const KIBIBYTE: u64 = 1 << 10;
const UNITS: [(&str, u64); 4] = [
    ("T", 1 << 40),
    ("G", 1 << 30),
    ("M", 1 << 20),
    ("K", KIBIBYTE),
];
const SUFFIXES_AFTER_A_UNIT: [&str; 3] = ["iB", "B", ""];

pub fn bytes_named(word: &str) -> Option<u64> {
    let word = word.trim();
    let figure_ends = word
        .find(|letter: char| !(letter.is_ascii_digit() || letter == '.'))
        .unwrap_or(word.len());

    let (figure, unit) = word.split_at(figure_ends);
    let figure: f64 = figure.parse().ok()?;

    let scale = if unit.is_empty() || unit.eq_ignore_ascii_case("B") {
        1
    } else {
        UNITS.into_iter().find_map(|(letter, scale)| {
            let rest = unit
                .strip_prefix(letter)
                .or_else(|| unit.strip_prefix(&letter.to_ascii_lowercase()))?;
            SUFFIXES_AFTER_A_UNIT.contains(&rest).then_some(scale)
        })?
    };

    let bytes = figure * scale as f64;
    (bytes.is_finite() && bytes >= 0.0 && bytes < u64::MAX as f64).then_some(bytes.round() as u64)
}

pub fn shown(bytes: u64) -> String {
    match UNITS.into_iter().find(|(_, scale)| bytes >= *scale) {
        Some((letter, scale)) => format!("{:.1} {letter}iB", bytes as f64 / scale as f64),
        None => format!("{bytes} B"),
    }
}
