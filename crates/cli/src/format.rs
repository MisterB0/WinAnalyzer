//! Turns numbers and paths into text.

use std::path::Path;

/// Formats bytes with binary units, like `1.0 GiB`.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    // 1023.95 would print as "1024.0", so it already belongs to the next unit.
    while value >= 1023.95 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

/// Formats a number with thousands separators.
pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// `1 folder`, `2 folders`.
pub fn plural(n: u64, noun: &str) -> String {
    format!("{} {noun}{}", count(n), if n == 1 { "" } else { "s" })
}

/// Shows a `\\?\` path the way people know it.
pub fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
    }
}

/// Compares the space Windows reports as used with what the scan found.
pub fn unaccounted(used: u64, scanned: u64) -> String {
    match used.checked_sub(scanned) {
        Some(rest) => format!(
            "Not accounted for: {} (protected folders, shadow copies, file system data)",
            size(rest)
        ),
        None => "Scanned size exceeds used space because hard links are counted more than once."
            .to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        for (bytes, want) in [
            (0, "0 B"),
            (1023, "1023 B"),
            (1024, "1.0 KiB"),
            (1_048_575, "1.0 MiB"),
            (1_073_741_824, "1.0 GiB"),
            (u64::MAX, "16.0 EiB"),
        ] {
            assert_eq!(size(bytes), want);
        }
    }

    #[test]
    fn counts() {
        for (n, want) in [
            (0, "0"),
            (999, "999"),
            (1000, "1,000"),
            (1_204_881, "1,204,881"),
        ] {
            assert_eq!(count(n), want);
        }
    }

    #[test]
    fn paths_lose_their_prefix() {
        for (path, want) in [
            (r"\\?\C:\a", r"C:\a"),
            (r"\\?\UNC\srv\share", r"\\srv\share"),
            (r"C:\a", r"C:\a"),
        ] {
            assert_eq!(display_path(Path::new(path)), want);
        }
    }

    #[test]
    fn unaccounted_space() {
        assert_eq!(
            unaccounted(3 * 1024, 1024),
            "Not accounted for: 2.0 KiB (protected folders, shadow copies, file system data)"
        );
        assert_eq!(
            unaccounted(1, 2),
            "Scanned size exceeds used space because hard links are counted more than once."
        );
    }
}
