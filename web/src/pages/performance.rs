//! System Performance page (port of `components/Performance.tsx`).
//!
//! Live I/O gauges, historical / live throughput chart, pool capacity history
//! with fill forecast, SMART health, per-disk I/O and module widgets, all in a
//! customizable widget layout (`useLayout('performance')`).

mod chart;
mod helpers;

use crate::api;
use crate::charts::{ChartRow, Curve, Fill, Series};
use crate::components::add_module_widget_modal::AddModuleWidgetModal;
use crate::components::common::WidgetShell;
use crate::components::module_widget_renderer::ModuleWidgetRenderer;
use crate::components::physical_disks_table::PhysicalDisksTable;
use crate::dom::{locale_date_string, locale_time_string, ls_get, ls_set, now_ms, parse_date_ms};
use crate::format::{fmt_num, format_bytes, format_speed, to_fixed};
use crate::icons::Icon;
use crate::js::{js_number, js_string, Jv};
use crate::layout::{use_layout, Layout, WidgetConfig};
use crate::module_cache::get_active_modules_cached;
use crate::state::{use_app, use_is_mobile, AppState};
use crate::types::{ActiveModule, ActiveModulesResponse, WidgetDefinition};
use chart::{PerfChart, XAxis};
use helpers::*;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

// Series colours (`C` in the old code).
const C_READ: &str = "#38bdf8";
const C_WRITE: &str = "#818cf8";
const C_ALLOC: &str = "#6366f1";
const C_FREE: &str = "#22c55e";

fn widget_label(id: &str) -> Option<&'static str> {
    Some(match id {
        "live-read-speed" => "Live Read Speed",
        "live-write-speed" => "Live Write Speed",
        "live-read-iops" => "Live Read IOPS",
        "live-write-iops" => "Live Write IOPS",
        "live-total-read" => "Live Total Read",
        "live-total-write" => "Live Total Write",
        "disk-io" => "Physical Disks",
        "io-chart" => "Historical I/O Chart",
        "storage-history" => "Storage Space History",
        "smart-health" => "SMART / Disk Health",
        _ => return None,
    })
}

/// Widgets `renderWidget` produces content for (others render nothing).
fn is_renderable(id: &str) -> bool {
    id == "live-gauges" || id.starts_with("module:") || widget_label(id).is_some()
}

// Module-level caches persisting data across mounts (tab switches).
thread_local! {
    static HISTORY_CACHE: RefCell<HashMap<String, Vec<Point>>> = RefCell::new(HashMap::new());
    static CAPACITY_CACHE: RefCell<HashMap<String, Vec<Point>>> = RefCell::new(HashMap::new());
    static SMART_CACHE: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
    static DISK_CACHE: RefCell<HashMap<String, Vec<Value>>> = RefCell::new(HashMap::new());
}

fn cache_get(
    cache: &'static std::thread::LocalKey<RefCell<HashMap<String, Vec<Point>>>>,
    key: &str,
) -> Vec<Point> {
    cache.with(|c| c.borrow().get(key).cloned().unwrap_or_default())
}

fn cache_put(
    cache: &'static std::thread::LocalKey<RefCell<HashMap<String, Vec<Point>>>>,
    key: String,
    v: Vec<Point>,
) {
    cache.with(|c| c.borrow_mut().insert(key, v));
}

// ── Time formatting (browser locale) ─────────────────────────────────────────

const HM: &[(&str, &str)] = &[("hour", "2-digit"), ("minute", "2-digit")];

fn fmt_hm(ms: f64) -> String {
    locale_time_string(ms, Some("de-DE"), HM)
}

/// `fmtTickLabel(v, interval)`
fn fmt_tick_label(v: f64, iv: Iv) -> String {
    if iv.ticks_show_time() {
        fmt_hm(v)
    } else {
        locale_date_string(
            v,
            Some("de-DE"),
            &[("day", "2-digit"), ("month", "2-digit")],
        )
    }
}

/// `fmtTs(iso, interval)`
fn fmt_ts(iso: &str, iv: Iv) -> String {
    if iso.is_empty() {
        return String::new();
    }
    let ms = parse_date_ms(iso);
    if ms.is_nan() {
        return iso.to_string();
    }
    match iv {
        Iv::H1 | Iv::H6 | Iv::D1 => fmt_hm(ms),
        Iv::D7 | Iv::M1 => locale_date_string(
            ms,
            Some("de-DE"),
            &[("day", "2-digit"), ("month", "2-digit")],
        ),
        Iv::Y1 => locale_date_string(
            ms,
            Some("de-DE"),
            &[("month", "short"), ("year", "2-digit")],
        ),
    }
}

/// `DD.MM.YYYY` of a local date (forecast).
fn fmt_dmy(ms: f64) -> String {
    let d = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms));
    if d.get_time().is_nan() {
        return "NaN.NaN.NaN".into();
    }
    format!(
        "{:02}.{:02}.{}",
        d.get_date(),
        d.get_month() + 1,
        d.get_full_year()
    )
}

// ── Small presentational components ──────────────────────────────────────────

#[component]
fn Skeleton(#[prop(into)] height: Signal<f64>) -> impl IntoView {
    view! {
        <div class="skeleton" style=move || format!("height: {}px; border-radius: var(--radius-lg);", fmt_num(height.get()))></div>
    }
}

#[component]
fn Panel(
    #[prop(into)] title: Signal<String>,
    #[prop(into, optional)] sub: MaybeProp<String>,
    #[prop(optional)] right: Option<AnyView>,
    children: Children,
) -> impl IntoView {
    view! {
        <div style="background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); overflow: hidden;">
            <div style="display: flex; align-items: center; justify-content: space-between; padding: 14px 20px; border-bottom: 1px solid var(--border);">
                <div>
                    <div style="font-family: var(--font-ui); font-size: 13px; font-weight: 600; color: var(--text-primary);">{move || title.get()}</div>
                    {move || sub.get().filter(|s| !s.is_empty()).map(|s| view! {
                        <div style="font-family: var(--font-ui); font-size: 11px; color: var(--text-muted); margin-top: 2px;">{s}</div>
                    })}
                </div>
                {right}
            </div>
            <div style="padding: 16px 20px;">{children()}</div>
        </div>
    }
}

#[component]
fn Toggle(
    color: &'static str,
    label: &'static str,
    #[prop(into)] active: Signal<bool>,
    #[prop(into)] on_click: Callback<()>,
) -> impl IntoView {
    view! {
        <button
            on:click=move |_| on_click.run(())
            style=move || {
                let a = active.get();
                format!(
                    "display: flex; align-items: center; gap: 5px; height: 24px; padding: 0 8px; border-radius: var(--radius-sm); border: 1px solid {}; background: {}; color: {}; font-size: 10px; font-family: var(--font-mono); font-weight: 600; letter-spacing: 0.05em; text-transform: uppercase; cursor: pointer; transition: all 0.12s;",
                    if a { format!("{color}44") } else { "var(--border)".into() },
                    if a { format!("{color}15") } else { "transparent".into() },
                    if a { color } else { "var(--text-muted)" },
                )
            }
        >
            <span style=move || format!(
                "width: 5px; height: 5px; border-radius: 50%; background: {}; flex-shrink: 0; display: inline-block;",
                if active.get() { color } else { "currentColor" }
            )></span>
            {label}
        </button>
    }
}

#[component]
fn GaugeCard(
    label: &'static str,
    #[prop(into)] value: Signal<String>,
    #[prop(into)] unit: Signal<String>,
    color: &'static str,
    #[prop(into, optional)] sub: MaybeProp<String>,
) -> impl IntoView {
    view! {
        <div style="background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); padding: 14px 12px; display: flex; flex-direction: column; align-items: center; text-align: center;">
            <div style="display: flex; align-items: center; justify-content: center; gap: 5px; margin-bottom: 8px;">
                <span style=format!("width: 6px; height: 6px; border-radius: 50%; background: {color}; flex-shrink: 0; display: inline-block;")></span>
                <span style="font-family: var(--font-ui); font-size: 10px; font-weight: 500; text-transform: uppercase; letter-spacing: 0.06em; color: var(--text-muted);">
                    {label}
                </span>
            </div>
            <div style="flex: 1; display: flex; flex-direction: column; justify-content: center; align-items: center;">
                <div style="font-family: var(--font-mono); font-size: clamp(20px, 4vw, 30px); font-weight: 700; color: var(--text-primary); line-height: 1; letter-spacing: -0.03em;">
                    {move || value.get()}
                </div>
                <div style="display: flex; align-items: baseline; justify-content: center; gap: 5px; margin-top: 3px;">
                    <span style=format!("font-family: var(--font-mono); font-size: 10px; color: {color};")>{move || unit.get()}</span>
                    {move || sub.get().filter(|s| !s.is_empty()).map(|s| view! {
                        <span style="font-family: var(--font-ui); font-size: 9px; color: var(--text-muted);">{s}</span>
                    })}
                </div>
            </div>
        </div>
    }
}

#[component]
fn SectionHeader(#[prop(into)] label: Signal<String>, badge: &'static str) -> impl IntoView {
    view! {
        <div style="display: flex; align-items: center; gap: 8px; margin-bottom: 12px;">
            <span style="font-family: var(--font-ui); font-size: 11px; font-weight: 500; letter-spacing: 0.08em; text-transform: uppercase; color: var(--text-muted);">
                {move || label.get()}
            </span>
            <span style="font-family: var(--font-mono); font-size: 9px; font-weight: 700; color: var(--success); background: rgba(34,197,94,0.1); border: 1px solid rgba(34,197,94,0.25); border-radius: 4px; padding: 1px 5px; letter-spacing: 0.05em;">{badge}</span>
        </div>
    }
}

/// Compact pool selector shown in the page header.
#[component]
fn PoolSelector(#[prop(into)] selected: Signal<String>) -> impl IntoView {
    let app = use_app();
    move || {
        let pools = app.pools.get();
        if pools.len() <= 1 {
            return ().into_any();
        }
        if pools.len() > 4 {
            return view! {
                <select
                    prop:value=move || selected.get()
                    on:change=move |ev| app.select_pool(&event_target_value(&ev))
                    style="background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); padding: 0 28px 0 10px; font-size: 12px; font-family: var(--font-mono); font-weight: 600; color: var(--accent); cursor: pointer; outline: none; height: 32px;"
                >
                    {pools.iter().map(|p| view! {
                        <option value=p.name.clone()>{format!("{} [{}]", p.name, p.health)}</option>
                    }).collect_view()}
                </select>
            }
            .into_any();
        }
        view! {
            <div style="display: flex; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); overflow: hidden;">
                {pools.into_iter().map(|p| {
                    let name = p.name.clone();
                    let n2 = name.clone();
                    let online = p.health == "ONLINE";
                    view! {
                        <button
                            on:click=move |_| app.select_pool(&n2)
                            style=move || {
                                let active = selected.get() == name;
                                format!(
                                    "height: 32px; padding: 0 14px; font-size: 11px; font-family: var(--font-mono); font-weight: 600; letter-spacing: 0.04em; background: {}; color: {}; cursor: pointer; transition: all 0.12s; border: none; border-bottom: 2px solid {}; display: flex; align-items: center; gap: 6px; border-right: 1px solid var(--border);",
                                    if active { "var(--accent-dim)" } else { "transparent" },
                                    if active { "var(--accent)" } else { "var(--text-muted)" },
                                    if active { "var(--accent)" } else { "transparent" },
                                )
                            }
                        >
                            <span style=format!(
                                "width: 5px; height: 5px; border-radius: 50%; background: {}; display: inline-block; flex-shrink: 0;",
                                if online { "var(--success)" } else { "var(--danger)" }
                            )></span>
                            {p.name.clone()}
                        </button>
                    }
                }).collect_view()}
            </div>
        }
        .into_any()
    }
}

// ── Page state ───────────────────────────────────────────────────────────────

/// All reactive state of the page (Copy, shared by the widget renderers).
#[derive(Clone, Copy)]
struct Ctx {
    app: AppState,
    is_mobile: Signal<bool>,
    interval: RwSignal<Iv>,
    live_mode: RwSignal<bool>,
    multi_pool: Memo<bool>,
    effective_pool: Memo<String>,
    capacity_data: RwSignal<Vec<Point>>,
    loading_capacity: RwSignal<bool>,
    loading_history: RwSignal<bool>,
    hidden: RwSignal<HashSet<String>>,
    smart_data: RwSignal<Vec<Value>>,
    disk_metrics: RwSignal<HashMap<String, Vec<Value>>>,
    disk_pools: RwSignal<Vec<String>>,
    active_modules: RwSignal<Vec<ActiveModule>>,
    /// `Date.now() + serverTimeOffsetMs`, refreshed every second.
    server_now: Memo<f64>,
    smoothed_live: Memo<Vec<Point>>,
    io_display: Memo<Vec<Point>>,
    windowed: Memo<Vec<Point>>,
}

impl Ctx {
    fn vis(&self, key: &'static str) -> Signal<bool> {
        let hidden = self.hidden;
        Signal::derive(move || !hidden.with(|h| h.contains(key)))
    }

    fn toggle(&self, key: &'static str) -> Callback<()> {
        let hidden = self.hidden;
        Callback::new(move |_| {
            hidden.update(|h| {
                if !h.remove(key) {
                    h.insert(key.to_string());
                }
            })
        })
    }

    /// `" · pool"` suffix when several pools exist.
    fn pool_suffix(&self) -> String {
        let ep = self.effective_pool.get();
        if self.multi_pool.get() && !ep.is_empty() {
            format!(" · {ep}")
        } else {
            String::new()
        }
    }

    /// Per-disk rows of the selected pool (multi-pool only).
    fn sel_disk_rows(&self) -> Vec<Value> {
        if !self.multi_pool.get() {
            return vec![];
        }
        let ep = self.effective_pool.get();
        if ep.is_empty() {
            return vec![];
        }
        self.disk_metrics
            .with(|m| m.get(&ep).cloned().unwrap_or_default())
    }

    fn disk_sum(&self, key: &str) -> Option<f64> {
        let rows = self.sel_disk_rows();
        (!rows.is_empty()).then(|| rows.iter().map(|d| d.n(key)).sum())
    }

    fn live_metric(&self, key: &str) -> Option<f64> {
        self.app
            .live_metrics
            .with(|m| m.as_ref().and_then(|m| m.on(key)))
    }

    fn io_read_bw(&self) -> f64 {
        if let Some(v) = self.disk_sum("read_bw_mb") {
            return v;
        }
        let last = self.smoothed_live.with(|d| d.last().map(|p| p.read));
        match (self.live_mode.get(), last) {
            (true, Some(v)) => v,
            _ => self
                .live_metric("read_bw_mb")
                .or_else(|| self.app.stats.with(|s| s.last().map(|p| p.read)))
                .unwrap_or(0.0),
        }
    }

    fn io_write_bw(&self) -> f64 {
        if let Some(v) = self.disk_sum("write_bw_mb") {
            return v;
        }
        let last = self.smoothed_live.with(|d| d.last().map(|p| p.write));
        match (self.live_mode.get(), last) {
            (true, Some(v)) => v,
            _ => self
                .live_metric("write_bw_mb")
                .or_else(|| self.app.stats.with(|s| s.last().map(|p| p.write)))
                .unwrap_or(0.0),
        }
    }

    fn io_read_iops(&self) -> f64 {
        self.disk_sum("read_iops").unwrap_or_else(|| {
            self.live_metric("read_iops")
                .or_else(|| self.app.stats.with(|s| s.last().map(|p| p.read_iops)))
                .unwrap_or(0.0)
        })
    }

    fn io_write_iops(&self) -> f64 {
        self.disk_sum("write_iops").unwrap_or_else(|| {
            self.live_metric("write_iops")
                .or_else(|| self.app.stats.with(|s| s.last().map(|p| p.write_iops)))
                .unwrap_or(0.0)
        })
    }

    fn peak(&self, f: fn(&crate::types::StatPoint) -> f64) -> f64 {
        self.app
            .stats
            .with(|s| s.iter().fold(0.0, |m, d| f64::max(m, f(d))))
    }

    fn total_read_gb(&self) -> f64 {
        self.disk_sum("total_read_gb")
            .unwrap_or_else(|| self.live_metric("total_read_mb").unwrap_or(0.0) / 1024.0)
    }

    fn total_write_gb(&self) -> f64 {
        self.disk_sum("total_write_gb")
            .unwrap_or_else(|| self.live_metric("total_write_mb").unwrap_or(0.0) / 1024.0)
    }

    fn chart_height(&self) -> Signal<f64> {
        let m = self.is_mobile;
        Signal::derive(move || if m.get() { 170.0 } else { 240.0 })
    }
}

// ── Gauges ───────────────────────────────────────────────────────────────────

fn read_speed_gauge(c: Ctx) -> impl IntoView {
    let s = Memo::new(move |_| split_unit(&format_speed(c.io_read_bw() * 1_048_576.0)));
    view! {
        <GaugeCard label="↑ Read Speed" value=Signal::derive(move || s.get().0) unit=Signal::derive(move || s.get().1)
            color=C_READ sub=Signal::derive(move || Some(format!("Peak {}", fmt_bw(c.peak(|p| p.read))))) />
    }
}

fn write_speed_gauge(c: Ctx) -> impl IntoView {
    let s = Memo::new(move |_| split_unit(&format_speed(c.io_write_bw() * 1_048_576.0)));
    view! {
        <GaugeCard label="↓ Write Speed" value=Signal::derive(move || s.get().0) unit=Signal::derive(move || s.get().1)
            color=C_WRITE sub=Signal::derive(move || Some(format!("Peak {}", fmt_bw(c.peak(|p| p.write))))) />
    }
}

fn read_iops_gauge(c: Ctx) -> impl IntoView {
    view! { <GaugeCard label="↑ Read IOPS" value=Signal::derive(move || to_fixed(c.io_read_iops(), 0)) unit="ops/s".to_string() color=C_READ /> }
}

fn write_iops_gauge(c: Ctx) -> impl IntoView {
    view! { <GaugeCard label="↓ Write IOPS" value=Signal::derive(move || to_fixed(c.io_write_iops(), 0)) unit="ops/s".to_string() color=C_WRITE /> }
}

fn total_read_gauge(c: Ctx) -> impl IntoView {
    let s = Memo::new(move |_| split_unit(&format_bytes(c.total_read_gb() * 1_073_741_824.0)));
    view! {
        <GaugeCard label="Total Read" value=Signal::derive(move || s.get().0) unit=Signal::derive(move || s.get().1)
            color=C_READ sub="all time".to_string() />
    }
}

fn total_write_gauge(c: Ctx) -> impl IntoView {
    let s = Memo::new(move |_| split_unit(&format_bytes(c.total_write_gb() * 1_073_741_824.0)));
    view! {
        <GaugeCard label="Total Write" value=Signal::derive(move || s.get().0) unit=Signal::derive(move || s.get().1)
            color=C_WRITE sub="all time".to_string() />
    }
}

// ── I/O chart ────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum IoState {
    Loading,
    Empty,
    Chart,
}

fn io_chart_widget(c: Ctx) -> impl IntoView {
    let select_interval = move |iv: Iv| {
        ls_set("perf_interval", iv.key());
        c.interval.set(iv);
    };
    let state = Memo::new(move |_| {
        if c.loading_history.get() {
            IoState::Loading
        } else if c.io_display.with(|d| d.is_empty()) {
            IoState::Empty
        } else {
            IoState::Chart
        }
    });
    // Data shown in the chart (history is extended to "now").
    let chart_data = Memo::new(move |_| {
        if c.live_mode.get() || c.windowed.with(|w| w.is_empty()) {
            c.io_display.get()
        } else {
            c.windowed.with(|w| extend_to_now(w, c.server_now.get()))
        }
    });
    let rows = Signal::derive(move || {
        chart_data.with(|d| {
            d.iter()
                .map(|p| ChartRow {
                    x: p.ts_ms,
                    label: String::new(),
                    tooltip_label: p.hhmmss.clone().unwrap_or_else(|| p.timestamp.clone()),
                    values: vec![Some(p.read), Some(p.write)],
                })
                .collect::<Vec<_>>()
        })
    });
    let vis_r = c.vis("read");
    let vis_w = c.vis("write");
    let series = Signal::derive(move || {
        vec![
            Series::area(C_READ).named("").visible(vis_r.get()),
            Series::area(C_WRITE).named("").visible(vis_w.get()),
        ]
    });
    let x_axis = Signal::derive(move || {
        if c.live_mode.get() {
            // type number, domain ['dataMin', 'dataMax'], tickCount 10
            let (lo, hi) = chart_data.with(|d| {
                d.iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                        (lo.min(p.ts_ms), hi.max(p.ts_ms))
                    })
            });
            let (lo, hi) = if lo.is_finite() { (lo, hi) } else { (0.0, 1.0) };
            XAxis {
                domain: (lo, hi),
                ticks: fixed_domain_ticks(lo, hi, 10)
                    .into_iter()
                    .map(|t| (t, fmt_hm(t)))
                    .collect(),
                min_gap: 5.0,
            }
        } else {
            let iv = c.interval.get();
            let now = c.server_now.get();
            XAxis {
                domain: (now - iv.ms(), now),
                ticks: get_x_ticks(iv, now)
                    .into_iter()
                    .map(|t| (t, fmt_tick_label(t, iv)))
                    .collect(),
                min_gap: 30.0,
            }
        }
    });

    // Windowed averages / totals below the chart.
    let summary = move || {
        let live = c.live_mode.get();
        let (data_avg, sec) = if live {
            (c.smoothed_live.get(), 5.0)
        } else {
            (c.windowed.get(), c.interval.get().secs_per_point())
        };
        [
            ("Avg Read", fmt_bw(average(&data_avg, |p| p.read))),
            ("Avg Write", fmt_bw(average(&data_avg, |p| p.write))),
            ("Total Read", fmt_gb(total_gb(&data_avg, |p| p.read, sec))),
            ("Total Write", fmt_gb(total_gb(&data_avg, |p| p.write, sec))),
        ]
        .into_iter()
        .map(|(l, v)| {
            view! {
                <div>
                    <div style="font-size: 9px; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.08em; margin-bottom: 2px;">{l}</div>
                    <div style="font-family: var(--font-mono); font-size: 12px; font-weight: 600; color: var(--text-primary);">{v}</div>
                </div>
            }
        })
        .collect_view()
    };

    let body = move || {
        match state.get() {
        IoState::Loading => view! { <Skeleton height=220.0 /> }.into_any(),
        IoState::Empty => view! {
            <div style="background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); padding: 48px 32px; text-align: center;">
                <Icon name="Activity" size=24.0 style="color: var(--text-muted); margin: 0 auto 12px;" />
                <p style="font-size: 13px; color: var(--text-muted); font-family: var(--font-ui);">
                    {move || if c.live_mode.get() {
                        "Waiting for live data…".to_string()
                    } else {
                        format!("No data for {} window", c.interval.get().key())
                    }}
                </p>
            </div>
        }
        .into_any(),
        IoState::Chart => {
            let right = view! {
                <div style="display: flex; gap: 6px;">
                    <Toggle color=C_READ label="↑ Read" active=vis_r on_click=c.toggle("read") />
                    <Toggle color=C_WRITE label="↓ Write" active=vis_w on_click=c.toggle("write") />
                </div>
            }
            .into_any();
            let sub = Signal::derive(move || {
                Some(if c.live_mode.get() {
                    "Real-time · live session".to_string()
                } else {
                    format!(
                        "{} samples · {}",
                        c.windowed.with(|w| w.len()),
                        c.interval.get().window_label()
                    )
                })
            });
            let h = c.chart_height();
            view! {
                <Panel title="Read / Write Throughput".to_string() sub=sub right=right>
                    <div style=move || format!("height: {}px; overflow: visible;", fmt_num(h.get()))>
                        <PerfChart rows=rows series=series height=h x_axis=x_axis
                            y_fmt=Callback::new(move |v: f64| {
                                let max = c.io_display.with(|d| d.iter().fold(0.01, |m, p| f64::max(m, f64::max(p.read, p.write))));
                                get_bw_scale(max).fmt(v)
                            }) tooltip_fmt=Callback::new(fmt_bw) />
                    </div>
                    <div style="display: grid; grid-template-columns: repeat(4, 1fr); gap: 12px; margin-top: 12px; padding: 12px 0; border-top: 1px solid var(--border-subtle);">
                        {summary}
                    </div>
                </Panel>
            }
            .into_any()
        }
    }
    };

    view! {
        <div>
            <div style="display: flex; gap: 8px; margin-bottom: 12px; align-items: center; flex-wrap: wrap;">
                <div style=move || format!(
                    "display: flex; background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius); overflow: hidden; opacity: {}; pointer-events: {};",
                    if c.live_mode.get() { "0.4" } else { "1" },
                    if c.live_mode.get() { "none" } else { "auto" },
                )>
                    {Iv::ALL.into_iter().map(|iv| view! {
                        <button
                            on:click=move |_| select_interval(iv)
                            style=move || {
                                let a = c.interval.get() == iv;
                                format!(
                                    "height: 32px; padding: 0 16px; font-size: 11px; font-family: var(--font-mono); font-weight: 600; letter-spacing: 0.06em; text-transform: uppercase; border-right: 1px solid var(--border); cursor: pointer; transition: all 0.12s; border: none; background: {}; color: {}; border-bottom: 2px solid {};",
                                    if a { "var(--accent-dim)" } else { "transparent" },
                                    if a { "var(--accent)" } else { "var(--text-muted)" },
                                    if a { "var(--accent)" } else { "transparent" },
                                )
                            }
                        >
                            {iv.label()}
                        </button>
                    }).collect_view()}
                </div>

                <button
                    on:click=move |_| {
                        let next = !c.live_mode.get_untracked();
                        ls_set("perf_live", if next { "true" } else { "false" });
                        c.live_mode.set(next);
                    }
                    style=move || {
                        let l = c.live_mode.get();
                        format!(
                            "height: 32px; padding: 0 14px; display: flex; align-items: center; gap: 6px; border-radius: var(--radius); border: 1px solid {}; background: {}; color: {}; font-size: 11px; font-family: var(--font-mono); font-weight: 700; cursor: pointer; transition: all 0.15s; letter-spacing: 0.05em;",
                            if l { "rgba(34,197,94,0.35)" } else { "var(--border)" },
                            if l { "rgba(34,197,94,0.08)" } else { "transparent" },
                            if l { "var(--success)" } else { "var(--text-muted)" },
                        )
                    }
                >
                    <span
                        class=move || if c.live_mode.get() { "live-dot" } else { "" }
                        style=move || format!(
                            "width: 6px; height: 6px; border-radius: 50%; display: inline-block; flex-shrink: 0; background: {};",
                            if c.live_mode.get() { "var(--success)" } else { "var(--text-muted)" }
                        )
                    ></span>
                    {move || if c.live_mode.get() { "LIVE" } else { "Live" }}
                </button>

                {move || (!c.live_mode.get()).then(|| view! {
                    <span style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono);">
                        {move || format!(
                            "{} pts · {}s/sample{}",
                            c.windowed.with(|w| w.len()),
                            fmt_num(c.interval.get().secs_per_point()),
                            c.pool_suffix()
                        )}
                    </span>
                })}
            </div>
            {body}
        </div>
    }
}

// ── Storage history ──────────────────────────────────────────────────────────

fn storage_history_widget(c: Ctx) -> impl IntoView {
    // Capacity history with the current totals (per pool when multiPool).
    let corrected = Memo::new(move |_| {
        let cap = c.capacity_data.get();
        let ep = c.effective_pool.get();
        let (used, avail) = c.app.pools.with(|pools| {
            let sel = c
                .multi_pool
                .get()
                .then(|| pools.iter().find(|p| p.name == ep))
                .flatten();
            match sel {
                Some(p) => (p.used_bytes, p.available_bytes),
                None => pools.iter().fold((0.0, 0.0), |(u, a), p| {
                    (u + p.used_bytes, a + p.available_bytes)
                }),
            }
        });
        let used_gb = used / 1_073_741_824.0;
        let avail_gb = avail / 1_073_741_824.0;
        if (used_gb <= 0.0 && avail_gb <= 0.0) || cap.is_empty() {
            return cap;
        }
        cap.into_iter()
            .map(|d| Point {
                alloc: used_gb,
                free: avail_gb,
                ..d
            })
            .collect::<Vec<_>>()
    });
    let display = Memo::new(move |_| corrected.with(|d| extend_to_now(d, c.server_now.get())));
    let rows = Signal::derive(move || {
        display.with(|d| {
            d.iter()
                .map(|p| ChartRow {
                    x: p.ts_ms,
                    label: String::new(),
                    // No labelFormatter: recharts shows the raw numeric X value.
                    tooltip_label: fmt_num(p.ts_ms),
                    values: vec![Some(p.alloc), Some(p.free)],
                })
                .collect::<Vec<_>>()
        })
    });
    let vis_a = c.vis("alloc");
    let vis_f = c.vis("free");
    let series = Signal::derive(move || {
        vec![
            Series::area(C_ALLOC)
                .named("")
                .curve(Curve::StepAfter)
                .fill(Fill::Solid(format!("{C_ALLOC}10")))
                .visible(vis_a.get()),
            Series::area(C_FREE)
                .named("")
                .curve(Curve::StepAfter)
                .fill(Fill::Solid(format!("{C_FREE}10")))
                .visible(vis_f.get()),
        ]
    });
    let x_axis = Signal::derive(move || {
        let iv = c.interval.get();
        let now = c.server_now.get();
        XAxis {
            domain: (now - iv.ms(), now),
            ticks: get_x_ticks(iv, now)
                .into_iter()
                .map(|t| (t, fmt_tick_label(t, iv)))
                .collect(),
            min_gap: 30.0,
        }
    });
    let y_fmt = Callback::new(move |v: f64| {
        let max = display.with(|d| {
            d.iter()
                .fold(0.01, |m, p| f64::max(m, f64::max(p.alloc, p.free)))
        });
        get_gb_scale(max).fmt(v)
    });

    let forecast = move || {
        let last_free = corrected.with(|d| d.last().map(|p| p.free).unwrap_or(0.0));
        let last_free = if last_free.is_nan() { 0.0 } else { last_free };
        // The history holds ZFS values; free space above is the corrected one.
        let ep = c.effective_pool.get();
        let factor = c.app.pools.with(|pools| {
            pools
                .iter()
                .find(|p| p.name == ep)
                .or(pools.first())
                .map_or(1.0, |p| p.capacity_factor())
        });
        let rate = c.capacity_data.with(|d| avg_write_gb_per_day(d)) * factor;
        if rate > 0.000001 && last_free > 0.0 {
            let days = last_free / rate;
            let date = fmt_dmy(c.server_now.get_untracked() + days * 86_400_000.0);
            let time = fmt_time_remaining(last_free, rate);
            let color = forecast_color(days);
            view! {
                <span style=format!("font-size: 12px; font-family: var(--font-mono); color: {color}; font-weight: 600;")>
                    {format!("Full on {date} ({time})")}
                </span>
                <span style="font-size: 11px; font-family: var(--font-mono); color: var(--text-muted);">
                    {format!("· Write rate: {}", fmt_rate_gb_day(rate))}
                </span>
            }
            .into_any()
        } else {
            view! { <span style="font-size: 12px; font-family: var(--font-mono); color: var(--text-muted);">"No growth detected"</span> }.into_any()
        }
    };

    let h = c.chart_height();
    let right = view! {
        <div style="display: flex; gap: 6px; align-items: center;">
            <Toggle color=C_ALLOC label="Used" active=vis_a on_click=c.toggle("alloc") />
            <Toggle color=C_FREE label="Free" active=vis_f on_click=c.toggle("free") />
        </div>
    }
    .into_any();
    let sub = Signal::derive(move || {
        Some(format!(
            "Allocation trends · {}{}",
            c.interval.get().window_label(),
            c.pool_suffix()
        ))
    });
    view! {
        <Panel title="Pool Capacity".to_string() sub=sub right=right>
            <div style=move || format!("height: {}px;", fmt_num(h.get()))>
                {move || if c.loading_capacity.get() {
                    view! { <Skeleton height=h /> }.into_any()
                } else {
                    view! {
                        <PerfChart rows=rows series=series height=h x_axis=x_axis
                            y_fmt=y_fmt tooltip_fmt=Callback::new(fmt_gb) />
                    }.into_any()
                }}
            </div>
            <div style="margin-top: 10px; padding-top: 10px; border-top: 1px solid var(--border-subtle); display: flex; align-items: center; flex-wrap: wrap; gap: 6px;">
                <span style="font-size: 10px; color: var(--text-muted); font-family: var(--font-ui); text-transform: uppercase; letter-spacing: 0.05em;">"Forecast:"</span>
                {forecast}
            </div>
        </Panel>
    }
}

// ── SMART ────────────────────────────────────────────────────────────────────

fn smart_card(d: Value) -> impl IntoView {
    let smart = d.g("smart");
    let passed = smart.path("smart_status.passed").as_bool();
    let zfs_state = smart.g("zfs_disk_state").as_str().map(str::to_string);
    let zfs_role = smart.g("zfs_disk_role").as_str().map(str::to_string);
    let temp = smart.g("temperature").get("current").cloned();
    let hours = smart.g("power_on_time").get("hours").cloned();
    let (healthy, failed) = smart_health(passed, zfs_state.as_deref());
    let standby = smart.s("power_mode") == "standby";
    let status_label = if healthy {
        "PASSED"
    } else if failed {
        "FAIL"
    } else if standby {
        "STANDBY"
    } else {
        "N/A"
    };
    let status_color = if healthy {
        "var(--success)"
    } else if failed {
        "var(--danger)"
    } else {
        "var(--text-muted)"
    };
    let icon_bg = if healthy {
        "var(--success-dim)"
    } else if failed {
        "var(--danger-dim)"
    } else {
        "var(--bg-surface)"
    };
    let role = zfs_role.filter(|r| !r.is_empty()).map(|r| {
        let (label, color, bg) = role_badge(&r);
        view! {
            <span style=format!("font-size: 9px; font-weight: 700; letter-spacing: 0.06em; font-family: var(--font-mono); flex-shrink: 0; color: {color}; background: {bg}; border: 1px solid {color}44; border-radius: 3px; padding: 1px 5px;")>{label}</span>
        }
    });
    let temp_v = temp.map(|t| {
        let hot = js_number(&t) > 50.0;
        view! {
            <span>"Temp: "<span style=format!("color: {};", if hot { "var(--danger)" } else { "var(--text-secondary)" })>{format!("{}°C", js_string(&t))}</span></span>
        }
    });
    let hours_v = hours.map(|h| {
        view! {
            <span>"Power-on: "<span style="color: var(--text-secondary);">{format!("{}d", to_fixed(js_number(&h) / 24.0, 0))}</span></span>
        }
    });
    view! {
        <div style="background: var(--bg-elevated); border-radius: var(--radius); border: 1px solid var(--border); padding: 12px 16px; display: flex; align-items: center; gap: 14px;">
            <div style=format!("width: 32px; height: 32px; border-radius: 50%; background: {icon_bg}; display: flex; align-items: center; justify-content: center; flex-shrink: 0;")>
                <Icon name="HardDrive" size=16.0 style=format!("color: {status_color};") />
            </div>
            <div style="flex: 1; min-width: 0px;">
                <div style="display: flex; justify-content: space-between; align-items: center; margin-bottom: 4px; gap: 6px;">
                    <div style="display: flex; align-items: center; gap: 6px; min-width: 0px;">
                        <span style="font-family: var(--font-mono); font-size: 12px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;">{d.path("disk.name").as_str().unwrap_or("").to_string()}</span>
                        {role}
                    </div>
                    <span style=format!("font-size: 10px; font-weight: 700; color: {status_color}; flex-shrink: 0;")>{status_label}</span>
                </div>
                <div style="display: flex; gap: 12px; font-size: 10px; color: var(--text-muted);">
                    {temp_v}
                    {hours_v}
                        {standby.then(|| view! { <span style="color: var(--accent);">"Standby (spun down)"</span> })}
                </div>
            </div>
        </div>
    }
}

fn smart_widget(c: Ctx) -> impl IntoView {
    let filtered = Memo::new(move |_| {
        let mp = c.multi_pool.get();
        let ep = c.effective_pool.get();
        let disk_pools = c.disk_pools.get();
        let names: HashSet<String> = c.disk_metrics.with(|dm| {
            let rows: Vec<&Value> = if mp && !ep.is_empty() {
                dm.get(&ep).map(|v| v.iter().collect()).unwrap_or_default()
            } else {
                disk_pools
                    .iter()
                    .flat_map(|p| dm.get(p).into_iter().flatten())
                    .collect()
            };
            rows.iter().map(|d| js_string(d.g("name"))).collect()
        });
        let target = (mp && !ep.is_empty()).then_some(ep);
        c.smart_data
            .with(|s| filter_smart(s, &names, target.as_deref(), &disk_pools))
    });
    let sub = Signal::derive(move || {
        let n = filtered.with(|f| f.len());
        Some(format!(
            "Physical health summary{} · {} disk{}",
            c.pool_suffix(),
            n,
            if n != 1 { "s" } else { "" }
        ))
    });
    view! {
        <Panel title="Disk SMART Status".to_string() sub=sub>
            <div style=move || {
                if filtered.with(|f| f.len()) > 8 {
                    "max-height: 520px; overflow-y: auto; padding-right: 4px;"
                } else {
                    "padding-right: 0px;"
                }
            }>
                <div style="display: grid; grid-template-columns: repeat(auto-fill, minmax(300px, 1fr)); gap: 12px;">
                    {move || {
                        if c.smart_data.with(|s| s.is_empty()) {
                            (1..=3).map(|_| view! { <div><Skeleton height=80.0 /></div> }).collect_view().into_any()
                        } else if filtered.with(|f| f.is_empty()) {
                            view! {
                                <div style="grid-column: 1/-1; text-align: center; padding: 24px 0; color: var(--text-muted); font-size: 12px; font-family: var(--font-ui);">
                                    "No SMART data for disks in this pool"
                                </div>
                            }.into_any()
                        } else {
                            filtered.get().into_iter().map(smart_card).collect_view().into_any()
                        }
                    }}
                </div>
            </div>
        </Panel>
    }
}

// ── Widget dispatch ──────────────────────────────────────────────────────────

fn module_widget(c: Ctx, id: &str) -> AnyView {
    let parts: Vec<&str> = id.split(':').collect();
    let mod_id = parts.get(1).copied().unwrap_or("").to_string();
    let widget_key = parts.get(2..).map(|p| p.join(":")).unwrap_or_default();
    (move || {
        let (mod_id, widget_key) = (mod_id.clone(), widget_key.clone());
        let modules = c.active_modules.get();
        let m = modules.iter().find(|m| m.id == mod_id).cloned();
        let w: Option<WidgetDefinition> = m.as_ref().and_then(|m| {
            m.widget_schema
                .as_ref()
                .and_then(|ws| ws.iter().find(|w| w.key == widget_key).cloned())
        });
        let title = w
            .as_ref()
            .map(|w| w.label.clone())
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| widget_key.clone());
        let sub = match &m {
            Some(m) => format!("Modul: {}", m.name),
            None => format!("Modul: {mod_id}"),
        };
        let wtype = w
            .as_ref()
            .map(|w| w.widget_type.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "line".into());
        let metrics = w
            .as_ref()
            .map(|w| w.metrics.clone())
            .unwrap_or_else(|| vec![widget_key.clone()]);
        let unit = w.as_ref().and_then(|w| w.unit.clone());
        let color = w
            .as_ref()
            .and_then(|w| w.color.clone())
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| "var(--accent)".into());
        view! {
            <Panel title=title.clone() sub=sub>
                <div style="padding: 16px 20px;">
                    {match unit {
                        Some(unit) => view! {
                            <ModuleWidgetRenderer
                                module_id=mod_id.clone()
                                widget_key=widget_key.clone()
                                widget_type=wtype
                                metrics=metrics
                                title=title
                                unit=unit
                                color=color
                            />
                        }
                        .into_any(),
                        None => view! {
                            <ModuleWidgetRenderer
                                module_id=mod_id.clone()
                                widget_key=widget_key.clone()
                                widget_type=wtype
                                metrics=metrics
                                title=title
                                color=color
                            />
                        }
                        .into_any(),
                    }}
                </div>
            </Panel>
        }
    })
    .into_any()
}

fn render_widget(c: Ctx, id: &str) -> AnyView {
    match id {
        "live-read-speed" => read_speed_gauge(c).into_any(),
        "live-write-speed" => write_speed_gauge(c).into_any(),
        "live-read-iops" => read_iops_gauge(c).into_any(),
        "live-write-iops" => write_iops_gauge(c).into_any(),
        "live-total-read" => total_read_gauge(c).into_any(),
        "live-total-write" => total_write_gauge(c).into_any(),
        "live-gauges" => view! {
            <div>
                <SectionHeader
                    label=Signal::derive(move || if c.multi_pool.get() { format!("Live I/O · {}", c.effective_pool.get()) } else { "Live I/O".into() })
                    badge="1 s"
                />
                <div class="perf-stats-grid">
                    {read_speed_gauge(c)}
                    {write_speed_gauge(c)}
                    {read_iops_gauge(c)}
                    {write_iops_gauge(c)}
                    {total_read_gauge(c)}
                    {total_write_gauge(c)}
                </div>
            </div>
        }
        .into_any(),
        "disk-io" => {
            let sub = Signal::derive(move || Some(format!("Per-disk I/O · 1 s refresh{}", c.pool_suffix())));
            let sel_pools = Signal::derive(move || {
                let ep = c.effective_pool.get();
                if c.multi_pool.get() && !ep.is_empty() {
                    vec![ep]
                } else {
                    c.disk_pools.get()
                }
            });
            view! {
                <Panel title="Physical Disks".to_string() sub=sub>
                    <PhysicalDisksTable disk_pools=sel_pools disk_metrics=c.disk_metrics />
                </Panel>
            }
            .into_any()
        }
        "io-chart" => io_chart_widget(c).into_any(),
        "storage-history" => storage_history_widget(c).into_any(),
        "smart-health" => smart_widget(c).into_any(),
        other if other.starts_with("module:") => module_widget(c, other),
        _ => ().into_any(),
    }
}

// ── Page ─────────────────────────────────────────────────────────────────────

#[component]
pub fn Performance() -> impl IntoView {
    let app = use_app();
    let is_mobile = use_is_mobile();
    let layout: Layout = use_layout("performance");
    let widgets = layout.widgets;
    let edit_mode = RwSignal::new(false);
    let drag_from = RwSignal::new(None::<String>);
    let drag_over = RwSignal::new(None::<String>);

    let interval = RwSignal::new(
        ls_get("perf_interval")
            .and_then(|s| Iv::from_key(&s))
            .unwrap_or(Iv::D1),
    );
    let pools = app.pools;
    let multi_pool = Memo::new(move |_| pools.with(|p| p.len() > 1));
    let effective_pool = Memo::new(move |_| {
        if !multi_pool.get() {
            return String::new();
        }
        let sel = app.selected_pool.get();
        pools.with(|p| {
            if !sel.is_empty() && p.iter().any(|x| x.name == sel) {
                sel
            } else {
                p.first().map(|x| x.name.clone()).unwrap_or_default()
            }
        })
    });
    let cache_key =
        Memo::new(move |_| format!("{}_{}", interval.get().key(), effective_pool.get()));

    let ck = cache_key.get_untracked();
    let capacity_data = RwSignal::new(cache_get(&CAPACITY_CACHE, &ck));
    let live_mode = RwSignal::new(ls_get("perf_live").as_deref() == Some("true"));
    let history_data = RwSignal::new(cache_get(&HISTORY_CACHE, &ck));
    let loading_capacity = RwSignal::new(false);
    let loading_history = RwSignal::new(false);
    let hidden = RwSignal::new(HashSet::<String>::new());
    let smart_data = RwSignal::new(SMART_CACHE.with(|c| c.borrow().clone()));
    let disk_metrics = RwSignal::new(DISK_CACHE.with(|c| c.borrow().clone()));
    let disk_pools = RwSignal::new(Vec::<String>::new());
    let active_modules = RwSignal::new(Vec::<ActiveModule>::new());
    let show_add_module = RwSignal::new(false);

    // Clock tick (the React page re-rendered every second with new live stats).
    let tick = RwSignal::new(now_ms());
    if let Ok(h) = set_interval_with_handle(move || tick.set(now_ms()), Duration::from_secs(1)) {
        on_cleanup(move || h.clear());
    }
    let offset = app.server_time_offset_ms;
    let server_now = Memo::new(move |_| tick.get() + offset.get());

    spawn_local(async move {
        if let Ok(res) = get_active_modules_cached(false).await {
            let mods = serde_json::from_value::<ActiveModulesResponse>(res)
                .map(|r| r.modules)
                .unwrap_or_default();
            active_modules.set(mods);
        }
    });

    // Show cached data immediately when the interval / pool changes.
    Effect::new(move |_| {
        let ck = cache_key.get();
        let lm = live_mode.get();
        capacity_data.set(cache_get(&CAPACITY_CACHE, &ck));
        if !lm {
            history_data.set(cache_get(&HISTORY_CACHE, &ck));
        }
    });

    // History: fetch now and every 30 s; filter per pool client-side.
    Effect::new(move |_| {
        let iv = interval.get();
        let lm = live_mode.get();
        let mp = multi_pool.get();
        let ep = effective_pool.get();
        let off = offset.get();
        let first = Rc::new(Cell::new(true));
        let fetch = move || {
            loading_capacity.set(true);
            loading_history.set(true);
            let first = first.clone();
            let ep = ep.clone();
            spawn_local(async move {
                match api::get_metrics_history(iv.api()).await {
                    Ok(res) => {
                        let all = res.arr("metrics");
                        if iv == Iv::H1 {
                            let cutoff = now_ms() + off - Iv::H1.ms();
                            let in_window = all
                                .iter()
                                .filter(|m| parse_date_ms(&m.s("collected_at")) >= cutoff)
                                .count();
                            let range = match (all.first(), all.last()) {
                                (Some(a), Some(b)) => {
                                    format!("{} → {}", a.s("collected_at"), b.s("collected_at"))
                                }
                                _ => "empty".into(),
                            };
                            web_sys::console::debug_1(
                                &format!(
                                    "[1h debug] raw points: {} / in-window: {} / time range: {}",
                                    all.len(),
                                    in_window,
                                    range
                                )
                                .into(),
                            );
                        }
                        let pool_filter = (mp && !ep.is_empty()).then_some(ep.as_str());
                        let cutoff = now_ms() + off - iv.ms();
                        let windowed: Vec<Point> =
                            transform_history(&all, pool_filter, &parse_date_ms, &|s| {
                                fmt_ts(s, iv)
                            })
                            .into_iter()
                            .filter(|d| d.ts_ms >= cutoff)
                            .collect();
                        capacity_data.set(windowed.clone());
                        if !lm {
                            history_data.set(windowed.clone());
                        }
                        let key = format!("{}_{}", iv.key(), ep);
                        cache_put(&CAPACITY_CACHE, key.clone(), windowed.clone());
                        cache_put(&HISTORY_CACHE, key, windowed);
                    }
                    Err(_) => {
                        if first.get() {
                            capacity_data.set(vec![]);
                            if !lm {
                                history_data.set(vec![]);
                            }
                        }
                    }
                }
                loading_capacity.set(false);
                loading_history.set(false);
                first.set(false);
            });
        };
        fetch();
        if let Ok(h) = set_interval_with_handle(fetch, Duration::from_secs(30)) {
            on_cleanup(move || h.clear());
        }
    });

    // SMART data of all block devices (once).
    spawn_local(async move {
        if let Ok(res) = api::get_disks().await {
            let devices = res.arr("blockdevices");
            let futs = devices.into_iter().map(|d| async move {
                let name = d
                    .os("name")
                    .or_else(|| d.os("path"))
                    .unwrap_or_else(|| "undefined".into());
                api::get_smart_data(&name)
                    .await
                    .ok()
                    .map(|s| json!({"disk": d, "smart": s}))
            });
            let data: Vec<Value> = futures::future::join_all(futs)
                .await
                .into_iter()
                .flatten()
                .collect();
            SMART_CACHE.with(|c| *c.borrow_mut() = data.clone());
            smart_data.set(data);
        }
    });

    // Per-disk metrics of every pool, refreshed every second.
    let pool_names = Memo::new(move |_| {
        pools.with(|p| {
            p.iter()
                .map(|x| x.name.clone())
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
        })
    });
    Effect::new(move |_| {
        let names = pool_names.get();
        if names.is_empty() {
            disk_metrics.set(HashMap::new());
            disk_pools.set(vec![]);
            return;
        }
        disk_pools.set(names.clone());
        let fetch = move || {
            let names = names.clone();
            spawn_local(async move {
                let results =
                    futures::future::join_all(names.iter().map(|n| api::get_pool_disk_metrics(n)))
                        .await;
                let mut map = HashMap::new();
                for (name, r) in names.iter().zip(results) {
                    match r {
                        Ok(v) => {
                            map.insert(name.clone(), v.arr("disks"));
                        }
                        Err(_) => return,
                    }
                }
                DISK_CACHE.with(|c| *c.borrow_mut() = map.clone());
                disk_metrics.set(map);
            });
        };
        fetch();
        if let Ok(h) = set_interval_with_handle(fetch, Duration::from_secs(1)) {
            on_cleanup(move || h.clear());
        }
    });

    // Live session data with timestamps, smoothed over 3 samples.
    let live_data = Memo::new(move |_| {
        let now = now_ms() + offset.get();
        app.stats.with(|stats| {
            let n = stats.len();
            stats
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let t = now - (n - 1 - i) as f64 * 1000.0;
                    Point {
                        ts_ms: t,
                        timestamp: fmt_hm(t),
                        hhmmss: Some(locale_time_string(
                            t,
                            Some("de-DE"),
                            &[
                                ("hour", "2-digit"),
                                ("minute", "2-digit"),
                                ("second", "2-digit"),
                            ],
                        )),
                        read: s.read,
                        write: s.write,
                        iops: s.iops,
                        ..Default::default()
                    }
                })
                .collect::<Vec<_>>()
        })
    });
    let smoothed_live = Memo::new(move |_| live_data.with(|d| rolling_average(d, 3)));
    let io_display = Memo::new(move |_| {
        if live_mode.get() {
            smoothed_live.get()
        } else {
            history_data.get()
        }
    });
    let windowed = Memo::new(move |_| {
        let cutoff = server_now.get() - interval.get().ms();
        history_data.with(|h| {
            h.iter()
                .filter(|d| d.ts_ms >= cutoff)
                .cloned()
                .collect::<Vec<_>>()
        })
    });

    let c = Ctx {
        app,
        is_mobile,
        interval,
        live_mode,
        multi_pool,
        effective_pool,
        capacity_data,
        loading_capacity,
        loading_history,
        hidden,
        smart_data,
        disk_metrics,
        disk_pools,
        active_modules,
        server_now,
        smoothed_live,
        io_display,
        windowed,
    };

    let handle_drop = Callback::new(move |to_id: String| {
        if let Some(from) = drag_from.get_untracked() {
            if from != to_id {
                layout.reorder(&from, &to_id);
            }
        }
        drag_from.set(None);
        drag_over.set(None);
    });

    let visible_widgets = move || {
        widgets.with(|w| {
            w.iter()
                .filter(|w| w.visible && is_renderable(&w.id))
                .map(|w| w.id.clone())
                .collect::<Vec<_>>()
        })
    };

    let on_select_widget = Callback::new(move |(m, w): (ActiveModule, WidgetDefinition)| {
        let widget_id = format!("module:{}:{}", m.id, w.key);
        let list = widgets.get_untracked();
        if list.iter().any(|x| x.id == widget_id) {
            layout.set_visible(&widget_id, true);
        } else {
            let order = list.len() as f64;
            let mut next = list;
            next.push(WidgetConfig {
                id: widget_id,
                visible: true,
                order,
            });
            layout.save(next);
        }
    });

    move || {
        if !layout.loaded.get() {
            return view! { <div style="padding: 24px;"><Skeleton height=400.0 /></div> }
                .into_any();
        }
        view! {
            <div>
                <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 24px;">
                    <h1 style="font-size: 22px; font-weight: 700; letter-spacing: -0.01em;">"System Performance"</h1>
                    <div style="display: flex; align-items: center; gap: 8px;">
                        {move || multi_pool.get().then(|| view! { <PoolSelector selected=effective_pool /> })}
                        {move || edit_mode.get().then(|| view! {
                            <button class="btn btn-secondary" on:click=move |_| show_add_module.set(true)>
                                <Icon name="Plus" size=14.0 />" Add Module Widget"
                            </button>
                        })}
                        <button class="btn btn-secondary" on:click=move |_| edit_mode.update(|e| *e = !*e)>
                            <Icon name=Signal::derive(move || if edit_mode.get() { "Check".to_string() } else { "Edit2".to_string() }) size=14.0 />
                            {move || if edit_mode.get() { "Done" } else { "Edit Layout" }}
                        </button>
                    </div>
                </div>

                <div style="display: grid; grid-template-columns: repeat(auto-fill, minmax(240px, 1fr)); gap: 16px;">
                    <For
                        each=visible_widgets
                        key=|id| id.clone()
                        children=move |id| {
                            let is_gauge = id.starts_with("live-") && id != "live-gauges";
                            let content = render_widget(c, &id);
                            let id2 = id.clone();
                            view! {
                                <div style=if is_gauge { "" } else { "grid-column: 1 / -1;" }>
                                    <WidgetShell
                                        id=id.clone()
                                        edit_mode=edit_mode
                                        on_drag_start=move |id: String| drag_from.set(Some(id))
                                        on_drag_over=move |id: String| drag_over.set(Some(id))
                                        on_drop=handle_drop
                                        is_drag_over=Signal::derive(move || drag_over.get().as_deref() == Some(id2.as_str()))
                                        on_remove=move |id: String| layout.set_visible(&id, false)
                                    >
                                        {content}
                                    </WidgetShell>
                                </div>
                            }
                        }
                    />
                </div>

                {move || edit_mode.get().then(|| view! {
                    <div style="margin-top: 32px; padding: 24px; border: 1px dashed var(--border); border-radius: var(--radius-lg); text-align: center;">
                        <h3 style="font-size: 14px; font-weight: 600; margin-bottom: 16px;">"Hidden Widgets"</h3>
                        <div style="display: flex; flex-wrap: wrap; gap: 12px; justify-content: center;">
                            {move || widgets.get().into_iter().filter(|w| !w.visible).map(|w| {
                                let id = w.id.clone();
                                let label = widget_label(&w.id).map(str::to_string).unwrap_or_else(|| w.id.clone());
                                view! {
                                    <button class="btn btn-secondary" on:click=move |_| layout.set_visible(&id, true) style="display: flex; align-items: center; gap: 6px;">
                                        <Icon name="Plus" size=14.0 />" "{label}
                                    </button>
                                }
                            }).collect_view()}
                            {move || widgets.with(|w| w.iter().all(|w| w.visible)).then(|| view! {
                                <p style="font-size: 12px; color: var(--text-muted);">"All widgets are currently visible."</p>
                            })}
                        </div>
                    </div>
                })}

                <AddModuleWidgetModal
                    is_open=show_add_module
                    on_close=move |_| show_add_module.set(false)
                    on_select_widget=on_select_widget
                />
            </div>
        }
        .into_any()
    }
}
