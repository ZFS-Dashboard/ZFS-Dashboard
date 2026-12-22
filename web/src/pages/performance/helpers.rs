//! Pure helpers of the Performance page (no browser calls, unit tested).

use crate::format::{format_bytes, format_speed};
use crate::js::{js_number, js_string, Jv};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

// ── Intervals ────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Iv {
    H1,
    H6,
    D1,
    D7,
    M1,
    Y1,
}

const MIN_MS: f64 = 60.0 * 1000.0;
const HOUR_MS: f64 = 60.0 * MIN_MS;
const DAY_MS: f64 = 24.0 * HOUR_MS;

impl Iv {
    pub const ALL: [Iv; 6] = [Iv::H1, Iv::H6, Iv::D1, Iv::D7, Iv::M1, Iv::Y1];

    /// `key` of the old `INTERVALS` table (stored in `perf_interval`).
    pub fn key(self) -> &'static str {
        match self {
            Iv::H1 => "1h",
            Iv::H6 => "6h",
            Iv::D1 => "1d",
            Iv::D7 => "7d",
            Iv::M1 => "1m",
            Iv::Y1 => "1y",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Iv::H1 => "1H",
            Iv::H6 => "6H",
            Iv::D1 => "24H",
            Iv::D7 => "7D",
            Iv::M1 => "1M",
            Iv::Y1 => "1Y",
        }
    }

    /// Interval parameter sent to `/metrics/history`.
    pub fn api(self) -> &'static str {
        match self {
            Iv::D7 => "1w",
            other => other.key(),
        }
    }

    pub fn from_key(s: &str) -> Option<Iv> {
        Iv::ALL.into_iter().find(|i| i.key() == s)
    }

    /// `SECONDS_PER_POINT`
    pub fn secs_per_point(self) -> f64 {
        match self {
            Iv::H1 => 60.0,
            Iv::H6 | Iv::D1 => 300.0,
            Iv::D7 => 1800.0,
            Iv::M1 => 7200.0,
            Iv::Y1 => 86400.0,
        }
    }

    /// `INTERVAL_MS`
    pub fn ms(self) -> f64 {
        match self {
            Iv::H1 => HOUR_MS,
            Iv::H6 => 6.0 * HOUR_MS,
            Iv::D1 => DAY_MS,
            Iv::D7 => 7.0 * DAY_MS,
            Iv::M1 => 30.0 * DAY_MS,
            Iv::Y1 => 365.0 * DAY_MS,
        }
    }

    /// `getIntervalLabel`
    pub fn window_label(self) -> &'static str {
        match self {
            Iv::H1 => "last 1h",
            Iv::H6 => "last 6h",
            Iv::D1 => "last 24h",
            Iv::D7 => "last 7d",
            Iv::M1 => "last 1M",
            Iv::Y1 => "last 1Y",
        }
    }

    /// Whether tick labels show a time of day (else a date).
    pub fn ticks_show_time(self) -> bool {
        matches!(self, Iv::H1 | Iv::H6 | Iv::D1)
    }
}

/// `getXTicks(interval, now)`: evenly spaced ticks ending at `now`.
pub fn get_x_ticks(iv: Iv, now: f64) -> Vec<f64> {
    let (step, count) = match iv {
        Iv::H1 => (10.0 * MIN_MS, 7),
        Iv::H6 => (30.0 * MIN_MS, 13),
        Iv::D1 => (2.0 * HOUR_MS, 13),
        Iv::D7 => (DAY_MS, 8),
        Iv::M1 => (7.0 * DAY_MS, 5),
        Iv::Y1 => (30.0 * DAY_MS, 13),
    };
    (0..count)
        .map(|i| now - (count - 1 - i) as f64 * step)
        .collect()
}

/// recharts-scale `getFormatStep(roughStep, allowDecimals = true, 0)`.
fn format_step(rough: f64) -> f64 {
    if rough <= 0.0 || !rough.is_finite() {
        return 1.0;
    }
    let dc = rough.abs().log10().floor() as i32 + 1;
    let dcv = 10f64.powi(dc);
    let ratio = rough / dcv;
    let scale = if dc != 1 { 0.05 } else { 0.1 };
    ((ratio / scale).ceil() * scale) * dcv
}

/// recharts-scale `getTickValuesFixedDomain([min, max], tickCount)`: ticks of a
/// numeric axis with a fixed domain (`['dataMin', 'dataMax']`).
pub fn fixed_domain_ticks(min: f64, max: f64, tick_count: usize) -> Vec<f64> {
    if !min.is_finite() || !max.is_finite() {
        return vec![min, max];
    }
    let (lo, hi) = if min > max { (max, min) } else { (min, max) };
    if lo == hi {
        return vec![lo];
    }
    let count = tick_count.max(2);
    let step = format_step((hi - lo) / (count as f64 - 1.0));
    let end = hi - 0.99 * step;
    let mut out = Vec::new();
    let mut v = lo;
    while v < end && out.len() < 1000 {
        out.push(v);
        v += step;
    }
    out.push(hi);
    if min > max {
        out.reverse();
    }
    out
}

// ── Scales / formatting ──────────────────────────────────────────────────────

/// `fmtBw`: MB/s → speed text.
pub fn fmt_bw(v: f64) -> String {
    format_speed(v * 1_048_576.0)
}

/// `fmtGB`: GB → size text.
pub fn fmt_gb(v: f64) -> String {
    format_bytes(v * 1_073_741_824.0)
}

/// Result of `getBwScale` / `getGbScale`.
pub struct Scale {
    /// Unit of the largest value (kept from the old code; the axis formatter
    /// always uses the auto-scaling `fmt`).
    #[allow(dead_code)]
    pub unit: &'static str,
    fmt: fn(f64) -> String,
}

impl Scale {
    pub fn fmt(&self, v: f64) -> String {
        (self.fmt)(v)
    }
}

/// `getBwScale(maxMB)`
pub fn get_bw_scale(max_mb: f64) -> Scale {
    let unit = if max_mb >= 1.16e18 {
        "YB/s"
    } else if max_mb >= 1.13e15 {
        "ZB/s"
    } else if max_mb >= 1.10e12 {
        "EB/s"
    } else if max_mb >= 1.07e9 {
        "PB/s"
    } else if max_mb >= 1.05e6 {
        "TB/s"
    } else if max_mb >= 1024.0 {
        "GB/s"
    } else if max_mb >= 1.0 {
        "MB/s"
    } else {
        "KB/s"
    };
    Scale { unit, fmt: fmt_bw }
}

/// `getGbScale(maxGB)`
pub fn get_gb_scale(max_gb: f64) -> Scale {
    let unit = if max_gb >= 1.13e15 {
        "YB"
    } else if max_gb >= 1.10e12 {
        "ZB"
    } else if max_gb >= 1.07e9 {
        "EB"
    } else if max_gb >= 1.05e6 {
        "PB"
    } else if max_gb >= 1024.0 {
        "TB"
    } else {
        "GB"
    };
    Scale { unit, fmt: fmt_gb }
}

/// `splitUnit("12.5 MB/s")` → ("12.5", "MB/s")
pub fn split_unit(s: &str) -> (String, String) {
    match s.rfind(' ') {
        None => (s.to_string(), String::new()),
        Some(i) => (s[..i].to_string(), s[i + 1..].to_string()),
    }
}

/// JavaScript `Math.round` (halves round towards +∞).
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `fmtTimeRemaining(freeGb, rateGbDay)`
pub fn fmt_time_remaining(free_gb: f64, rate: f64) -> String {
    if rate.is_nan() || rate <= 0.0 {
        return "–".into();
    }
    let days = free_gb / rate;
    let n = |x: f64| crate::format::fmt_num(js_round(x));
    if days < 14.0 {
        format!("in ~{} days", n(days))
    } else if days < 90.0 {
        format!("in ~{} weeks", n(days / 7.0))
    } else if days < 730.0 {
        format!("in ~{} months", n(days / 30.0))
    } else {
        format!("in ~{} years", n(days / 365.0))
    }
}

/// `fmtRateGbDay(gbPerDay)`
pub fn fmt_rate_gb_day(gb_per_day: f64) -> String {
    if gb_per_day.is_nan() || gb_per_day < 0.001 {
        return "< 1 MB/day".into();
    }
    format!("{}/day", fmt_gb(gb_per_day))
}

/// Colour of the fill forecast for the given number of days until full.
pub fn forecast_color(days_until_full: f64) -> &'static str {
    if days_until_full < 30.0 {
        "var(--danger)"
    } else if days_until_full < 180.0 {
        "var(--warning)"
    } else {
        "var(--success)"
    }
}

// ── History data ─────────────────────────────────────────────────────────────

/// One chart point (history sample or live sample).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Point {
    /// Formatted timestamp (`timestamp` in the old code).
    pub timestamp: String,
    /// `hhmmss` of live points (tooltip label).
    pub hhmmss: Option<String>,
    pub ts_ms: f64,
    pub read: f64,
    pub write: f64,
    pub iops: f64,
    pub alloc: f64,
    pub free: f64,
    pub cpu: f64,
    pub arc_hit: f64,
}

/// JavaScript value of `m[k]` used in arithmetic (`undefined` → NaN).
fn num(m: &Value, k: &str) -> f64 {
    m.get(k).map(js_number).unwrap_or(f64::NAN)
}

/// `transformHistory(metrics, interval, poolFilter)`: group samples by
/// `collected_at` (summing pools, averaging cpu / arc) and sort by time.
/// `parse` = `new Date(s).getTime()`, `fmt_ts` = `fmtTs(s, interval)`.
pub fn transform_history(
    metrics: &[Value],
    pool_filter: Option<&str>,
    parse: &dyn Fn(&str) -> f64,
    fmt_ts: &dyn Fn(&str) -> String,
) -> Vec<Point> {
    let mut order: Vec<String> = Vec::new();
    let mut seen: HashMap<String, (Point, f64)> = HashMap::new();
    for m in metrics {
        if let Some(p) = pool_filter {
            if m.g("pool_name").as_str() != Some(p) {
                continue;
            }
        }
        let key = js_string(m.g("collected_at"));
        if let Some((g, n)) = seen.get_mut(&key) {
            g.read += num(m, "read_bw_mb");
            g.write += num(m, "write_bw_mb");
            g.iops += num(m, "iops");
            g.alloc += num(m, "alloc_gb");
            g.free += num(m, "free_gb");
            g.cpu += num(m, "cpu_percent");
            g.arc_hit += num(m, "arc_hit_ratio");
            *n += 1.0;
        } else {
            let p = Point {
                timestamp: fmt_ts(&key),
                hhmmss: None,
                ts_ms: parse(&key),
                read: num(m, "read_bw_mb"),
                write: num(m, "write_bw_mb"),
                iops: num(m, "iops"),
                alloc: num(m, "alloc_gb"),
                free: num(m, "free_gb"),
                cpu: num(m, "cpu_percent"),
                arc_hit: num(m, "arc_hit_ratio"),
            };
            order.push(key.clone());
            seen.insert(key, (p, 1.0));
        }
    }
    let mut out: Vec<Point> = order
        .into_iter()
        .filter_map(|k| seen.remove(&k))
        .map(|(g, n)| Point {
            read: if g.read.is_nan() { 0.0 } else { g.read },
            write: if g.write.is_nan() { 0.0 } else { g.write },
            cpu: g.cpu / n,
            arc_hit: g.arc_hit / n,
            ..g
        })
        .filter(|d| !d.ts_ms.is_nan() && d.ts_ms > 0.0)
        .collect();
    out.sort_by(|a, b| {
        a.ts_ms
            .partial_cmp(&b.ts_ms)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

/// `x || 0`
fn or0(x: f64) -> f64 {
    if x.is_nan() {
        0.0
    } else {
        x
    }
}

/// `rollingAverage(data, ['read','write','iops'], window)`
pub fn rolling_average(data: &[Point], window: usize) -> Vec<Point> {
    let window = window.max(1);
    (0..data.len())
        .map(|i| {
            let start = (i + 1).saturating_sub(window);
            let slice = &data[start..=i];
            let n = slice.len() as f64;
            Point {
                read: slice.iter().map(|d| or0(d.read)).sum::<f64>() / n,
                write: slice.iter().map(|d| or0(d.write)).sum::<f64>() / n,
                iops: slice.iter().map(|d| or0(d.iops)).sum::<f64>() / n,
                ..data[i].clone()
            }
        })
        .collect()
}

/// Average of `f` over `data` (0 when empty).
pub fn average(data: &[Point], f: fn(&Point) -> f64) -> f64 {
    if data.is_empty() {
        0.0
    } else {
        data.iter().map(|d| or0(f(d))).sum::<f64>() / data.len() as f64
    }
}

/// Transferred GB within the window: Σ MB/s × seconds per point / 1024.
pub fn total_gb(data: &[Point], f: fn(&Point) -> f64, secs_per_point: f64) -> f64 {
    data.iter()
        .map(|d| or0(f(d)) * secs_per_point / 1024.0)
        .sum()
}

/// Append a copy of the last point at `now` when it is older than 60 s, so the
/// area reaches the right edge of the time axis.
pub fn extend_to_now(data: &[Point], now: f64) -> Vec<Point> {
    let mut out = data.to_vec();
    if let Some(last) = data.last() {
        if (now - last.ts_ms) / 1000.0 > 60.0 {
            out.push(Point {
                ts_ms: now,
                ..last.clone()
            });
        }
    }
    out
}

/// Average growth of the allocated space in GB/day (first → last sample).
pub fn avg_write_gb_per_day(cap: &[Point]) -> f64 {
    if cap.len() > 1 {
        let first = &cap[0];
        let last = &cap[cap.len() - 1];
        let days = (last.ts_ms - first.ts_ms) / (86400.0 * 1000.0);
        if days > 0.01 {
            let delta = or0(last.alloc) - or0(first.alloc);
            return (delta / days).max(0.0);
        }
    }
    0.0
}

// ── SMART ────────────────────────────────────────────────────────────────────

/// Disks to show in the SMART panel (`filteredSmartData`).
/// `items` are `{disk, smart}` objects.
pub fn filter_smart(
    items: &[Value],
    pool_disk_names: &HashSet<String>,
    target_pool: Option<&str>,
    disk_pools: &[String],
) -> Vec<Value> {
    if pool_disk_names.is_empty() && target_pool.is_none() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|d| {
            if let Some(name) = d.path("disk.name").as_str() {
                if pool_disk_names.contains(name) {
                    return true;
                }
            }
            let pool = d.path("smart.zfs_disk_pool").as_str().unwrap_or("");
            let role = d.path("smart.zfs_disk_role").as_str().unwrap_or("");
            if pool.is_empty() || role.is_empty() {
                return false;
            }
            if let Some(t) = target_pool {
                return pool == t;
            }
            disk_pools.iter().any(|p| p == pool) || pool_disk_names.is_empty()
        })
        .cloned()
        .collect()
}

/// Health of one disk: (healthy, failed). ZFS state is ground truth, the SMART
/// verdict is the fallback.
pub fn smart_health(passed: Option<bool>, zfs_state: Option<&str>) -> (bool, bool) {
    let healthy = matches!(zfs_state, Some("ONLINE") | Some("AVAIL")) || passed == Some(true);
    let failed = passed == Some(false)
        || zfs_state
            .filter(|s| !s.is_empty())
            .is_some_and(|s| !["ONLINE", "AVAIL", "NOT_IN_POOL"].contains(&s));
    (healthy, failed)
}

/// Role badge (label, colour, background); unknown roles fall back to data.
pub fn role_badge(role: &str) -> (&'static str, &'static str, &'static str) {
    match role {
        "cache" => ("CACHE", "#f59e0b", "rgba(245,158,11,0.12)"),
        "spare" => ("SPARE", "#38bdf8", "rgba(56,189,248,0.12)"),
        "log" => ("LOG", "#a78bfa", "rgba(167,139,250,0.12)"),
        _ => ("DATA", "#818cf8", "rgba(129,140,248,0.12)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn intervals() {
        assert_eq!(Iv::from_key("7d"), Some(Iv::D7));
        assert_eq!(Iv::from_key("1w"), None);
        assert_eq!(Iv::D7.api(), "1w");
        assert_eq!(Iv::D1.api(), "1d");
        assert_eq!(Iv::D1.label(), "24H");
        assert_eq!(Iv::M1.window_label(), "last 1M");
        assert_eq!(Iv::H6.secs_per_point(), 300.0);
        assert_eq!(Iv::Y1.ms(), 365.0 * 86_400_000.0);
    }

    #[test]
    fn x_ticks_end_at_now() {
        let now = 1_800_000_000_000.0;
        let t = get_x_ticks(Iv::D1, now);
        assert_eq!(t.len(), 13);
        assert_eq!(*t.last().unwrap(), now);
        assert_eq!(t[0], now - 24.0 * HOUR_MS);
        let t = get_x_ticks(Iv::H1, now);
        assert_eq!(t.len(), 7);
        assert_eq!(t[1] - t[0], 600_000.0);
        for iv in Iv::ALL {
            let t = get_x_ticks(iv, now);
            assert!(t[0] >= now - iv.ms(), "{iv:?} ticks inside window");
        }
    }

    #[test]
    fn fixed_domain_ticks_match_recharts() {
        assert_eq!(
            fixed_domain_ticks(0.0, 100.0, 5),
            vec![0.0, 25.0, 50.0, 75.0, 100.0]
        );
        assert_eq!(fixed_domain_ticks(3.0, 3.0, 5), vec![3.0]);
        // 299 s of live data with tickCount 10 → 35 s steps, always ending at max
        let t = fixed_domain_ticks(1000.0, 300_000.0, 10);
        assert_eq!(t[1] - t[0], 35_000.0);
        assert_eq!(*t.last().unwrap(), 300_000.0);
        assert!(t.len() <= 10);
    }

    #[test]
    fn scales() {
        assert_eq!(get_bw_scale(0.5).unit, "KB/s");
        assert_eq!(get_bw_scale(12.0).unit, "MB/s");
        assert_eq!(get_bw_scale(2048.0).unit, "GB/s");
        assert_eq!(get_bw_scale(2e6).unit, "TB/s");
        assert_eq!(get_gb_scale(100.0).unit, "GB");
        assert_eq!(get_gb_scale(28_000.0).unit, "TB");
        assert_eq!(get_bw_scale(1.0).fmt(1.0), "1 MiB/s");
        assert_eq!(get_gb_scale(1.0).fmt(1536.0), "1.5 TiB");
        assert_eq!(fmt_bw(0.0), "0 B/s");
    }

    #[test]
    fn split_units() {
        assert_eq!(split_unit("12.5 MB/s"), ("12.5".into(), "MB/s".into()));
        assert_eq!(split_unit("abc"), ("abc".into(), "".into()));
    }

    #[test]
    fn time_remaining_and_rates() {
        assert_eq!(fmt_time_remaining(100.0, 0.0), "–");
        assert_eq!(fmt_time_remaining(100.0, f64::NAN), "–");
        assert_eq!(fmt_time_remaining(10.0, 1.0), "in ~10 days");
        assert_eq!(fmt_time_remaining(35.0, 1.0), "in ~5 weeks");
        assert_eq!(fmt_time_remaining(300.0, 1.0), "in ~10 months");
        assert_eq!(fmt_time_remaining(3650.0, 1.0), "in ~10 years");
        assert_eq!(fmt_time_remaining(2.5, 1.0), "in ~3 days");
        assert_eq!(fmt_rate_gb_day(0.0), "< 1 MB/day");
        assert_eq!(fmt_rate_gb_day(2.0), "2 GiB/day");
        assert_eq!(forecast_color(10.0), "var(--danger)");
        assert_eq!(forecast_color(100.0), "var(--warning)");
        assert_eq!(forecast_color(1000.0), "var(--success)");
    }

    fn parse(s: &str) -> f64 {
        // test stand-in for Date parsing: "t<ms>"
        s.strip_prefix('t')
            .and_then(|x| x.parse().ok())
            .unwrap_or(f64::NAN)
    }

    #[test]
    fn transform_groups_filters_and_sorts() {
        let m = vec![
            json!({"collected_at": "t2000", "pool_name": "a", "read_bw_mb": 1.0, "write_bw_mb": 2.0, "iops": 10, "alloc_gb": 5.0, "free_gb": 6.0, "cpu_percent": 10.0, "arc_hit_ratio": 90.0}),
            json!({"collected_at": "t2000", "pool_name": "b", "read_bw_mb": 3.0, "write_bw_mb": 4.0, "iops": 20, "alloc_gb": 1.0, "free_gb": 1.0, "cpu_percent": 20.0, "arc_hit_ratio": 80.0}),
            json!({"collected_at": "t1000", "pool_name": "a", "read_bw_mb": 7.0, "iops": 1, "alloc_gb": 5.0, "free_gb": 6.0, "cpu_percent": 1.0, "arc_hit_ratio": 99.0}),
            json!({"collected_at": "bad", "pool_name": "a", "read_bw_mb": 7.0}),
        ];
        let f = |s: &str| format!("<{s}>");
        let all = transform_history(&m, None, &parse, &f);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].ts_ms, 1000.0);
        assert_eq!(all[0].write, 0.0, "missing write → NaN → 0");
        assert_eq!(all[1].read, 4.0);
        assert_eq!(all[1].iops, 30.0);
        assert_eq!(all[1].cpu, 15.0);
        assert_eq!(all[1].arc_hit, 85.0);
        assert_eq!(all[1].timestamp, "<t2000>");
        let a = transform_history(&m, Some("b"), &parse, &f);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].read, 3.0);
    }

    fn pt(ts: f64, read: f64) -> Point {
        Point {
            ts_ms: ts,
            read,
            write: read * 2.0,
            ..Default::default()
        }
    }

    #[test]
    fn rolling_and_averages() {
        let d = vec![pt(1.0, 3.0), pt(2.0, 6.0), pt(3.0, 9.0), pt(4.0, f64::NAN)];
        let r = rolling_average(&d, 3);
        assert_eq!(r[0].read, 3.0);
        assert_eq!(r[1].read, 4.5);
        assert_eq!(r[2].read, 6.0);
        assert_eq!(r[3].read, 5.0);
        assert_eq!(r[3].ts_ms, 4.0);
        assert_eq!(average(&d[..3], |p| p.read), 6.0);
        assert_eq!(average(&[], |p| p.read), 0.0);
        assert_eq!(total_gb(&d[..2], |p| p.read, 1024.0), 9.0);
    }

    #[test]
    fn extend_and_growth() {
        let d = vec![pt(0.0, 1.0), pt(10_000.0, 2.0)];
        assert_eq!(extend_to_now(&d, 50_000.0).len(), 2);
        let e = extend_to_now(&d, 100_000.0);
        assert_eq!(e.len(), 3);
        assert_eq!(e[2].ts_ms, 100_000.0);
        assert_eq!(e[2].read, 2.0);
        assert!(extend_to_now(&[], 1.0).is_empty());

        let day = 86_400_000.0;
        let cap = vec![
            Point {
                ts_ms: 0.0,
                alloc: 100.0,
                ..Default::default()
            },
            Point {
                ts_ms: 2.0 * day,
                alloc: 110.0,
                ..Default::default()
            },
        ];
        assert_eq!(avg_write_gb_per_day(&cap), 5.0);
        let shrink = vec![
            cap[1].clone(),
            Point {
                ts_ms: 4.0 * day,
                alloc: 50.0,
                ..Default::default()
            },
        ];
        assert_eq!(avg_write_gb_per_day(&shrink), 0.0);
        assert_eq!(avg_write_gb_per_day(&cap[..1]), 0.0);
    }

    #[test]
    fn smart_filter_and_health() {
        let items = vec![
            json!({"disk": {"name": "sda"}, "smart": {"zfs_disk_pool": "tank", "zfs_disk_role": "data"}}),
            json!({"disk": {"name": "sdd"}, "smart": {"zfs_disk_pool": "tank", "zfs_disk_role": "spare"}}),
            json!({"disk": {"name": "sde"}, "smart": {"zfs_disk_pool": "backup", "zfs_disk_role": "data"}}),
            json!({"disk": {"name": "sdx"}, "smart": {}}),
        ];
        let names: HashSet<String> = ["sda".to_string()].into();
        let pools = vec!["tank".to_string(), "backup".to_string()];
        let f = filter_smart(&items, &names, Some("tank"), &pools);
        assert_eq!(f.len(), 2);
        let f = filter_smart(&items, &names, None, &pools);
        assert_eq!(f.len(), 3);
        assert_eq!(filter_smart(&items, &HashSet::new(), None, &pools).len(), 4);

        assert_eq!(smart_health(None, Some("ONLINE")), (true, false));
        assert_eq!(smart_health(Some(true), None), (true, false));
        assert_eq!(smart_health(Some(false), Some("FAULTED")), (false, true));
        assert_eq!(smart_health(None, Some("NOT_IN_POOL")), (false, false));
        assert_eq!(smart_health(None, None), (false, false));
        assert_eq!(role_badge("spare").0, "SPARE");
        assert_eq!(role_badge("weird").0, "DATA");
    }
}
