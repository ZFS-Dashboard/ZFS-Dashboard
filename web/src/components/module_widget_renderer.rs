//! Port of `components/ModuleWidgetRenderer.tsx`: renders one module widget
//! (stat card, gauge, or line / bar chart; "table" falls back to the line chart
//! exactly like the old component did).

use crate::charts::{Chart, ChartRow, ChartStyle, Fill, Margin, Series};
use crate::icons::Icon;
use crate::js::Jv;
use leptos::prelude::*;
use send_wrapper::SendWrapper;
use serde_json::Value;
use std::time::Duration;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

// ── Pure helpers (unit tested) ───────────────────────────────────────────────

/// JavaScript `Number.prototype.toFixed`: exact ties round away from zero
/// (Rust's formatter rounds exact ties to even, e.g. `2.5` → `"2"`).
fn js_to_fixed(x: f64, decimals: usize) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let p = 10f64.powi(decimals as i32);
    let scaled = x.abs() * p;
    // Only a value that is an exact binary tie (e.g. 2.5, 0.25) needs fixing.
    if (scaled - scaled.trunc()) == 0.5 && scaled / p == x.abs() {
        let r = scaled.trunc() + 1.0;
        let sign = if x < 0.0 { "-" } else { "" };
        return format!("{sign}{:.decimals$}", r / p);
    }
    format!("{x:.decimals$}")
}

/// en-US `Number.prototype.toLocaleString()` (grouping, max. 3 fraction
/// digits). Used natively; in the browser the real JS method is called.
fn locale_number_en(val: f64) -> String {
    let s = js_to_fixed(val, 3);
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r.to_string()),
        None => (false, s),
    };
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i.to_string(), f.trim_end_matches('0').to_string()),
        None => (s.clone(), String::new()),
    };
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let mut out = if neg && (grouped != "0" || !frac.is_empty()) {
        format!("-{grouped}")
    } else {
        grouped
    };
    if !frac.is_empty() {
        out.push('.');
        out.push_str(&frac);
    }
    out
}

/// `val.toLocaleString()` with the browser's default locale.
fn locale_number(val: f64) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let n = JsValue::from_f64(val);
        if let Some(s) = js_sys::Reflect::get(&n, &JsValue::from_str("toLocaleString"))
            .ok()
            .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
            .and_then(|f| f.call0(&n).ok())
            .and_then(|v| v.as_string())
        {
            return s;
        }
    }
    locale_number_en(val)
}

/// `formatVal(val, unit)` from the old ModuleWidgetRenderer.
pub fn format_val(val: f64, unit: Option<&str>) -> String {
    if val.is_nan() {
        return "N/A".into();
    }
    match unit {
        Some("bytes") => crate::format::format_bytes(val),
        Some(u @ ("MB/s" | "GB/s" | "MB" | "KB/s")) => format!("{} {u}", js_to_fixed(val, 1)),
        Some("%" | "percent") => format!("{}%", js_to_fixed(val, 1)),
        Some(u @ ("ms" | "s")) => format!("{} {u}", js_to_fixed(val, 0)),
        _ => {
            if val >= 1000.0 {
                locale_number(val)
            } else {
                js_to_fixed(val, 1)
            }
        }
    }
}

/// `(latest, min, max, avg)` of the metric values with JS semantics
/// (`Math.min(...values)` propagates NaN, empty list → zeros).
fn summarize(values: &[f64]) -> (f64, f64, f64, f64) {
    if values.is_empty() {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let has_nan = values.iter().any(|v| v.is_nan());
    let latest = values[values.len() - 1];
    let (min, max) = if has_nan {
        (f64::NAN, f64::NAN)
    } else {
        (
            values.iter().cloned().fold(f64::INFINITY, f64::min),
            values.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
        )
    };
    let avg = values.iter().sum::<f64>() / values.len() as f64;
    (latest, min, max, avg)
}

/// Gauge geometry: (circumference, strokeDashoffset) for the latest value.
fn gauge_dash(latest: f64) -> (f64, f64) {
    // Math.min(100, Math.max(0, NaN)) is NaN in JS.
    let pct = if latest.is_nan() {
        f64::NAN
    } else {
        latest.clamp(0.0, 100.0)
    };
    let circumference = 2.0 * std::f64::consts::PI * 38.0;
    (circumference, circumference * (1.0 - pct / 100.0))
}

/// `date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })`
fn format_chart_time(iso: &str) -> String {
    crate::dom::locale_time_string(
        crate::dom::parse_date_ms(iso),
        None,
        &[("hour", "2-digit"), ("minute", "2-digit")],
    )
}

/// Measure an element's height reactively (ResizeObserver); the chart lives
/// in a `flex: 1` box (recharts' ResponsiveContainer height="100%").
fn use_element_height(node: NodeRef<leptos::html::Div>) -> RwSignal<f64> {
    let height = RwSignal::new(0.0);
    Effect::new(move |_| {
        let Some(el) = node.get() else { return };
        let el: web_sys::HtmlElement = el.into();
        height.set(el.client_height() as f64);
        let cb = Closure::<dyn FnMut(js_sys::Array)>::new(move |entries: js_sys::Array| {
            if let Some(entry) = entries.get(0).dyn_ref::<web_sys::ResizeObserverEntry>() {
                height.try_set(entry.content_rect().height());
            }
        });
        if let Ok(obs) = web_sys::ResizeObserver::new(cb.as_ref().unchecked_ref()) {
            obs.observe(&el);
            let keep = SendWrapper::new((obs, cb));
            on_cleanup(move || {
                let (obs, _cb) = keep.take();
                obs.disconnect();
            });
        }
    });
    height
}

const SUMMARY_LABEL: &str = "font-size: 9px; font-family: var(--font-ui); font-weight: 800; color: var(--text-muted); letter-spacing: 0.05em;";
const EMPTY_STYLE: &str = "height: 100%; display: flex; align-items: center; justify-content: center; color: var(--text-muted); font-size: 12px; font-family: var(--font-ui);";

/// Renders one module widget (stat / line / bar / gauge / table).
/// `widget_type`: "stat" | "line" | "bar" | "gauge" | "table".
#[component]
pub fn ModuleWidgetRenderer(
    #[prop(into)] module_id: String,
    #[prop(into)] widget_key: String,
    #[prop(into)] widget_type: String,
    metrics: Vec<String>,
    #[prop(into)] title: String,
    #[prop(into, optional)] unit: Option<String>,
    #[prop(into, optional)] color: Option<String>,
) -> impl IntoView {
    let _ = widget_key; // unused by the old component as well
    let color = color.unwrap_or_else(|| "var(--accent)".into());
    let primary_metric = metrics.first().cloned().unwrap_or_default();

    // (collected_at, value) points of the primary metric
    let data = RwSignal::new(Vec::<(String, f64)>::new());
    let time_range = RwSignal::new("1h".to_string());
    let loading = RwSignal::new(true);

    {
        let module_id = module_id.clone();
        let primary_metric = primary_metric.clone();
        Effect::new(move |_| {
            let range = time_range.get();
            let load = {
                let module_id = module_id.clone();
                let primary_metric = primary_metric.clone();
                move || {
                    let module_id = module_id.clone();
                    let primary_metric = primary_metric.clone();
                    let range = range.clone();
                    leptos::task::spawn_local(async move {
                        match crate::api::get_module_metrics(
                            &module_id,
                            Some(&primary_metric),
                            &range,
                        )
                        .await
                        {
                            Ok(res) => {
                                let pts = res
                                    .arr("metrics")
                                    .iter()
                                    .map(|d: &Value| {
                                        (d.s("collected_at"), d.on("value").unwrap_or(f64::NAN))
                                    })
                                    .collect();
                                data.try_set(pts);
                            }
                            Err(err) => crate::dom::console_error(&format!(
                                "Failed to load metrics for {module_id}/{primary_metric}: {err}"
                            )),
                        }
                        loading.try_set(false);
                    });
                }
            };
            load();
            if let Ok(h) = set_interval_with_handle(load, Duration::from_secs(5)) {
                on_cleanup(move || h.clear());
            }
        });
    }

    let stats = Memo::new(move |_| {
        data.with(|d| summarize(&d.iter().map(|(_, v)| *v).collect::<Vec<_>>()))
    });
    let unit = StoredValue::new(unit);
    let fv = move |v: f64| unit.with_value(|u| format_val(v, u.as_deref()));

    let panel_style = |height: u32, extra: &str| {
        format!(
            "background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius-lg); box-shadow: 0 4px 16px rgba(0,0,0,0.25); padding: 14px 16px; display: flex; flex-direction: column; gap: 12px; height: {height}px; width: 100%; box-sizing: border-box; position: relative; overflow: hidden;{extra}"
        )
    };
    let top_bar = format!(
        "position: absolute; top: 0px; left: 0px; right: 0px; height: 2px; background: {color};"
    );
    let dot = format!("width: 6px; height: 6px; border-radius: 50%; background: {color};");

    // ── Stat card ────────────────────────────────────────────────────────────
    if widget_type == "stat" {
        let foot = move |label: &'static str, pick: fn((f64, f64, f64, f64)) -> f64| {
            view! {
                <span style="font-family: var(--font-mono); font-size: 10px; color: var(--text-muted);">
                    {label}
                    <strong style="color: var(--text-secondary);">{move || fv(pick(stats.get()))}</strong>
                </span>
            }
        };
        return view! {
            <div style=panel_style(140, "")>
                <div style=top_bar></div>
                <div style="display: flex; align-items: center; justify-content: space-between;">
                    <div style="display: flex; align-items: center; gap: 6px;">
                        <span style=dot></span>
                        <span style="font-family: var(--font-ui); font-size: 12px; font-weight: 700; color: var(--text-secondary); text-transform: uppercase; letter-spacing: 0.05em;">
                            {title}
                        </span>
                    </div>
                    <Icon name="Activity" size=14.0 color=color.clone() />
                </div>

                <div style="display: flex; align-items: baseline; gap: 8px; margin-top: 4px;">
                    <span style="font-family: var(--font-mono); font-size: 30px; font-weight: 800; color: var(--text-primary); letter-spacing: -0.02em;">
                        {move || fv(stats.get().0)}
                    </span>
                </div>

                <div style="display: flex; align-items: center; justify-content: space-between; border-top: 1px solid var(--border); padding-top: 8px;">
                    {foot("MIN: ", |s| s.1)}
                    {foot("AVG: ", |s| s.3)}
                    {foot("MAX: ", |s| s.2)}
                </div>
            </div>
        }
        .into_any();
    }

    // ── Gauge card ───────────────────────────────────────────────────────────
    if widget_type == "gauge" {
        let dash = Memo::new(move |_| gauge_dash(stats.get().0));
        return view! {
            <div style=panel_style(200, " align-items: center; justify-content: center;")>
                <div style=top_bar></div>
                <div style="width: 100%; display: flex; align-items: center; justify-content: space-between; margin-bottom: 4px;">
                    <div style="display: flex; align-items: center; gap: 6px;">
                        <span style=dot></span>
                        <span style="font-family: var(--font-ui); font-size: 12px; font-weight: 700; color: var(--text-secondary);">
                            {title}
                        </span>
                    </div>
                    <span style="font-family: var(--font-mono); font-size: 10px; color: var(--text-muted);">{module_id}</span>
                </div>

                <div style="position: relative; width: 110px; height: 110px; display: flex; align-items: center; justify-content: center;">
                    <svg width="110" height="110" viewBox="0 0 100 100">
                        <circle cx="50" cy="50" r="38" stroke="var(--border)" stroke-width="7" fill="none" />
                        <circle
                            cx="50"
                            cy="50"
                            r="38"
                            stroke=color.clone()
                            stroke-width="7"
                            fill="none"
                            stroke-dasharray=move || dash.get().0.to_string()
                            stroke-dashoffset=move || dash.get().1.to_string()
                            stroke-linecap="round"
                            transform="rotate(-90 50 50)"
                            style="transition: stroke-dashoffset 0.4s cubic-bezier(0.4, 0, 0.2, 1);"
                        />
                    </svg>
                    <div style="position: absolute; text-align: center;">
                        <div style="font-family: var(--font-mono); font-size: 18px; font-weight: 800; color: var(--text-primary);">
                            {move || fv(stats.get().0)}
                        </div>
                        <div style="font-family: var(--font-ui); font-size: 9px; font-weight: 700; color: var(--text-muted); text-transform: uppercase;">
                            {primary_metric.clone()}
                        </div>
                    </div>
                </div>
            </div>
        }
        .into_any();
    }

    // ── Line / Bar chart ─────────────────────────────────────────────────────
    let is_bar = widget_type == "bar";
    let rows = Memo::new(move |_| {
        data.with(|d| {
            d.iter()
                .enumerate()
                .map(|(i, (t, v))| {
                    let time = format_chart_time(t);
                    ChartRow {
                        x: i as f64,
                        label: time.clone(),
                        tooltip_label: time,
                        values: vec![Some(*v)],
                    }
                })
                .collect::<Vec<_>>()
        })
    });
    let series = {
        let s = if is_bar {
            Series::bar(&color)
        } else {
            Series::area(&color).fill(Fill::Gradient(0.35, 0.01))
        };
        vec![s.named(primary_metric.clone())]
    };
    let chart_box = NodeRef::<leptos::html::Div>::new();
    let chart_h = use_element_height(chart_box);
    let summary = move |label: &'static str,
                        value_color: String,
                        pick: fn((f64, f64, f64, f64)) -> f64| {
        view! {
            <div style="display: flex; flex-direction: column;">
                <span style=SUMMARY_LABEL>{label}</span>
                <span style=format!("font-size: 11px; font-family: var(--font-mono); font-weight: 700; color: {value_color};")>
                    {move || fv(pick(stats.get()))}
                </span>
            </div>
        }
    };
    let sep = || view! { <div style="width: 1px; height: 16px; background: var(--border);"></div> };

    view! {
        <div style=panel_style(280, "")>
            <div style=top_bar></div>
            <div style="display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap;">
                <div>
                    <div style="display: flex; align-items: center; gap: 8px;">
                        <span style=dot></span>
                        <h4 style="font-family: var(--font-ui); font-size: 13px; font-weight: 700; color: var(--text-primary); margin: 0px;">
                            {title}
                        </h4>
                    </div>
                    <div style="font-family: var(--font-mono); font-size: 10px; color: var(--text-muted); margin-top: 2px;">
                        {format!("{module_id} · {primary_metric}")}
                    </div>
                </div>

                <div style="display: flex; align-items: center; gap: 12px; background: var(--bg-base); border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 4px 10px;">
                    {summary("LAST", color.clone(), |s| s.0)}
                    {sep()}
                    {summary("MIN", "var(--text-secondary)".into(), |s| s.1)}
                    {sep()}
                    {summary("AVG", "var(--text-secondary)".into(), |s| s.3)}
                    {sep()}
                    {summary("MAX", color.clone(), |s| s.2)}

                    <select
                        prop:value=move || time_range.get()
                        on:change=move |ev| time_range.set(event_target_value(&ev))
                        style="background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius-sm); color: var(--text-secondary); font-size: 10px; font-family: var(--font-mono); font-weight: 700; padding: 2px 6px; cursor: pointer; margin-left: 4px;"
                    >
                        <option value="15m">"15m"</option>
                        <option value="1h" selected>"1h"</option>
                        <option value="6h">"6h"</option>
                        <option value="1d">"24h"</option>
                        <option value="1w">"7d"</option>
                    </select>
                </div>
            </div>

            <div node_ref=chart_box style="flex: 1; width: 100%; min-height: 0px; margin-top: 4px;">
                {move || {
                    let empty = rows.with(|r| r.is_empty());
                    if loading.get() && empty {
                        view! { <div style=EMPTY_STYLE>"Loading data…"</div> }.into_any()
                    } else if empty {
                        view! {
                            <div style=EMPTY_STYLE>
                                "No metric data available for the selected time range"
                            </div>
                        }
                            .into_any()
                    } else {
                        view! {
                            <Chart
                                rows=rows
                                series=Signal::stored(series.clone())
                                height=Signal::derive(move || chart_h.get())
                                margin=Margin { top: 8.0, right: 12.0, left: -20.0, bottom: 0.0 }
                                y_width=60.0
                                y_fmt=Callback::new(move |v: f64| fv(v))
                                tooltip_fmt=Callback::new(move |(_, v): (usize, f64)| fv(v))
                                style=ChartStyle::module_widget()
                            />
                        }
                            .into_any()
                    }
                }}
            </div>
        </div>
    }
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_val_units() {
        assert_eq!(format_val(f64::NAN, None), "N/A");
        assert_eq!(format_val(f64::NAN, Some("bytes")), "N/A");
        assert_eq!(format_val(1536.0, Some("bytes")), "1.5 KB");
        assert_eq!(format_val(0.0, Some("bytes")), "0 B");
        assert_eq!(format_val(12.345, Some("MB/s")), "12.3 MB/s");
        assert_eq!(format_val(1.0, Some("GB/s")), "1.0 GB/s");
        assert_eq!(format_val(3.0, Some("MB")), "3.0 MB");
        assert_eq!(format_val(0.25, Some("KB/s")), "0.3 KB/s");
        assert_eq!(format_val(42.0, Some("%")), "42.0%");
        assert_eq!(format_val(99.96, Some("percent")), "100.0%");
        assert_eq!(format_val(12.5, Some("ms")), "13 ms");
        assert_eq!(format_val(2.4, Some("s")), "2 s");
        assert_eq!(format_val(999.94, None), "999.9");
        assert_eq!(format_val(5.0, Some("req")), "5.0");
        assert_eq!(format_val(-3.25, None), "-3.3");
    }

    #[test]
    fn format_val_locale_for_large_values() {
        assert_eq!(format_val(1000.0, None), "1,000");
        assert_eq!(format_val(1234567.891234, None), "1,234,567.891");
        assert_eq!(format_val(12345.5, Some("items")), "12,345.5");
    }

    #[test]
    fn js_to_fixed_ties_away_from_zero() {
        assert_eq!(js_to_fixed(2.5, 0), "3");
        assert_eq!(js_to_fixed(-2.5, 0), "-3");
        assert_eq!(js_to_fixed(0.125, 2), "0.13");
        assert_eq!(js_to_fixed(1.005, 2), "1.00"); // binary 1.00499…
        assert_eq!(js_to_fixed(1.45, 1), "1.5"); // binary 1.4500000000000000177…
        assert_eq!(js_to_fixed(f64::NAN, 1), "NaN");
    }

    #[test]
    fn summarize_values() {
        assert_eq!(summarize(&[]), (0.0, 0.0, 0.0, 0.0));
        assert_eq!(summarize(&[3.0, 1.0, 5.0, 3.0]), (3.0, 1.0, 5.0, 3.0));
        let (l, mn, mx, avg) = summarize(&[1.0, f64::NAN, 2.0]);
        assert_eq!(l, 2.0);
        assert!(mn.is_nan() && mx.is_nan() && avg.is_nan());
    }

    #[test]
    fn gauge_geometry() {
        let (c, off) = gauge_dash(25.0);
        assert!((c - 238.76104167282426).abs() < 1e-9);
        assert!((off - c * 0.75).abs() < 1e-9);
        assert_eq!(gauge_dash(150.0).1, 0.0);
        assert!((gauge_dash(-5.0).1 - c).abs() < 1e-9);
    }
}
