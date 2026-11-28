//! SVG charts replacing `recharts` (AreaChart / LineChart / BarChart with
//! CartesianGrid, XAxis, YAxis and Tooltip).
//!
//! The geometry follows recharts' defaults so the charts look the same:
//! * plot area = margins + Y axis width (left) + X axis height 30 (bottom)
//! * Y ticks use recharts-scale's "nice" tick algorithm, domain `[0, auto]`
//! * X tick labels are thinned with the `preserveEnd` strategy + `minTickGap`
//! * monotone curves use d3's `curveMonotoneX`
//! * the tooltip shows a label line and one `name : value` row per series

use leptos::prelude::*;
use send_wrapper::SendWrapper;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

// ── Pure math (unit tested) ──────────────────────────────────────────────────

fn digit_count(v: f64) -> i32 {
    if v == 0.0 {
        1
    } else {
        v.abs().log10().floor() as i32 + 1
    }
}

fn format_step(rough: f64, allow_decimals: bool, correction: i32) -> f64 {
    if rough <= 0.0 {
        return 1.0;
    }
    let dc = digit_count(rough);
    let dcv = 10f64.powi(dc);
    let ratio = rough / dcv;
    let scale = if dc != 1 { 0.05 } else { 0.1 };
    let amend = ((ratio / scale).ceil() + correction as f64) * scale;
    let step = amend * dcv;
    if allow_decimals {
        step
    } else {
        step.ceil()
    }
}

/// Round away floating point noise (recharts uses decimal.js).
fn clean(v: f64) -> f64 {
    let r = (v * 1e10).round() / 1e10;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

fn calculate_step(
    min: f64,
    max: f64,
    count: usize,
    allow_decimals: bool,
    correction: i32,
) -> (f64, f64, f64) {
    let est = (max - min) / (count as f64 - 1.0);
    let step = format_step(est, allow_decimals, correction);
    let mut middle = if min <= 0.0 && max >= 0.0 {
        0.0
    } else {
        let m = (min + max) / 2.0;
        m - m % step
    };
    middle = clean(middle);
    let mut below = ((middle - min) / step).ceil() as i64;
    let mut up = ((max - middle) / step).ceil() as i64;
    let scale_count = below + up + 1;
    if scale_count > count as i64 {
        return calculate_step(min, max, count, allow_decimals, correction + 1);
    }
    if scale_count < count as i64 {
        let diff = count as i64 - scale_count;
        if max > 0.0 {
            up += diff;
        } else {
            below += diff;
        }
    }
    (
        step,
        clean(middle - below as f64 * step),
        clean(middle + up as f64 * step),
    )
}

/// recharts-scale `getNiceTickValues([min, max], tickCount, allowDecimals=true)`.
pub fn nice_ticks(min: f64, max: f64, count: usize) -> Vec<f64> {
    let count = count.max(2);
    let (min, max) = if min > max { (max, min) } else { (min, max) };
    if !min.is_finite() || !max.is_finite() {
        return vec![0.0];
    }
    if min == max {
        // getTickOfSingleValue (allowDecimals = true)
        let value = min;
        let mut step = 1.0;
        let middle_index = ((count as f64 - 1.0) / 2.0).floor();
        let middle = if value.fract() != 0.0 {
            if value.abs() < 1.0 {
                step = 10f64.powi(digit_count(value) - 1);
                (value / step).floor() * step
            } else {
                value.floor()
            }
        } else if value == 0.0 {
            middle_index
        } else {
            value
        };
        return (0..count)
            .map(|i| clean(middle + (i as f64 - middle_index) * step))
            .collect();
    }
    let (step, lo, hi) = calculate_step(min, max, count, true, 0);
    let mut out = Vec::new();
    let mut v = lo;
    let end = hi + step * 0.1;
    while v < end && out.len() < 100 {
        out.push(clean(v));
        v += step;
    }
    out
}

/// d3 `curveMonotoneX` path through the given points.
pub fn monotone_path(pts: &[(f64, f64)]) -> String {
    let n = pts.len();
    if n == 0 {
        return String::new();
    }
    if n == 1 {
        return format!("M{},{}Z", fmt(pts[0].0), fmt(pts[0].1));
    }
    if n == 2 {
        return format!(
            "M{},{}L{},{}",
            fmt(pts[0].0),
            fmt(pts[0].1),
            fmt(pts[1].0),
            fmt(pts[1].1)
        );
    }
    fn sign(x: f64) -> f64 {
        if x < 0.0 {
            -1.0
        } else {
            1.0
        }
    }
    // slope3 / slope2 from d3-shape
    let slope3 = |p0: (f64, f64), p1: (f64, f64), p2: (f64, f64)| -> f64 {
        let h0 = p1.0 - p0.0;
        let h1 = p2.0 - p1.0;
        let s0 = (p1.1 - p0.1)
            / if h0 != 0.0 {
                h0
            } else if h1 < 0.0 {
                -0.0
            } else {
                0.0
            };
        let s1 = (p2.1 - p1.1)
            / if h1 != 0.0 {
                h1
            } else if h0 < 0.0 {
                -0.0
            } else {
                0.0
            };
        let p = (s0 * h1 + s1 * h0) / (h0 + h1);
        let r = (sign(s0) + sign(s1)) * s0.abs().min(s1.abs()).min(0.5 * p.abs());
        if r.is_nan() {
            0.0
        } else {
            r
        }
    };
    let slope2 = |p0: (f64, f64), p1: (f64, f64), t: f64| -> f64 {
        let h = p1.0 - p0.0;
        if h != 0.0 {
            (3.0 * (p1.1 - p0.1) / h - t) / 2.0
        } else {
            t
        }
    };
    let mut d = format!("M{},{}", fmt(pts[0].0), fmt(pts[0].1));
    let seg = |d: &mut String, p0: (f64, f64), p1: (f64, f64), t0: f64, t1: f64| {
        let dx = (p1.0 - p0.0) / 3.0;
        d.push_str(&format!(
            "C{},{},{},{},{},{}",
            fmt(p0.0 + dx),
            fmt(p0.1 + dx * t0),
            fmt(p1.0 - dx),
            fmt(p1.1 - dx * t1),
            fmt(p1.0),
            fmt(p1.1)
        ));
    };
    let mut tangents = vec![0.0; n];
    for i in 1..n - 1 {
        tangents[i] = slope3(pts[i - 1], pts[i], pts[i + 1]);
    }
    tangents[0] = slope2(pts[0], pts[1], tangents[1]);
    tangents[n - 1] = slope2(pts[n - 2], pts[n - 1], tangents[n - 2]);
    for i in 0..n - 1 {
        seg(&mut d, pts[i], pts[i + 1], tangents[i], tangents[i + 1]);
    }
    d
}

pub fn linear_path(pts: &[(f64, f64)]) -> String {
    pts.iter()
        .enumerate()
        .map(|(i, p)| {
            format!(
                "{}{},{}",
                if i == 0 { "M" } else { "L" },
                fmt(p.0),
                fmt(p.1)
            )
        })
        .collect()
}

/// d3 `curveStepAfter`
pub fn step_after_path(pts: &[(f64, f64)]) -> String {
    let mut d = String::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 {
            d.push_str(&format!("M{},{}", fmt(p.0), fmt(p.1)));
        } else {
            let prev = pts[i - 1];
            d.push_str(&format!(
                "L{},{}L{},{}",
                fmt(p.0),
                fmt(prev.1),
                fmt(p.0),
                fmt(p.1)
            ));
        }
    }
    d
}

fn fmt(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    crate::format::fmt_num(if r == 0.0 { 0.0 } else { r })
}

/// recharts `getTicks` with `interval="preserveEnd"`: returns indexes of the
/// ticks to show given their pixel coordinates and label widths.
pub fn preserve_end_ticks(
    coords: &[f64],
    widths: &[f64],
    start: f64,
    end: f64,
    min_gap: f64,
) -> Vec<usize> {
    let n = coords.len();
    let mut shown = Vec::new();
    let mut end_bound = end;
    for i in (0..n).rev() {
        let size = widths[i];
        let mut c = coords[i];
        if i == n - 1 {
            let gap = c + size / 2.0 - end_bound;
            if gap > 0.0 {
                c -= gap;
            }
        }
        let visible = c - size / 2.0 >= start - 0.5 && c + size / 2.0 <= end_bound + 0.5;
        if visible {
            end_bound = c - (size / 2.0 + min_gap);
            shown.push(i);
        }
    }
    shown.reverse();
    shown
}

// ── Chart configuration ──────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Monotone,
    StepAfter,
    Linear,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SeriesKind {
    Area,
    Line,
    Bar,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    None,
    /// Solid fill color (may contain alpha, e.g. "#22c55e10").
    Solid(String),
    /// Vertical gradient of the stroke color: (opacity at 5%, opacity at 95%).
    Gradient(f64, f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    /// Name shown in the tooltip (`None` hides the "name : " prefix).
    pub name: Option<String>,
    pub color: String,
    pub kind: SeriesKind,
    pub curve: Curve,
    pub stroke_width: f64,
    pub fill: Fill,
    pub visible: bool,
    /// Radius of a line chart's active dot (0 = recharts default 4 with white stroke).
    pub active_dot_r: f64,
    /// Top corner radius for bars.
    pub bar_radius: f64,
}

impl Series {
    pub fn area(color: &str) -> Self {
        Self {
            name: None,
            color: color.into(),
            kind: SeriesKind::Area,
            curve: Curve::Monotone,
            stroke_width: 2.0,
            fill: Fill::Gradient(0.15, 0.0),
            visible: true,
            active_dot_r: 0.0,
            bar_radius: 0.0,
        }
    }
    pub fn line(color: &str) -> Self {
        Self {
            kind: SeriesKind::Line,
            fill: Fill::None,
            stroke_width: 1.5,
            ..Self::area(color)
        }
    }
    pub fn bar(color: &str) -> Self {
        Self {
            kind: SeriesKind::Bar,
            fill: Fill::Solid(color.into()),
            bar_radius: 3.0,
            ..Self::area(color)
        }
    }
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
    pub fn curve(mut self, c: Curve) -> Self {
        self.curve = c;
        self
    }
    pub fn fill(mut self, f: Fill) -> Self {
        self.fill = f;
        self
    }
    pub fn stroke(mut self, w: f64) -> Self {
        self.stroke_width = w;
        self
    }
    pub fn visible(mut self, v: bool) -> Self {
        self.visible = v;
        self
    }
    pub fn active_dot(mut self, r: f64) -> Self {
        self.active_dot_r = r;
        self
    }
}

/// One data row: x value (numeric axis) or index (category axis), the
/// category / tick label, the tooltip label and one value per series.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ChartRow {
    pub x: f64,
    pub label: String,
    pub tooltip_label: String,
    pub values: Vec<Option<f64>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum XAxisMode {
    /// Category axis using `row.label`; points spread edge to edge.
    Category,
    /// Numeric axis using `row.x`. `domain` None = data min / max.
    /// `ticks` None = nice ticks with `tick_count`.
    Numeric {
        domain: Option<(f64, f64)>,
        ticks: Option<Vec<f64>>,
        tick_count: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Margin {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

/// `{ top: 24, right: 8, left: 16, bottom: 8 }` used by Dashboard / Performance.
pub const CHART_MARGIN: Margin = Margin {
    top: 24.0,
    right: 8.0,
    bottom: 8.0,
    left: 16.0,
};

/// Visual style of axes, grid and tooltip.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartStyle {
    pub tick_fill: String,
    pub tick_font_size: f64,
    pub grid_stroke: String,
    pub grid_dash: String,
    /// X axis line color (None = no axis line).
    pub x_axis_line: Option<String>,
    pub tooltip_style: String,
    pub tooltip_label_style: String,
    pub tooltip_item_font_size: Option<f64>,
}

impl Default for ChartStyle {
    /// Dashboard / Performance style (AXIS_TICK, GRID_PROPS, TOOLTIP_STYLE).
    fn default() -> Self {
        Self {
            tick_fill: "#52525b".into(),
            tick_font_size: 10.0,
            grid_stroke: "rgba(255,255,255,0.15)".into(),
            grid_dash: "3 6".into(),
            x_axis_line: None,
            tooltip_style: "background: #18181b; border: 1px solid #3f3f46; border-radius: 6px; padding: 6px 10px; font-size: 11px; font-family: \"JetBrains Mono\", monospace;".into(),
            tooltip_label_style: "color: #71717a; font-size: 10px;".into(),
            tooltip_item_font_size: None,
        }
    }
}

impl ChartStyle {
    /// Style used by module widgets (stroke var(--text-muted), dashed 3 3 grid).
    pub fn module_widget() -> Self {
        Self {
            tick_fill: "var(--text-muted)".into(),
            tick_font_size: 10.0,
            grid_stroke: "var(--border-subtle)".into(),
            grid_dash: "3 3".into(),
            x_axis_line: Some("var(--border)".into()),
            tooltip_style: "background: var(--bg-elevated); border: 1px solid var(--border); border-radius: 6px; font-size: 12px; color: var(--text-primary); padding: 10px;".into(),
            tooltip_label_style: "".into(),
            tooltip_item_font_size: None,
        }
    }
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

/// Estimated label width in px (no text measuring in SVG without layout).
fn text_width(s: &str, font_size: f64) -> f64 {
    s.chars().count() as f64 * font_size * 0.6
}

/// Generic cartesian chart. Fills the width of its parent; `height` in px.
#[component]
pub fn Chart(
    #[prop(into)] rows: Signal<Vec<ChartRow>>,
    #[prop(into)] series: Signal<Vec<Series>>,
    #[prop(into)] height: Signal<f64>,
    #[prop(default = CHART_MARGIN)] margin: Margin,
    /// Y axis width (recharts default 60).
    #[prop(default = 60.0)]
    y_width: f64,
    #[prop(default = 5)] y_tick_count: usize,
    #[prop(into)] y_fmt: Callback<f64, String>,
    /// Tooltip value formatter: (series index, value) → text.
    #[prop(into)]
    tooltip_fmt: Callback<(usize, f64), String>,
    #[prop(default = XAxisMode::Category)] x_mode: XAxisMode,
    /// Tick label formatter for numeric X axes.
    #[prop(into, optional)]
    x_fmt: Option<Callback<f64, String>>,
    #[prop(default = 5.0)] min_tick_gap: f64,
    #[prop(default = true)] show_x_axis: bool,
    #[prop(default = true)] show_y_axis: bool,
    #[prop(default = true)] show_grid: bool,
    #[prop(default = ChartStyle::default())] style: ChartStyle,
) -> impl IntoView {
    let node = NodeRef::<leptos::html::Div>::new();
    let width = use_element_width(node);
    let hover = RwSignal::new(None::<(usize, f64, f64)>); // (row index, mouse x, mouse y)
    let uid = format!("c{}", (js_sys::Math::random() * 1e9) as u64);
    let style = StoredValue::new(style);
    let x_mode = StoredValue::new(x_mode);

    // Layout derived from size + data.
    let geometry = Memo::new(move |_| {
        let w = width.get();
        let h = height.get();
        let rows = rows.get();
        let series = series.get();
        let x_mode = x_mode.get_value();
        let left = margin.left + if show_y_axis { y_width } else { 0.0 };
        let right = (w - margin.right).max(left + 1.0);
        let top = margin.top;
        let bottom = (h - margin.bottom - if show_x_axis { 30.0 } else { 0.0 }).max(top + 1.0);

        // Y domain [0, auto] over visible series
        let mut max = f64::MIN;
        let mut min = 0f64;
        for r in &rows {
            for (i, v) in r.values.iter().enumerate() {
                if let (Some(v), Some(s)) = (v, series.get(i)) {
                    if s.visible && v.is_finite() {
                        max = max.max(*v);
                        min = min.min(*v);
                    }
                }
            }
        }
        if max == f64::MIN {
            max = 0.0;
        }
        let yticks = nice_ticks(min, max, y_tick_count);
        let y0 = *yticks.first().unwrap_or(&0.0);
        let y1 = *yticks.last().unwrap_or(&1.0);
        let y_span = if y1 - y0 == 0.0 { 1.0 } else { y1 - y0 };

        let n = rows.len();
        let has_bars = series.iter().any(|s| s.kind == SeriesKind::Bar);
        let (xs, xticks): (Vec<f64>, Vec<(f64, String)>) = match &x_mode {
            XAxisMode::Category => {
                let xs: Vec<f64> = (0..n)
                    .map(|i| {
                        if has_bars {
                            let band = (right - left) / n.max(1) as f64;
                            left + band * (i as f64 + 0.5)
                        } else if n <= 1 {
                            (left + right) / 2.0
                        } else {
                            left + (right - left) * i as f64 / (n - 1) as f64
                        }
                    })
                    .collect();
                let ticks = xs
                    .iter()
                    .zip(rows.iter())
                    .map(|(x, r)| (*x, r.label.clone()))
                    .collect();
                (xs, ticks)
            }
            XAxisMode::Numeric {
                domain,
                ticks,
                tick_count,
            } => {
                let (d0, d1) = domain.unwrap_or_else(|| {
                    let lo = rows.iter().map(|r| r.x).fold(f64::INFINITY, f64::min);
                    let hi = rows.iter().map(|r| r.x).fold(f64::NEG_INFINITY, f64::max);
                    if lo.is_finite() {
                        (lo, hi)
                    } else {
                        (0.0, 1.0)
                    }
                });
                let span = if d1 - d0 == 0.0 { 1.0 } else { d1 - d0 };
                let sx = |x: f64| left + (x - d0) / span * (right - left);
                let xs = rows.iter().map(|r| sx(r.x)).collect();
                let tick_vals = ticks.clone().unwrap_or_else(|| {
                    nice_ticks(d0, d1, *tick_count)
                        .into_iter()
                        .filter(|t| *t >= d0 && *t <= d1)
                        .collect()
                });
                let f = x_fmt;
                let ticks = tick_vals
                    .into_iter()
                    .map(|t| {
                        (
                            sx(t),
                            f.map(|f| f.run(t))
                                .unwrap_or_else(|| crate::format::fmt_num(t)),
                        )
                    })
                    .collect();
                (xs, ticks)
            }
        };
        let st = style.get_value();
        let widths: Vec<f64> = xticks
            .iter()
            .map(|(_, l)| text_width(l, st.tick_font_size))
            .collect();
        let coords: Vec<f64> = xticks.iter().map(|(c, _)| *c).collect();
        let shown = preserve_end_ticks(&coords, &widths, left, right, min_tick_gap);
        let xticks: Vec<(f64, String)> = shown.into_iter().map(|i| xticks[i].clone()).collect();
        let sy = move |v: f64| bottom - (v - y0) / y_span * (bottom - top);
        let yticks_px: Vec<(f64, f64)> = yticks.iter().map(|t| (sy(*t), *t)).collect();
        (
            left, right, top, bottom, xs, xticks, yticks_px, y0, y_span, n,
        )
    });

    let svg = move || {
        let (left, right, top, bottom, xs, xticks, yticks, y0, y_span, n) = geometry.get();
        let w = width.get();
        let h = height.get();
        if w <= 0.0 {
            return ().into_any();
        }
        let rows = rows.get();
        let series = series.get();
        let st = style.get_value();
        let sy = move |v: f64| bottom - (v - y0) / y_span * (bottom - top);
        let uid = uid.clone();

        let grid = show_grid.then(|| {
            yticks
                .iter()
                .map(|(y, _)| view! {
                    <line x1=fmt(left) x2=fmt(right) y1=fmt(*y) y2=fmt(*y) stroke=st.grid_stroke.clone() stroke-dasharray=st.grid_dash.clone() fill="none" />
                })
                .collect_view()
        });

        let bar_series: Vec<usize> = series
            .iter()
            .enumerate()
            .filter(|(_, s)| s.visible && s.kind == SeriesKind::Bar)
            .map(|(i, _)| i)
            .collect();
        let band = (right - left) / n.max(1) as f64;
        let bar_group_w = band * 0.8;
        let bar_w = if bar_series.is_empty() {
            0.0
        } else {
            bar_group_w / bar_series.len() as f64
        };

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
                if s.kind == SeriesKind::Bar {
                    let pos = bar_series.iter().position(|x| *x == si).unwrap_or(0);
                    let fill = match &s.fill {
                        Fill::Solid(c) => c.clone(),
                        _ => s.color.clone(),
                    };
                    return rows
                        .iter()
                        .enumerate()
                        .filter_map(|(ri, r)| {
                            let v = r.values.get(si).copied().flatten()?;
                            let x = xs[ri] - bar_group_w / 2.0 + pos as f64 * bar_w;
                            let y = sy(v.max(y0));
                            let hgt = (sy(y0) - y).max(0.0);
                            let rad = s.bar_radius.min(bar_w / 2.0).min(hgt);
                            let d = format!(
                                "M{},{}L{},{}Q{},{} {},{}L{},{}Q{},{} {},{}L{},{}Z",
                                fmt(x), fmt(y + hgt),
                                fmt(x), fmt(y + rad),
                                fmt(x), fmt(y), fmt(x + rad), fmt(y),
                                fmt(x + bar_w - rad), fmt(y),
                                fmt(x + bar_w), fmt(y), fmt(x + bar_w), fmt(y + rad),
                                fmt(x + bar_w), fmt(y + hgt)
                            );
                            Some(view! { <path d=d fill=fill.clone() /> })
                        })
                        .collect_view()
                        .into_any();
                }
                let pts: Vec<(f64, f64)> = rows
                    .iter()
                    .enumerate()
                    .filter_map(|(ri, r)| r.values.get(si).copied().flatten().map(|v| (xs[ri], sy(v))))
                    .collect();
                let line = match s.curve {
                    Curve::Monotone => monotone_path(&pts),
                    Curve::StepAfter => step_after_path(&pts),
                    Curve::Linear => linear_path(&pts),
                };
                let area = (s.kind == SeriesKind::Area && pts.len() > 1).then(|| {
                    let base = sy(y0.max(0.0).min(y0 + y_span));
                    let d = format!(
                        "{}L{},{}L{},{}Z",
                        line,
                        fmt(pts.last().unwrap().0),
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
                .into_any()
            })
            .collect_view();

        let y_axis = show_y_axis.then(|| {
            yticks
                .iter()
                .map(|(y, v)| view! {
                    <text x=fmt(left - 8.0) y=fmt(*y) dy="0.355em" text-anchor="end" fill=st.tick_fill.clone() font-size=st.tick_font_size.to_string()>
                        {y_fmt.run(*v)}
                    </text>
                })
                .collect_view()
        });
        let x_axis = show_x_axis.then(|| {
            let line = st.x_axis_line.clone().map(|c| view! {
                <line x1=fmt(left) x2=fmt(right) y1=fmt(bottom) y2=fmt(bottom) stroke=c />
            });
            view! {
                {line}
                {xticks.iter().map(|(x, l)| view! {
                    <text x=fmt(*x) y=fmt(bottom + 8.0) dy="0.71em" text-anchor="middle" fill=st.tick_fill.clone() font-size=st.tick_font_size.to_string()>
                        {l.clone()}
                    </text>
                }).collect_view()}
            }
        });

        // Hover cursor + active dots
        let hover_layer = hover.get().and_then(|(ri, _, _)| {
            let r = rows.get(ri)?;
            let x = *xs.get(ri)?;
            let cursor = if bar_series.is_empty() {
                view! { <line x1=fmt(x) x2=fmt(x) y1=fmt(top) y2=fmt(bottom) stroke="#ccc" stroke-width="1" fill="none" /> }.into_any()
            } else {
                view! { <rect x=fmt(x - band / 2.0) y=fmt(top) width=fmt(band) height=fmt(bottom - top) fill="#ccc" fill-opacity="0.15" /> }.into_any()
            };
            let dots = series
                .iter()
                .enumerate()
                .filter(|(_, s)| s.visible && s.kind != SeriesKind::Bar)
                .filter_map(|(si, s)| {
                    let v = r.values.get(si).copied().flatten()?;
                    Some(if s.active_dot_r > 0.0 {
                        view! { <circle cx=fmt(x) cy=fmt(sy(v)) r=s.active_dot_r.to_string() fill=s.color.clone() stroke-width="0" /> }.into_any()
                    } else {
                        view! { <circle cx=fmt(x) cy=fmt(sy(v)) r="4" fill=s.color.clone() stroke="#fff" stroke-width="2" /> }.into_any()
                    })
                })
                .collect_view();
            Some(view! { {cursor} {dots} })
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
                {x_axis}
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
        let st = style.get_value();
        let w = width.get();
        let items = series
            .iter()
            .enumerate()
            .filter(|(_, s)| s.visible)
            .filter_map(|(si, s)| {
                let v = r.values.get(si).copied().flatten()?;
                let value = tooltip_fmt.run((si, v));
                let fs = st.tooltip_item_font_size.map(|f| format!("font-size: {f}px;")).unwrap_or_default();
                Some(view! {
                    <li style=format!("display: block; padding-top: 4px; padding-bottom: 4px; color: {}; {fs}", s.color)>
                        {s.name.clone().map(|n| view! { <span>{n}</span><span>" : "</span> })}
                        <span>{value}</span>
                    </li>
                })
            })
            .collect_view();
        // Flip to the left side when close to the right edge.
        let left = if mx + 10.0 + 180.0 > w {
            (mx - 190.0).max(0.0)
        } else {
            mx + 10.0
        };
        Some(view! {
            <div style=format!("position: absolute; left: {}px; top: {}px; pointer-events: none; z-index: 10; white-space: nowrap; margin: 0px; {}", fmt(left), fmt(my + 10.0), st.tooltip_style)>
                <p style=format!("margin: 0px; {}", st.tooltip_label_style)>{r.tooltip_label.clone()}</p>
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_ticks_match_recharts() {
        assert_eq!(
            nice_ticks(0.0, 100.0, 5),
            vec![0.0, 25.0, 50.0, 75.0, 100.0]
        );
        assert_eq!(nice_ticks(0.0, 97.0, 5), vec![0.0, 25.0, 50.0, 75.0, 100.0]);
        assert_eq!(nice_ticks(0.0, 3.2, 5), vec![0.0, 0.8, 1.6, 2.4, 3.2]);
        assert_eq!(nice_ticks(0.0, 3.3, 5), vec![0.0, 0.85, 1.7, 2.55, 3.4]);
        assert_eq!(nice_ticks(0.0, 0.0, 5), vec![0.0, 1.0, 2.0, 3.0, 4.0]);
        assert_eq!(nice_ticks(7.0, 7.0, 3), vec![6.0, 7.0, 8.0]);
        let t = nice_ticks(0.0, 1234.0, 6);
        assert_eq!(t.first(), Some(&0.0));
        assert!(*t.last().unwrap() >= 1234.0);
        assert_eq!(t.len(), 6);
    }

    #[test]
    fn monotone_path_shapes() {
        assert_eq!(monotone_path(&[]), "");
        assert_eq!(monotone_path(&[(0.0, 0.0), (10.0, 5.0)]), "M0,0L10,5");
        let p = monotone_path(&[(0.0, 0.0), (10.0, 10.0), (20.0, 10.0)]);
        assert!(p.starts_with("M0,0C"));
        assert_eq!(p.matches('C').count(), 2);
    }

    #[test]
    fn step_after() {
        assert_eq!(step_after_path(&[(0.0, 1.0), (5.0, 2.0)]), "M0,1L5,1L5,2");
    }

    #[test]
    fn preserve_end_keeps_last_and_thins() {
        let coords: Vec<f64> = (0..10).map(|i| i as f64 * 10.0).collect();
        let widths = vec![30.0; 10];
        let shown = preserve_end_ticks(&coords, &widths, -15.0, 105.0, 5.0);
        assert_eq!(*shown.last().unwrap(), 9);
        assert!(shown.len() < 10);
        for w in shown.windows(2) {
            assert!(coords[w[1]] - coords[w[0]] >= 35.0);
        }
    }
}
