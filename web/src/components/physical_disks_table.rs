//! Placeholder – ported in a follow-up step (signature is final).

use leptos::prelude::*;
use serde_json::Value;
use std::collections::HashMap;

/// Per-disk I/O table for the selected pools (`diskPools`, `diskMetrics`).
#[component]
pub fn PhysicalDisksTable(
    #[prop(into)] disk_pools: Signal<Vec<String>>,
    #[prop(into)] disk_metrics: Signal<HashMap<String, Vec<Value>>>,
) -> impl IntoView {
    let _ = (disk_pools, disk_metrics);
    view! { <div /> }
}
