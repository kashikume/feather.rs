//! Names for new files.

/// Names Windows gives to devices, whatever the extension.
const DEVICES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

/// `name` as both systems accept it for a file: a song's title can be anything ("AC/DC").
/// What they don't allow becomes `_`; it can't lead out of the folder either.
pub(crate) fn safe(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    // Windows drops these from the end by itself.
    let name = name.trim_start().trim_end_matches([' ', '.']);
    let stem = name.split('.').next().unwrap_or("").trim_end();
    let port = |port: &str| {
        let number = stem.get(..3).filter(|s| s.eq_ignore_ascii_case(port));
        number.is_some() && stem.len() == 4 && stem.ends_with(|c: char| c.is_ascii_digit())
    };
    let device = DEVICES.iter().any(|d| stem.eq_ignore_ascii_case(d)) || port("COM") || port("LPT");
    if name.is_empty() || device {
        format!("_{name}")
    } else {
        name.to_string()
    }
}

/// `name`, ending with `.extension`: added unless it is there.
pub(crate) fn with_extension(name: &str, extension: &str) -> String {
    let end = format!(".{}", extension.to_lowercase());
    if name.to_lowercase().ends_with(&end) {
        name.to_string()
    } else {
        format!("{name}{end}")
    }
}

/// The name to try when `name` is taken: `song (2).gpd`, as Android's picker does it.
pub(crate) fn numbered(name: &str, number: u32) -> String {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => format!("{stem} ({number}).{extension}"),
        _ => format!("{name} ({number})"),
    }
}
