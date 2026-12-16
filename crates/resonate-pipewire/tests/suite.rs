macro_rules! passed_over {
    ($($why:tt)*) => {{
        let why = format!($($why)*);

        assert!(
            std::env::var(REQUIRED_BY).as_deref() != Ok("required"),
            "{why}, and {REQUIRED_BY} asks for it"
        );

        eprintln!("skipped: {why}");
    }};
}

fn this_test() -> String {
    std::thread::current()
        .name()
        .expect("a test runs on a thread named for it")
        .to_owned()
}

fn told_by(ran: &std::process::Output) -> String {
    let said = String::from_utf8_lossy(&ran.stdout).into_owned();

    print!("{said}");
    eprint!("{}", String::from_utf8_lossy(&ran.stderr));
    said
}

fn ran_one_test(report: &str) -> bool {
    report.contains(" 1 passed;")
}

mod formats;
mod reconnect;
mod stream;
mod teardown;
