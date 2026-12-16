use std::{env, process::Command};

const OPTED_IN: &str = "RESONATE_UI_LAB_REFERENCE_TESTS";

#[test]
fn every_screen_a_reference_keeps_is_drawn_as_it_was_recorded() {
    if env::var_os(OPTED_IN).is_none() {
        eprintln!("skipped: {OPTED_IN} is not set");
        return;
    }

    let checked = Command::new(env!("CARGO_BIN_EXE_ui-lab"))
        .arg("check")
        .status()
        .expect("the lab is started");

    assert!(
        checked.success(),
        "a screen no longer matches its reference; the lines above name each and where its changes are marked"
    );
}
