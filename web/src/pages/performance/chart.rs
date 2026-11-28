//! Area chart for the Performance page.
//!
//! This is a trimmed local variant of `crate::charts::Chart`: the shared
//! component takes its X axis configuration (`x_mode`, `x_fmt`,
//! `min_tick_gap`) once at construction, but the Performance charts use a
//! numeric time axis whose domain and explicit ticks move with the clock every
//! second. Re-creating the shared chart each second would reset the hover
//! tooltip, so this variant takes a reactive [`XAxis`] instead. It also adds the
//! page's tooltip details (box shadow, label margin, bold items).

use crate::charts::{
    monotone_path, nice_ticks, preserve_end_ticks, step_after_path, ChartRow, Curve, Fill, Series,
    SeriesKind, CHART_MARGIN,
};
use leptos::prelude::*;
use send_wrapper::SendWrapper;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

/// Numeric X axis: explicit domain and pre-formatted ticks `(value, label)`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct XAxis {
    pub domain: (f64, f64),
    pub ticks: Vec<(f64, String)>,
    pub min_gap: f64,
}

const Y_WIDTH: f64 = 85.0;
const Y_TICK_COUNT: usize = 5;
const TICK_FILL: &str = "#52525b";
const TICK_FONT: f64 = 10.0;
const GRID_STROKE: &str = "rgba(255,255,255,0.15)";
const GRID_DASH: &str = "3 6";
const TOOLTIP_STYLE: &str = "margin: 0px; padding: 6px 10px; background: #18181b; border: 1px solid #3f3f46; white-space: nowrap; border-radius: 6px; font-size: 11px; font-family: \"JetBrains Mono\", monospace; box-shadow: 0 8px 24px rgba(0,0,0,0.5);";
const TOOLTIP_LABEL_STYLE: &str =
    "margin: 0px; color: #71717a; font-size: 10px; margin-bottom: 2px;";

fn fmt(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    crate::format::fmt_num(if r == 0.0 { 0.0 } else { r })
}

fn text_width(s: &str, font_size: f64) -> f64 {
    s.chars().count() as f64 * font_size * 0.6
}

/// Measure an element's width reactively (ResizeObserver).
fn use_element_width(node: NodeRef<leptos::html::Div>) -> RwSignal<f64> {
    let width = RwSignal::new(0.0);
    Effect::new(move |_| {
        let Some(el) = node.get() else { return };
        let el: web_sys::HtmlElement = el.into();
        width.set(el.client_width() as f64);
        let cb = Closure::<dyn FnMut(js_sys::Array)>::new(move |entries: js_sys::Array| {
            if let Some(entry) = entries.get(0).dyn_ref::<web_sys::ResizeObserverEntry>() {
                width.set(entry.content_rect().width());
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
    width
}

/// Area chart with a numeric (time) X axis. Fills the width of its parent.
#[component]
pub fn PerfChart(
    #[prop(into)] rows: Signal<Vec<ChartRow>>,
    #[prop(into)] series: Signal<Vec<Series>>,
    #[prop(into)] height: Signal<f64>,
    #[prop(into)] x_axis: Signal<XAxis>,
    #[prop(into)] y_fmt: Callback<f64, String>,
    /// Tooltip value formatter.
    #[prop(into)]
    tooltip_fmt: Callback<f64, String>,
) -> impl IntoView {
    let node = NodeRef::<leptos::html::Div>::new();
    let width = use_element_width(node);
    let hover = RwSignal::new(None::<(usize, f64, f64)>);
    let uid = format!("pc{}", (js_sys::Math::random() * 1e9) as u64);
    let margin = CHART_MARGIN;

    let geometry = Memo::new(move |_| {
        let w = width.get();
        let h = height.get();
        let left = margin.left + Y_WIDTH;
        let right = (w - margin.right).max(left + 1.0);
        let top = margin.top;
        let bottom = (h - margin.bottom - 30.0).max(top + 1.0);
        let (max, min) = rows.with(|rows| {
            series.with(|series| {
                let mut max = f64::MIN;
                let mut min = 0f64;
                for r in rows {
                    for (i, v) in r.values.iter().enumerate() {
                        if let (Some(v), Some(s)) = (v, series.get(i)) {
                            if s.visible && v.is_finite() {
                                max = max.max(*v);
                                min = min.min(*v);
                            }
                        }
                    }
                }
                (if max == f64::MIN { 0.0 } else { max }, min)
            })
        });
        let yticks = nice_ticks(min, max, Y_TICK_COUNT);
        let y0 = *yticks.first().unwrap_or(&0.0);
        let y1 = *yticks.last().unwrap_or(&1.0);
        let y_span = if y1 - y0 == 0.0 { 1.0 } else { y1 - y0 };
        let ax = x_axis.get();
        let (d0, d1) = ax.domain;
        let span = if d1 - d0 == 0.0 { 1.0 } else { d1 - d0 };
        let sx = |x: f64| left + (x - d0) / span * (right - left);
        let xs: Vec<f64> = rows.with(|rows| rows.iter().map(|r| sx(r.x)).collect());
        let ticks: Vec<(f64, String)> = ax.ticks.iter().map(|(t, l)| (sx(*t), l.clone())).collect();
        let widths: Vec<f64> = ticks
            .iter()
            .map(|(_, l)| text_width(l, TICK_FONT))
            .collect();
        let coords: Vec<f64> = ticks.iter().map(|(c, _)| *c).collect();
        // recharts keeps the first tick although its label overhangs the plot area.
        let shown = preserve_end_ticks(&coords, &widths, 0.0, right, ax.min_gap);
        let xticks: Vec<(f64, String)> = shown.into_iter().map(|i| ticks[i].clone()).collect();
        let sy = move |v: f64| bottom - (v - y0) / y_span * (bottom - top);
        let yticks_px: Vec<(f64, f64)> = yticks.iter().map(|t| (sy(*t), *t)).collect();
        (left, right, top, bottom, xs, xticks, yticks_px, y0, y_span)
    });

    let svg = move || {
        let (left, right, top, bottom, xs, xticks, yticks, y0, y_span) = geometry.get();
        let w = width.get();
        let h = height.get();
        if w <= 0.0 {
            return ().into_any();
        }
        let rows = rows.get();
        let series = series.get();
        let sy = move |v: f64| bottom - (v - y0) / y_span * (bottom - top);
        let uid = uid.clone();

        let grid = yticks
            .iter()
            .map(|(y, _)| view! {
                <line x1=fmt(left) x2=fmt(right) y1=fmt(*y) y2=fmt(*y) stroke=GRID_STROKE stroke-dasharray=GRID_DASH fill="none" />
            })
            .collect_view();

        let defs = series
            .iter()
            .enumerate()
            .filter_map(|(i, s)| match s.fill {
                Fill::Gradient(a, b) => Some(view! {
                    <linearGradient id=format!("{uid}-g{i}") x1="0" y1="0" x2="0" y2="1">
                        <stop offset="5%" stop-color=s.color.clone() stop-opacity=a.to_string() />
                        <stop offset="95%" stop-color=s.color.clone() stop-opacity=b.to_string() />
                    </linearGradient>
                }),
                _ => None,
            })
            .collect_view();

        let paths = series
            .iter()
            .enumerate()
            .filter(|(_, s)| s.visible)
            .map(|(si, s)| {
                let pts: Vec<(f64, f64)> = rows
                    .iter()
                    .enumerate()
                    .filter_map(|(ri, r)| {
                        r.values
                            .get(si)
                            .copied()
                            .flatten()
                            .filter(|v| v.is_finite())
                            .map(|v| (xs[ri], sy(v)))
                    })
                    .collect();
                let line = match s.curve {
                    Curve::StepAfter => step_after_path(&pts),
                    _ => monotone_path(&pts),
                };
                let area = (s.kind == SeriesKind::Area && pts.len() > 1).then(|| {
                    let base = sy(y0.max(0.0).min(y0 + y_span));
                    let d = format!(
                        "{}L{},{}L{},{}Z",
                        line,
                        fmt(pts.last().map(|p| p.0).unwrap_or(0.0)),
                        fmt(base),
                        fmt(pts[0].0),
                        fmt(base)
                    );
                    let fill = match &s.fill {
                        Fill::Gradient(..) => format!("url(#{uid}-g{si})"),
                        Fill::Solid(c) => c.clone(),
                        Fill::None => "none".into(),
                    };
                    view! { <path d=d fill=fill stroke="none" /> }
                });
                view! {
                    {area}
                    <path d=line fill="none" stroke=s.color.clone() stroke-width=s.stroke_width.to_string() />
                }
            })
            .collect_view();

        let y_axis = yticks
            .iter()
            .map(|(y, v)| view! {
                <text x=fmt(left - 8.0) y=fmt(*y) dy="0.355em" text-anchor="end" fill=TICK_FILL font-size=TICK_FONT.to_string()>
                    {y_fmt.run(*v)}
                </text>
            })
            .collect_view();
        let x_axis_v = xticks
            .iter()
            .map(|(x, l)| view! {
                <text x=fmt(*x) y=fmt(bottom + 8.0) dy="0.71em" text-anchor="middle" fill=TICK_FILL font-size=TICK_FONT.to_string()>
                    {l.clone()}
                </text>
            })
            .collect_view();

        let hover_layer = hover.get().and_then(|(ri, _, _)| {
            let r = rows.get(ri)?;
            let x = *xs.get(ri)?;
            let dots = series
                .iter()
                .enumerate()
                .filter(|(_, s)| s.visible)
                .filter_map(|(si, s)| {
                    let v = r.values.get(si).copied().flatten().filter(|v| v.is_finite())?;
                    Some(view! { <circle cx=fmt(x) cy=fmt(sy(v)) r="4" fill=s.color.clone() stroke="#fff" stroke-width="2" /> })
                })
                .collect_view();
            Some(view! {
                <line x1=fmt(x) x2=fmt(x) y1=fmt(top) y2=fmt(bottom) stroke="#ccc" stroke-width="1" fill="none" />
                {dots}
            })
        });

        let xs_for_move = xs.clone();
        let on_move = move |ev: web_sys::MouseEvent| {
            let Some(t) = ev
                .current_target()
                .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            else {
                return;
            };
            let rect = t.get_bounding_client_rect();
            let mx = ev.client_x() as f64 - rect.left();
            let my = ev.client_y() as f64 - rect.top();
            if mx < left - 1.0
                || mx > right + 1.0
                || my < top
                || my > bottom
                || xs_for_move.is_empty()
            {
                hover.set(None);
                return;
            }
            let mut best = 0;
            let mut bd = f64::MAX;
            for (i, x) in xs_for_move.iter().enumerate() {
                let d = (x - mx).abs();
                if d < bd {
                    bd = d;
                    best = i;
                }
            }
            hover.set(Some((best, mx, my)));
        };

        view! {
            <svg width=fmt(w) height=fmt(h) style="display: block; overflow: visible;"
                on:mousemove=on_move
                on:mouseleave=move |_| hover.set(None)
            >
                <defs>{defs}</defs>
                {grid}
                {y_axis}
                {x_axis_v}
                {paths}
                {hover_layer}
            </svg>
        }
        .into_any()
    };

    let tooltip = move || {
        let (ri, mx, my) = hover.get()?;
        let rows = rows.get();
        let r = rows.get(ri)?;
        let series = series.get();
        let w = width.get();
        let items = series
            .iter()
            .enumerate()
            .filter(|(_, s)| s.visible)
            .filter_map(|(si, s)| {
                let v = r.values.get(si).copied().flatten()?;
                let value = tooltip_fmt.run(v);
                Some(view! {
                    <li style=format!("display: block; padding-top: 4px; padding-bottom: 4px; color: {}; font-weight: 600;", s.color)>
                        {s.name.clone().map(|n| view! { <span>{n}</span><span>" : "</span> })}
                        <span>{value}</span>
                    </li>
                })
            })
            .collect_view();
        let left = if mx + 10.0 + 180.0 > w {
            (mx - 190.0).max(0.0)
        } else {
            mx + 10.0
        };
        Some(view! {
            <div style=format!("position: absolute; left: {}px; top: {}px; pointer-events: none; z-index: 10; {}", fmt(left), fmt(my + 10.0), TOOLTIP_STYLE)>
                <p style=TOOLTIP_LABEL_STYLE>{r.tooltip_label.clone()}</p>
                <ul style="padding: 0px; margin: 0px; list-style: none;">{items}</ul>
            </div>
        })
    };

    view! {
        <div node_ref=node style=move || format!("position: relative; width: 100%; height: {}px;", fmt(height.get()))>
            {svg}
            {tooltip}
        </div>
    }
}
