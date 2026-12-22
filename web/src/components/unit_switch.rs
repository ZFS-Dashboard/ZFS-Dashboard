//! TiB / TB switch of the top bar, with a short explanation behind an "i".

use crate::icons::Icon;
use crate::state::use_app;
use leptos::prelude::*;

#[component]
pub fn UnitSwitch() -> impl IntoView {
    let app = use_app();
    let info_open = RwSignal::new(false);
    let root = NodeRef::<leptos::html::Div>::new();

    // Close the explanation on outside click.
    let handle = window_event_listener(leptos::ev::mousedown, move |e| {
        use wasm_bindgen::JsCast;
        if !info_open.get_untracked() {
            return;
        }
        let target = e.target().and_then(|t| t.dyn_into::<web_sys::Node>().ok());
        if let (Some(el), Some(target)) = (root.get_untracked(), target) {
            let el: web_sys::Node = el.into();
            if !el.contains(Some(&target)) {
                info_open.set(false);
            }
        }
    });
    on_cleanup(move || handle.remove());

    let option = move |decimal: bool, label: &'static str| {
        let active = move || app.decimal_units.get() == decimal;
        view! {
            <button
                type="button"
                aria-pressed=move || active().to_string()
                on:click=move |_| app.select_units(decimal)
                style=move || format!(
                    "height: 22px; padding: 0px 8px; border: none; border-radius: var(--radius-sm); cursor: pointer; font-family: var(--font-mono); font-size: 11px; font-weight: 600; background: {}; color: {};",
                    if active() { "var(--bg-elevated)" } else { "transparent" },
                    if active() { "var(--text-primary)" } else { "var(--text-muted)" },
                )
            >
                {label}
            </button>
        }
    };

    view! {
        <div node_ref=root style="position: relative; display: flex; align-items: center; gap: 4px;">
            <div role="group" aria-label="Size units" style="display: flex; padding: 1px; border: 1px solid var(--border); border-radius: var(--radius);">
                {option(false, "TiB")}
                {option(true, "TB")}
            </div>
            <button
                type="button"
                aria-label="Explain TiB and TB"
                aria-expanded=move || info_open.get().to_string()
                on:click=move |_| info_open.update(|o| *o = !*o)
                style="background: transparent; border: none; cursor: pointer; display: flex; align-items: center; justify-content: center; width: 24px; height: 24px; color: var(--text-muted);"
            >
                <Icon name="Info" size=14.0 />
            </button>
            {move || info_open.get().then(|| view! {
                <div style="position: absolute; top: calc(100% + 8px); right: 0px; z-index: 200; width: 270px; padding: 12px 14px; background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); box-shadow: 0 8px 24px rgba(0,0,0,0.35); font-family: var(--font-ui); font-size: 12px; line-height: 1.5; color: var(--text-secondary);">
                    <div style="font-weight: 600; color: var(--text-primary); margin-bottom: 6px;">"Same space, two units"</div>
                    <div><b>"TiB"</b>" counts in steps of 1024. ZFS uses it, so the numbers match zpool list, which prints it as T."</div>
                    <div style="margin-top: 6px;"><b>"TB"</b>" counts in steps of 1000. Disk manufacturers use it."</div>
                    <div style="margin-top: 6px;">"1 TiB = 1.1 TB. A 28 TB disk has 25.5 TiB."</div>
                </div>
            })}
        </div>
    }
}
