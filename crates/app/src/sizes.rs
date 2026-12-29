//! Sizes in bytes as the app writes them.

/// "212 KB", "8.2 MB", "25 GB": one decimal under 10 and whole numbers from 10 up, as `du -h`
/// rounds.
pub(crate) fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1_024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1_024.;
    let mut unit = 0;
    // The unit after rounding, so 1023.6 KB reads "1.0 MB", not "1024 KB".
    while value.round() >= 1_024. && unit < UNITS.len() - 1 {
        value /= 1_024.;
        unit += 1;
    }
    let tenths = (value * 10.).round() / 10.;
    if tenths < 10. {
        format!("{tenths:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_round_before_their_unit_is_picked() {
        const MB: u64 = 1 << 20;
        const GB: u64 = 1 << 30;
        assert_eq!(format_size(900), "900 B");
        assert_eq!(format_size(1_536), "1.5 KB");
        assert_eq!(format_size(212 * 1_024), "212 KB");
        assert_eq!(format_size(1_468_006), "1.4 MB");
        assert_eq!(format_size(10 * MB - 1), "10 MB");
        assert_eq!(format_size(1_048_167), "1.0 MB");
        assert_eq!(format_size(24_700 * MB), "24 GB");
        assert_eq!(format_size(839 * GB), "839 GB");
        assert_eq!(format_size(1_536 * GB), "1.5 TB");
        assert_eq!(format_size(5_000 * 1_024 * GB), "5000 TB");
    }
}
