#![cfg(unix)]

use std::{
    fs,
    io::{self, Write},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use resonate_spotify::soloist::{Launch, Quality, Soloist, SoloistKey, Timings};
use tracing::Level;

use crate::support::soloist::FakeSoloist;

const KEY: &str = "feedface-not-a-real-key";

#[derive(Clone, Default)]
struct Logged(Arc<Mutex<Vec<u8>>>);

impl Write for Logged {
    fn write(&mut self, said: &[u8]) -> io::Result<usize> {
        self.0.lock().extend_from_slice(said);
        Ok(said.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn the_api_key_never_reaches_debug_or_a_logged_line() {
    let logged = Logged::default();
    let writer = logged.clone();

    tracing_subscriber::fmt()
        .with_max_level(Level::DEBUG)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .init();

    let folder = std::env::temp_dir().join(format!("resonate-withheld-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    let data = folder.join("data");

    fs::create_dir_all(&data).expect("a data folder");

    let fake = FakeSoloist::lingering(&folder, &data);
    let launch = Launch {
        program: fake.program.clone(),
        key: SoloistKey::new(KEY),
        device: "Resonate Test".to_owned(),
        data: data.clone(),
        cache: data.join("cache"),
        output: None,
        quality: Quality::Spotifys,
        normalise: false,
    };

    let shown = format!("{launch:?} {:?} {}", launch.key, launch.key);

    assert!(!shown.contains(KEY), "{shown}");

    let soloist = Soloist::started_with(launch, Timings::default()).expect("started");
    let began = Instant::now();

    while !String::from_utf8_lossy(&logged.0.lock()).contains("--verbose") {
        assert!(
            began.elapsed() < Duration::from_secs(8),
            "nothing was logged"
        );

        thread::sleep(Duration::from_millis(10));
    }

    soloist.stopped();

    let log = String::from_utf8_lossy(&logged.0.lock()).into_owned();

    assert!(log.contains("--api-key …"), "{log}");
    assert!(!log.contains(KEY), "{log}");
}
