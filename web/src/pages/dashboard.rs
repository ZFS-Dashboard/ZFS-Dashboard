//! Dashboard page (port of the old `components/Dashboard.tsx`).
//!
//! Customizable widget layout (`useLayout('dashboard')`): stats row, I/O
//! activity chart, physical disks, pool cards, live I/O + system resources,
//! recent activity and module widgets. The pool cards live in `pool_card.rs`.

mod pool_card;

use crate::charts::{Chart, ChartRow, Series, CHART_MARGIN};
use crate::components::add_module_widget_modal::AddModuleWidgetModal;
use crate::components::common::WidgetShell;
use crate::components::module_widget_renderer::ModuleWidgetRenderer;
use crate::components::physical_disks_table::PhysicalDisksTable;
use crate::format::{fmt_num, format_bytes, format_bytes_dec, format_speed, to_fixed};
use crate::icons::Icon;
use crate::js::{js_number, js_parse_float, js_string, Jv};
use crate::layout::{use_layout, WidgetConfig};
use crate::state::{use_app, use_is_mobile, AppState};
use crate::types::{ActiveModule, StatPoint, ZfsDataset, ZfsLog, ZfsPool};
use leptos::prelude::*;
use pool_card::PoolCard;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

// ── Pure helpers (unit tested) ───────────────────────────────────────────────

/// JavaScript `Math.round` rendered with `String(n)`.
pub(crate) fn js_round(x: f64) -> String {
    fmt_num((x + 0.5).floor())
}

/// `fmtDays(d)`
pub(crate) fn fmt_days(d: f64) -> String {
    if d < 14.0 {
        format!("~{} days", js_round(d))
    } else if d < 90.0 {
        format!("~{} weeks", js_round(d / 7.0))
    } else if d < 730.0 {
        format!("~{} months", js_round(d / 30.0))
    } else {
        format!("~{} yrs", to_fixed(d / 365.0, 1))
    }
}

/// `fmtTimeUntilFull(days)`
pub(crate) fn fmt_time_until_full(days: f64) -> String {
    if days == 0.0 || days.is_nan() || !days.is_finite() || days <= 0.0 {
        return "–".into();
    }
    if days < 14.0 {
        format!("in ~{} days", js_round(days))
    } else if days < 90.0 {
        format!("in ~{} weeks", js_round(days / 7.0))
    } else if days < 730.0 {
        format!("in ~{} months", js_round(days / 30.0))
    } else {
        format!("in ~{} years", js_round(days / 365.0))
    }
}

/// `fmtUsableSpace(bytes)`
pub(crate) fn fmt_usable_space(bytes: f64) -> String {
    if bytes == 0.0 || bytes.is_nan() {
        return "—".into();
    }
    format_bytes(bytes)
}

/// `colorVar(c)`
pub(crate) fn color_var(c: &str) -> &'static str {
    match c {
        "danger" => "var(--danger)",
        "warning" => "var(--warning)",
        "success" => "var(--success)",
        "secondary" => "var(--text-secondary)",
        _ => "var(--text-muted)",
    }
}

const SHRINKING: &str = "Shrinking – not filling";
const STABLE: &str = "Stable";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PoolFillInfo {
    pub days: f64,
    pub rate_gb_day: f64,
    pub fill_date: String,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FillPrediction {
    pub text: String,
    pub color: String,
    pub time_text: String,
}

impl FillPrediction {
    fn none() -> Self {
        Self {
            text: "–".into(),
            color: "var(--text-muted)".into(),
            time_text: String::new(),
        }
    }
}

/// The `.then()` part of `useFillPrediction()`.
pub(crate) fn compute_fill_prediction(
    res: &Value,
) -> (FillPrediction, HashMap<String, PoolFillInfo>) {
    let preds = res.arr("predictions");
    let mut map = HashMap::new();
    for p in &preds {
        let rate = js_parse_float(p.g("rate_gb_day"));
        let fd = p.s("fill_date");
        let days = if fd != SHRINKING && fd != STABLE && rate > 0.0 {
            js_number(p.g("free_gb")) / rate
        } else {
            0.0
        };
        map.insert(
            p.s("pool"),
            PoolFillInfo {
                days,
                rate_gb_day: rate,
                fill_date: fd,
                color: color_var(&p.s("color")).into(),
            },
        );
    }
    if preds.is_empty() {
        return (FillPrediction::none(), map);
    }
    // Earliest fill date (string comparison, like the old code) of growing pools.
    let growing: Vec<&Value> = preds
        .iter()
        .filter(|p| {
            let fd = p.s("fill_date");
            fd != "–" && fd != SHRINKING && fd != STABLE
        })
        .collect();
    let pred = if let Some(first) = growing.first() {
        let earliest = growing.iter().skip(1).fold(*first, |min, p| {
            if p.s("fill_date") < min.s("fill_date") {
                p
            } else {
                min
            }
        });
        let rate = js_parse_float(earliest.g("rate_gb_day"));
        let days = if rate > 0.0 {
            js_number(earliest.g("free_gb")) / rate
        } else {
            0.0
        };
        FillPrediction {
            text: format!("Full on {}", earliest.s("fill_date")),
            color: color_var(&earliest.s("color")).into(),
            time_text: fmt_time_until_full(days),
        }
    } else {
        let any_shrinking = preds.iter().any(|p| p.s("fill_date") == SHRINKING);
        FillPrediction {
            text: if any_shrinking { SHRINKING } else { STABLE }.into(),
            color: if any_shrinking {
                "var(--success)"
            } else {
                "var(--text-muted)"
            }
            .into(),
            time_text: String::new(),
        }
    };
    (pred, map)
}

/// One point of the I/O activity chart.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct HistPoint {
    pub timestamp: String,
    pub read: Option<f64>,
    pub write: Option<f64>,
}

impl From<&StatPoint> for HistPoint {
    fn from(p: &StatPoint) -> Self {
        Self {
            timestamp: p.timestamp.clone(),
            read: Some(p.read),
            write: Some(p.write),
        }
    }
}

/// First metric per `collected_at` (insertion order), like the old `Map`.
pub(crate) fn dedupe_by_collected_at(metrics: &[Value]) -> Vec<&Value> {
    let mut seen = std::collections::HashSet::new();
    metrics
        .iter()
        .filter(|m| seen.insert(js_string(m.g("collected_at"))))
        .collect()
}

/// `{ totalR, totalW, peakW }` of the I/O panel (in MB).
pub(crate) fn io_totals(data: &[HistPoint], secs_per_point: f64) -> (f64, f64, f64) {
    let r: f64 = data.iter().map(|d| or0(d.read)).sum::<f64>() * secs_per_point;
    let w: f64 = data.iter().map(|d| or0(d.write)).sum::<f64>() * secs_per_point;
    let peak = data.iter().fold(0f64, |m, d| m.max(or0(d.write)));
    (r, w, peak)
}

/// `(x || 0)`
fn or0(x: Option<f64>) -> f64 {
    x.filter(|v| !v.is_nan()).unwrap_or(0.0)
}

/// `fmtSecsDash(s)` → `hh:mm:ss`
pub(crate) fn fmt_secs_dash(s: f64) -> String {
    let h = (s / 3600.0).floor();
    let m = ((s % 3600.0) / 60.0).floor();
    let sec = (s % 60.0).floor();
    [h, m, sec]
        .iter()
        .map(|v| format!("{:0>2}", fmt_num(*v)))
        .collect::<Vec<_>>()
        .join(":")
}

/// `computeRewriteDash(r)` → (pct, label)
pub(crate) fn compute_rewrite_dash(r: &Value) -> (f64, String) {
    let total = r.n("total_bytes");
    let done = r.n("processed_bytes");
    let pct = if total > 0.0 {
        (done / total * 100.0).min(100.0)
    } else {
        0.0
    };
    let elapsed = r.n("elapsed_secs");
    let speed = r.on("speed_bps").unwrap_or(if elapsed > 0.0 {
        done / elapsed
    } else {
        100.0 * 1024.0 * 1024.0
    });
    let rem = if speed > 0.0 {
        (total - done).max(0.0) / speed
    } else {
        0.0
    };
    (
        pct,
        format!(
            "Rewriting: {} / {} at {}, {}% done, {} to go",
            format_bytes(done),
            format_bytes(total),
            format_speed(speed),
            to_fixed(pct, 2),
            fmt_secs_dash(rem)
        ),
    )
}

/// Text of the capacity warning banner.
pub(crate) fn capacity_banner_text(name: &str, pct: f64, days_until_full: Option<f64>) -> String {
    let days = match days_until_full {
        Some(d) if d < 365.0 => format!(" · {} at current rate", fmt_days(d)),
        _ => String::new(),
    };
    let p = fmt_num(pct);
    if pct >= 95.0 {
        format!("CRITICAL: Pool \"{name}\" at {p}% — ZFS may become read-only.{days}")
    } else if pct >= 90.0 {
        format!("Pool \"{name}\" at {p}% — ZFS performance degrades above 80%{days}")
    } else {
        format!("Pool \"{name}\" is at {p}% — consider freeing space{days}")
    }
}

/// `{label, color, bg, border}` of a log row badge.
pub(crate) fn log_cfg(level: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    match level {
        "error" => (
            "ERR",
            "var(--danger)",
            "var(--danger-dim)",
            "rgba(239,68,68,0.22)",
        ),
        "warning" => (
            "WRN",
            "var(--warning)",
            "var(--warning-dim)",
            "rgba(245,158,11,0.22)",
        ),
        "info" => (
            "INF",
            "var(--info)",
            "var(--info-dim)",
            "rgba(56,189,248,0.18)",
        ),
        _ => ("LOG", "var(--text-muted)", "transparent", "var(--border)"),
    }
}

/// Multi-pool: the effective selected pool name.
pub(crate) fn effective_pool_name(pools: &[ZfsPool], selected: &str) -> String {
    let first = pools.first().map(|p| p.name.clone()).unwrap_or_default();
    if pools.len() > 1 && !selected.is_empty() && pools.iter().any(|p| p.name == selected) {
        selected.to_string()
    } else {
        first
    }
}

/// Health dot color of the pool selector.
pub(crate) fn health_dot(health: &str) -> &'static str {
    match health {
        "ONLINE" => "var(--success)",
        "DEGRADED" => "var(--warning)",
        _ => "var(--danger)",
    }
}

/// Values of the stats row (selected pool when several pools exist).
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct SelStats {
    pub capacity: f64,
    pub used_storage: f64,
    pub avail_bytes: f64,
    pub used_bytes: f64,
    pub raw_cap: f64,
    pub raw_used: f64,
    pub usage_pct: f64,
    pub pct_free: f64,
    pub raw_pct: f64,
    pub health_label: String,
    pub health_sub: String,
    pub health_color: String,
    pub datasets: usize,
    pub snapshots: usize,
    /// Tooltip with the ZFS values when the shown ones are corrected.
    pub capacity_note: String,
}

pub(crate) struct Totals {
    pub capacity: f64,
    pub used_storage: f64,
    pub raw_capacity: f64,
    pub raw_used: f64,
}

/// The original ZFS values of the pools, or "" when nothing was corrected.
fn capacity_note(pools: &[ZfsPool]) -> String {
    if !pools.iter().any(|p| p.raw.t("usable_used_bytes")) {
        return String::new();
    }
    let sum = |key: &str| format_bytes(pools.iter().map(|p| p.raw.n(key)).sum());
    format!(
        "Corrected for RAIDZ expansion. Free space is estimated from the current mix of block sizes. ZFS reports {} used, {} available.",
        sum("used_bytes"),
        sum("available_bytes"),
    )
}

pub(crate) fn compute_sel_stats(
    pools: &[ZfsPool],
    datasets: &[ZfsDataset],
    snapshots: &[Value],
    selected: &str,
    t: &Totals,
) -> SelStats {
    let multi = pools.len() > 1;
    let eff = effective_pool_name(pools, selected);
    let sel = pools
        .iter()
        .find(|p| p.name == eff)
        .or_else(|| pools.first());
    let ms = if multi { sel } else { None };
    let (capacity, used_storage, avail_bytes, used_bytes, raw_cap, raw_used) = match ms {
        Some(p) => (
            p.used_bytes + p.available_bytes,
            p.used_bytes,
            p.available_bytes,
            p.used_bytes,
            p.raw.n("size"),
            p.raw.n("alloc"),
        ),
        None => (
            t.capacity,
            t.used_storage,
            pools.iter().map(|p| p.available_bytes).sum(),
            pools.iter().map(|p| p.used_bytes).sum(),
            t.raw_capacity,
            t.raw_used,
        ),
    };
    let usage_pct = if capacity > 0.0 {
        used_storage / capacity * 100.0
    } else {
        0.0
    };
    let (health_label, health_sub, health_color) = match ms {
        Some(p) => {
            let online = p.health == "ONLINE";
            (
                if online {
                    "Healthy".to_string()
                } else {
                    p.health.clone()
                },
                if online {
                    "ONLINE".to_string()
                } else {
                    p.health.clone()
                },
                if online {
                    "var(--success)"
                } else {
                    "var(--danger)"
                },
            )
        }
        None => {
            let n = pools.len();
            let all_online = n > 0 && pools.iter().all(|p| p.health == "ONLINE");
            if n == 0 {
                (
                    "No pools".into(),
                    "Add a pool to get started".into(),
                    "var(--text-muted)",
                )
            } else if all_online {
                (
                    "Healthy".into(),
                    format!("{n}/{n} online"),
                    "var(--success)",
                )
            } else {
                (
                    "Degraded".into(),
                    format!(
                        "{} need attention",
                        pools.iter().filter(|p| p.health != "ONLINE").count()
                    ),
                    "var(--danger)",
                )
            }
        }
    };
    let capacity_note = match ms {
        Some(p) => capacity_note(std::slice::from_ref(p)),
        None => capacity_note(pools),
    };
    let filter = multi && !eff.is_empty();
    let ds_prefix = format!("{eff}/");
    let snap_prefix = format!("{eff}@");
    let n_datasets = if filter {
        datasets
            .iter()
            .filter(|d| d.id == eff || d.id.starts_with(&ds_prefix))
            .count()
    } else {
        datasets.len()
    };
    let n_snapshots = if filter {
        snapshots
            .iter()
            .filter(|s| {
                let n = s.s("name");
                n.starts_with(&ds_prefix) || n.starts_with(&snap_prefix)
            })
            .count()
    } else {
        snapshots.len()
    };
    SelStats {
        capacity,
        used_storage,
        avail_bytes,
        used_bytes,
        raw_cap,
        raw_used,
        usage_pct,
        pct_free: if avail_bytes > 0.0 {
            avail_bytes / (avail_bytes + used_bytes) * 100.0
        } else {
            0.0
        },
        raw_pct: if raw_cap > 0.0 {
            raw_used / raw_cap * 100.0
        } else {
            0.0
        },
        health_label,
        health_sub,
        health_color: health_color.into(),
        datasets: n_datasets,
        snapshots: n_snapshots,
        capacity_note,
    }
}

/// `cpuPct` from `systemStats?.cpu_load?.[0] ?? currentStats.cpu ?? 0`.
pub(crate) fn cpu_percent(system_stats: Option<&Value>, current_cpu: f64) -> f64 {
    let load = system_stats
        .map(|s| s.g("cpu_load").g("0"))
        .filter(|v| !v.is_null())
        .map(js_number)
        .unwrap_or(current_cpu);
    if load <= 1.0 {
        load * 100.0
    } else {
        load
    }
}

/// Live scrub / expansion state of one pool (`scrubLive[pool]`).
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct ScrubLive {
    pub in_progress: bool,
    pub progress: f64,
    pub time_remaining: String,
    pub is_resilver: bool,
    pub expansion_in_progress: bool,
    pub expansion_vdev: String,
    pub expansion_progress: f64,
    pub expansion_eta: String,
}

impl ScrubLive {
    pub(crate) fn from_status(res: &Value) -> Self {
        let e = res.g("expansion");
        Self {
            in_progress: res.t("in_progress"),
            progress: res.n("progress"),
            time_remaining: res.s("time_remaining"),
            is_resilver: res.t("is_resilver"),
            expansion_in_progress: e.t("in_progress"),
            expansion_vdev: e.s("vdev"),
            expansion_progress: e.n("progress"),
            expansion_eta: e.s("eta"),
        }
    }
}

const WIDGET_LABELS: &[(&str, &str)] = &[
    ("stats-row", "Stats Row"),
    ("io-activity", "I/O Activity"),
    ("disk-io", "Physical Disks"),
    ("pool-cards", "Pool Cards"),
    ("system-resources", "System Resources"),
    ("activity-log", "Activity Log"),
];

pub(crate) fn widget_label(id: &str) -> String {
    WIDGET_LABELS
        .iter()
        .find(|(k, _)| *k == id)
        .map(|(_, v)| v.to_string())
        .unwrap_or_else(|| id.to_string())
}

/// `module:<modId>:<widgetKey>` → (modId, widgetKey)
pub(crate) fn parse_module_widget_id(id: &str) -> Option<(String, String)> {
    let rest = id.strip_prefix("module:")?;
    let mut parts = rest.splitn(2, ':');
    let m = parts.next().unwrap_or("").to_string();
    let k = parts.next().unwrap_or("").to_string();
    Some((m, k))
}

/// Widget list after adding a module widget (`onSelectWidget`); `None` means
/// "only make it visible".
pub(crate) fn add_module_widget(
    widgets: &[WidgetConfig],
    mod_id: &str,
    widget_key: &str,
) -> (String, Option<Vec<WidgetConfig>>) {
    let id = format!("module:{mod_id}:{widget_key}");
    if widgets.iter().any(|w| w.id == id) {
        return (id, None);
    }
    let mut next = widgets.to_vec();
    next.push(WidgetConfig {
        id: id.clone(),
        visible: true,
        order: widgets.len() as f64,
    });
    (id, Some(next))
}

// ── Module-level caches (persist data across mounts) ─────────────────────────

thread_local! {
    static HIST_1D_CACHE: RefCell<Vec<HistPoint>> = const { RefCell::new(Vec::new()) };
    static DISK_METRICS_CACHE: RefCell<HashMap<String, Vec<Value>>> = RefCell::new(HashMap::new());
}

// ── Animated counter ─────────────────────────────────────────────────────────

/// `useCounter(target, 600)` — eases (cubic out) from the previous value to
/// the new target on every change.
pub(crate) fn use_counter(target: Signal<f64>) -> RwSignal<f64> {
    let val = RwSignal::new(0.0);
    let gen = StoredValue::new(0u64);
    fn step(val: RwSignal<f64>, gen: StoredValue<u64>, my: u64, from: f64, to: f64, start: f64) {
        if gen.try_get_value() != Some(my) {
            return;
        }
        let t = ((crate::dom::now_ms() - start) / 600.0).min(1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        val.try_set(from + (to - from) * ease);
        if t < 1.0 {
            request_animation_frame(move || step(val, gen, my, from, to, start));
        }
    }
    Effect::new(move |_| {
        let to = target.get();
        let from = val.get_untracked();
        gen.update_value(|g| *g += 1);
        let my = gen.get_value();
        let start = crate::dom::now_ms();
        request_animation_frame(move || step(val, gen, my, from, to, start));
    });
    on_cleanup(move || {
        gen.try_update_value(|g| *g += 1);
    });
    val
}

// ── Small presentational components ──────────────────────────────────────────

/// `Panel` wrapper (title row + content).
#[component]
pub(crate) fn Panel(
    #[prop(into)] title: Signal<String>,
    #[prop(into, optional)] sub: MaybeProp<String>,
    #[prop(optional)] right: Option<Children>,
    children: Children,
) -> impl IntoView {
    view! {
        <div style="background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); overflow: hidden;">
            <div style="display: flex; align-items: center; justify-content: space-between; padding: 14px 20px; border-bottom: 1px solid var(--border);">
                <div>
                    <div style="font-family: var(--font-ui); font-size: 13px; font-weight: 600; color: var(--text-primary);">
                        {move || title.get()}
                    </div>
                    {move || sub.get().filter(|s| !s.is_empty()).map(|s| view! {
                        <div style="font-family: var(--font-ui); font-size: 11px; color: var(--text-muted); margin-top: 2px;">{s}</div>
                    })}
                </div>
                {right.map(|r| r())}
            </div>
            {children()}
        </div>
    }
}

#[component]
fn StatCard(
    label: &'static str,
    #[prop(into)] value: Signal<String>,
    #[prop(into)] sub: Signal<String>,
    icon: &'static str,
    #[prop(into)] color: Signal<String>,
    #[prop(default = 130.0)] min_height: f64,
    #[prop(optional, into)] tooltip: Signal<String>,
) -> impl IntoView {
    view! {
        <div title=move || Some(tooltip.get()).filter(|t| !t.is_empty()) style=format!("background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); min-height: {}px; position: relative;", fmt_num(min_height))>
            <div style=move || {
                let c = color.get();
                format!("position: absolute; top: 12px; right: 12px; width: 28px; height: 28px; background: color-mix(in srgb, {c} 12%, transparent); border: 1px solid color-mix(in srgb, {c} 25%, transparent); border-radius: var(--radius); display: flex; align-items: center; justify-content: center;")
            }>
                <Icon name=icon size=14.0 color=color stroke_width=1.75 />
            </div>
            <div style="display: flex; flex-direction: column; justify-content: center; align-items: flex-start; height: 100%; padding: 0px 20px;">
                <span style="font-family: var(--font-ui); font-size: 11px; font-weight: 500; letter-spacing: 0.05em; text-transform: uppercase; color: var(--text-muted);">
                    {label}
                </span>
                <div style="font-family: var(--font-mono); font-size: 28px; font-weight: 600; color: var(--text-primary); line-height: 1; letter-spacing: -0.02em; margin: 4px 0px 0px;">
                    {move || value.get()}
                </div>
                {move || {
                    let s = sub.get();
                    (!s.is_empty()).then(|| view! {
                        <div style="font-family: var(--font-ui); font-size: 12px; color: var(--text-muted); margin-top: 3px;">{s}</div>
                    })
                }}
            </div>
        </div>
    }
}

#[component]
fn LogRow(log: ZfsLog) -> impl IntoView {
    let (label, color, bg, border) = log_cfg(&log.level);
    view! {
        <div style="display: flex; align-items: flex-start; gap: 12px; padding: 9px 0px; border-bottom: 1px solid var(--border-subtle);">
            <div style=format!("flex-shrink: 0; margin-top: 1px; width: 36px; height: 18px; display: flex; align-items: center; justify-content: center; background: {bg}; border: 1px solid {border}; border-radius: 3px; font-size: 9px; font-family: var(--font-mono); font-weight: 700; color: {color}; letter-spacing: 0.04em;")>
                {label}
            </div>
            <div style="flex: 1 1 0%; min-width: 0px;">
                <div style="font-family: var(--font-mono); font-size: 12px; color: var(--text-secondary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis;">
                    {log.message.clone()}
                </div>
                <div style="font-family: var(--font-mono); font-size: 10px; color: var(--text-muted); margin-top: 2px;">
                    {log.timestamp.clone()}
                    {log.pool.clone().filter(|p| !p.is_empty()).map(|p| view! {
                        <span style="margin-left: 8px; color: var(--accent); opacity: 0.7;">{p}</span>
                    })}
                </div>
            </div>
        </div>
    }
}

/// Compact pool selector (pills for 2–4 pools, dropdown for 5+).
#[component]
fn PoolSelector(
    #[prop(into)] pools: Signal<Vec<ZfsPool>>,
    #[prop(into)] selected: Signal<String>,
    #[prop(into)] on_select: Callback<String>,
) -> impl IntoView {
    move || {
        let list = pools.get();
        if list.len() <= 1 {
            return None;
        }
        if list.len() > 4 {
            let sel = selected.get();
            let cur = list.iter().find(|p| p.name == sel).cloned();
            return Some(view! {
                <div style="display: flex; align-items: center; gap: 8px;">
                    {cur.map(|c| view! {
                        <span style=format!("width: 6px; height: 6px; border-radius: 50%; background: {}; flex-shrink: 0; display: inline-block;", health_dot(&c.health)) />
                    })}
                    <select
                        prop:value=sel.clone()
                        on:change=move |ev| on_select.run(event_target_value(&ev))
                        style="background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); padding: 4px 28px 4px 10px; font-size: 12px; font-family: var(--font-mono); font-weight: 600; color: var(--accent); cursor: pointer; outline: none; height: 30px;"
                    >
                        {list.iter().map(|p| view! {
                            <option value=p.name.clone() selected=p.name == sel>{format!("{} [{}]", p.name, p.health)}</option>
                        }).collect_view()}
                    </select>
                </div>
            }.into_any());
        }
        let sel = selected.get();
        Some(view! {
            <div style="display: flex; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); overflow: hidden;">
                {list.into_iter().map(|p| {
                    let active = sel == p.name;
                    let name = p.name.clone();
                    view! {
                        <button
                            on:click=move |_| on_select.run(name.clone())
                            style=format!(
                                "height: 30px; padding: 0px 14px; font-size: 11px; font-family: var(--font-mono); font-weight: 600; letter-spacing: 0.04em; background: {}; color: {}; cursor: pointer; transition: all 0.12s; border: none; border-bottom-width: 2px; border-bottom-style: solid; border-bottom-color: {}; border-right: 1px solid var(--border); display: flex; align-items: center; gap: 6px;",
                                if active { "var(--accent-dim)" } else { "transparent" },
                                if active { "var(--accent)" } else { "var(--text-muted)" },
                                if active { "var(--accent)" } else { "transparent" },
                            )
                        >
                            <span style=format!("width: 5px; height: 5px; border-radius: 50%; background: {}; display: inline-block; flex-shrink: 0;", health_dot(&p.health)) />
                            {p.name.clone()}
                        </button>
                    }
                }).collect_view()}
            </div>
        }.into_any())
    }
}

#[component]
fn CapacityBanner(pool: ZfsPool, days_until_full: Option<f64>) -> impl IntoView {
    let pct = pool.cap;
    let danger = pct >= 90.0;
    let color = if danger {
        "var(--danger)"
    } else {
        "var(--warning)"
    };
    let bg = if danger {
        "rgba(239,68,68,0.07)"
    } else {
        "rgba(245,158,11,0.07)"
    };
    let border = if danger {
        "rgba(239,68,68,0.25)"
    } else {
        "rgba(245,158,11,0.25)"
    };
    view! {
        <div style=format!("display: flex; align-items: center; gap: 12px; padding: 10px 16px; margin-bottom: 8px; background: {bg}; border: 1px solid {border}; border-radius: var(--radius);")>
            <Icon name="AlertTriangle" size=14.0 style=format!("color: {color}; flex-shrink: 0;") />
            <span style=format!("font-size: 13px; color: {color}; font-family: var(--font-ui); font-weight: 500; flex: 1 1 0%;")>
                {capacity_banner_text(&pool.name, pct, days_until_full)}
            </span>
            <a
                href="/pools"
                on:click=|ev| {
                    ev.prevent_default();
                    crate::dom::hard_navigate("/pools");
                }
                style=format!("font-size: 11px; color: {color}; font-family: var(--font-ui); font-weight: 600; white-space: nowrap; text-decoration: underline; opacity: 0.8;")
            >
                "Manage Pool →"
            </a>
            <span style=format!("font-family: var(--font-mono); font-size: 11px; color: {color}; opacity: 0.6;")>
                {format!("{} / {}", pool.alloc, pool.size)}
            </span>
        </div>
    }
}

fn skeleton(height: u32) -> impl IntoView {
    view! { <div class="skeleton" style=format!("height: {height}px; border-radius: var(--radius-lg);") /> }
}

// ── Main Dashboard ───────────────────────────────────────────────────────────

/// Shared reactive state of the dashboard widgets.
#[derive(Clone, Copy)]
struct Ctx {
    app: AppState,
    is_mobile: Signal<bool>,
    multi_pool: Memo<bool>,
    effective: Memo<String>,
    sel: Memo<SelStats>,
    display_pools: Memo<Vec<ZfsPool>>,
    fill_pred: RwSignal<Option<FillPrediction>>,
    fill_by_pool: RwSignal<HashMap<String, PoolFillInfo>>,
    hist_1d: RwSignal<Vec<HistPoint>>,
    scrub_live: RwSignal<Vec<(String, ScrubLive)>>,
    disk_metrics: RwSignal<HashMap<String, Vec<Value>>>,
    disk_pools: RwSignal<Vec<String>>,
    io_show_read: RwSignal<bool>,
    io_show_write: RwSignal<bool>,
    active_modules: RwSignal<Vec<ActiveModule>>,
}

#[component]
pub fn Dashboard() -> impl IntoView {
    let app = use_app();
    let is_mobile = use_is_mobile();
    let layout = use_layout("dashboard");
    let edit_mode = RwSignal::new(false);
    let drag_from = RwSignal::new(None::<String>);
    let drag_over = RwSignal::new(None::<String>);
    let active_modules = RwSignal::new(Vec::<ActiveModule>::new());
    let show_add_module_modal = RwSignal::new(false);

    leptos::task::spawn_local(async move {
        if let Ok(res) = crate::module_cache::get_active_modules_cached(false).await {
            let mods = res
                .get("modules")
                .and_then(|m| serde_json::from_value::<Vec<ActiveModule>>(m.clone()).ok())
                .unwrap_or_default();
            active_modules.try_set(mods);
        }
    });

    let hist_1d = RwSignal::new(HIST_1D_CACHE.with(|c| c.borrow().clone()));
    let scrub_live = RwSignal::new(Vec::<(String, ScrubLive)>::new());
    let disk_metrics = RwSignal::new(DISK_METRICS_CACHE.with(|c| c.borrow().clone()));
    let disk_pools = RwSignal::new(Vec::<String>::new());
    let io_show_read = RwSignal::new(true);
    let io_show_write = RwSignal::new(true);

    let multi_pool = Memo::new(move |_| app.pools.with(|p| p.len() > 1));
    let effective = Memo::new(move |_| {
        app.pools
            .with(|p| effective_pool_name(p, &app.selected_pool.get()))
    });
    let sel = Memo::new(move |_| {
        let t = Totals {
            capacity: app.total_capacity.get(),
            used_storage: app.total_used_storage.get(),
            raw_capacity: app.total_raw_capacity.get(),
            raw_used: app.total_raw_used.get(),
        };
        let selected = app.selected_pool.get();
        app.pools.with(|p| {
            app.datasets.with(|d| {
                app.snapshots
                    .with(|s| compute_sel_stats(p, d, s, &selected, &t))
            })
        })
    });
    let display_pools = Memo::new(move |_| {
        let eff = effective.get();
        app.pools.with(|p| {
            if p.len() > 1 {
                p.iter()
                    .find(|x| x.name == eff)
                    .or_else(|| p.first())
                    .cloned()
                    .into_iter()
                    .collect()
            } else {
                p.clone()
            }
        })
    });

    // Fill prediction (shared backend endpoint, longest window auto-selected).
    let fill_pred = RwSignal::new(None::<FillPrediction>);
    let fill_by_pool = RwSignal::new(HashMap::<String, PoolFillInfo>::new());
    leptos::task::spawn_local(async move {
        match crate::api::get_fill_prediction("auto").await {
            Ok(res) => {
                let (p, map) = compute_fill_prediction(&res);
                fill_by_pool.try_set(map);
                fill_pred.try_set(Some(p));
            }
            Err(_) => {
                fill_pred.try_set(Some(FillPrediction::none()));
            }
        }
    });

    // Chart data (24 h + 7 d history), refreshed every 10 s.
    let fetch_chart_data = move || {
        leptos::task::spawn_local(async move {
            if let Ok(res) = crate::api::get_metrics_history("1d").await {
                let metrics = res.arr("metrics");
                let data: Vec<HistPoint> = dedupe_by_collected_at(&metrics)
                    .into_iter()
                    .map(|m| HistPoint {
                        timestamp: crate::dom::locale_time_string(
                            crate::dom::parse_date_ms(&m.s("collected_at")),
                            Some("de-DE"),
                            &[("hour", "2-digit"), ("minute", "2-digit")],
                        ),
                        read: m.on("read_bw_mb"),
                        write: m.on("write_bw_mb"),
                    })
                    .collect();
                HIST_1D_CACHE.with(|c| *c.borrow_mut() = data.clone());
                hist_1d.try_set(data);
            }
        });
        // The old dashboard also fetched the 7-day history (its result was
        // never rendered); keep the request for identical backend traffic.
        leptos::task::spawn_local(async move {
            let _ = crate::api::get_metrics_history("1w").await;
        });
    };
    fetch_chart_data();
    if let Ok(h) = set_interval_with_handle(fetch_chart_data, Duration::from_secs(10)) {
        on_cleanup(move || h.clear());
    }

    // Live scrub / expansion status of every pool (1 s), restarted when the
    // number of pools changes.
    let pool_count = Memo::new(move |_| app.pools.with(|p| p.len()));
    Effect::new(move |_| {
        if pool_count.get() == 0 {
            return;
        }
        let names: Vec<String> = app
            .pools
            .with_untracked(|p| p.iter().map(|p| p.name.clone()).collect());
        let poll = move || {
            for name in names.clone() {
                leptos::task::spawn_local(async move {
                    if let Ok(res) = crate::api::get_scrub_status(&name).await {
                        let s = ScrubLive::from_status(&res);
                        scrub_live.try_update(|v| match v.iter_mut().find(|(n, _)| *n == name) {
                            Some(e) => e.1 = s,
                            None => v.push((name, s)),
                        });
                    }
                });
            }
        };
        poll();
        if let Ok(h) = set_interval_with_handle(poll, Duration::from_secs(1)) {
            on_cleanup(move || h.clear());
        }
    });

    // Per-disk metrics of all pools (1 s).
    let pool_names_key = Memo::new(move |_| {
        app.pools.with(|p| {
            p.iter()
                .map(|p| p.name.clone())
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
        })
    });
    Effect::new(move |_| {
        let names = pool_names_key.get();
        if names.is_empty() {
            disk_metrics.set(HashMap::new());
            disk_pools.set(vec![]);
            return;
        }
        disk_pools.set(names.clone());
        let fetch = move || {
            let names = names.clone();
            leptos::task::spawn_local(async move {
                let results = futures::future::join_all(
                    names.iter().map(|n| crate::api::get_pool_disk_metrics(n)),
                )
                .await;
                let mut map = HashMap::new();
                for (n, r) in names.iter().zip(results) {
                    // Promise.all: one failure drops the whole update.
                    let Ok(r) = r else { return };
                    map.insert(n.clone(), r.arr("disks"));
                }
                DISK_METRICS_CACHE.with(|c| *c.borrow_mut() = map.clone());
                disk_metrics.try_set(map);
            });
        };
        fetch();
        if let Ok(h) = set_interval_with_handle(fetch, Duration::from_secs(1)) {
            on_cleanup(move || h.clear());
        }
    });

    let cx = Ctx {
        app,
        is_mobile,
        multi_pool,
        effective,
        sel,
        display_pools,
        fill_pred,
        fill_by_pool,
        hist_1d,
        scrub_live,
        disk_metrics,
        disk_pools,
        io_show_read,
        io_show_write,
        active_modules,
    };

    // Capacity banners — only the selected pool when several pools exist.
    let banner_pools = Memo::new(move |_| {
        if multi_pool.get() {
            display_pools.with(|d| d.iter().filter(|p| p.cap >= 80.0).cloned().collect())
        } else {
            let mut v: Vec<ZfsPool> = app
                .pools
                .with(|p| p.iter().filter(|p| p.cap >= 80.0).cloned().collect());
            v.sort_by(|a, b| {
                b.cap
                    .partial_cmp(&a.cap)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            v
        }
    });

    let visible_ids = Memo::new(move |_| {
        let mut w = layout.widgets.get();
        w.sort_by(|a, b| {
            a.order
                .partial_cmp(&b.order)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        w.into_iter()
            .filter(|w| w.visible)
            .map(|w| w.id)
            .collect::<Vec<_>>()
    });

    let on_drag_start = Callback::new(move |id: String| drag_from.set(Some(id)));
    let on_drag_over = Callback::new(move |id: String| drag_over.set(Some(id)));
    let on_drop = Callback::new(move |to: String| {
        if let Some(from) = drag_from.get_untracked() {
            if from != to {
                layout.reorder(&from, &to);
            }
        }
        drag_from.set(None);
        drag_over.set(None);
    });
    let on_remove = Callback::new(move |id: String| layout.set_visible(&id, false));

    let render_shell = move |id: String| {
        let id_c = id.clone();
        let has = Memo::new(move |_| widget_has_content(&id_c, cx));
        let id_d = id.clone();
        let is_drag_over = Signal::derive(move || {
            drag_over.get().as_deref() == Some(id_d.as_str())
                && drag_from.get().as_deref() != Some(id_d.as_str())
        });
        move || {
            has.get().then(|| {
                let id = id.clone();
                view! {
                    <WidgetShell
                        id=id.clone()
                        edit_mode=edit_mode
                        on_remove=on_remove
                        on_drag_start=on_drag_start
                        on_drag_over=on_drag_over
                        on_drop=on_drop
                        is_drag_over=is_drag_over
                    >
                        {render_widget(&id, cx)}
                    </WidgetShell>
                }
            })
        }
    };

    view! {
        <div style="padding-bottom: 48px;">
            // Toast
            {move || layout.toast.get().map(|t| view! {
                <div style="position: fixed; top: 20px; right: 24px; z-index: 200; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); padding: 8px 14px; font-size: 12px; font-family: var(--font-ui); color: var(--text-secondary); box-shadow: 0 4px 16px rgba(0,0,0,0.4);">
                    {t}
                </div>
            })}

            // Toolbar — pool selector (right) + Edit Layout button
            <div style="display: flex; align-items: center; justify-content: flex-end; flex-wrap: wrap; gap: 8px; margin-bottom: 16px;">
                {move || multi_pool.get().then(|| view! {
                    <PoolSelector
                        pools=app.pools
                        selected=effective
                        on_select=Callback::new(move |n: String| app.select_pool(&n))
                    />
                })}
                {move || (!is_mobile.get()).then(|| view! {
                    <div style="display: flex; align-items: center; gap: 8px;">
                        {move || edit_mode.get().then(|| view! {
                            <button on:click=move |_| show_add_module_modal.set(true) class="btn btn-secondary" style="gap: 6px;">
                                <Icon name="Plus" size=13.0 />
                                " Add Module Widget"
                            </button>
                        })}
                        <button on:click=move |_| edit_mode.update(|m| *m = !*m) class="btn btn-secondary" style="gap: 6px;">
                            {move || if edit_mode.get() {
                                view! { <Icon name="Check" size=13.0 />" Done" }.into_any()
                            } else {
                                view! { <Icon name="Edit2" size=13.0 />" Edit Layout" }.into_any()
                            }}
                        </button>
                    </div>
                })}
            </div>

            // Capacity banners
            {move || {
                let list = banner_pools.get();
                (!list.is_empty()).then(|| {
                    let by_pool = fill_by_pool.get();
                    view! {
                        <div style="margin-bottom: 16px;">
                            {list.into_iter().map(|p| {
                                let days = by_pool.get(&p.name).map(|f| f.days);
                                view! { <CapacityBanner pool=p days_until_full=days /> }
                            }).collect_view()}
                        </div>
                    }
                })
            }}

            // Skeleton
            {move || (!layout.loaded.get()).then(|| view! {
                <div style="display: flex; flex-direction: column; gap: 16px;">
                    {skeleton(120)}{skeleton(220)}{skeleton(220)}
                </div>
            })}

            // Widget grid
            <Show when=move || layout.loaded.get()>
                <div style="display: flex; flex-direction: column; gap: 16px;">
                    <For each=move || visible_ids.get() key=|id| id.clone() children=render_shell />
                </div>
            </Show>

            // Hidden widgets tray (edit mode)
            {move || edit_mode.get().then(|| view! {
                <div style="margin-top: 24px; padding: 24px; border: 1px dashed var(--border); border-radius: var(--radius-lg); text-align: center;">
                    <h3 style="font-size: 14px; font-weight: 600; margin-bottom: 16px; color: var(--text-secondary);">"Hidden Widgets"</h3>
                    <div style="display: flex; flex-wrap: wrap; gap: 12px; justify-content: center;">
                        {move || {
                            let widgets = layout.widgets.get();
                            let all_visible = widgets.iter().all(|w| w.visible);
                            view! {
                                {widgets.into_iter().filter(|w| !w.visible).map(|w| {
                                    let id = w.id.clone();
                                    view! {
                                        <button class="btn btn-secondary" on:click=move |_| layout.set_visible(&id, true) style="display: flex; align-items: center; gap: 6px;">
                                            <Icon name="Plus" size=14.0 />
                                            {format!(" {}", widget_label(&w.id))}
                                        </button>
                                    }
                                }).collect_view()}
                                {all_visible.then(|| view! {
                                    <p style="font-size: 12px; color: var(--text-muted);">"All widgets are currently visible."</p>
                                })}
                            }
                        }}
                    </div>
                </div>
            })}

            // Add Module Widget Modal
            <AddModuleWidgetModal
                is_open=show_add_module_modal
                on_close=Callback::new(move |_| show_add_module_modal.set(false))
                on_select_widget=Callback::new(move |(m, w): (ActiveModule, crate::types::WidgetDefinition)| {
                    let widgets = layout.widgets.get_untracked();
                    match add_module_widget(&widgets, &m.id, &w.key) {
                        (id, None) => layout.set_visible(&id, true),
                        (_, Some(next)) => layout.save(next),
                    }
                })
            />

            // Empty state
            {move || (layout.loaded.get() && app.pools.with(|p| p.is_empty()) && !app.loading.get()).then(|| view! {
                <div style="background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); padding: 64px 32px; text-align: center; margin-top: 16px;">
                    <Icon name="Database" size=40.0 color="var(--text-muted)" stroke_width=1.0 style="margin: 0px auto 16px;" />
                    <h3 style="font-family: var(--font-ui); font-size: 16px; font-weight: 600; color: var(--text-primary); margin-bottom: 6px;">
                        "No storage pools configured"
                    </h3>
                    <p style="font-family: var(--font-ui); font-size: 13px; color: var(--text-muted);">
                        "Navigate to Storage Pools to create or import a pool."
                    </p>
                </div>
            })}
        </div>
    }
}

/// Whether `renderWidget(id)` returns content (the old code skipped the
/// WidgetShell for `null`).
fn widget_has_content(id: &str, cx: Ctx) -> bool {
    match id {
        "stats-row" | "disk-io" | "io-activity" | "system-resources" => true,
        "pool-cards" => cx.display_pools.with(|d| !d.is_empty()),
        "activity-log" => activity_live_count(cx) + cx.app.logs.with(|l| l.len()) > 0,
        _ => id.starts_with("module:"),
    }
}

fn activity_live_count(cx: Ctx) -> usize {
    cx.scrub_live.with(|s| {
        s.iter().filter(|(_, s)| s.in_progress).count()
            + s.iter().filter(|(_, s)| s.expansion_in_progress).count()
    })
}

fn usage_color(pct: f64) -> String {
    if pct > 90.0 {
        "var(--danger)"
    } else if pct > 80.0 {
        "var(--warning)"
    } else {
        "var(--accent)"
    }
    .into()
}

fn render_widget(id: &str, cx: Ctx) -> AnyView {
    match id {
        "stats-row" => render_stats_row(cx).into_any(),
        "disk-io" => {
            let sub = Signal::derive(move || {
                if cx.multi_pool.get() {
                    format!("Per-disk I/O · 1 s refresh · {}", cx.effective.get())
                } else {
                    "Per-disk I/O · 1 s refresh".to_string()
                }
            });
            let sel_disk_pools = Signal::derive(move || {
                let eff = cx.effective.get();
                if cx.multi_pool.get() && !eff.is_empty() {
                    vec![eff]
                } else {
                    cx.disk_pools.get()
                }
            });
            view! {
                <Panel title="Physical Disks" sub=sub>
                    <PhysicalDisksTable disk_pools=sel_disk_pools disk_metrics=cx.disk_metrics />
                </Panel>
            }
            .into_any()
        }
        "io-activity" => render_io_activity(cx).into_any(),
        "pool-cards" => render_pool_cards(cx).into_any(),
        "system-resources" => render_system_resources(cx).into_any(),
        "activity-log" => render_activity_log(cx).into_any(),
        _ => match parse_module_widget_id(id) {
            Some((mod_id, widget_key)) => render_module_widget(mod_id, widget_key, cx).into_any(),
            None => ().into_any(),
        },
    }
}

fn render_stats_row(cx: Ctx) -> impl IntoView {
    let s = cx.sel;
    let note = Signal::derive(move || s.with(|s| s.capacity_note.clone()));
    view! {
        <div class="stats-row-5">
            <StatCard
                label="Total Storage"
                value=Signal::derive(move || format_bytes_dec(s.with(|s| s.capacity), 2))
                sub=Signal::derive(move || s.with(|s| format!("{} used · {}% raw", format_bytes_dec(s.used_storage, 2), to_fixed(s.raw_pct, 2))))
                icon="HardDrive"
                tooltip=note
                color=Signal::derive(move || usage_color(s.with(|s| s.usage_pct)))
            />
            <StatCard
                label="Pool Health"
                value=Signal::derive(move || s.with(|s| s.health_label.clone()))
                sub=Signal::derive(move || s.with(|s| s.health_sub.clone()))
                icon="ShieldCheck"
                color=Signal::derive(move || s.with(|s| s.health_color.clone()))
            />
            <StatCard
                label="Datasets"
                value=Signal::derive(move || s.with(|s| s.datasets.to_string()))
                sub=Signal::derive(move || s.with(|s| format!("{} snapshot{}", s.snapshots, if s.snapshots != 1 { "s" } else { "" })))
                icon="Layers"
                color="var(--info)".to_string()
            />
            <StatCard
                label="Used Storage"
                value=Signal::derive(move || format_bytes_dec(s.with(|s| s.used_bytes), 2))
                sub=Signal::derive(move || format!("Raw (incl. parity): {}", format_bytes_dec(s.with(|s| s.raw_used), 2)))
                icon="Database"
                tooltip=note
                color=Signal::derive(move || usage_color(s.with(|s| s.usage_pct)))
            />
            <StatCard
                label="Available Space"
                value=Signal::derive(move || fmt_usable_space(s.with(|s| s.avail_bytes)))
                sub=Signal::derive(move || s.with(|s| format!("{}% free{}", to_fixed(s.pct_free, 2), if s.capacity_note.is_empty() { "" } else { " · estimated" })))
                icon="TrendingUp"
                tooltip=note
                min_height=160.0
                color=Signal::derive(move || {
                    match cx.fill_pred.with(|p| p.as_ref().map(|p| p.color.clone())).as_deref() {
                        Some("var(--danger)") => "var(--danger)",
                        Some("var(--warning)") => "var(--warning)",
                        _ => "var(--success)",
                    }.to_string()
                })
            />
        </div>
    }
}

fn io_toggle_style(on: bool, color: &str) -> String {
    format!(
        "display: flex; align-items: center; gap: 5px; height: 24px; padding: 0px 8px; border-radius: var(--radius-sm); border: 1px solid {}; background: {}; color: {}; font-size: 10px; font-family: var(--font-mono); font-weight: 600; letter-spacing: 0.05em; cursor: pointer; transition: all 0.12s;",
        if on { format!("{color}44") } else { "var(--border)".into() },
        if on { format!("{color}15") } else { "var(--bg-elevated)".into() },
        if on { color.to_string() } else { "var(--text-muted)".into() },
    )
}

fn render_io_activity(cx: Ctx) -> impl IntoView {
    let use_hist = Memo::new(move |_| cx.hist_1d.with(|h| h.len() > 2));
    // ioData = histData1d.length > 2 ? histData1d : historicalStats
    let io_data = Memo::new(move |_| {
        if use_hist.get() {
            cx.hist_1d.get()
        } else {
            cx.app
                .stats
                .with(|s| s.iter().map(HistPoint::from).collect::<Vec<_>>())
        }
    });
    let has_data = Memo::new(move |_| io_data.with(|d| d.len() > 1));
    let rows = Signal::derive(move || {
        io_data.with(|d| {
            d.iter()
                .enumerate()
                .map(|(i, p)| ChartRow {
                    x: i as f64,
                    label: p.timestamp.clone(),
                    tooltip_label: p.timestamp.clone(),
                    values: vec![p.read, p.write],
                })
                .collect::<Vec<_>>()
        })
    });
    let series = Signal::derive(move || {
        vec![
            Series::line("#38bdf8")
                .named("↑ Read")
                .stroke(1.5)
                .active_dot(3.0)
                .visible(cx.io_show_read.get()),
            Series::line("#818cf8")
                .named("↓ Write")
                .stroke(1.5)
                .active_dot(3.0)
                .visible(cx.io_show_write.get()),
        ]
    });
    let height = Signal::derive(move || if cx.is_mobile.get() { 140.0 } else { 180.0 });
    let speed_fmt = |v: f64| format_speed(v * 1_048_576.0);
    let sub = Signal::derive(move || {
        if use_hist.get() {
            "Last 24 hours"
        } else {
            "Current session · 5s resolution"
        }
        .to_string()
    });
    let right: Children = Box::new(move || {
        view! {
            <div style="display: flex; gap: 6px;">
                <button on:click=move |_| cx.io_show_read.update(|v| *v = !*v) style=move || io_toggle_style(cx.io_show_read.get(), "#38bdf8")>
                    <Icon name="ArrowUp" size=10.0 />
                    " Read"
                </button>
                <button on:click=move |_| cx.io_show_write.update(|v| *v = !*v) style=move || io_toggle_style(cx.io_show_write.get(), "#818cf8")>
                    <Icon name="ArrowDown" size=10.0 />
                    " Write"
                </button>
            </div>
        }
        .into_any()
    });
    view! {
        <Panel title="I/O Activity" sub=sub right=right>
            <div style="padding: 16px 20px;">
                {move || if has_data.get() {
                    view! {
                        <div style=move || format!("height: {}px; margin-left: {}px; overflow: visible;", if cx.is_mobile.get() { 140 } else { 180 }, if cx.is_mobile.get() { 0 } else { 8 })>
                            <Chart
                                rows=rows
                                series=series
                                height=height
                                margin=CHART_MARGIN
                                y_width=85.0
                                y_tick_count=6
                                y_fmt=Callback::new(speed_fmt)
                                tooltip_fmt=Callback::new(move |(_, v): (usize, f64)| speed_fmt(v))
                                min_tick_gap=48.0
                            />
                        </div>
                        {move || {
                            let secs = if use_hist.get() { 300.0 } else { 1.0 };
                            let (tr, tw, pw) = io_data.with(|d| io_totals(d, secs));
                            let items = [
                                ("↑ Read total", format_bytes(tr * 1_048_576.0), "#38bdf8"),
                                ("↓ Write total", format_bytes(tw * 1_048_576.0), "#818cf8"),
                                ("Peak write", format_speed(pw * 1_048_576.0), "var(--text-muted)"),
                            ];
                            view! {
                                <div style="display: flex; gap: 32px; margin-top: 14px; padding-top: 14px; border-top: 1px solid var(--border);">
                                    {items.into_iter().map(|(label, value, color)| view! {
                                        <div>
                                            <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-ui); text-transform: uppercase; letter-spacing: 0.05em; margin-bottom: 3px;">{label}</div>
                                            <div style=format!("font-size: 13px; font-family: var(--font-mono); color: {color}; font-weight: 600;")>{value}</div>
                                        </div>
                                    }).collect_view()}
                                </div>
                            }
                        }}
                        <div style="margin-top: 10px; padding-top: 10px; border-top: 1px solid var(--border-subtle); display: flex; align-items: center; gap: 6px;">
                            <span style="font-size: 10px; color: var(--text-muted); font-family: var(--font-ui); text-transform: uppercase; letter-spacing: 0.05em;">"Forecast:"</span>
                            {move || match cx.fill_pred.get() {
                                Some(p) if p.text != "–" && !p.time_text.is_empty() => view! {
                                    <span style=format!("font-size: 12px; font-family: var(--font-mono); color: {}; font-weight: 600;", p.color)>
                                        {format!("Full on {} ({})", p.text.replacen("Full on ", "", 1), p.time_text)}
                                    </span>
                                }.into_any(),
                                _ => view! {
                                    <span style="font-size: 12px; font-family: var(--font-mono); color: var(--text-muted);">"No growth detected"</span>
                                }.into_any(),
                            }}
                        </div>
                    }.into_any()
                } else {
                    view! {
                        <div style="height: 80px; display: flex; align-items: center; justify-content: center;">
                            <span style="font-size: 12px; color: var(--text-muted); font-family: var(--font-ui);">"Collecting I/O data…"</span>
                        </div>
                    }.into_any()
                }}
            </div>
        </Panel>
    }
}

fn render_pool_cards(cx: Ctx) -> impl IntoView {
    let count = Memo::new(move |_| cx.display_pools.with(|d| d.len()));
    view! {
        <div>
            <div style="font-family: var(--font-ui); font-size: 11px; font-weight: 500; letter-spacing: 0.08em; text-transform: uppercase; color: var(--text-muted); margin-bottom: 12px;">
                "Storage Pools"
            </div>
            <div style=move || {
                let n = count.get();
                let cols = if cx.is_mobile.get() || n == 1 {
                    "1fr"
                } else if n == 2 || n == 4 {
                    "1fr 1fr"
                } else {
                    "repeat(auto-fill, minmax(320px, 1fr))"
                };
                format!("display: grid; grid-template-columns: {cols}; gap: 16px;")
            }>
                // Keyed by index like the old `key={i}`: the card keeps its
                // state when the selected pool changes.
                <For
                    each=move || 0..count.get()
                    key=|i| *i
                    children=move |i| {
                        let pool = Memo::new(move |_| cx.display_pools.with(|d| d.get(i).cloned().unwrap_or_default()));
                        let fill_info = Memo::new(move |_| {
                            let name = pool.with(|p| p.name.clone());
                            cx.fill_by_pool.with(|m| m.get(&name).cloned())
                        });
                        view! { <PoolCard pool=pool fill_info=fill_info /> }
                    }
                />
            </div>
        </div>
    }
}

fn render_system_resources(cx: Ctx) -> impl IntoView {
    let pool_rows = Memo::new(move |_| {
        let eff = cx.effective.get();
        cx.disk_metrics
            .with(|m| m.get(&eff).cloned().unwrap_or_default())
    });
    let sum = move |k: &'static str| pool_rows.with(|r| r.iter().map(|d| d.n(k)).sum::<f64>());
    let live = Memo::new(move |_| {
        if cx.multi_pool.get() {
            (
                sum("read_bw_mb"),
                sum("write_bw_mb"),
                sum("read_iops"),
                sum("write_iops"),
            )
        } else {
            let c = cx.app.current_stats();
            (c.read, c.write, c.read_iops, c.write_iops)
        }
    });
    let live_sub = Signal::derive(move || {
        if cx.multi_pool.get() {
            format!("Pool: {} · 1s refresh", cx.effective.get())
        } else {
            "Current throughput · 1s refresh".to_string()
        }
    });
    let cells: [(&'static str, &'static str, bool); 4] = [
        ("↑ Read", "#38bdf8", false),
        ("↓ Write", "#818cf8", false),
        ("↑ IOPS Read", "#38bdf8", true),
        ("↓ IOPS Write", "#818cf8", true),
    ];
    let is_mobile = cx.is_mobile;
    view! {
        <div class="two-col">
            <Panel title="Live I/O" sub=live_sub>
                <div style=move || format!("display: grid; grid-template-columns: {};", if is_mobile.get() { "1fr 1fr" } else { "repeat(4, 1fr)" })>
                    {cells.into_iter().enumerate().map(|(i, (label, color, is_iops))| {
                        let value = move || {
                            let (r, w, ri, wi) = live.get();
                            match i {
                                0 => format_speed(r * 1048576.0),
                                1 => format_speed(w * 1048576.0),
                                2 => to_fixed(ri, 0),
                                _ => to_fixed(wi, 0),
                            }
                        };
                        view! {
                            <div style=move || {
                                let m = is_mobile.get();
                                let br = if m { i % 2 == 0 } else { i < 3 };
                                format!(
                                    "padding: {}; border-right: {}; border-bottom: {};",
                                    if m { "12px 10px" } else { "16px 18px" },
                                    if br { "1px solid var(--border)" } else { "none" },
                                    if m && i < 2 { "1px solid var(--border)" } else { "none" },
                                )
                            }>
                                <div style="display: flex; align-items: center; gap: 5px; margin-bottom: 8px;">
                                    <span style=format!("width: 5px; height: 5px; border-radius: 50%; background: {color}; flex-shrink: 0; display: inline-block;") />
                                    <span style=move || format!("font-family: var(--font-ui); font-size: {}px; font-weight: 500; text-transform: uppercase; letter-spacing: 0.06em; color: var(--text-muted);", if is_mobile.get() { 10 } else { 11 })>{label}</span>
                                </div>
                                <div style=move || format!("font-family: var(--font-mono); font-size: {}px; font-weight: 700; color: var(--text-primary); line-height: 1; letter-spacing: -0.02em;", if is_mobile.get() { 16 } else { 22 })>
                                    {value}
                                    {is_iops.then(|| view! {
                                        <span style=move || format!("font-size: {}px; font-weight: 400; color: var(--text-muted); margin-left: 3px;", if is_mobile.get() { 10 } else { 12 })>"ops/s"</span>
                                    })}
                                </div>
                            </div>
                        }
                    }).collect_view()}
                </div>
                {move || {
                    let (total_read_mb, total_write_mb) = cx.app.live_metrics.with(|m| {
                        m.as_ref()
                            .map(|m| (m.on("total_read_mb").unwrap_or(0.0), m.on("total_write_mb").unwrap_or(0.0)))
                            .unwrap_or((0.0, 0.0))
                    });
                    let eff = cx.effective.get();
                    let sel_fill = cx.fill_by_pool.with(|m| m.get(&eff).cloned());
                    if total_read_mb == 0.0 && total_write_mb == 0.0 && sel_fill.is_none() {
                        return None;
                    }
                    let fmt_gb = |v: f64| format_bytes(v * 1073741824.0);
                    Some(view! {
                        <div style="border-top: 1px solid var(--border); padding: 10px 18px; display: flex; gap: 20px; flex-wrap: wrap; align-items: center;">
                            {(total_read_mb > 0.0).then(|| view! {
                                <span style="font-size: 11px; font-family: var(--font-ui); color: var(--text-muted);">
                                    "Total ↑ "
                                    <span style="font-family: var(--font-mono); font-weight: 600; color: #38bdf8;">{fmt_gb(total_read_mb / 1024.0)}</span>
                                </span>
                            })}
                            {(total_write_mb > 0.0).then(|| view! {
                                <span style="font-size: 11px; font-family: var(--font-ui); color: var(--text-muted);">
                                    "Total ↓ "
                                    <span style="font-family: var(--font-mono); font-weight: 600; color: #818cf8;">{fmt_gb(total_write_mb / 1024.0)}</span>
                                </span>
                            })}
                            {sel_fill.filter(|f| f.rate_gb_day > 0.0 && f.days > 0.0).map(|f| view! {
                                <span style="font-size: 11px; font-family: var(--font-ui); color: var(--text-muted); margin-left: auto;">
                                    "Est. full in "
                                    <span style=format!("font-family: var(--font-mono); font-weight: 600; color: {};", f.color)>{fmt_days(f.days)}</span>
                                </span>
                            })}
                        </div>
                    })
                }}
            </Panel>

            <Panel title="System Resources">
                <div style="padding: 16px 20px; display: flex; flex-direction: column; gap: 12px;">
                    {move || {
                        let ss = cx.app.system_stats.get();
                        let cs = cx.app.current_stats();
                        let cpu_pct = cpu_percent(ss.as_ref(), cs.cpu);
                        let arc_hit = ss.as_ref().and_then(|s| s.on("arc_hit_ratio")).unwrap_or(cs.arc_hit);
                        let mem = ss.as_ref().map(|s| s.g("memory").clone()).unwrap_or_default();
                        let mem_total = mem.on("total").unwrap_or(0.0);
                        let mem_used = mem.on("used").unwrap_or(0.0);
                        let mem_pct = if mem_total > 0.0 { mem_used / mem_total * 100.0 } else { 0.0 };
                        let m = is_mobile.get();
                        let rows = [
                            ("CPU", cpu_pct, format!("{}%", to_fixed(cpu_pct, 1)), if cpu_pct > 80.0 { "var(--danger)" } else { "var(--accent)" }),
                            ("Memory", mem_pct,
                                if mem_total != 0.0 { format!("{} / {}", format_bytes_dec(mem_used, 2), format_bytes_dec(mem_total, 2)) } else { "—".into() },
                                if mem_pct > 85.0 { "var(--danger)" } else { "var(--info)" }),
                            ("ARC Hit", arc_hit, format!("{}%", to_fixed(arc_hit, 1)), "var(--success)"),
                        ];
                        view! {
                            {rows.into_iter().map(|(label, pct, value, color)| view! {
                                <div style="display: flex; align-items: center; gap: 12px;">
                                    <div style=format!("font-family: var(--font-ui); font-size: 11px; font-weight: 500; text-transform: uppercase; letter-spacing: 0.06em; color: var(--text-muted); width: {}px; flex-shrink: 0;", if m { 44 } else { 64 })>{label}</div>
                                    <div class="progress-track" style="flex: 1 1 0%;">
                                        <div class="progress-fill" style=format!("width: {}%; background: {color};", fmt_num(pct.min(100.0)))></div>
                                    </div>
                                    <div style=format!("font-family: var(--font-mono); font-size: {}px; color: var(--text-secondary); width: {}px; text-align: right; flex-shrink: 0;", if m { 10 } else { 11 }, if m { 72 } else { 96 })>{value}</div>
                                </div>
                            }).collect_view()}
                            {ss.filter(|s| s.n("arc_size") > 0.0).map(|s| {
                                let arc_target = s.n("arc_target");
                                let arc_data = s.n("arc_data");
                                let arc_meta = s.n("arc_metadata");
                                view! {
                                    <div style="margin-top: 8px; padding-top: 12px; border-top: 1px solid var(--border-subtle);">
                                        <div style="display: flex; justify-content: space-between; margin-bottom: 6px;">
                                            <span style="font-family: var(--font-ui); font-size: 10px; font-weight: 600; color: var(--text-muted); text-transform: uppercase;">"ARC Breakdown"</span>
                                            <span style="font-family: var(--font-mono); font-size: 10px; color: var(--text-secondary);">
                                                {format!("{} / {}", format_bytes(s.n("arc_size")), format_bytes(arc_target))}
                                            </span>
                                        </div>
                                        <div class="progress-track" style="display: flex; overflow: hidden;">
                                            <div style=format!("width: {}%; height: 100%; background: #3b82f6; transition: width 0.3s;", fmt_num(arc_data / arc_target * 100.0)) title="Data"></div>
                                            <div style=format!("width: {}%; height: 100%; background: #a855f7; transition: width 0.3s;", fmt_num(arc_meta / arc_target * 100.0)) title="Metadata"></div>
                                        </div>
                                        <div style="display: flex; gap: 12px; margin-top: 6px;">
                                            <div style="display: flex; align-items: center; gap: 4px;">
                                                <div style="width: 6px; height: 6px; border-radius: 50%; background: #3b82f6;"></div>
                                                <span style="font-size: 9px; color: var(--text-muted); font-family: var(--font-ui);">{format!("Data: {}", format_bytes(arc_data))}</span>
                                            </div>
                                            <div style="display: flex; align-items: center; gap: 4px;">
                                                <div style="width: 6px; height: 6px; border-radius: 50%; background: #a855f7;"></div>
                                                <span style="font-size: 9px; color: var(--text-muted); font-family: var(--font-ui);">{format!("Meta: {}", format_bytes(arc_meta))}</span>
                                            </div>
                                        </div>
                                    </div>
                                }
                            })}
                        }
                    }}
                </div>
            </Panel>
        </div>
    }
}

const LIVE_BADGE: &str = "flex-shrink: 0; margin-top: 1px; width: 36px; height: 18px; display: flex; align-items: center; justify-content: center; border-radius: 3px; font-size: 9px; font-family: var(--font-mono); font-weight: 700; color: var(--accent); letter-spacing: 0.04em;";

fn live_row(
    badge_style: &'static str,
    badge: &'static str,
    text: String,
    pool: String,
) -> impl IntoView {
    view! {
        <div style="display: flex; align-items: flex-start; gap: 12px; padding: 9px 0px; border-bottom: 1px solid var(--border-subtle);">
            <div style=format!("{LIVE_BADGE} {badge_style}")>
                <span class="live-dot" style="width: 5px; height: 5px; border-radius: 50%; background: var(--accent); display: inline-block; margin-right: 3px;"></span>
                {badge}
            </div>
            <div style="flex: 1 1 0%; min-width: 0px;">
                <div style="font-family: var(--font-mono); font-size: 12px; color: var(--accent);">{text}</div>
                <div style="font-family: var(--font-mono); font-size: 10px; color: var(--text-muted); margin-top: 2px;">
                    {format!("Live · {pool}")}
                </div>
            </div>
        </div>
    }
}

/// Text of a live scrub / resilver row.
pub(crate) fn scrub_row_text(pool: &str, s: &ScrubLive) -> String {
    format!(
        "{} {} — {}% complete{}",
        if s.is_resilver {
            "Resilvering"
        } else {
            "Scrubbing"
        },
        pool,
        to_fixed(s.progress, 1),
        if s.time_remaining.is_empty() {
            String::new()
        } else {
            format!(" · {} remaining", s.time_remaining)
        }
    )
}

/// Text of a live RAIDZ expansion row.
pub(crate) fn expansion_row_text(pool: &str, s: &ScrubLive) -> String {
    format!(
        "Expanding {} in {} — {}%{}",
        s.expansion_vdev,
        pool,
        to_fixed(s.expansion_progress, 2),
        if s.expansion_eta.is_empty() {
            String::new()
        } else {
            format!(" · {} remaining", s.expansion_eta)
        }
    )
}

fn render_activity_log(cx: Ctx) -> impl IntoView {
    let live_count = Memo::new(move |_| activity_live_count(cx));
    let total = Memo::new(move |_| live_count.get() + cx.app.logs.with(|l| l.len()));
    let right: Children = Box::new(move || {
        view! {
            <span style="font-family: var(--font-mono); font-size: 11px; color: var(--text-muted);">
                {move || format!("{} events", total.get())}
            </span>
        }
        .into_any()
    });
    let live_rows = Memo::new(move |_| cx.scrub_live.get());
    let shown_logs = Memo::new(move |_| {
        let n = 20usize.saturating_sub(live_count.get());
        cx.app
            .logs
            .with(|l| l.iter().take(n).cloned().collect::<Vec<_>>())
    });
    view! {
        <Panel title="Recent Activity" right=right>
            <div style="padding: 0px 20px; max-height: 280px; overflow-y: auto;" class="no-scrollbar">
                {move || live_rows.with(|rows| {
                    let scrubs = rows.iter().filter(|(_, s)| s.in_progress).map(|(p, s)| {
                        live_row("background: var(--accent-dim); border: 1px solid var(--accent-mid);", "RUN", scrub_row_text(p, s), p.clone())
                    }).collect_view();
                    let expands = rows.iter().filter(|(_, s)| s.expansion_in_progress).map(|(p, s)| {
                        live_row("background: rgba(99,102,241,0.15); border: 1px solid rgba(99,102,241,0.3);", "EXP", expansion_row_text(p, s), p.clone())
                    }).collect_view();
                    view! { {scrubs}{expands} }
                })}
                {move || shown_logs.get().into_iter().map(|log| view! { <LogRow log=log /> }).collect_view()}
            </div>
        </Panel>
    }
}

fn render_module_widget(mod_id: String, widget_key: String, cx: Ctx) -> impl IntoView {
    move || {
        let mods = cx.active_modules.get();
        let m = mods.iter().find(|m| m.id == mod_id);
        let w_def = m.and_then(|m| {
            m.widget_schema
                .as_ref()
                .and_then(|s| s.iter().find(|w| w.key == widget_key))
        });
        let title = w_def
            .map(|w| w.label.clone())
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| widget_key.clone());
        let sub = match m {
            Some(m) => format!("Modul: {}", m.name),
            None => format!("Modul: {mod_id}"),
        };
        let widget_type = w_def
            .map(|w| w.widget_type.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "line".into());
        // `wDef?.metrics || [widgetKey]` — an empty array is truthy in JS.
        let metrics = w_def
            .map(|w| w.metrics.clone())
            .unwrap_or_else(|| vec![widget_key.clone()]);
        let unit = w_def.and_then(|w| w.unit.clone());
        let color = w_def
            .and_then(|w| w.color.clone())
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| "var(--accent)".into());
        let title2 = title.clone();
        let (mod_id, widget_key) = (mod_id.clone(), widget_key.clone());
        view! {
            <Panel title=title sub=sub>
                <div style="padding: 16px 20px;">
                    {match unit {
                        Some(unit) => view! {
                            <ModuleWidgetRenderer
                                module_id=mod_id
                                widget_key=widget_key
                                widget_type=widget_type
                                metrics=metrics
                                title=title2
                                unit=unit
                                color=color
                            />
                        }.into_any(),
                        None => view! {
                            <ModuleWidgetRenderer
                                module_id=mod_id
                                widget_key=widget_key
                                widget_type=widget_type
                                metrics=metrics
                                title=title2
                                color=color
                            />
                        }.into_any(),
                    }}
                </div>
            </Panel>
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pool(name: &str, health: &str, used: f64, avail: f64) -> ZfsPool {
        ZfsPool {
            name: name.into(),
            health: health.into(),
            used_bytes: used,
            available_bytes: avail,
            raw: json!({"size": "1000", "alloc": "400"}),
            ..Default::default()
        }
    }

    #[test]
    fn capacity_note_only_for_corrected_pools() {
        let plain = pool("a", "ONLINE", 1.0, 1.0);
        assert_eq!(capacity_note(std::slice::from_ref(&plain)), "");
        let mut fixed = plain.clone();
        fixed.raw = json!({"used_bytes": 1024, "available_bytes": 2048, "usable_used_bytes": 1500});
        assert!(capacity_note(&[plain, fixed]).ends_with("1 KiB used, 2 KiB available."));
    }

    #[test]
    fn days_formatting() {
        assert_eq!(fmt_days(3.5), "~4 days");
        assert_eq!(fmt_days(2.5), "~3 days");
        assert_eq!(fmt_days(20.0), "~3 weeks");
        assert_eq!(fmt_days(100.0), "~3 months");
        assert_eq!(fmt_days(800.0), "~2.2 yrs");
        assert_eq!(fmt_time_until_full(0.0), "–");
        assert_eq!(fmt_time_until_full(f64::INFINITY), "–");
        assert_eq!(fmt_time_until_full(-3.0), "–");
        assert_eq!(fmt_time_until_full(10.0), "in ~10 days");
        assert_eq!(fmt_time_until_full(107.0), "in ~4 months");
        assert_eq!(fmt_time_until_full(1000.0), "in ~3 years");
        assert_eq!(fmt_usable_space(0.0), "—");
        assert_eq!(fmt_usable_space(1024.0), "1 KiB");
    }

    #[test]
    fn fill_prediction_earliest_growing_pool() {
        let res = json!({"predictions": [
            {"pool": "tank", "fill_date": "14.03.2027", "color": "secondary", "rate_gb_day": "52.3000", "free_gb": 5600},
            {"pool": "backup", "fill_date": "09.12.2026", "color": "danger", "rate_gb_day": "100.0000", "free_gb": 1000},
            {"pool": "old", "fill_date": "Stable", "color": "secondary", "rate_gb_day": "0.0000", "free_gb": 10},
        ]});
        let (p, map) = compute_fill_prediction(&res);
        assert_eq!(p.text, "Full on 09.12.2026");
        assert_eq!(p.color, "var(--danger)");
        assert_eq!(p.time_text, "in ~10 days");
        assert_eq!(map["backup"].days, 10.0);
        assert_eq!(map["old"].days, 0.0);
        assert_eq!(map["tank"].color, "var(--text-secondary)");
    }

    #[test]
    fn fill_prediction_shrinking_stable_empty() {
        let res = json!({"predictions": [
            {"pool": "a", "fill_date": "Shrinking – not filling", "color": "success", "rate_gb_day": "-1.0", "free_gb": 1},
            {"pool": "b", "fill_date": "Stable", "color": "secondary", "rate_gb_day": "0", "free_gb": 1},
        ]});
        let (p, _) = compute_fill_prediction(&res);
        assert_eq!(p.text, "Shrinking – not filling");
        assert_eq!(p.color, "var(--success)");
        let (p, _) = compute_fill_prediction(
            &json!({"predictions": [{"pool": "b", "fill_date": "Stable"}]}),
        );
        assert_eq!(p.text, "Stable");
        assert_eq!(p.color, "var(--text-muted)");
        let (p, m) = compute_fill_prediction(&json!({"predictions": []}));
        assert_eq!(p, FillPrediction::none());
        assert!(m.is_empty());
    }

    #[test]
    fn rewrite_progress_label() {
        assert_eq!(fmt_secs_dash(3725.9), "01:02:05");
        let (pct, label) = compute_rewrite_dash(&json!({
            "total_bytes": 2048.0, "processed_bytes": 1024.0, "elapsed_secs": 0, "speed_bps": 512.0
        }));
        assert_eq!(pct, 50.0);
        assert_eq!(
            label,
            "Rewriting: 1 KiB / 2 KiB at 512 B/s, 50.00% done, 00:00:02 to go"
        );
        // No speed and no elapsed time → assumed 100 MiB/s.
        let (_, label) = compute_rewrite_dash(&json!({"total_bytes": 0, "processed_bytes": 0}));
        assert!(label.contains("at 100 MiB/s"), "{label}");
    }

    #[test]
    fn hist_dedupe_and_totals() {
        let m = vec![
            json!({"collected_at": "a", "read_bw_mb": 1}),
            json!({"collected_at": "a", "read_bw_mb": 9}),
            json!({"collected_at": "b", "read_bw_mb": 2}),
        ];
        let d = dedupe_by_collected_at(&m);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0]["read_bw_mb"], 1);
        let pts = vec![
            HistPoint {
                timestamp: "x".into(),
                read: Some(1.0),
                write: Some(4.0),
            },
            HistPoint {
                timestamp: "y".into(),
                read: None,
                write: Some(2.0),
            },
        ];
        assert_eq!(io_totals(&pts, 300.0), (300.0, 1800.0, 4.0));
    }

    #[test]
    fn banner_texts() {
        assert_eq!(
            capacity_banner_text("tank", 96.0, Some(3.0)),
            "CRITICAL: Pool \"tank\" at 96% — ZFS may become read-only. · ~3 days at current rate"
        );
        assert_eq!(
            capacity_banner_text("tank", 91.0, None),
            "Pool \"tank\" at 91% — ZFS performance degrades above 80%"
        );
        assert_eq!(
            capacity_banner_text("b", 86.0, Some(400.0)),
            "Pool \"b\" is at 86% — consider freeing space"
        );
        assert_eq!(
            capacity_banner_text("b", 86.0, Some(0.0)),
            "Pool \"b\" is at 86% — consider freeing space · ~0 days at current rate"
        );
    }

    #[test]
    fn selection_and_stats() {
        let pools = vec![
            pool("tank", "ONLINE", 300.0, 700.0),
            pool("backup", "DEGRADED", 50.0, 50.0),
        ];
        assert_eq!(effective_pool_name(&pools, "backup"), "backup");
        assert_eq!(effective_pool_name(&pools, "nope"), "tank");
        assert_eq!(effective_pool_name(&pools, ""), "tank");
        assert_eq!(effective_pool_name(&[], "x"), "");
        let ds = vec![
            ZfsDataset {
                id: "backup".into(),
                ..Default::default()
            },
            ZfsDataset {
                id: "backup/a".into(),
                ..Default::default()
            },
            ZfsDataset {
                id: "backupx".into(),
                ..Default::default()
            },
            ZfsDataset {
                id: "tank/b".into(),
                ..Default::default()
            },
        ];
        let snaps = vec![
            json!({"name": "backup@s1"}),
            json!({"name": "backup/a@s2"}),
            json!({"name": "tank@s"}),
        ];
        let t = Totals {
            capacity: 1100.0,
            used_storage: 350.0,
            raw_capacity: 5.0,
            raw_used: 1.0,
        };
        let s = compute_sel_stats(&pools, &ds, &snaps, "backup", &t);
        assert_eq!(s.capacity, 100.0);
        assert_eq!(s.usage_pct, 50.0);
        assert_eq!(s.raw_pct, 40.0);
        assert_eq!(s.health_label, "DEGRADED");
        assert_eq!(s.health_color, "var(--danger)");
        assert_eq!(s.datasets, 2);
        assert_eq!(s.snapshots, 2);
        // Single pool → totals and aggregate health.
        let single = vec![pool("tank", "ONLINE", 300.0, 700.0)];
        let s = compute_sel_stats(&single, &ds, &snaps, "", &t);
        assert_eq!(s.capacity, 1100.0);
        assert_eq!(s.avail_bytes, 700.0);
        assert_eq!(s.pct_free, 70.0);
        assert_eq!(s.health_sub, "1/1 online");
        assert_eq!(s.datasets, 4);
        let s = compute_sel_stats(&[], &[], &[], "", &t);
        assert_eq!(s.health_label, "No pools");
        assert_eq!(s.health_sub, "Add a pool to get started");
    }

    #[test]
    fn cpu_and_misc() {
        assert_eq!(cpu_percent(Some(&json!({"cpu_load": [0.42]})), 7.5), 42.0);
        assert_eq!(cpu_percent(Some(&json!({})), 7.5), 7.5);
        assert_eq!(cpu_percent(None, 0.5), 50.0);
        assert_eq!(log_cfg("error").0, "ERR");
        assert_eq!(log_cfg("debug").0, "LOG");
        assert_eq!(widget_label("disk-io"), "Physical Disks");
        assert_eq!(widget_label("module:x:y"), "module:x:y");
        assert_eq!(
            parse_module_widget_id("module:immich:a:b"),
            Some(("immich".into(), "a:b".into()))
        );
        assert_eq!(parse_module_widget_id("stats-row"), None);
        let s = ScrubLive::from_status(
            &json!({"in_progress": true, "progress": 42.37, "time_remaining": "1h"}),
        );
        assert_eq!(
            scrub_row_text("tank", &s),
            "Scrubbing tank — 42.4% complete · 1h remaining"
        );
        let e = ScrubLive::from_status(
            &json!({"expansion": {"in_progress": true, "vdev": "raidz1-0", "progress": 5}}),
        );
        assert_eq!(
            expansion_row_text("tank", &e),
            "Expanding raidz1-0 in tank — 5.00%"
        );
    }

    #[test]
    fn adding_module_widgets() {
        let d = crate::layout::defaults("dashboard");
        let (id, next) = add_module_widget(&d, "immich", "photos");
        assert_eq!(id, "module:immich:photos");
        let next = next.unwrap();
        assert_eq!(next.len(), 7);
        assert_eq!(next[6].order, 6.0);
        let (_, again) = add_module_widget(&next, "immich", "photos");
        assert!(again.is_none());
    }
}
