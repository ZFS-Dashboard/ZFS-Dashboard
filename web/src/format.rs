//! Pure formatting / classification helpers.
//!
//! These are 1:1 ports of the helpers that used to live in `api.ts`, `App.tsx`
//! and `utils/moduleCache.ts`. They contain no browser calls so they can be
//! unit-tested natively with `cargo test`.

use regex_lite::Regex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

const BINARY_UNITS: [&str; 9] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB", "ZiB", "YiB"];
const DECIMAL_UNITS: [&str; 9] = ["B", "KB", "MB", "GB", "TB", "PB", "EB", "ZB", "YB"];

/// Whether sizes are shown in powers of 1000 (TB) instead of 1024 (TiB).
static DECIMAL: AtomicBool = AtomicBool::new(false);

/// Selects the unit system of all following `format_*` calls.
pub fn set_decimal_units(decimal: bool) {
    DECIMAL.store(decimal, Ordering::Relaxed);
}

/// Equivalent of JavaScript's `parseFloat(x.toFixed(decimals))` rendered back
/// to a string: rounds to `decimals` places and strips trailing zeros.
pub fn fixed_trim(x: f64, decimals: usize) -> String {
    let s = to_fixed(x, decimals);
    if s.contains('.') {
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" {
            "0".to_string()
        } else {
            s.to_string()
        }
    } else {
        s
    }
}

/// JavaScript `Number.prototype.toFixed` (no trimming).
///
/// JavaScript rounds an exact tie away from zero ("pick the larger n"), while
/// Rust's formatter rounds ties to even, so the rounding is done here on the
/// exact decimal expansion of the double.
pub fn to_fixed(x: f64, decimals: usize) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if !x.is_finite() || x.abs() >= 1e21 {
        return crate::format::fmt_num(x);
    }
    // A double has at most 1074 fractional digits; 1100 is always exact.
    let exact = format!("{:.1100}", x.abs());
    let (int_part, frac) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digits: Vec<u8> = int_part
        .bytes()
        .chain(frac.bytes().take(decimals))
        .map(|b| b - b'0')
        .collect();
    let rest = &frac[decimals.min(frac.len())..];
    let round_up = rest.as_bytes().first().is_some_and(|d| *d >= b'5');
    if round_up {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let int_len = digits.len() - decimals;
    let mut out: String = digits[..int_len]
        .iter()
        .map(|d| (d + b'0') as char)
        .collect();
    if decimals > 0 {
        out.push('.');
        out.extend(digits[int_len..].iter().map(|d| (d + b'0') as char));
    }
    // JavaScript: "If x < 0, then let s be "-"" (so -0.001 → "-0.00", -0 → "0").
    if x < 0.0 {
        out.insert(0, '-');
    }
    out
}

fn scaled(n: f64, decimals: usize, decimal_units: bool) -> String {
    let (k, units) = if decimal_units {
        (1000f64, &DECIMAL_UNITS)
    } else {
        (1024f64, &BINARY_UNITS)
    };
    let mut i = 0;
    let mut value = n;
    while value >= k && i < units.len() - 1 {
        value /= k;
        i += 1;
    }
    format!("{} {}", fixed_trim(value, decimals), units[i])
}

/// `formatBytes(bytes, decimals = 2)` from the old `api.ts`.
pub fn format_bytes(bytes: f64) -> String {
    format_bytes_dec(bytes, 2)
}

pub fn format_bytes_dec(bytes: f64, decimals: usize) -> String {
    if bytes == 0.0 || bytes.is_nan() || bytes < 0.0 {
        return "0 B".into();
    }
    scaled(bytes, decimals, DECIMAL.load(Ordering::Relaxed))
}

/// `formatSpeed(bytesPerSec, decimals = 2)` from the old `api.ts`.
pub fn format_speed(bytes_per_sec: f64) -> String {
    format_speed_dec(bytes_per_sec, 2)
}

pub fn format_speed_dec(bytes_per_sec: f64, decimals: usize) -> String {
    if bytes_per_sec.is_nan() || bytes_per_sec <= 0.0 {
        return "0 B/s".into();
    }
    let size = scaled(bytes_per_sec, decimals, DECIMAL.load(Ordering::Relaxed));
    format!("{size}/s")
}

static HISTORY_TS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{4}-\d{2}-\d{2}\.\d{2}:\d{2}:\d{2}\s+").unwrap());
static SCRUB_READ_ERR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b[1-9]\d* read errors?\b").unwrap());
static SCRUB_WRITE_ERR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b[1-9]\d* write errors?\b").unwrap());
static ZERO_ERRORS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b0 (read |write |data |checksum )?errors?\b").unwrap());
static ZERO_CHECKSUM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b0 checksum\b").unwrap());

/// Remove the `YYYY-MM-DD.HH:MM:SS ` prefix of a `zpool history` line.
pub fn strip_history_timestamp(line: &str) -> String {
    HISTORY_TS.replace(line, "").trim().to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warning,
    Error,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            LogLevel::Info => "info",
            LogLevel::Warning => "warning",
            LogLevel::Error => "error",
        }
    }
}

/// Port of `classifyLogLevel` from the old `App.tsx`.
pub fn classify_log_level(line: &str) -> LogLevel {
    let lower = line.to_lowercase();
    let cmd = strip_history_timestamp(line).to_lowercase();

    // ERROR — pool state problems and real I/O errors
    if lower.contains("degraded") || lower.contains("faulted") || lower.contains("unavail") {
        return LogLevel::Error;
    }
    if lower.contains("missing") && lower.contains("disk") {
        return LogLevel::Error;
    }
    // Scrub finished with read or write errors (not just "0 errors")
    if lower.contains("scrub") && (SCRUB_READ_ERR.is_match(line) || SCRUB_WRITE_ERR.is_match(line))
    {
        return LogLevel::Error;
    }
    // Generic error but NOT "0 errors" and NOT routine zfs commands
    if lower.contains("error")
        && !ZERO_ERRORS.is_match(line)
        && !cmd.starts_with("zfs ")
        && !cmd.starts_with("zpool ")
    {
        return LogLevel::Error;
    }

    // WARNING — needs attention but not broken
    if lower.contains("checksum") && !ZERO_CHECKSUM.is_match(line) {
        return LogLevel::Warning;
    }
    if lower.contains("resilver") || lower.contains("resilvering") {
        return LogLevel::Warning;
    }
    if lower.contains("warn") {
        return LogLevel::Warning;
    }
    LogLevel::Info
}

/// JavaScript `parseInt(s, 10) || 0` semantics for dotted version parts.
fn js_parse_int_or_zero(s: &str) -> i64 {
    let s = s.trim_start();
    let (sign, rest) = match s.strip_prefix('-') {
        Some(r) => (-1, r),
        None => (1, s.strip_prefix('+').unwrap_or(s)),
    };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<i64>().map(|n| n * sign).unwrap_or(0)
}

/// Port of `isUpdateAvailable` from `utils/moduleCache.ts`.
pub fn is_update_available(current: Option<&str>, latest: Option<&str>) -> bool {
    let (Some(current), Some(latest)) = (current, latest) else {
        return false;
    };
    let strip_v = |s: &str| s.trim().trim_start_matches(['v', 'V']).to_string();
    let c = strip_v(current);
    let l = strip_v(latest);
    if c.is_empty() || l.is_empty() || c == l {
        return false;
    }
    let cp: Vec<i64> = c.split('.').map(js_parse_int_or_zero).collect();
    let lp: Vec<i64> = l.split('.').map(js_parse_int_or_zero).collect();
    for i in 0..cp.len().max(lp.len()) {
        let cv = cp.get(i).copied().unwrap_or(0);
        let lv = lp.get(i).copied().unwrap_or(0);
        if lv > cv {
            return true;
        }
        if lv < cv {
            return false;
        }
    }
    false
}

/// Port of the sidebar's dashboard-version comparison (uses `Number()`; a
/// non-numeric part becomes NaN, and `NaN || 0` is 0).
pub fn is_dashboard_update_available(remote_tag: Option<&str>, local: Option<&str>) -> bool {
    let (Some(remote), Some(local)) = (remote_tag, local) else {
        return false;
    };
    let remote = remote.strip_prefix('v').unwrap_or(remote);
    let local = local.strip_prefix('v').unwrap_or(local);
    if remote == local {
        return false;
    }
    let num = |s: &str| -> f64 {
        let t = s.trim();
        if t.is_empty() {
            0.0
        } else {
            t.parse::<f64>().unwrap_or(0.0)
        }
    };
    let r: Vec<f64> = remote.split('.').map(num).collect();
    let l: Vec<f64> = local.split('.').map(num).collect();
    for i in 0..r.len().max(l.len()) {
        let rv = r.get(i).copied().unwrap_or(0.0);
        let lv = l.get(i).copied().unwrap_or(0.0);
        if rv > lv {
            return true;
        }
        if rv < lv {
            return false;
        }
    }
    false
}

/// `encodeURIComponent` equivalent.
pub fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Duration as `"{m}m {s}s"` (rewrite-completed modal).
pub fn minutes_seconds(total_secs: f64) -> String {
    let m = (total_secs / 60.0).floor();
    let s = total_secs % 60.0;
    format!("{} {}", fmt_num(m) + "m", fmt_num(s) + "s")
}

/// Render a number the way JavaScript's `String(n)` would for common values.
pub fn fmt_num(n: f64) -> String {
    if n.is_nan() {
        return "NaN".into();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if n.fract() == 0.0 && n.abs() < 1e21 {
        return format!("{}", n as i64);
    }
    // Shortest round-trip representation, like JS.
    let s = format!("{n}");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_systems() {
        // A 28 TB disk, as sold and as ZFS reports it.
        assert_eq!(scaled(28e12, 2, true), "28 TB");
        assert_eq!(scaled(28e12, 2, false), "25.47 TiB");
        assert_eq!(scaled(1000.0, 2, true), "1 KB");
        assert_eq!(scaled(1000.0, 2, false), "1000 B");
        assert_eq!(scaled(1024f64.powi(4), 2, false), "1 TiB");
        assert_eq!(scaled(1e15, 2, true), "1 PB");
    }

    #[test]
    fn bytes_formatting_matches_js() {
        assert_eq!(format_bytes(0.0), "0 B");
        assert_eq!(format_bytes(f64::NAN), "0 B");
        assert_eq!(format_bytes(512.0), "512 B");
        assert_eq!(format_bytes(1024.0), "1 KiB");
        assert_eq!(format_bytes(1536.0), "1.5 KiB");
        assert_eq!(format_bytes(1_073_741_824.0), "1 GiB");
        assert_eq!(format_bytes(1_234_567_890.0), "1.15 GiB");
        assert_eq!(format_bytes(13_634_437_201_920.0), "12.4 TiB");
        assert_eq!(format_bytes_dec(1_234_567_890.0, 0), "1 GiB");
        assert_eq!(format_bytes_dec(1_610_612_736.0, 1), "1.5 GiB");
    }

    #[test]
    fn speed_formatting_matches_js() {
        assert_eq!(format_speed(0.0), "0 B/s");
        assert_eq!(format_speed(-5.0), "0 B/s");
        assert_eq!(format_speed(1_048_576.0), "1 MiB/s");
        assert_eq!(format_speed(125.5 * 1_048_576.0), "125.5 MiB/s");
    }

    #[test]
    fn fixed_trim_matches_parse_float_to_fixed() {
        assert_eq!(fixed_trim(1.0, 2), "1");
        assert_eq!(fixed_trim(1.10, 2), "1.1");
        assert_eq!(fixed_trim(1.005, 2), "1"); // binary repr 1.00499.. like JS
        assert_eq!(fixed_trim(12.0, 0), "12");
        assert_eq!(fixed_trim(-0.0001, 2), "0");
    }

    #[test]
    fn to_fixed_rounds_ties_like_js() {
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(0.125, 2), "0.13");
        assert_eq!(to_fixed(1.005, 2), "1.00"); // 1.00499999… in binary
        assert_eq!(to_fixed(9.995, 2), "9.99");
        assert_eq!(to_fixed(99.5, 0), "100");
        assert_eq!(to_fixed(-2.5, 0), "-3");
        assert_eq!(to_fixed(-0.001, 2), "-0.00");
        assert_eq!(to_fixed(-0.0, 2), "0.00");
        assert_eq!(to_fixed(1.45, 1), "1.4");
        assert_eq!(to_fixed(1234.5678, 1), "1234.6");
        assert_eq!(fixed_trim(2.5, 0), "3");
    }

    #[test]
    fn log_level_classification() {
        use LogLevel::*;
        let ts = "2024-01-02.03:04:05 ";
        assert_eq!(
            classify_log_level(&format!("{ts}zpool create tank mirror a b")),
            Info
        );
        assert_eq!(
            classify_log_level(&format!("{ts}pool tank is DEGRADED")),
            Error
        );
        assert_eq!(classify_log_level("disk sdb missing"), Error);
        assert_eq!(
            classify_log_level("scrub repaired 0B with 3 read errors"),
            Error
        );
        assert_eq!(classify_log_level("scrub finished with 0 errors"), Info);
        assert_eq!(
            classify_log_level(&format!("{ts}zfs destroy tank/error-logs")),
            Info
        );
        assert_eq!(classify_log_level("unexpected error happened"), Error);
        assert_eq!(classify_log_level("checksum mismatch on sda"), Warning);
        assert_eq!(classify_log_level("0 checksum issues"), Info);
        assert_eq!(
            classify_log_level(&format!("{ts}zpool resilver tank")),
            Warning
        );
        assert_eq!(classify_log_level("warning: low space"), Warning);
    }

    #[test]
    fn history_timestamp_is_stripped() {
        assert_eq!(
            strip_history_timestamp("2024-01-02.03:04:05   zpool scrub tank "),
            "zpool scrub tank"
        );
        assert_eq!(
            strip_history_timestamp("History for 'tank':"),
            "History for 'tank':"
        );
    }

    #[test]
    fn module_update_detection() {
        assert!(is_update_available(Some("1.0.0"), Some("v1.0.1")));
        assert!(is_update_available(Some("v1.2"), Some("1.10")));
        assert!(!is_update_available(Some("1.0.0"), Some("1.0.0")));
        assert!(!is_update_available(Some("2.0.0"), Some("1.9.9")));
        assert!(!is_update_available(None, Some("1.0.0")));
        assert!(!is_update_available(Some(""), Some("1.0.0")));
        assert!(is_update_available(Some("1.0.0-beta"), Some("1.0.1")));
    }

    #[test]
    fn dashboard_update_detection() {
        assert!(is_dashboard_update_available(Some("v1.2.0"), Some("1.1.9")));
        assert!(!is_dashboard_update_available(
            Some("v1.2.0"),
            Some("v1.2.0")
        ));
        assert!(!is_dashboard_update_available(Some("1.0.0"), Some("1.0.1")));
        assert!(!is_dashboard_update_available(None, Some("1.0.0")));
    }

    #[test]
    fn uri_component_encoding() {
        assert_eq!(encode_uri_component("tank/data set"), "tank%2Fdata%20set");
        assert_eq!(encode_uri_component("a&b=c"), "a%26b%3Dc");
        assert_eq!(encode_uri_component("ü"), "%C3%BC");
        assert_eq!(encode_uri_component("A-z_0.!~*'()"), "A-z_0.!~*'()");
    }

    #[test]
    fn number_rendering() {
        assert_eq!(fmt_num(3.0), "3");
        assert_eq!(fmt_num(2.5), "2.5");
        assert_eq!(minutes_seconds(125.0), "2m 5s");
    }
}
