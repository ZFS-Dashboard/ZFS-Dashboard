//! Placeholder – ported in a follow-up step (signatures are final).

use leptos::prelude::*;

/// `formatVal(val, unit)` from the old ModuleWidgetRenderer.
pub fn format_val(val: f64, unit: Option<&str>) -> String {
    let _ = unit;
    val.to_string()
}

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
    let _ = (
        module_id,
        widget_key,
        widget_type,
        metrics,
        title,
        unit,
        color,
    );
    view! { <div /> }
}
