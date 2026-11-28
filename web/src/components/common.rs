//! Shared building blocks: Modal, ConfirmDialog, Pagination, WidgetShell.

use crate::icons::Icon;
use leptos::prelude::*;

/// Unified application modal (centered dialog, radius 14, blur backdrop).
/// Port of `components/Modal.tsx`; the framer-motion entry animation is
/// reproduced with the `fx-fade-in` / `fx-modal-in` CSS classes.
#[component]
pub fn Modal(
    #[prop(into)] title: Signal<String>,
    #[prop(into)] on_close: Callback<()>,
    #[prop(default = 440.0)] max_width: f64,
    children: Children,
) -> impl IntoView {
    view! {
        <div
            class="fx-fade-in"
            style="position: fixed; inset: 0px; z-index: 1100; display: flex; align-items: center; justify-content: center; padding: 16px; background: rgba(0,0,0,0.72); backdrop-filter: blur(6px);"
            on:click=move |_| on_close.run(())
        >
            <div
                class="card fx-modal-in"
                style=format!("width: 100%; max-width: {}px; padding: 28px; border-radius: 14px; box-shadow: 0 8px 40px rgba(0,0,0,0.4); max-height: 88vh; display: flex; flex-direction: column; overflow: hidden;", crate::format::fmt_num(max_width))
                on:click=move |ev| ev.stop_propagation()
            >
                <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 24px; flex-shrink: 0;">
                    <h3 style="font-size: 16px; font-weight: 700; color: var(--text-primary); font-family: var(--font-ui); margin: 0px;">
                        {move || title.get()}
                    </h3>
                    <button
                        on:click=move |_| on_close.run(())
                        style="width: 28px; height: 28px; border-radius: 6px; background: transparent; border: 1px solid var(--border); display: flex; align-items: center; justify-content: center; cursor: pointer; color: var(--text-muted); flex-shrink: 0;"
                    >
                        <Icon name="X" size=14.0 />
                    </button>
                </div>
                <div style="overflow-y: auto; min-height: 0px;">{children()}</div>
            </div>
        </div>
    }
}

/// Unified confirmation dialog (replaces `window.confirm()`).
/// `variant`: "danger" (red confirm button, default) or "primary".
#[component]
pub fn ConfirmDialog(
    #[prop(into)] title: Signal<String>,
    #[prop(into)] message: Signal<String>,
    #[prop(into, optional)] confirm_label: MaybeProp<String>,
    #[prop(into, optional)] cancel_label: MaybeProp<String>,
    #[prop(into, optional)] variant: MaybeProp<String>,
    #[prop(into)] on_confirm: Callback<()>,
    #[prop(into)] on_cancel: Callback<()>,
) -> impl IntoView {
    let is_danger = move || variant.get().as_deref().unwrap_or("danger") == "danger";
    let colors = move || {
        if is_danger() {
            (
                "var(--danger)",
                "rgba(239,68,68,0.1)",
                "rgba(239,68,68,0.2)",
            )
        } else {
            ("var(--accent)", "var(--accent-dim)", "var(--accent-mid)")
        }
    };
    let cancel_ref = NodeRef::<leptos::html::Button>::new();
    let confirm_ref = NodeRef::<leptos::html::Button>::new();
    // autoFocus: cancel for destructive dialogs, confirm otherwise.
    Effect::new(move |_| {
        let target = if is_danger() {
            cancel_ref.get()
        } else {
            confirm_ref.get()
        };
        if let Some(b) = target {
            let _ = b.focus();
        }
    });
    view! {
        <Modal title=title on_close=on_cancel>
            <div style="display: flex; flex-direction: column; gap: 20px;">
                <div style=move || {
                    let (_, bg, border) = colors();
                    format!("display: flex; gap: 14px; padding: 14px 16px; background: {bg}; border: 1px solid {border}; border-radius: 8px;")
                }>
                    <Icon name="AlertTriangle" size=18.0 style=Signal::derive(move || format!("color: {}; flex-shrink: 0; margin-top: 2px;", colors().0)) />
                    <p style="font-size: 13px; color: var(--text-secondary); font-family: var(--font-ui); margin: 0px; line-height: 1.5;">
                        {move || message.get()}
                    </p>
                </div>
                <div style="display: flex; gap: 10px;">
                    <button node_ref=cancel_ref class="btn btn-secondary" style="flex: 1;" on:click=move |_| on_cancel.run(())>
                        {move || cancel_label.get().unwrap_or_else(|| "Cancel".into())}
                    </button>
                    <button
                        node_ref=confirm_ref
                        class=move || if is_danger() { "btn btn-danger" } else { "btn btn-primary" }
                        style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 8px;"
                        on:click=move |_| on_confirm.run(())
                    >
                        {move || confirm_label.get().unwrap_or_else(|| "Confirm".into())}
                    </button>
                </div>
            </div>
        </Modal>
    }
}

/// Page numbers to show (`'...'` encoded as `None`). Port of the Pagination logic.
pub fn pagination_pages(page: usize, total_pages: usize) -> Vec<Option<usize>> {
    let mut pages = Vec::new();
    if total_pages <= 7 {
        pages.extend((1..=total_pages).map(Some));
    } else {
        pages.push(Some(1));
        if page > 3 {
            pages.push(None);
        }
        let lo = 2.max(page.saturating_sub(1));
        let hi = (total_pages - 1).min(page + 1);
        for i in lo..=hi {
            pages.push(Some(i));
        }
        if page + 2 < total_pages {
            pages.push(None);
        }
        pages.push(Some(total_pages));
    }
    pages
}

#[component]
pub fn Pagination(
    #[prop(into)] total: Signal<usize>,
    #[prop(into)] page: Signal<usize>,
    #[prop(into)] page_size: Signal<usize>,
    #[prop(into)] on_change: Callback<usize>,
) -> impl IntoView {
    const BTN: &str = "height: 28px; padding: 0 10px; font-size: 12px; min-width: 28px; display: inline-flex; align-items: center; justify-content: center;";
    move || {
        let total = total.get();
        let page = page.get();
        let size = page_size.get().max(1);
        let total_pages = total.div_ceil(size);
        if total_pages <= 1 {
            return None;
        }
        let start = (page - 1) * size + 1;
        let end = (page * size).min(total);
        Some(view! {
            <div style="display: flex; align-items: center; justify-content: space-between; padding: 10px 20px; border-top: 1px solid var(--border); background: rgba(255,255,255,0.01); flex-wrap: wrap; gap: 8px;">
                <span style="font-size: 11px; color: var(--text-muted); font-family: var(--font-mono); white-space: nowrap;">
                    {format!("Showing {start}–{end} of {total}")}
                </span>
                <div style="display: flex; gap: 4px; align-items: center; flex-wrap: wrap;">
                    <button class="btn btn-secondary" style=BTN on:click=move |_| on_change.run(page - 1) disabled=page == 1>"‹ Prev"</button>
                    {pagination_pages(page, total_pages).into_iter().map(|p| match p {
                        None => view! { <span style="padding: 0 2px; color: var(--text-muted); font-size: 12px;">"…"</span> }.into_any(),
                        Some(p) => view! {
                            <button
                                class=if page == p { "btn btn-primary" } else { "btn btn-secondary" }
                                style=BTN
                                on:click=move |_| on_change.run(p)
                            >{p}</button>
                        }.into_any(),
                    }).collect_view()}
                    <button class="btn btn-secondary" style=BTN on:click=move |_| on_change.run(page + 1) disabled=page == total_pages>"Next ›"</button>
                </div>
            </div>
        })
    }
}

/// Draggable widget wrapper used by the customizable Dashboard / Performance pages.
#[component]
pub fn WidgetShell(
    #[prop(into)] id: String,
    #[prop(into)] edit_mode: Signal<bool>,
    #[prop(into)] on_remove: Callback<String>,
    #[prop(into)] on_drag_start: Callback<String>,
    #[prop(into)] on_drag_over: Callback<String>,
    #[prop(into)] on_drop: Callback<String>,
    #[prop(into)] is_drag_over: Signal<bool>,
    #[prop(into, optional)] style: MaybeProp<String>,
    children: Children,
) -> impl IntoView {
    let (id1, id2, id3, id4) = (id.clone(), id.clone(), id.clone(), id);
    view! {
        <div
            draggable=move || if edit_mode.get() { "true" } else { "false" }
            on:dragstart=move |e: web_sys::DragEvent| {
                if !edit_mode.get_untracked() { return; }
                if let Some(dt) = e.data_transfer() { dt.set_effect_allowed("move"); }
                on_drag_start.run(id1.clone());
            }
            on:dragover=move |e: web_sys::DragEvent| {
                if !edit_mode.get_untracked() { return; }
                e.prevent_default();
                if let Some(dt) = e.data_transfer() { dt.set_drop_effect("move"); }
                on_drag_over.run(id2.clone());
            }
            on:drop=move |e: web_sys::DragEvent| {
                if !edit_mode.get_untracked() { return; }
                e.prevent_default();
                on_drop.run(id3.clone());
            }
            class=move || if is_drag_over.get() { "widget-shell drag-over" } else { "widget-shell" }
            style=move || format!("position: relative; {}", style.get().unwrap_or_default())
        >
            {move || edit_mode.get().then(|| {
                let id = id4.clone();
                view! {
                    <div class="widget-handle" on:mousedown=|e| e.stop_propagation() title="Drag to reorder">
                        <Icon name="GripVertical" size=13.0 />
                    </div>
                    <button class="widget-remove" on:click=move |_| on_remove.run(id.clone()) title="Remove widget">
                        <Icon name="X" size=13.0 />
                    </button>
                }
            })}
            {children()}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::pagination_pages;

    #[test]
    fn pagination_small() {
        assert_eq!(pagination_pages(1, 3), vec![Some(1), Some(2), Some(3)]);
    }

    #[test]
    fn pagination_large_matches_react_logic() {
        assert_eq!(
            pagination_pages(1, 10),
            vec![Some(1), Some(2), None, Some(10)]
        );
        assert_eq!(
            pagination_pages(5, 10),
            vec![Some(1), None, Some(4), Some(5), Some(6), None, Some(10)]
        );
        assert_eq!(
            pagination_pages(10, 10),
            vec![Some(1), None, Some(9), Some(10)]
        );
        assert_eq!(
            pagination_pages(8, 10),
            vec![Some(1), None, Some(7), Some(8), Some(9), Some(10)]
        );
    }
}
