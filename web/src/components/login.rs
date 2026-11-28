//! Placeholder – ported in a follow-up step.

use leptos::prelude::*;
use serde_json::Value;

#[component]
pub fn Login(#[prop(into)] on_login: Callback<Value>) -> impl IntoView {
    let _ = on_login;
    view! { <div /> }
}
