//! "Tabs" section: custom dashboard tabs + sidebar navigation layout editor
//! (port of `CustomTabsTab` in the old Settings.tsx).

use super::logic::{
    delete_category, move_category, move_item, remove_custom_tab, rename_category, tab_count_label,
};
use super::{AddToast, ToastKind, INPUT_STYLE, LABEL_STYLE};
use crate::components::common::ConfirmDialog;
use crate::icons::Icon;
use crate::js::Jv;
use crate::nav_storage::{
    get_nav_layout, mark_custom_tab_deleting, reset_nav_layout, save_nav_layout,
    sync_custom_tabs_to_layout, unmark_custom_tab_deleting, NavCategory, NavItem,
};
use crate::types::CustomTab;
use leptos::prelude::*;
use leptos::task::spawn_local;
use web_sys::{DragEvent, KeyboardEvent};

/// Pending confirmation (the old `confirmState` with its `onConfirm` closure).
#[derive(Clone)]
enum ConfirmAction {
    DeleteTab { slug: String, name: String },
    DeleteCategory { id: String, label: String },
    Reset,
}

impl ConfirmAction {
    fn title(&self) -> &'static str {
        match self {
            Self::DeleteTab { .. } => "Delete tab",
            Self::DeleteCategory { .. } => "Delete category",
            Self::Reset => "Reset navigation",
        }
    }
    fn message(&self) -> String {
        match self {
            Self::DeleteTab { name, .. } => format!(
                "Really delete tab \"{name}\"? The layout and all contained widgets will be lost."
            ),
            Self::DeleteCategory { label, .. } => format!(
                "Delete category \"{label}\"? Contained tabs will be moved to the first category."
            ),
            Self::Reset => "Reset navigation to default settings? Custom categories and orderings will be lost.".into(),
        }
    }
    fn confirm_label(&self) -> &'static str {
        match self {
            Self::Reset => "Reset",
            _ => "Delete",
        }
    }
    fn variant(&self) -> &'static str {
        match self {
            Self::Reset => "primary",
            _ => "danger",
        }
    }
}

/// Shared state of the editor (all Copy handles).
#[derive(Clone, Copy)]
struct Editor {
    layout: RwSignal<Vec<NavCategory>>,
    loading: RwSignal<bool>,
    editing_cat_id: RwSignal<Option<String>>,
    editing_cat_label: RwSignal<String>,
    confirm: RwSignal<Option<ConfirmAction>>,
    dragged_cat: RwSignal<Option<usize>>,
    drag_over_cat: RwSignal<Option<usize>>,
    dragged_item: RwSignal<Option<(usize, usize)>>,
    /// `(catIdx, itemIdx)`; `-1` = the items area itself.
    drag_over_item: RwSignal<Option<(usize, i64)>>,
    add_toast: AddToast,
}

/// Set a signal only when the value changes (dragover fires continuously).
fn set_if_changed<T: PartialEq + Send + Sync + 'static>(s: RwSignal<T>, v: T) {
    if s.with_untracked(|cur| *cur != v) {
        s.set(v);
    }
}

impl Editor {
    fn load(self) {
        spawn_local(async move {
            match crate::api::get_custom_tabs().await {
                Ok(res) => {
                    let tabs: Vec<CustomTab> =
                        serde_json::from_value(res.g("tabs").clone()).unwrap_or_default();
                    self.layout.set(sync_custom_tabs_to_layout(&tabs));
                }
                Err(e) => {
                    self.layout.set(get_nav_layout());
                    let msg = if e.is_empty() {
                        "Failed to load tabs".to_string()
                    } else {
                        e
                    };
                    self.add_toast.run((msg, ToastKind::Error));
                }
            }
            self.loading.set(false);
        });
    }

    fn update_and_save(self, next: Vec<NavCategory>) {
        save_nav_layout(&next);
        self.layout.set(next);
    }

    fn clear_drag(self) {
        set_if_changed(self.dragged_cat, None);
        set_if_changed(self.drag_over_cat, None);
        set_if_changed(self.dragged_item, None);
        set_if_changed(self.drag_over_item, None);
    }

    fn cat_drag_start(self, e: &DragEvent, cat_idx: usize) {
        e.stop_propagation();
        self.dragged_cat.set(Some(cat_idx));
        if let Some(dt) = e.data_transfer() {
            dt.set_effect_allowed("move");
            let _ = dt.set_data("type", "category");
        }
    }

    fn cat_drag_over(self, e: &DragEvent, cat_idx: usize) {
        e.prevent_default();
        e.stop_propagation();
        if let Some(d) = self.dragged_cat.get_untracked() {
            set_if_changed(
                self.drag_over_cat,
                if d != cat_idx { Some(cat_idx) } else { None },
            );
        }
    }

    fn cat_drop(self, e: &DragEvent, target: usize) {
        e.prevent_default();
        e.stop_propagation();
        let src = self.dragged_cat.get_untracked();
        self.clear_drag();
        if let Some(src) = src {
            if let Some(next) = self
                .layout
                .with_untracked(|l| move_category(l, src, target))
            {
                self.update_and_save(next);
            }
        }
    }

    fn item_drag_start(self, e: &DragEvent, cat_idx: usize, item_idx: usize) {
        e.stop_propagation();
        self.dragged_item.set(Some((cat_idx, item_idx)));
        if let Some(dt) = e.data_transfer() {
            dt.set_effect_allowed("move");
            let _ = dt.set_data("type", "item");
        }
    }

    fn item_drag_over(self, e: &DragEvent, cat_idx: usize, item_idx: Option<usize>) {
        e.prevent_default();
        e.stop_propagation();
        if self.dragged_item.get_untracked().is_some() {
            let idx = item_idx.map(|i| i as i64).unwrap_or(-1);
            set_if_changed(self.drag_over_item, Some((cat_idx, idx)));
        }
    }

    fn item_drop(self, e: &DragEvent, target_cat: usize, target_item: Option<usize>) {
        e.prevent_default();
        e.stop_propagation();
        let Some((src_cat, src_item)) = self.dragged_item.get_untracked() else {
            self.clear_drag();
            return;
        };
        self.clear_drag();
        if let Some(next) = self
            .layout
            .with_untracked(|l| move_item(l, src_cat, src_item, target_cat, target_item))
        {
            self.update_and_save(next);
        }
    }

    fn save_cat_rename(self, cat_id: &str) {
        let label = self.editing_cat_label.get_untracked();
        if label.trim().is_empty() {
            return;
        }
        let next = self
            .layout
            .with_untracked(|l| rename_category(l, cat_id, label.trim()));
        self.editing_cat_id.set(None);
        self.update_and_save(next);
    }

    fn delete_category_request(self, id: String, label: String) {
        if self.layout.with_untracked(|l| l.len()) <= 1 {
            self.add_toast.run((
                "At least one category must remain.".into(),
                ToastKind::Error,
            ));
            return;
        }
        self.confirm
            .set(Some(ConfirmAction::DeleteCategory { id, label }));
    }

    fn run_confirm(self, action: ConfirmAction) {
        match action {
            ConfirmAction::DeleteTab { slug, name } => {
                // Optimistic update: remove the tab from the nav layout
                // immediately; the pending-deletion marker prevents background
                // syncs from resurrecting it while the request is in flight.
                mark_custom_tab_deleting(&slug);
                let next = self.layout.with_untracked(|l| remove_custom_tab(l, &slug));
                self.update_and_save(next);
                spawn_local(async move {
                    match crate::api::delete_custom_tab(&slug).await {
                        Ok(_) => self
                            .add_toast
                            .run((format!("Tab \"{name}\" deleted"), ToastKind::Success)),
                        Err(e) => self.add_toast.run((
                            if e.is_empty() {
                                "Failed to delete tab".into()
                            } else {
                                e
                            },
                            ToastKind::Error,
                        )),
                    }
                    // Silent background re-sync (also restores state on failure).
                    self.load();
                    unmark_custom_tab_deleting(&slug);
                });
            }
            ConfirmAction::DeleteCategory { id, label } => {
                if let Some(next) = self.layout.with_untracked(|l| delete_category(l, &id)) {
                    self.update_and_save(next);
                    self.add_toast
                        .run((format!("Category \"{label}\" deleted"), ToastKind::Success));
                }
            }
            ConfirmAction::Reset => {
                reset_nav_layout();
                self.load();
                self.add_toast
                    .run(("Navigation reset".into(), ToastKind::Success));
            }
        }
    }
}

fn cat_rows(ed: Editor) -> Vec<(usize, NavCategory)> {
    ed.layout.get().into_iter().enumerate().collect()
}

fn cat_key(pair: &(usize, NavCategory)) -> (usize, String) {
    (pair.0, serde_json::to_string(&pair.1).unwrap_or_default())
}

const CARD_STYLE: &str = "background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); padding: 16px; display: flex; flex-direction: column; gap: 10px;";

#[component]
pub fn CustomTabsTab(add_toast: AddToast) -> impl IntoView {
    let ed = Editor {
        layout: RwSignal::new(vec![]),
        loading: RwSignal::new(true),
        editing_cat_id: RwSignal::new(None),
        editing_cat_label: RwSignal::new(String::new()),
        confirm: RwSignal::new(None),
        dragged_cat: RwSignal::new(None),
        drag_over_cat: RwSignal::new(None),
        dragged_item: RwSignal::new(None),
        drag_over_item: RwSignal::new(None),
        add_toast,
    };
    let new_tab_name = RwSignal::new(String::new());
    let new_cat_name = RwSignal::new(String::new());

    ed.load();

    let create_tab = move || {
        let name = new_tab_name.get_untracked();
        if name.trim().is_empty() {
            return;
        }
        spawn_local(async move {
            match crate::api::create_custom_tab(name.trim(), "layout").await {
                Ok(_) => {
                    new_tab_name.set(String::new());
                    add_toast.run((format!("Tab \"{name}\" created"), ToastKind::Success));
                    ed.load();
                }
                Err(e) => add_toast.run((
                    if e.is_empty() {
                        "Failed to create tab".into()
                    } else {
                        e
                    },
                    ToastKind::Error,
                )),
            }
        });
    };

    let add_category = move || {
        let name = new_cat_name.get_untracked();
        if name.trim().is_empty() {
            return;
        }
        let cat = NavCategory {
            id: format!("cat_{}", crate::dom::now_ms() as i64),
            label: name.trim().to_string(),
            items: vec![],
        };
        let label = cat.label.clone();
        let mut next = ed.layout.get_untracked();
        next.push(cat);
        new_cat_name.set(String::new());
        ed.update_and_save(next);
        add_toast.run((format!("Category \"{label}\" added"), ToastKind::Success));
    };

    view! {
        <div style="display: flex; flex-direction: column; gap: 24px;">
            // Top action cards
            <div style="display: grid; grid-template-columns: repeat(auto-fit, minmax(280px, 1fr)); gap: 16px;">
                // Create tab
                <div style=CARD_STYLE>
                    <label style=format!("{LABEL_STYLE} margin: 0px; display: flex; align-items: center; gap: 6px;")>
                        <Icon name="Zap" size=14.0 color="var(--accent)" />
                        " Create new tab"
                    </label>
                    <div style="display: flex; gap: 8px;">
                        <input
                            type="text"
                            prop:value=move || new_tab_name.get()
                            on:input=move |ev| new_tab_name.set(event_target_value(&ev))
                            on:keydown=move |e: KeyboardEvent| if e.key() == "Enter" { create_tab() }
                            placeholder="e.g. Immich Metrics"
                            style=format!("{INPUT_STYLE} flex: 1;")
                        />
                        <button
                            on:click=move |_| create_tab()
                            disabled=move || new_tab_name.with(|n| n.trim().is_empty())
                            class="btn btn-primary"
                            style="flex-shrink: 0; height: 40px;"
                        >
                            <Icon name="Plus" size=14.0 />
                            " Create tab"
                        </button>
                    </div>
                </div>

                // Create category
                <div style=CARD_STYLE>
                    <label style=format!("{LABEL_STYLE} margin: 0px; display: flex; align-items: center; gap: 6px;")>
                        <Icon name="FolderPlus" size=14.0 color="var(--accent)" />
                        " New navigation category"
                    </label>
                    <div style="display: flex; gap: 8px;">
                        <input
                            type="text"
                            prop:value=move || new_cat_name.get()
                            on:input=move |ev| new_cat_name.set(event_target_value(&ev))
                            on:keydown=move |e: KeyboardEvent| if e.key() == "Enter" { add_category() }
                            placeholder="e.g. Media Metrics"
                            style=format!("{INPUT_STYLE} flex: 1;")
                        />
                        <button
                            on:click=move |_| add_category()
                            disabled=move || new_cat_name.with(|n| n.trim().is_empty())
                            class="btn btn-secondary"
                            style="flex-shrink: 0; height: 40px;"
                        >
                            <Icon name="Plus" size=14.0 />
                            " Create category"
                        </button>
                    </div>
                </div>
            </div>

            // Header & reset button
            <div style="display: flex; align-items: center; justify-content: space-between;">
                <div>
                    <h4 style="margin: 0px; font-family: var(--font-ui); font-size: 15px; font-weight: 700; color: var(--text-primary);">
                        "Sidebar navigation & categories"
                    </h4>
                    <span style="font-size: 12px; color: var(--text-muted);">
                        "Easily reorder categories and tabs via drag & drop. Changes are applied to the sidebar immediately!"
                    </span>
                </div>
                <button
                    on:click=move |_| ed.confirm.set(Some(ConfirmAction::Reset))
                    class="btn btn-secondary"
                    style="height: 32px; padding: 0 12px; font-size: 12px; color: var(--text-muted);"
                    title="Reset to default layout"
                >
                    <Icon name="RotateCcw" size=13.0 />
                    " Restore default"
                </button>
            </div>

            // Category list
            {move || {
                if ed.loading.get() {
                    view! { <div style="font-size: 13px; color: var(--text-muted);">"Loading navigation structure..."</div> }.into_any()
                } else if ed.layout.with(|l| l.is_empty()) {
                    view! { <div style="font-size: 13px; color: var(--text-muted);">"No navigation categories found."</div> }.into_any()
                } else {
                    view! {
                        <div style="display: flex; flex-direction: column; gap: 16px;">
                            // Keyed by index + content: a category subtree is
                            // rebuilt only when its data changes, never while
                            // dragging (that would cancel the native drag).
                            <For
                                each=move || cat_rows(ed)
                                key=cat_key
                                children=move |pair| view! { <CategoryCard ed=ed cat_idx=pair.0 cat=pair.1 /> }
                            />
                        </div>
                    }.into_any()
                }
            }}

            {move || ed.confirm.get().map(|action| {
                let a = action.clone();
                view! {
                    <ConfirmDialog
                        title=action.title().to_string()
                        message=action.message()
                        confirm_label=action.confirm_label().to_string()
                        variant=action.variant().to_string()
                        on_confirm=Callback::new(move |_| {
                            ed.confirm.set(None);
                            ed.run_confirm(a.clone());
                        })
                        on_cancel=Callback::new(move |_| ed.confirm.set(None))
                    />
                }
            })}
        </div>
    }
}

#[component]
fn CategoryCard(ed: Editor, cat_idx: usize, cat: NavCategory) -> impl IntoView {
    let cat_id = StoredValue::new(cat.id.clone());
    let is_editing = Memo::new(move |_| {
        ed.editing_cat_id
            .with(|e| e.as_deref() == Some(cat_id.get_value().as_str()))
    });
    let label = cat.label.clone();
    let item_count = cat.items.len();

    let outer_style = move || {
        let over = ed.drag_over_cat.get() == Some(cat_idx);
        let dragged = ed.dragged_cat.get() == Some(cat_idx);
        format!(
            "background: var(--bg-elevated); border: {}; border-radius: var(--radius); overflow: hidden; opacity: {}; transition: border 0.15s ease, opacity 0.15s ease;",
            if over { "2px dashed var(--accent)" } else { "1px solid var(--border)" },
            if dragged { "0.4" } else { "1" }
        )
    };

    let header_label = {
        let label = label.clone();
        move || {
            if is_editing.get() {
                let input_ref = NodeRef::<leptos::html::Input>::new();
                // autoFocus
                Effect::new(move |_| {
                    if let Some(el) = input_ref.get() {
                        let _ = el.focus();
                    }
                });
                view! {
                    <div style="display: flex; align-items: center; gap: 6px; flex: 1;">
                        <input
                            node_ref=input_ref
                            type="text"
                            prop:value=move || ed.editing_cat_label.get()
                            on:input=move |ev| ed.editing_cat_label.set(event_target_value(&ev))
                            on:keydown=move |e: KeyboardEvent| if e.key() == "Enter" { ed.save_cat_rename(&cat_id.get_value()) }
                            style=format!("{INPUT_STYLE} height: 30px; font-size: 13px;")
                        />
                        <button class="btn btn-primary" style="height: 30px; padding: 0 8px;" on:click=move |_| ed.save_cat_rename(&cat_id.get_value())>
                            <Icon name="Check" size=14.0 />
                        </button>
                        <button class="btn btn-secondary" style="height: 30px; padding: 0 8px;" on:click=move |_| ed.editing_cat_id.set(None)>
                            <Icon name="X" size=14.0 />
                        </button>
                    </div>
                }
                .into_any()
            } else {
                let l2 = label.clone();
                view! {
                    <span style="font-family: var(--font-ui); font-size: 13px; font-weight: 700; color: var(--text-primary); letter-spacing: 0.04em; text-transform: uppercase;">
                        {label.clone()}
                    </span>
                    <span style="font-size: 11px; color: var(--text-muted); font-family: var(--font-mono);">
                        {tab_count_label(item_count)}
                    </span>
                    <button
                        on:click=move |e| {
                            e.stop_propagation();
                            ed.editing_cat_id.set(Some(cat_id.get_value()));
                            ed.editing_cat_label.set(l2.clone());
                        }
                        style="background: transparent; border: none; cursor: pointer; color: var(--text-muted); display: flex;"
                        title="Rename category"
                    >
                        <Icon name="Edit2" size=12.0 />
                    </button>
                }
                .into_any()
            }
        }
    };

    let items_view = if cat.items.is_empty() {
        view! {
            <div style="font-size: 12px; color: var(--text-muted); font-style: italic; padding: 8px;">
                "No tabs in this category. Drag tabs here via drag & drop."
            </div>
        }
        .into_any()
    } else {
        cat.items
            .into_iter()
            .enumerate()
            .map(|(item_idx, item)| view! { <ItemRow ed=ed cat_idx=cat_idx item_idx=item_idx item=item /> })
            .collect_view()
            .into_any()
    };

    view! {
        <div
            on:dragover=move |e: DragEvent| ed.cat_drag_over(&e, cat_idx)
            on:drop=move |e: DragEvent| {
                if ed.dragged_cat.get_untracked().is_some() {
                    ed.cat_drop(&e, cat_idx);
                } else if ed.dragged_item.get_untracked().is_some() {
                    ed.item_drop(&e, cat_idx, None);
                }
            }
            style=outer_style
        >
            // Category header (draggable for category reordering)
            <div
                draggable=move || if is_editing.get() { "false" } else { "true" }
                on:dragstart=move |e: DragEvent| ed.cat_drag_start(&e, cat_idx)
                on:dragend=move |_| ed.clear_drag()
                style=move || format!(
                    "display: flex; align-items: center; justify-content: space-between; padding: 10px 14px; background: var(--bg-hover); border-bottom: 1px solid var(--border); cursor: {};",
                    if is_editing.get() { "default" } else { "grab" }
                )
            >
                <div style="display: flex; align-items: center; gap: 8px; flex: 1;">
                    <Icon name="GripVertical" size=16.0 style="color: var(--text-muted); flex-shrink: 0; cursor: grab;" />
                    {header_label}
                </div>
                <div style="display: flex; align-items: center; gap: 4px;">
                    <button
                        on:click={
                            let label = label.clone();
                            move |e| {
                                e.stop_propagation();
                                ed.delete_category_request(cat_id.get_value(), label.clone());
                            }
                        }
                        style="background: transparent; border: none; color: var(--danger); cursor: pointer; margin-left: 6px; opacity: 0.8;"
                        title="Delete category"
                    >
                        <Icon name="Trash2" size=14.0 />
                    </button>
                </div>
            </div>

            // Items (draggable between categories and within a category)
            <div
                on:dragover=move |e: DragEvent| {
                    if ed.dragged_cat.get_untracked().is_some() {
                        ed.cat_drag_over(&e, cat_idx);
                    } else {
                        ed.item_drag_over(&e, cat_idx, None);
                    }
                }
                on:drop=move |e: DragEvent| {
                    // A category dropped onto the items area of another
                    // category must still snap into place (not be swallowed).
                    if ed.dragged_cat.get_untracked().is_some() {
                        ed.cat_drop(&e, cat_idx);
                    } else {
                        ed.item_drop(&e, cat_idx, None);
                    }
                }
                style="padding: 10px; display: flex; flex-direction: column; gap: 6px; min-height: 44px;"
            >
                {items_view}
            </div>
        </div>
    }
}

#[component]
fn ItemRow(ed: Editor, cat_idx: usize, item_idx: usize, item: NavItem) -> impl IntoView {
    let style = move || {
        let over = ed.drag_over_item.get() == Some((cat_idx, item_idx as i64));
        let dragged = ed.dragged_item.get() == Some((cat_idx, item_idx));
        format!(
            "display: flex; align-items: center; justify-content: space-between; padding: 8px 12px; background: var(--bg-base); border: {}; border-radius: var(--radius); opacity: {}; cursor: grab; transition: all 0.15s ease;",
            if over { "2px dashed var(--accent)" } else { "1px solid var(--border)" },
            if dragged { "0.4" } else { "1" }
        )
    };
    let is_custom = item.custom();
    let delete_btn = match (is_custom, item.custom_slug.clone()) {
        (true, Some(slug)) if !slug.is_empty() => {
            let name = item.label.clone();
            Some(view! {
                <button
                    on:click=move |e| {
                        e.stop_propagation();
                        ed.confirm.set(Some(ConfirmAction::DeleteTab { slug: slug.clone(), name: name.clone() }));
                    }
                    style="background: transparent; border: none; color: var(--danger); cursor: pointer; display: flex; margin-left: 4px;"
                    title="Delete tab"
                >
                    <Icon name="Trash2" size=13.0 />
                </button>
            })
        }
        _ => None,
    };

    view! {
        <div
            draggable="true"
            on:dragstart=move |e: DragEvent| ed.item_drag_start(&e, cat_idx, item_idx)
            on:dragend=move |_| ed.clear_drag()
            on:dragover=move |e: DragEvent| {
                if ed.dragged_cat.get_untracked().is_some() {
                    ed.cat_drag_over(&e, cat_idx);
                } else {
                    ed.item_drag_over(&e, cat_idx, Some(item_idx));
                }
            }
            on:drop=move |e: DragEvent| {
                // While dragging a category, item rows must not swallow the
                // drop — let the category snap in.
                if ed.dragged_cat.get_untracked().is_some() {
                    ed.cat_drop(&e, cat_idx);
                } else {
                    ed.item_drop(&e, cat_idx, Some(item_idx));
                }
            }
            style=style
        >
            <div style="display: flex; align-items: center; gap: 10px;">
                <Icon name="GripVertical" size=14.0 style="color: var(--text-muted); cursor: grab; flex-shrink: 0;" />
                <span style="font-family: var(--font-ui); font-size: 13px; font-weight: 500; color: var(--text-primary);">
                    {item.label.clone()}
                </span>
                {is_custom.then(|| view! {
                    <span style="font-size: 10px; background: var(--accent-dim); color: var(--accent); padding: 2px 6px; border-radius: 4px; font-family: var(--font-mono);">
                        "Custom"
                    </span>
                })}
                <span style="font-family: var(--font-mono); font-size: 11px; color: var(--text-muted);">
                    {item.path.clone()}
                </span>
            </div>
            <div style="display: flex; align-items: center; gap: 8px;">{delete_btn}</div>
        </div>
    }
}
