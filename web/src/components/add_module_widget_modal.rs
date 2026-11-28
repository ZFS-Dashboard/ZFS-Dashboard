//! Placeholder – ported in a follow-up step (signature is final).

use crate::types::{ActiveModule, WidgetDefinition};
use leptos::prelude::*;

/// Modal listing the widgets of all active modules.
#[component]
pub fn AddModuleWidgetModal(
    #[prop(into)] is_open: Signal<bool>,
    #[prop(into)] on_close: Callback<()>,
    #[prop(into)] on_select_widget: Callback<(ActiveModule, WidgetDefinition)>,
) -> impl IntoView {
    let _ = (is_open, on_close, on_select_widget);
    view! { <div /> }
}
