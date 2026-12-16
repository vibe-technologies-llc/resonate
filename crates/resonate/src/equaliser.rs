use std::{path::Path, sync::Arc};

use resonate_core::{SampleRate, Switch, eq::Profile};
use resonate_engine::NodeName;
use resonate_eq::{
    Binding, BuiltIn, Catalogue, Corrected, Device, DeviceId, Fitted, Fitting, Kept, Measured,
    ProfileName, Response, Store, fit, search_preferring, suggest_preferring,
};
use resonate_listen::Listening;
use resonate_mpris::Reloadable;

use crate::{
    Cli, ConfigKey, Error, Result,
    cli::EqArgs,
    config,
    config::Config,
    measuring::{self, Room},
    online, reloading,
    sinks::select_sink,
    table::Table,
    words,
};

const DRAWN_AT: SampleRate = SampleRate::HZ_48000;

const NOTHING_TO_SHOW: &str = "—";

fn counted(read: resonate_eq::Result<Option<Profile>>) -> (String, String) {
    match read {
        Ok(profile) => {
            let profile = profile.unwrap_or_else(Profile::flat);
            (
                profile.bands().len().to_string(),
                format!("{}", profile.preamp()),
            )
        }

        Err(error) => {
            tracing::warn!(%error, "a kept curve could not be read for the list");
            (
                words::equaliser::unreadable().to_owned(),
                NOTHING_TO_SHOW.to_owned(),
            )
        }
    }
}

pub fn run(cli: &Cli, config: &Config, wanted: &EqArgs) -> Result<()> {
    let settings = crate::settings_path(cli)?;

    reloading::delivering(&settings, Some(Reloadable::Equaliser), || {
        performed(cli, config, wanted, &settings)
    })
}

fn performed(cli: &Cli, config: &Config, wanted: &EqArgs, settings: &Path) -> Result<()> {
    let store = Store::at(config::equaliser_dir()?);
    let bound = wanted.r#for.as_deref().map(NodeName::new);

    if let Some(text) = wanted.find.as_deref() {
        let sink = crate::sinks::wanted_sink(cli, config);

        return find(config, text, measurer_of(config, wanted, sink.as_ref()));
    }

    if wanted.suggest {
        return suggested(cli, config, wanted);
    }

    if wanted.list {
        return list(&store, config);
    }

    if let Some(name) = wanted.forget.as_deref() {
        return forget(&store, settings, config, name);
    }

    if wanted.forget_own {
        return forget_own(&store, settings, config, bound.as_ref());
    }

    if let Some(from) = wanted.import.as_deref() {
        return import(&store, settings, bound.as_ref(), wanted, from);
    }

    if let Some(from) = wanted.fit_measurement.as_deref() {
        return fit_measurement(&store, settings, bound.as_ref(), wanted, from);
    }

    if let Some(device) = wanted.fetch.as_deref() {
        return fetch(&store, settings, config, bound.as_ref(), wanted, device);
    }

    if let Some(text) = wanted.fetch_every.as_deref() {
        return fetch_every(&store, config, wanted, text);
    }

    if wanted.measure {
        let through = crate::sinks::wanted_sink(cli, config);

        return measure(
            &store,
            settings,
            config,
            through.as_ref(),
            bound.as_ref(),
            wanted,
        );
    }

    if let Some(to) = wanted.export.as_deref() {
        return export(&store, config, bound.as_ref(), wanted, to);
    }

    if wanted.unbind {
        return unbind(settings, bound.as_ref());
    }

    if let Some(name) = wanted.profile.as_deref() {
        return bind(&store, settings, bound.as_ref(), name);
    }

    if wanted.own {
        return bound_as(settings, bound.as_ref(), &Binding::Own);
    }

    if wanted.on || wanted.off {
        config::store(settings, ConfigKey::Equaliser, wanted.on)?;
        said!("{}", words::equaliser::switched(switched(wanted.on)));
        return Ok(());
    }

    print(&store, config, bound.as_ref())
}

fn switched(on: bool) -> &'static str {
    if on {
        words::equaliser::on()
    } else {
        words::equaliser::off()
    }
}

fn named(text: &str) -> Result<ProfileName> {
    Ok(ProfileName::standing(text)?)
}

fn spoken_of(sink: Option<&NodeName>) -> String {
    sink.map_or_else(
        || words::equaliser::every_other_device().to_owned(),
        |sink| sink.as_str().to_owned(),
    )
}

fn spoken_binding(binding: &Binding) -> String {
    match binding {
        Binding::Profile(name) => name.to_string(),
        Binding::Own => words::equaliser::its_own_curve().to_owned(),
    }
}

fn spoken_own(owner: Option<&NodeName>) -> String {
    words::equaliser::own_curve_of(spoken_of(owner))
}

fn curve_of(store: &Store, owner: Option<&NodeName>, binding: &Binding) -> Result<Option<Profile>> {
    Ok(match binding {
        Binding::Profile(name) => store.read(name)?,
        Binding::Own => Some(store.own(owner.map(NodeName::as_str))?),
    })
}

fn bind(store: &Store, settings: &Path, sink: Option<&NodeName>, name: &str) -> Result<()> {
    let name = named(name)?;

    if store.read(&name)?.is_none() {
        return Err(Error::Eq(resonate_eq::Error::NoSuchProfile));
    }

    bound_as(settings, sink, &Binding::Profile(name))
}

fn bound_as(settings: &Path, sink: Option<&NodeName>, binding: &Binding) -> Result<()> {
    let written = config::written(binding);

    match sink {
        Some(sink) => {
            config::store_in_table(settings, ConfigKey::EqualiserFor, sink.as_str(), written)?;
        }

        None => config::store(settings, ConfigKey::EqualiserProfile, written)?,
    }

    config::store(settings, ConfigKey::Equaliser, true)?;

    said!(
        "{}",
        words::equaliser::Bound {
            binding: spoken_binding(binding),
            sink: spoken_of(sink)
        }
        .said()
    );
    Ok(())
}

fn unbound_from(settings: &Path, sink: Option<&NodeName>) -> Result<()> {
    match sink {
        Some(sink) => config::clear_in_table(settings, ConfigKey::EqualiserFor, sink.as_str()),
        None => config::clear(settings, ConfigKey::EqualiserProfile),
    }
}

fn unbind(settings: &Path, sink: Option<&NodeName>) -> Result<()> {
    unbound_from(settings, sink)?;
    said!("{}", words::equaliser::unbound(spoken_of(sink)));
    Ok(())
}

fn import(
    store: &Store,
    settings: &Path,
    sink: Option<&NodeName>,
    wanted: &EqArgs,
    from: &Path,
) -> Result<()> {
    if wanted.own {
        let kept = Store::read_in(from)?;

        store.keep_own_read(sink.map(NodeName::as_str), &kept)?;
        said!(
            "{}",
            words::equaliser::ShapedFrom {
                bands: kept.profile.bands().len(),
                from: from.display().to_string(),
                own: spoken_own(sink)
            }
            .said()
        );
        passed_over(&kept);
        return bound_as(settings, sink, &Binding::Own);
    }

    let called = wanted.profile.as_deref().map(named).transpose()?;
    let held = unless_taken(
        store,
        &Store::name_for_import(from, called.as_ref()),
        wanted,
    )?;
    let (name, kept) = store.import(from, called.as_ref())?;

    replaced_if(held, &name);

    if kept.converted {
        said!(
            "{}",
            words::equaliser::KeptGraphic {
                bands: kept.profile.bands().len(),
                name: name.to_string(),
                rate: DRAWN_AT.to_string()
            }
            .said()
        );
    } else {
        said!(
            "{}",
            words::equaliser::Kept {
                bands: kept.profile.bands().len(),
                name: name.to_string()
            }
            .said()
        );
    }

    passed_over(&kept);

    if wanted.r#for.is_some() {
        return bind(store, settings, sink, name.as_str());
    }
    Ok(())
}

fn fit_measurement(
    store: &Store,
    settings: &Path,
    sink: Option<&NodeName>,
    wanted: &EqArgs,
    from: &Path,
) -> Result<()> {
    let target = target_of(wanted);
    let goal = Store::goal_named(target)?;
    let Measured {
        fitted,
        layout,
        passed_over,
    } = Store::fit_file(from, &goal, &Fitting::default())?;
    let called = wanted.profile.as_deref().map(named).transpose()?;
    let name = Store::name_for_import(from, called.as_ref());

    keep_fitted(
        store,
        settings,
        sink,
        wanted,
        &Fit {
            fitted: &fitted,
            target,
            origin: words::equaliser::TheLayoutFile {
                file: from.display().to_string(),
                layout: layout.label(),
            }
            .said(),
            passed_over,
            name,
        },
    )
}

fn target_of(wanted: &EqArgs) -> &str {
    wanted
        .target
        .as_deref()
        .unwrap_or(BuiltIn::HarmanOverEar2018.name())
}

struct Fit<'a> {
    fitted: &'a Fitted,
    target: &'a str,
    origin: String,
    passed_over: usize,
    name: ProfileName,
}

fn keep_fitted(
    store: &Store,
    settings: &Path,
    sink: Option<&NodeName>,
    wanted: &EqArgs,
    kept: &Fit,
) -> Result<()> {
    let Fit {
        fitted,
        target,
        origin,
        passed_over,
        name,
    } = kept;
    let bands = fitted.profile.bands().len();

    let told = words::equaliser::FittedToward {
        after: format!("{:.1}", fitted.off_by_db_after),
        bands,
        before: format!("{:.1}", fitted.off_by_db_before),
        target: *target,
    }
    .said();

    if wanted.own {
        store.keep_own(sink.map(NodeName::as_str), &fitted.profile)?;
        said!(
            "{}",
            words::equaliser::ShapedFromTold {
                origin,
                own: spoken_own(sink),
                told: &told
            }
            .said()
        );
        measurement_passed_over(*passed_over);
        return bound_as(settings, sink, &Binding::Own);
    }

    let held = unless_taken(store, name, wanted)?;

    store.keep(name, &fitted.profile)?;
    replaced_if(held, name);
    said!(
        "{}",
        words::equaliser::KeptFromTold {
            name: name.to_string(),
            origin,
            told: &told
        }
        .said()
    );
    measurement_passed_over(*passed_over);

    if wanted.r#for.is_some() {
        return bind(store, settings, sink, name.as_str());
    }
    Ok(())
}

fn measure(
    store: &Store,
    settings: &Path,
    config: &Config,
    through: Option<&NodeName>,
    sink: Option<&NodeName>,
    wanted: &EqArgs,
) -> Result<()> {
    let through = measured_through(through, sink)?;
    let through = through.as_ref();
    let target = target_of(wanted);
    let goal = Store::goal_named(target)?;
    let called = wanted.profile.as_deref().map(named).transpose()?;
    let name = called.unwrap_or_else(|| ProfileName::after(words::equaliser::measured()));

    if !wanted.own {
        unless_taken(store, &name, wanted)?;
    }

    let from = match wanted.microphone.as_deref() {
        None => config.listen_from.clone().unwrap_or_default(),
        Some("") => Listening::Microphone(None),
        Some(name) => Listening::Microphone(Some(NodeName::new(name.to_owned()))),
    };
    let heard_from = match &from {
        Listening::Desktop => words::equaliser::what_the_desktop_plays().to_owned(),
        Listening::Microphone(None) => words::equaliser::the_default_microphone().to_owned(),
        Listening::Microphone(Some(name)) => name.to_string(),
    };

    told!(
        "{}",
        words::equaliser::PlayingASweep {
            heard: heard_from,
            seconds: (measuring::SWEEP_FOR + measuring::HEARD_AFTER_THE_SWEEP).as_secs(),
            through: through.map_or(words::equaliser::the_default_output(), NodeName::as_str)
        }
        .said()
    );

    let heard: Response =
        measuring::measured_by(&Room { through, from }, &resonate_listen::Hearing::new())?;
    let measured = match wanted.calibration.as_deref() {
        Some(file) => measuring::calibrated(&heard, &Store::response_in(file)?.response)?,
        None => heard,
    };

    if let Some(to) = wanted.keep_measurement.as_deref() {
        measuring::kept_whole(to, measuring::as_csv(&measured).as_bytes()).map_err(|source| {
            Error::WriteMeasurement {
                path: to.to_path_buf(),
                source,
            }
        })?;
        said!(
            "{}",
            words::equaliser::wrote_the_measurement(to.display().to_string())
        );
    }

    let fitted = fit(&measured, &goal, &Fitting::default())?;

    keep_fitted(
        store,
        settings,
        sink,
        wanted,
        &Fit {
            fitted: &fitted,
            target,
            origin: words::equaliser::the_sweep().to_owned(),
            passed_over: 0,
            name,
        },
    )
}

fn measured_through(
    through: Option<&NodeName>,
    bound: Option<&NodeName>,
) -> Result<Option<NodeName>> {
    match (through, bound) {
        (Some(through), Some(bound)) if through != bound => Err(Error::MeasuredThroughAnother {
            through: through.clone(),
            bound: bound.clone(),
        }),
        (None, Some(bound)) => Ok(Some(bound.clone())),
        (through, _) => Ok(through.cloned()),
    }
}

fn fetch_every(store: &Store, config: &Config, wanted: &EqArgs, text: &str) -> Result<()> {
    let (corrections, catalogue) = asked(config)?;
    let devices: Vec<&Device> = search_preferring(&catalogue, text, None)
        .into_iter()
        .filter_map(|found| catalogue.device(found))
        .collect();

    if devices.is_empty() {
        said!("{}", words::equaliser::nothing_measured());
        return Ok(());
    }

    let ids: Vec<DeviceId> = devices.iter().map(|device| device.id.clone()).collect();
    let mut kept = 0;

    for (device, fetched) in devices.into_iter().zip(corrections.profiles(&ids)) {
        match fetched.profile {
            Ok(Some(profile)) => {
                let name = ProfileName::after(&named_by_measurer(device));
                let held = store.holds(&name);

                if held && !wanted.replace {
                    said!("{}", words::equaliser::already_kept(name.to_string()));
                    continue;
                }

                store.keep(&name, &profile)?;
                replaced_if(held, &name);
                said!(
                    "{}",
                    words::equaliser::Kept {
                        bands: profile.bands().len(),
                        name: name.to_string()
                    }
                    .said()
                );
                kept += 1;
            }

            Ok(None) => said!("{}", words::equaliser::no_correction(device.shown())),

            Err(error) => {
                tracing::warn!(%error, device = %fetched.device, "a correction could not be fetched");
                said!("{}", words::equaliser::not_fetched(device.shown()));
            }
        }
    }

    said!(
        "{}",
        words::equaliser::KeptCorrections {
            asked: ids.len(),
            kept
        }
        .said()
    );
    Ok(())
}

fn named_by_measurer(device: &Device) -> String {
    match device.rig.as_deref() {
        Some(rig) => format!("{} ({} on {rig})", device.label, device.measured_by),
        None => format!("{} ({})", device.label, device.measured_by),
    }
}

fn measurement_passed_over(passed_over: usize) {
    if passed_over > 0 {
        said!("{}", words::equaliser::measurement_passed_over(passed_over));
    }
}

fn replaced_if(held: bool, name: &ProfileName) {
    if held {
        said!("{}", words::equaliser::replaced(name.to_string()));
    }
}

fn unless_taken(store: &Store, name: &ProfileName, wanted: &EqArgs) -> Result<bool> {
    let held = store.holds(name);

    if held && !wanted.replace {
        return Err(Error::ProfileKeptAlready { name: name.clone() });
    }
    Ok(held)
}

fn passed_over(kept: &Kept) {
    if kept.passed_over > 0 {
        said!("{}", words::equaliser::lines_passed_over(kept.passed_over));
    }

    if kept.approximated > 0 {
        said!(
            "{}",
            words::equaliser::filters_approximated(kept.approximated)
        );
    }

    if kept.clamped > 0 {
        said!("{}", words::equaliser::values_clamped(kept.clamped));
    }
}

fn export(
    store: &Store,
    config: &Config,
    sink: Option<&NodeName>,
    wanted: &EqArgs,
    to: &Path,
) -> Result<()> {
    let (spoken, profile, standing_in) = match wanted.profile.as_deref() {
        Some(name) => {
            let name = named(name)?;
            let standing_in = store.path_of(&name);
            (name.to_string(), store.read(&name)?, standing_in)
        }

        None if wanted.own => {
            let owner = sink.map(NodeName::as_str);
            (
                spoken_own(sink),
                Some(store.own(owner)?),
                store.own_path(owner)?,
            )
        }

        None => {
            let (owner, binding) =
                bound_to(config, sink).ok_or(Error::Eq(resonate_eq::Error::NoSuchProfile))?;
            (
                spoken_binding(binding),
                curve_of(store, owner, binding)?,
                store.file_of(owner.map(NodeName::as_str), binding)?,
            )
        }
    };
    let profile = profile.ok_or(Error::Eq(resonate_eq::Error::NoSuchProfile))?;

    store.export(&profile, Some(&standing_in), to)?;
    said!(
        "{}",
        words::equaliser::Wrote {
            path: to.display().to_string(),
            spoken
        }
        .said()
    );
    Ok(())
}

fn forget(store: &Store, settings: &Path, config: &Config, name: &str) -> Result<()> {
    let name = named(name)?;

    if !store.forget(&name)? {
        return Err(Error::Eq(resonate_eq::Error::NoSuchProfile));
    }

    let forgotten = Binding::Profile(name.clone());

    if let Some(bindings) = config.equaliser_for.as_ref() {
        if bindings.fallback() == Some(&forgotten) {
            config::clear(settings, ConfigKey::EqualiserProfile)?;
        }

        for (sink, bound) in bindings.by_sink() {
            if *bound == forgotten {
                config::clear_in_table(settings, ConfigKey::EqualiserFor, sink.as_str())?;
            }
        }
    }

    said!("{}", words::equaliser::forgot(name.to_string()));
    Ok(())
}

fn forget_own(
    store: &Store,
    settings: &Path,
    config: &Config,
    sink: Option<&NodeName>,
) -> Result<()> {
    let held = store.forget_own(sink.map(NodeName::as_str))?;
    let bound = bound_to_its_own(config, sink);

    if !held && !bound {
        return Err(Error::Eq(resonate_eq::Error::NoOwnCurve));
    }

    if bound {
        unbound_from(settings, sink)?;
    }

    said!("{}", words::equaliser::forgot(spoken_own(sink)));
    Ok(())
}

fn bound_to_its_own(config: &Config, owner: Option<&NodeName>) -> bool {
    config
        .equaliser_for
        .as_ref()
        .and_then(|bindings| bindings.of(owner))
        == Some(&Binding::Own)
}

fn bound_to<'c>(
    config: &'c Config,
    sink: Option<&NodeName>,
) -> Option<(Option<&'c NodeName>, &'c Binding)> {
    config
        .equaliser_for
        .as_ref()
        .and_then(|bindings| bindings.for_sink(sink))
}

fn list(store: &Store, config: &Config) -> Result<()> {
    let names = store.names()?;
    let owners = store.owners()?;

    if names.is_empty() && owners.is_empty() {
        said!(
            "{}",
            words::equaliser::no_profiles(store.folder().display().to_string())
        );
        return Ok(());
    }

    if !names.is_empty() {
        profiles(store, config, &names);
    }

    if !owners.is_empty() {
        if !names.is_empty() {
            said!();
        }

        own_curves(store, config, &owners);
    }
    Ok(())
}

fn own_curves(store: &Store, config: &Config, owners: &[Option<String>]) {
    let mut table = Table::new(vec![
        words::equaliser::own_curve_heading(),
        words::equaliser::bands_heading(),
        words::equaliser::preamp_heading(),
        words::equaliser::bound_heading(),
    ]);

    for owner in owners {
        let owner = owner.as_deref().map(NodeName::new);
        let (bands, preamp) = counted(store.own(owner.as_ref().map(NodeName::as_str)).map(Some));
        let bound = bound_to_its_own(config, owner.as_ref());

        table.push(vec![
            spoken_of(owner.as_ref()),
            bands,
            preamp,
            if bound {
                words::equaliser::yes()
            } else {
                NOTHING_TO_SHOW
            }
            .to_owned(),
        ]);
    }

    said_on!("{}", table.render());
}

fn profiles(store: &Store, config: &Config, names: &[ProfileName]) {
    let mut table = Table::new(vec![
        words::equaliser::profile_heading(),
        words::equaliser::bands_heading(),
        words::equaliser::preamp_heading(),
        words::equaliser::bound_to_heading(),
    ]);

    for name in names {
        let (bands, preamp) = counted(store.read(name));
        let binding = Binding::Profile(name.clone());
        let bound = config.equaliser_for.as_ref().map_or_else(Vec::new, |held| {
            held.by_sink()
                .filter(|(_, to)| **to == binding)
                .map(|(sink, _)| sink.as_str().to_owned())
                .chain(
                    (held.fallback() == Some(&binding))
                        .then(|| words::equaliser::every_other_device().to_owned()),
                )
                .collect()
        });

        table.push(vec![
            name.to_string(),
            bands,
            preamp,
            if bound.is_empty() {
                NOTHING_TO_SHOW.to_owned()
            } else {
                bound.join(", ")
            },
        ]);
    }

    said_on!("{}", table.render());
}

fn print(store: &Store, config: &Config, sink: Option<&NodeName>) -> Result<()> {
    said!(
        "{}",
        words::equaliser::switched(switched(config.is_on(Switch::Equaliser)))
    );

    match config
        .equaliser_for
        .as_ref()
        .filter(|held| !held.is_empty())
    {
        Some(bindings) => {
            let mut table = Table::new(vec![
                words::equaliser::device_heading(),
                words::equaliser::bound_to_heading(),
            ]);

            if let Some(fallback) = bindings.fallback() {
                table.push(vec![
                    words::equaliser::every_other_device().to_owned(),
                    spoken_binding(fallback),
                ]);
            }

            for (device, binding) in bindings.by_sink() {
                table.push(vec![device.as_str().to_owned(), spoken_binding(binding)]);
            }

            said_on!("{}", table.render());
        }

        None => said!("{}", words::equaliser::nothing_bound()),
    }

    let Some((owner, binding)) = bound_to(config, sink) else {
        return Ok(());
    };

    let spoken = match (binding, owner) {
        (Binding::Own, None) if sink.is_some() => spoken_own(None),
        _ => spoken_binding(binding),
    };
    let profile = match curve_of(store, owner, binding) {
        Ok(Some(profile)) => profile,

        Ok(None) => {
            said!("\n{}", words::equaliser::bound_but_not_kept(spoken));
            return Ok(());
        }

        Err(error) => {
            tracing::warn!(%error, binding = %spoken, "a bound curve could not be read");
            said!("\n{}", words::equaliser::bound_but_unreadable(spoken));
            return Ok(());
        }
    };

    said!(
        "\n{}",
        words::equaliser::ForSink {
            sink: spoken_of(sink),
            spoken
        }
        .said()
    );
    said!("{}", words::equaliser::preamp(profile.preamp().to_string()));

    if let Some(target) = profile.target() {
        said!(
            "{}",
            words::equaliser::FittedToGraphic {
                points: target.points().len(),
                rate: DRAWN_AT.to_string()
            }
            .said()
        );
    }

    if profile.bands().is_empty() {
        said!("{}", words::equaliser::holds_no_bands());
        return Ok(());
    }

    let mut table = Table::new(vec![
        "#",
        words::equaliser::type_heading(),
        words::equaliser::frequency_heading(),
        words::equaliser::gain_heading(),
        "Q",
        "",
    ]);

    for (at, band) in profile.bands().iter().enumerate() {
        table.push(vec![
            (at + 1).to_string(),
            band.kind.label().to_owned(),
            format!("{}", band.frequency),
            format!("{}", band.gain),
            format!("{}", band.q),
            if band.on {
                String::new()
            } else {
                words::equaliser::off().to_owned()
            },
        ]);
    }

    said_on!("{}", table.render());
    said!(
        "{}",
        words::equaliser::peak(format!("{:+.2}", profile.peak_db(DRAWN_AT)))
    );
    Ok(())
}

fn asked(config: &Config) -> Result<(Corrected, Arc<Catalogue>)> {
    let corrections = online::corrections_asked_for(config, None)?;
    let catalogue = corrections.catalogue()?;
    Ok((corrections, catalogue))
}

fn measurer_of<'a>(
    config: &'a Config,
    wanted: &'a EqArgs,
    sink: Option<&NodeName>,
) -> Option<&'a str> {
    wanted
        .measurer
        .as_deref()
        .or_else(|| config.equaliser_measurer_for(sink))
}

#[cfg(feature = "ui")]
pub fn measured_by(config: &Config) -> resonate_ui::Measurers {
    resonate_ui::Measurers {
        fallback: config.equaliser_measurer().map(str::to_owned),
        by_sink: config.equaliser_measurer_for.clone(),
    }
}

fn find(config: &Config, text: &str, measurer: Option<&str>) -> Result<()> {
    let (_, catalogue) = asked(config)?;
    let hits = search_preferring(&catalogue, text, measurer);

    if hits.is_empty() {
        said!("{}", words::equaliser::nothing_measured());
        return Ok(());
    }

    let mut table = Table::new(vec![
        words::equaliser::device_heading(),
        words::equaliser::measured_by_heading(),
        words::equaliser::rig_heading(),
        words::equaliser::path_heading(),
    ]);

    for device in hits.into_iter().filter_map(|found| catalogue.device(found)) {
        table.push(vec![
            device.label.clone(),
            device.measured_by.clone(),
            device.rig.clone().unwrap_or_else(|| "—".to_owned()),
            device.id.as_str().to_owned(),
        ]);
    }

    said_on!("{}", table.render());
    Ok(())
}

fn measurer_missed(asked_for: Option<&str>, chosen: &str) -> Option<String> {
    let asked_for = asked_for?;
    (asked_for.trim().to_lowercase() != chosen.trim().to_lowercase()).then(|| {
        words::equaliser::MeasurerMissed {
            asked: asked_for,
            chosen,
        }
        .said()
    })
}

fn suggested(cli: &Cli, config: &Config, wanted: &EqArgs) -> Result<()> {
    let sink = select_sink(
        crate::surveyed::sinks()?,
        crate::sinks::wanted_sink(cli, config).as_ref(),
    )?;

    said!(
        "{}",
        words::equaliser::Sink {
            description: &sink.description,
            name: sink.name.as_str()
        }
        .said()
    );

    let measurer = measurer_of(config, wanted, Some(&sink.name));

    let (_, catalogue) = asked(config)?;

    match suggest_preferring(&catalogue, &sink.description, measurer)
        .and_then(|found| catalogue.device(found))
    {
        Some(device) => {
            said!("{}", words::equaliser::looks_like(device.shown()));

            if let Some(told) = measurer_missed(measurer, &device.measured_by) {
                said!("{told}");
            }

            said!(
                "{}",
                words::equaliser::FetchIt {
                    device: device.id.as_str(),
                    sink: sink.name.as_str()
                }
                .said()
            );
        }

        None => {
            said!("{}", words::equaliser::not_clear_enough())
        }
    }
    Ok(())
}

fn fetch(
    store: &Store,
    settings: &Path,
    config: &Config,
    sink: Option<&NodeName>,
    wanted: &EqArgs,
    device: &str,
) -> Result<()> {
    let (corrections, _) = asked(config)?;
    let id = DeviceId::new(device)?;

    let profile = corrections
        .profile(&id)?
        .ok_or(Error::Eq(resonate_eq::Error::NoSuchProfile))?;

    if wanted.own {
        store.keep_own(sink.map(NodeName::as_str), &profile)?;
        said!(
            "{}",
            words::equaliser::ShapedFrom {
                bands: profile.bands().len(),
                from: id.to_string(),
                own: spoken_own(sink)
            }
            .said()
        );
        return bound_as(settings, sink, &Binding::Own);
    }

    let name = match wanted.profile.as_deref() {
        Some(name) => named(name)?,
        None => ProfileName::after(id.as_str().rsplit('/').next().unwrap_or(device)),
    };
    let held = unless_taken(store, &name, wanted)?;

    store.keep(&name, &profile)?;
    replaced_if(held, &name);
    said!(
        "{}",
        words::equaliser::Kept {
            bands: profile.bands().len(),
            name: name.to_string()
        }
        .said()
    );

    if wanted.r#for.is_some() {
        return bind(store, settings, sink, name.as_str());
    }
    Ok(())
}

#[cfg(feature = "ui")]
pub fn bound(config: &Config) -> resonate_ui::Bindings {
    let Some(bindings) = config.equaliser_for.as_ref() else {
        return resonate_ui::Bindings {
            enabled: config.is_on(Switch::Equaliser),
            ..resonate_ui::Bindings::default()
        };
    };

    resonate_ui::Bindings {
        enabled: config.is_on(Switch::Equaliser),
        fallback: bindings.fallback().cloned(),
        by_sink: bindings
            .by_sink()
            .map(|(sink, binding)| (sink.clone(), binding.clone()))
            .collect(),
    }
}

pub fn resolved(config: &Config) -> resonate_engine::Equalisation {
    let Ok(folder) = config::equaliser_dir() else {
        return resonate_engine::Equalisation::default();
    };

    resolved_in(&Store::at(folder), config)
}

fn resolved_in(store: &Store, config: &Config) -> resonate_engine::Equalisation {
    let in_force = config.bindings_in_force();
    let Some(bindings) = in_force.as_ref() else {
        return resonate_engine::Equalisation {
            enabled: config.is_on(Switch::Equaliser),
            ..resonate_engine::Equalisation::default()
        };
    };

    let held = |owner: Option<&NodeName>, binding: &Binding| -> Arc<Profile> {
        match curve_of(store, owner, binding) {
            Ok(Some(profile)) => Arc::new(profile),

            Ok(None) => {
                tracing::warn!(
                    binding = %spoken_binding(binding),
                    "a binding names a profile that is not kept, so it plays flat"
                );
                Arc::new(Profile::flat())
            }

            Err(error) => {
                tracing::warn!(
                    %error,
                    binding = %spoken_binding(binding),
                    "a bound curve could not be read, so it plays flat"
                );
                Arc::new(Profile::flat())
            }
        }
    };

    resonate_engine::Equalisation {
        enabled: config.is_on(Switch::Equaliser),
        bound: bindings
            .by_sink()
            .map(|(sink, binding)| (sink.clone(), held(Some(sink), binding)))
            .collect(),
        fallback: bindings.fallback().map(|binding| held(None, binding)),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        env, fs,
        path::PathBuf,
        process,
        sync::atomic::{AtomicU64, Ordering},
    };

    use clap::Parser;
    use resonate_core::Switch;

    use super::*;
    use crate::cli::Sub;

    const DEVICE: &str = "alsa_output.usb-Sennheiser_HD_650.analog-stereo";
    const PARAMETRIC: &str = "Preamp: -6.1 dB\nFilter 1: ON LSC Fc 105 Hz Gain 6.4 dB Q 0.70\n";

    struct Scratch {
        folder: PathBuf,
        store: Store,
    }

    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);

            let folder = env::temp_dir().join(format!(
                "resonate-equaliser-{}-{}",
                process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));

            fs::create_dir_all(&folder).expect("a writable temporary directory");
            fs::write(folder.join("config.toml"), "").expect("a writable temporary directory");
            fs::write(folder.join("profile.txt"), PARAMETRIC)
                .expect("a writable temporary directory");
            Self {
                store: Store::at(folder.join("equaliser")),
                folder,
            }
        }

        fn settings(&self) -> PathBuf {
            self.folder.join("config.toml")
        }

        fn profile_file(&self) -> PathBuf {
            self.folder.join("profile.txt")
        }

        fn config(&self) -> Config {
            config::load(Some(&self.settings())).expect("the settings read back")
        }

        fn bound(&self, owner: Option<&NodeName>) -> Option<Binding> {
            self.config()
                .equaliser_for
                .as_ref()
                .and_then(|bindings| bindings.of(owner))
                .cloned()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn asked(arguments: &[&str]) -> EqArgs {
        let parsed = Cli::try_parse_from(["resonate", "eq"].iter().chain(arguments));
        let Ok(Cli {
            command: Some(Sub::Eq(wanted)),
            ..
        }) = parsed
        else {
            panic!("{arguments:?} was refused: {parsed:?}");
        };
        wanted
    }

    #[test]
    fn a_measurer_is_asked_for_beside_a_search_or_a_suggestion_and_nowhere_else() {
        assert_eq!(
            asked(&["--find", "hd 650", "--measurer", "Rtings"])
                .measurer
                .as_deref(),
            Some("Rtings")
        );
        assert_eq!(
            asked(&["--suggest", "--measurer", "crinacle"])
                .measurer
                .as_deref(),
            Some("crinacle")
        );

        for refused in [
            &["--measurer", "Rtings"][..],
            &["--list", "--measurer", "Rtings"],
            &["--fetch", "a/b/C", "--measurer", "Rtings"],
        ] {
            assert!(
                Cli::try_parse_from(["resonate", "eq"].iter().chain(refused)).is_err(),
                "{refused:?} was taken"
            );
        }
    }

    #[test]
    fn the_measurer_a_flag_names_outranks_the_one_the_settings_keep() {
        let kept = Config {
            equaliser_measurer: Some("Rtings".to_owned()),
            ..Config::default()
        };
        let plain = asked(&["--suggest"]);
        let flagged = asked(&["--suggest", "--measurer", "crinacle"]);

        assert_eq!(measurer_of(&kept, &plain, None), Some("Rtings"));
        assert_eq!(measurer_of(&kept, &flagged, None), Some("crinacle"));
        assert_eq!(measurer_of(&Config::default(), &plain, None), None);
    }

    #[test]
    fn the_measurer_kept_for_the_sink_outranks_the_one_for_every_device_and_a_flag_outranks_both() {
        let dac = NodeName::new("alsa_output.dac");
        let kept = Config {
            equaliser_measurer: Some("Rtings".to_owned()),
            equaliser_measurer_for: BTreeMap::from([(dac.clone(), "oratory1990".to_owned())]),
            ..Config::default()
        };
        let plain = asked(&["--suggest"]);
        let flagged = asked(&["--suggest", "--measurer", "crinacle"]);

        assert_eq!(measurer_of(&kept, &plain, Some(&dac)), Some("oratory1990"));
        assert_eq!(measurer_of(&kept, &flagged, Some(&dac)), Some("crinacle"));
        assert_eq!(
            measurer_of(&kept, &plain, Some(&NodeName::new("alsa_output.other"))),
            Some("Rtings")
        );
    }

    #[test]
    fn a_measurer_that_did_not_measure_the_suggested_device_is_said_to_have_missed_it() {
        assert_eq!(measurer_missed(None, "Rtings"), None);
        assert_eq!(measurer_missed(Some(" rtings"), "Rtings"), None);
        assert_eq!(
            measurer_missed(Some("crinacle"), "Rtings").as_deref(),
            Some("crinacle measured nothing for it: Rtings's is the best ranked")
        );
    }

    #[test]
    fn a_file_read_in_as_a_devices_own_curve_shapes_that_curve_and_binds_it() {
        let scratch = Scratch::new();
        let device = NodeName::new(DEVICE);
        let from = scratch.profile_file();
        let wanted = asked(&[
            "--import",
            from.to_str().expect("a UTF-8 path"),
            "--own",
            "--for",
            DEVICE,
        ]);

        import(
            &scratch.store,
            &scratch.settings(),
            Some(&device),
            &wanted,
            &from,
        )
        .expect("the file reads in");

        assert_eq!(
            scratch.store.own(Some(DEVICE)).expect("it reads"),
            Store::read_in(&from).expect("it reads").profile
        );
        assert!(
            scratch.store.names().expect("it walks").is_empty(),
            "an own curve was kept as a named profile as well"
        );
        assert_eq!(scratch.bound(Some(&device)), Some(Binding::Own));
        assert_eq!(scratch.bound(None), None);
        assert!(scratch.config().is_on(Switch::Equaliser));
    }

    fn dipped_measurement(scratch: &Scratch) -> PathBuf {
        let text: String = (0..60)
            .map(|step| {
                let hertz = 20.0 * 1.12_f64.powi(step);
                let level = if (3_000.0..6_000.0).contains(&hertz) {
                    -5.0
                } else {
                    0.0
                };
                format!("{hertz:.2}, {level:.2}\n")
            })
            .collect();
        let file = scratch.folder.join("dipped.csv");

        fs::write(&file, format!("frequency,raw\n{text}")).expect("a writable temporary directory");
        file
    }

    #[test]
    fn a_measurement_is_fitted_toward_a_target_only_where_one_is_given_a_measurement() {
        let wanted = asked(&["--fit-measurement", "m.txt", "--target", "flat"]);

        assert_eq!(wanted.fit_measurement, Some(PathBuf::from("m.txt")));
        assert_eq!(wanted.target.as_deref(), Some("flat"));
        assert!(asked(&["--fit-measurement", "m.txt"]).target.is_none());

        for refused in [
            &["--target", "flat"][..],
            &["--fit-measurement", "m.txt", "--import", "p.txt"],
            &["--fit-measurement", "m.txt", "--fetch", "a/b/C"],
            &["--fit-measurement", "m.txt", "--export", "p.txt"],
            &["--fit-measurement", "m.txt", "--list"],
            &["--fit-measurement", "m.txt", "--on"],
        ] {
            assert!(
                Cli::try_parse_from(["resonate", "eq"].iter().chain(refused)).is_err(),
                "{refused:?} was taken"
            );
        }

        assert!(
            Cli::try_parse_from([
                "resonate",
                "eq",
                "--fit-measurement",
                "m.txt",
                "--profile",
                "mine",
                "--for",
                DEVICE,
            ])
            .is_ok()
        );
    }

    #[test]
    fn the_same_headphones_from_two_measurers_are_kept_under_names_that_tell_them_apart() {
        let by = |measured_by: &str, rig: Option<&str>| Device {
            id: DeviceId::new("a/over-ear/HIFIMAN Ananda").expect("a path"),
            label: "HIFIMAN Ananda".to_owned(),
            measured_by: measured_by.to_owned(),
            rig: rig.map(str::to_owned),
        };

        assert_eq!(
            named_by_measurer(&by("oratory1990", None)),
            "HIFIMAN Ananda (oratory1990)"
        );
        assert_eq!(
            named_by_measurer(&by("crinacle", Some("GRAS 43AG-7"))),
            "HIFIMAN Ananda (crinacle on GRAS 43AG-7)"
        );
    }

    fn refused(arguments: &[&str]) -> bool {
        Cli::try_parse_from(["resonate", "eq"].iter().chain(arguments)).is_err()
    }

    #[test]
    fn a_live_measurement_takes_the_targets_and_names_of_a_file_and_the_microphone_it_hears_with() {
        let wanted = asked(&[
            "--measure",
            "--microphone",
            "--target",
            "flat",
            "--keep-measurement",
            "m.csv",
            "--calibration",
            "mic.cal",
            "--profile",
            "mine",
            "--for",
            DEVICE,
        ]);

        assert!(wanted.measure);
        assert_eq!(wanted.microphone.as_deref(), Some(""));
        assert_eq!(wanted.target.as_deref(), Some("flat"));
        assert_eq!(wanted.keep_measurement, Some(PathBuf::from("m.csv")));
        assert_eq!(wanted.calibration, Some(PathBuf::from("mic.cal")));
        assert_eq!(
            asked(&["--measure", "--microphone", "usb-mic"])
                .microphone
                .as_deref(),
            Some("usb-mic")
        );
        assert!(asked(&["--measure", "--own"]).own);

        for refused_alone in [
            &["--microphone"][..],
            &["--keep-measurement", "m.csv"],
            &["--calibration", "mic.cal"],
            &["--measure", "--import", "p.txt"],
            &["--measure", "--fetch", "a/b/C"],
            &["--measure", "--fit-measurement", "m.txt"],
            &["--measure", "--list"],
            &["--measure", "--on"],
            &["--measure", "--fetch-every", "hd 650"],
        ] {
            assert!(refused(refused_alone), "{refused_alone:?} was taken");
        }
    }

    #[test]
    fn every_measurers_correction_of_a_device_is_asked_for_by_itself_and_nothing_beside_it() {
        assert_eq!(
            asked(&["--fetch-every", "hd 650"]).fetch_every.as_deref(),
            Some("hd 650")
        );

        for refused_beside in [
            &["--fetch-every", "hd 650", "--fetch", "a/b/C"][..],
            &["--fetch-every", "hd 650", "--find", "hd 650"],
            &["--fetch-every", "hd 650", "--profile", "mine"],
            &["--fetch-every", "hd 650", "--for", DEVICE],
            &["--fetch-every", "hd 650", "--fit-measurement", "m.txt"],
        ] {
            assert!(refused(refused_beside), "{refused_beside:?} was taken");
        }
    }

    #[test]
    fn a_fitted_measurement_is_kept_under_the_name_given_and_bound_where_a_device_is_named() {
        let scratch = Scratch::new();
        let device = NodeName::new(DEVICE);
        let from = dipped_measurement(&scratch);
        let wanted = asked(&[
            "--fit-measurement",
            from.to_str().expect("a UTF-8 path"),
            "--target",
            "flat",
            "--profile",
            "dipped",
            "--for",
            DEVICE,
        ]);

        fit_measurement(
            &scratch.store,
            &scratch.settings(),
            Some(&device),
            &wanted,
            &from,
        )
        .expect("the measurement is fitted");

        let name = ProfileName::new("dipped").expect("a usable name");
        let kept = scratch
            .store
            .read(&name)
            .expect("it reads")
            .expect("it is kept");

        assert!(!kept.bands().is_empty());
        assert!(kept.bands().iter().any(|band| band.gain.decibels() > 2.0));
        assert_eq!(scratch.bound(Some(&device)), Some(Binding::Profile(name)));
        assert!(scratch.config().is_on(Switch::Equaliser));
    }

    #[test]
    fn a_fitted_measurement_with_own_shapes_the_devices_own_curve_and_keeps_no_profile() {
        let scratch = Scratch::new();
        let device = NodeName::new(DEVICE);
        let from = dipped_measurement(&scratch);
        let wanted = asked(&[
            "--fit-measurement",
            from.to_str().expect("a UTF-8 path"),
            "--own",
            "--for",
            DEVICE,
        ]);

        fit_measurement(
            &scratch.store,
            &scratch.settings(),
            Some(&device),
            &wanted,
            &from,
        )
        .expect("the measurement is fitted");

        assert!(
            !scratch
                .store
                .own(Some(DEVICE))
                .expect("it reads")
                .bands()
                .is_empty()
        );
        assert!(scratch.store.names().expect("it walks").is_empty());
        assert_eq!(scratch.bound(Some(&device)), Some(Binding::Own));
    }

    #[test]
    fn a_target_file_is_read_in_place_of_a_built_in_and_a_missing_one_keeps_nothing() {
        let scratch = Scratch::new();
        let from = dipped_measurement(&scratch);
        let target = scratch.folder.join("target.csv");
        let target_text: String = (0..30)
            .map(|step| format!("{:.2},0\n", 20.0 * 1.3_f64.powi(step)))
            .collect();

        fs::write(&target, format!("frequency,raw\n{target_text}"))
            .expect("a writable temporary directory");

        let by_file = asked(&[
            "--fit-measurement",
            from.to_str().expect("a UTF-8 path"),
            "--target",
            target.to_str().expect("a UTF-8 path"),
            "--profile",
            "by-file",
        ]);

        fit_measurement(&scratch.store, &scratch.settings(), None, &by_file, &from)
            .expect("fitted to the file");

        assert_eq!(scratch.store.names().expect("it walks").len(), 1);

        let missing = scratch.folder.join("missing.csv");
        let by_missing = asked(&[
            "--fit-measurement",
            from.to_str().expect("a UTF-8 path"),
            "--target",
            missing.to_str().expect("a UTF-8 path"),
            "--profile",
            "by-missing",
        ]);

        assert!(matches!(
            fit_measurement(
                &scratch.store,
                &scratch.settings(),
                None,
                &by_missing,
                &from
            ),
            Err(Error::Eq(resonate_eq::Error::Store { .. }))
        ));
        assert_eq!(scratch.store.names().expect("it walks").len(), 1);
    }

    #[test]
    fn a_measurement_already_on_its_target_keeps_no_profile() {
        let scratch = Scratch::new();
        let text: String = (0..40)
            .map(|step| format!("{:.2} 0\n", 20.0 * 1.2_f64.powi(step)))
            .collect();
        let from = scratch.folder.join("flat.txt");

        fs::write(&from, text).expect("a writable temporary directory");

        let wanted = asked(&[
            "--fit-measurement",
            from.to_str().expect("a UTF-8 path"),
            "--target",
            "flat",
        ]);

        assert!(matches!(
            fit_measurement(&scratch.store, &scratch.settings(), None, &wanted, &from),
            Err(Error::Eq(resonate_eq::Error::NothingToCorrect { .. }))
        ));
        assert!(scratch.store.names().expect("it walks").is_empty());
    }

    #[test]
    fn a_device_is_bound_to_its_own_curve_without_one_being_shaped_first() {
        let scratch = Scratch::new();

        bound_as(&scratch.settings(), None, &Binding::Own).expect("the settings are written");

        assert_eq!(scratch.bound(None), Some(Binding::Own));
        assert!(scratch.config().is_on(Switch::Equaliser));
        assert!(scratch.store.owners().expect("it walks").is_empty());
    }

    #[test]
    fn an_own_curve_forgotten_takes_its_file_and_its_binding_and_nothing_else() {
        let scratch = Scratch::new();
        let device = NodeName::new(DEVICE);
        let other = NodeName::new("alsa_output.pci");
        let flat = Profile::flat();

        scratch
            .store
            .keep_own(Some(DEVICE), &flat)
            .expect("a writable folder");
        scratch
            .store
            .keep_own(Some(other.as_str()), &flat)
            .expect("a writable folder");
        bound_as(&scratch.settings(), Some(&device), &Binding::Own).expect("written");
        bound_as(&scratch.settings(), Some(&other), &Binding::Own).expect("written");
        bound_as(&scratch.settings(), None, &Binding::Own).expect("written");

        forget_own(
            &scratch.store,
            &scratch.settings(),
            &scratch.config(),
            Some(&device),
        )
        .expect("the curve is forgotten");

        assert_eq!(
            scratch.store.owners().expect("it walks"),
            vec![Some(other.as_str().to_owned())]
        );
        assert_eq!(scratch.bound(Some(&device)), None);
        assert_eq!(scratch.bound(Some(&other)), Some(Binding::Own));
        assert_eq!(scratch.bound(None), Some(Binding::Own));
        assert!(matches!(
            forget_own(
                &scratch.store,
                &scratch.settings(),
                &scratch.config(),
                Some(&device),
            ),
            Err(Error::Eq(resonate_eq::Error::NoOwnCurve))
        ));
    }

    #[test]
    fn forgetting_a_devices_own_curve_leaves_a_profile_it_is_bound_to() {
        let scratch = Scratch::new();
        let device = NodeName::new(DEVICE);
        let held = ProfileName::new("held").expect("a usable name");

        scratch
            .store
            .keep(&held, &Profile::flat())
            .expect("a writable folder");
        scratch
            .store
            .keep_own(Some(DEVICE), &Profile::flat())
            .expect("a writable folder");
        bind(&scratch.store, &scratch.settings(), Some(&device), "held").expect("written");

        forget_own(
            &scratch.store,
            &scratch.settings(),
            &scratch.config(),
            Some(&device),
        )
        .expect("the curve is forgotten");

        assert!(scratch.store.owners().expect("it walks").is_empty());
        assert_eq!(scratch.bound(Some(&device)), Some(Binding::Profile(held)));
    }

    #[test]
    fn a_kept_profile_too_large_to_read_is_a_row_of_the_list_and_not_its_end() {
        let scratch = Scratch::new();
        let held = ProfileName::new("held").expect("a usable name");
        let huge = ProfileName::new("huge").expect("a usable name");

        scratch
            .store
            .keep(&held, &Profile::flat())
            .expect("a writable folder");
        fs::write(
            scratch.store.path_of(&huge),
            "#".repeat(resonate_eq::LARGEST_PROFILE + 1),
        )
        .expect("a writable folder");

        assert_eq!(
            counted(scratch.store.read(&huge)),
            (
                words::equaliser::unreadable().to_owned(),
                NOTHING_TO_SHOW.to_owned()
            )
        );
        assert_eq!(counted(scratch.store.read(&held)).0, "0");

        profiles(&scratch.store, &scratch.config(), &[held, huge]);
    }

    #[test]
    fn a_sink_bound_to_a_profile_that_is_gone_or_unreadable_plays_flat_beside_a_fallback_curve() {
        let scratch = Scratch::new();
        let gone = NodeName::new(DEVICE);
        let unreadable = NodeName::new("alsa_output.usb-DAC.analog-stereo");
        let other = NodeName::new("alsa_output.pci-speakers.analog-stereo");
        let fallback = ProfileName::new("fallback").expect("a usable name");
        let huge = ProfileName::new("huge").expect("a usable name");

        scratch
            .store
            .keep(
                &fallback,
                &Store::read_in(&scratch.profile_file())
                    .expect("it reads")
                    .profile,
            )
            .expect("a writable folder");
        fs::write(
            scratch.store.path_of(&huge),
            "#".repeat(resonate_eq::LARGEST_PROFILE + 1),
        )
        .expect("a writable folder");
        fs::write(
            scratch.settings(),
            format!(
                "equaliser = true\nequaliser-profile = \"fallback\"\n[equaliser-for]\n\"{DEVICE}\" = \"missing\"\n\"{}\" = \"huge\"\n",
                unreadable.as_str()
            ),
        )
        .expect("a writable temporary directory");

        let resolved = resolved_in(&scratch.store, &scratch.config());

        let curve = resolved.for_name(&other).expect("the fallback binds it");

        assert!(!curve.is_transparent());

        for sink in [&gone, &unreadable] {
            let held = resolved.for_name(sink).expect("its own binding binds it");

            assert!(held.is_transparent(), "{sink} fell to the fallback curve");
        }
    }

    #[test]
    fn a_fallback_bound_to_a_profile_that_is_gone_plays_flat_and_not_unbound() {
        let scratch = Scratch::new();
        let other = NodeName::new("alsa_output.pci-speakers.analog-stereo");

        fs::write(
            scratch.settings(),
            "equaliser = true\nequaliser-profile = \"missing\"\n",
        )
        .expect("a writable temporary directory");

        let resolved = resolved_in(&scratch.store, &scratch.config());

        assert!(resolved.binds_anything());
        assert!(
            resolved
                .for_name(&other)
                .expect("the fallback binds it")
                .is_transparent()
        );
    }

    #[test]
    fn importing_over_a_kept_name_is_refused_unless_asked_to_replace_it() {
        let scratch = Scratch::new();
        let from = scratch.profile_file();
        let name = ProfileName::new("mine").expect("a usable name");
        let first = asked(&[
            "--import",
            from.to_str().expect("a UTF-8 path"),
            "--profile",
            "mine",
        ]);
        let again = asked(&[
            "--import",
            from.to_str().expect("a UTF-8 path"),
            "--profile",
            "mine",
            "--replace",
        ]);

        import(&scratch.store, &scratch.settings(), None, &first, &from).expect("it is kept");

        let before = fs::read(scratch.store.path_of(&name)).expect("it is kept");

        fs::write(scratch.store.path_of(&name), "Preamp: -2.0 dB\n").expect("a writable folder");

        let refused = import(&scratch.store, &scratch.settings(), None, &first, &from);

        assert!(matches!(
            refused,
            Err(Error::ProfileKeptAlready { name: taken }) if taken == name
        ));
        assert_eq!(
            fs::read(scratch.store.path_of(&name)).expect("it is kept"),
            b"Preamp: -2.0 dB\n"
        );

        import(&scratch.store, &scratch.settings(), None, &again, &from).expect("it is replaced");

        assert_eq!(
            fs::read(scratch.store.path_of(&name)).expect("it is kept"),
            before
        );
    }

    #[test]
    fn a_fitted_measurement_over_a_kept_name_is_refused_unless_asked_to_replace_it() {
        let scratch = Scratch::new();
        let from = dipped_measurement(&scratch);
        let name = ProfileName::new("dipped").expect("a usable name");
        let path = from.to_str().expect("a UTF-8 path");
        let plain = asked(&[
            "--fit-measurement",
            path,
            "--target",
            "flat",
            "--profile",
            "dipped",
        ]);
        let replacing = asked(&[
            "--fit-measurement",
            path,
            "--target",
            "flat",
            "--profile",
            "dipped",
            "--replace",
        ]);

        scratch
            .store
            .keep(&name, &Profile::flat())
            .expect("a writable folder");

        let refused = fit_measurement(&scratch.store, &scratch.settings(), None, &plain, &from);

        assert!(matches!(refused, Err(Error::ProfileKeptAlready { .. })));
        assert!(
            scratch
                .store
                .read(&name)
                .expect("it reads")
                .expect("it is kept")
                .bands()
                .is_empty()
        );

        fit_measurement(&scratch.store, &scratch.settings(), None, &replacing, &from)
            .expect("it is replaced");

        assert!(
            !scratch
                .store
                .read(&name)
                .expect("it reads")
                .expect("it is kept")
                .bands()
                .is_empty()
        );
    }

    #[test]
    fn a_replace_is_taken_only_beside_something_that_keeps_a_profile() {
        assert!(asked(&["--import", "p.txt", "--replace"]).replace);
        assert!(asked(&["--fetch", "a/b/C", "--replace"]).replace);
        assert!(asked(&["--fit-measurement", "m.txt", "--replace"]).replace);
        assert!(asked(&["--measure", "--replace"]).replace);
        assert!(refused(&["--replace"]));
        assert!(refused(&["--list", "--replace"]));
        assert!(refused(&["--on", "--replace"]));
    }

    #[test]
    fn a_curve_measured_through_one_output_is_refused_for_another() {
        let measured = NodeName::new("alsa_output.pci-speakers.analog-stereo");
        let named = NodeName::new(DEVICE);

        assert!(matches!(
            measured_through(Some(&measured), Some(&named)),
            Err(Error::MeasuredThroughAnother { through, bound })
                if through == measured && bound == named
        ));
        assert_eq!(
            measured_through(Some(&named), Some(&named)).expect("the same output"),
            Some(named.clone())
        );
        assert_eq!(
            measured_through(None, Some(&named)).expect("the output named"),
            Some(named)
        );
        assert_eq!(
            measured_through(Some(&measured), None).expect("no binding"),
            Some(measured)
        );
        assert_eq!(measured_through(None, None).expect("neither"), None);
    }

    #[test]
    fn measuring_through_one_sink_and_naming_another_plays_nothing_and_keeps_nothing() {
        let scratch = Scratch::new();
        let through = NodeName::new("alsa_output.pci-speakers.analog-stereo");
        let named = NodeName::new(DEVICE);
        let wanted = asked(&["--measure", "--for", DEVICE]);

        let refused = measure(
            &scratch.store,
            &scratch.settings(),
            &Config::default(),
            Some(&through),
            Some(&named),
            &wanted,
        );

        assert!(matches!(refused, Err(Error::MeasuredThroughAnother { .. })));
        assert!(scratch.store.names().expect("it walks").is_empty());
        assert_eq!(scratch.bound(Some(&named)), None);
    }

    #[test]
    fn measuring_under_a_kept_name_is_refused_before_the_sweep_plays() {
        let scratch = Scratch::new();
        let name = ProfileName::new("measured").expect("a usable name");
        let wanted = asked(&["--measure"]);

        scratch
            .store
            .keep(&name, &Profile::flat())
            .expect("a writable folder");

        let refused = measure(
            &scratch.store,
            &scratch.settings(),
            &Config::default(),
            None,
            None,
            &wanted,
        );

        assert!(matches!(refused, Err(Error::ProfileKeptAlready { .. })));
    }

    #[test]
    fn a_measurement_is_kept_whole_and_one_that_cannot_be_placed_leaves_no_stage() {
        let scratch = Scratch::new();
        let kept = scratch.folder.join("measured.csv");
        let in_the_way = scratch.folder.join("in-the-way.csv");

        measuring::kept_whole(&kept, b"first").expect("it is written");
        measuring::kept_whole(&kept, b"second").expect("it is written over");
        fs::create_dir_all(in_the_way.join("held")).expect("a folder in the way");

        assert_eq!(fs::read(&kept).expect("it reads"), b"second");
        assert!(measuring::kept_whole(&in_the_way, b"third").is_err());
        assert!(in_the_way.join("held").is_dir());

        let mut left: Vec<_> = fs::read_dir(&scratch.folder)
            .expect("the folder reads")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains("staged"))
            .collect();

        left.sort();

        assert!(left.is_empty(), "a stage was left: {left:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_measurement_that_cannot_be_staged_leaves_the_file_it_would_have_replaced() {
        use std::os::unix::fs::PermissionsExt as _;

        let scratch = Scratch::new();
        let folder = scratch.folder.join("kept");
        let kept = folder.join("measured.csv");

        fs::create_dir_all(&folder).expect("a writable temporary directory");
        fs::write(&kept, b"first").expect("a writable temporary directory");
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555))
            .expect("a folder made read-only");

        let refused = measuring::kept_whole(&kept, b"second");
        let standing = fs::read(&kept).expect("it reads");

        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755))
            .expect("a folder made writable again");

        if refused.is_err() {
            assert_eq!(standing, b"first");
        }
    }
}
