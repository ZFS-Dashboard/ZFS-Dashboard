//! Port of `pages/CustomTabPage.tsx`: a user-defined dashboard page made of
//! module widgets (add / remove / reorder in edit mode, then save the layout).

use crate::components::add_module_widget_modal::AddModuleWidgetModal;
use crate::components::module_widget_renderer::ModuleWidgetRenderer;
use crate::icons::Icon;
use crate::js::Jv;
use crate::types::{ActiveModule, ActiveModulesResponse, WidgetDefinition};
use leptos::prelude::*;
use leptos_router::hooks::use_params_map;
use serde_json::{json, Value};

// ── Pure helpers (unit tested) ───────────────────────────────────────────────

/// `handleAddWidget`: the new placement appended to the layout.
/// Layout items are kept as raw JSON so unknown fields survive a save.
fn new_placement(m: &ActiveModule, w: &WidgetDefinition, order: usize, now_ms: f64) -> Value {
    let width = if w.widget_type == "stat" || w.widget_type == "gauge" {
        "third"
    } else {
        "half"
    };
    json!({
        "id": format!("{}-{}-{}", m.id, w.key, now_ms.floor() as i64),
        "module_id": m.id,
        "widget_key": w.key,
        "title": format!("{}: {}", m.name, w.label),
        "visible": true,
        "order": order,
        "width": width,
    })
}

/// `handleMoveWidget`: swap with the neighbour; out-of-range moves are no-ops.
fn move_widget(layout: &mut [Value], index: usize, up: bool) {
    let target = if up {
        match index.checked_sub(1) {
            Some(t) => t,
            None => return,
        }
    } else {
        index + 1
    };
    if target >= layout.len() || index >= layout.len() {
        return;
    }
    layout.swap(index, target);
}

/// Props for `ModuleWidgetRenderer` derived from a placement and its widget
/// definition: (type, metrics, title, unit, color).
fn widget_props(
    item: &Value,
    def: Option<&WidgetDefinition>,
) -> (String, Vec<String>, String, Option<String>, String) {
    let widget_key = item.s("widget_key");
    let widget_type = def
        .map(|d| d.widget_type.clone())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "line".into());
    // `wDef?.metrics || [item.widget_key]` – an empty array is truthy in JS
    let metrics = def
        .map(|d| d.metrics.clone())
        .unwrap_or_else(|| vec![widget_key.clone()]);
    let title = item
        .os("title")
        .or_else(|| def.map(|d| d.label.clone()).filter(|l| !l.is_empty()))
        .unwrap_or(widget_key);
    let unit = def.and_then(|d| d.unit.clone());
    let color = def
        .and_then(|d| d.color.clone())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "var(--accent)".into());
    (widget_type, metrics, title, unit, color)
}

/// `<ModuleWidgetRenderer unit={wDef?.unit} …/>` – the optional `unit` prop
/// takes a plain `String`, so `None` means "prop omitted".
fn widget_view(
    module_id: String,
    widget_key: String,
    widget_type: String,
    metrics: Vec<String>,
    title: String,
    unit: Option<String>,
    color: String,
) -> AnyView {
    match unit {
        Some(unit) => view! {
            <ModuleWidgetRenderer
                module_id=module_id
                widget_key=widget_key
                widget_type=widget_type
                metrics=metrics
                title=title
                unit=unit
                color=color
            />
        }
        .into_any(),
        None => view! {
            <ModuleWidgetRenderer
                module_id=module_id
                widget_key=widget_key
                widget_type=widget_type
                metrics=metrics
                title=title
                color=color
            />
        }
        .into_any(),
    }
}

const BTN_SECONDARY: &str = "display: flex; align-items: center; gap: 6px; padding: 8px 14px; background: var(--bg-hover); border: 1px solid var(--border); border-radius: var(--radius); color: var(--text-primary); font-size: 12px; font-weight: 600; cursor: pointer;";

#[component]
pub fn CustomTabPage() -> impl IntoView {
    let params = use_params_map();
    let slug = Memo::new(move |_| params.with(|p| p.get("slug")).unwrap_or_default());

    let tab = RwSignal::new(None::<Value>);
    let active_modules = RwSignal::new(Vec::<ActiveModule>::new());
    let is_editing = RwSignal::new(false);
    let layout = RwSignal::new(Vec::<Value>::new());
    let show_add_modal = RwSignal::new(false);
    let loading = RwSignal::new(true);

    // loadTab on every slug change
    Effect::new(move |_| {
        let slug = slug.get();
        if slug.is_empty() {
            return;
        }
        leptos::task::spawn_local(async move {
            loading.try_set(true);
            let result: Result<(), String> = async {
                let res = crate::api::get_custom_tab(&slug).await?;
                layout.try_set(res.arr("layout"));
                tab.try_set(Some(res));
                let mods = crate::api::get_active_modules().await?;
                let mods: ActiveModulesResponse = serde_json::from_value(mods).unwrap_or_default();
                active_modules.try_set(mods.modules);
                Ok(())
            }
            .await;
            if let Err(err) = result {
                crate::dom::console_error(&format!("Failed to load tab {slug}: {err}"));
            }
            loading.try_set(false);
        });
    });

    let handle_save_layout = move |_| {
        let slug = slug.get_untracked();
        if slug.is_empty() {
            return;
        }
        let body = Value::Array(layout.get_untracked());
        leptos::task::spawn_local(async move {
            match crate::api::save_custom_tab_layout(&slug, body).await {
                Ok(_) => is_editing.set(false),
                Err(err) => crate::dom::console_error(&format!("Failed to save tab layout: {err}")),
            }
        });
    };

    let handle_add_widget = Callback::new(move |(m, w): (ActiveModule, WidgetDefinition)| {
        let p = new_placement(
            &m,
            &w,
            layout.with_untracked(|l| l.len()),
            crate::dom::now_ms(),
        );
        layout.update(|l| l.push(p));
        show_add_modal.set(false);
    });

    move || {
        if loading.get() {
            return view! {
                <div style="padding: 24px; color: var(--text-muted); font-family: var(--font-ui);">
                    "Loading custom tab..."
                </div>
            }
            .into_any();
        }
        if tab.with(|t| t.is_none()) {
            return view! {
                <div style="padding: 24px; color: var(--danger); font-family: var(--font-ui);">
                    "Custom tab not found."
                </div>
            }
            .into_any();
        }

        view! {
            <div style="padding: 24px; display: flex; flex-direction: column; gap: 20px;">
                <div style="display: flex; align-items: center; justify-content: space-between;">
                    <div>
                        <h1 style="font-family: var(--font-ui); font-size: 22px; font-weight: 700; color: var(--text-primary); margin: 0px;">
                            {move || tab.with(|t| t.as_ref().map(|t| t.s("name")).unwrap_or_default())}
                        </h1>
                        <p style="font-family: var(--font-ui); font-size: 12px; color: var(--text-muted); margin: 4px 0px 0px;">
                            "Custom modular dashboard page"
                        </p>
                    </div>

                    <div style="display: flex; gap: 10px;">
                        {move || {
                            if is_editing.get() {
                                view! {
                                    <button on:click=move |_| show_add_modal.set(true) style=BTN_SECONDARY>
                                        <Icon name="Plus" size=14.0 />
                                        " Add Widget"
                                    </button>
                                    <button
                                        on:click=handle_save_layout
                                        style="display: flex; align-items: center; gap: 6px; padding: 8px 14px; background: var(--accent); border: none; border-radius: var(--radius); color: #fff; font-size: 12px; font-weight: 600; cursor: pointer;"
                                    >
                                        <Icon name="Check" size=14.0 />
                                        " Save Layout"
                                    </button>
                                }
                                    .into_any()
                            } else {
                                view! {
                                    <button on:click=move |_| is_editing.set(true) style=BTN_SECONDARY>
                                        <Icon name="Edit2" size=14.0 />
                                        " Edit Layout"
                                    </button>
                                }
                                    .into_any()
                            }
                        }}
                    </div>
                </div>

                {move || {
                    layout
                        .with(|l| l.is_empty())
                        .then(|| {
                            view! {
                                <div style="background: var(--bg-elevated); border: 1px dashed var(--border); border-radius: var(--radius); padding: 40px; text-align: center; display: flex; flex-direction: column; align-items: center; gap: 12px;">
                                    <Icon name="Blocks" size=32.0 color="var(--text-muted)" />
                                    <div style="font-family: var(--font-ui); font-size: 14px; font-weight: 600; color: var(--text-primary);">
                                        "No widgets on this tab yet"
                                    </div>
                                    <div style="font-family: var(--font-ui); font-size: 12px; color: var(--text-muted);">
                                        "Click \"Edit Layout\" and \"Add Widget\" to add metrics charts from active modules."
                                    </div>
                                    <button
                                        on:click=move |_| {
                                            is_editing.set(true);
                                            show_add_modal.set(true);
                                        }
                                        style="display: flex; align-items: center; gap: 6px; padding: 8px 16px; margin-top: 8px; background: var(--accent); border: none; border-radius: var(--radius); color: #fff; font-size: 12px; font-weight: 600; cursor: pointer;"
                                    >
                                        <Icon name="Plus" size=14.0 />
                                        " Add First Widget"
                                    </button>
                                </div>
                            }
                        })
                }}

                <div style="display: grid; grid-template-columns: repeat(auto-fill, minmax(320px, 1fr)); gap: 16px;">
                    <For
                        each=move || layout.get()
                        key=|item| item.s("id")
                        children=move |item| {
                            let id = item.s("id");
                            let def = active_modules.with_untracked(|mods| {
                                mods.iter()
                                    .find(|m| m.id == item.s("module_id"))
                                    .and_then(|m| m.widget_schema.as_ref())
                                    .and_then(|ws| ws.iter().find(|w| w.key == item.s("widget_key")))
                                    .cloned()
                            });
                            let (widget_type, metrics, title, unit, color) = widget_props(&item, def.as_ref());
                            let id_s = StoredValue::new(id);
                            let idx = Memo::new(move |_| {
                                let id = id_s.get_value();
                                layout.with(|l| l.iter().position(|w| w.s("id") == id).unwrap_or(0))
                            });
                            let len = Memo::new(move |_| layout.with(|l| l.len()));
                            view! {
                                <div style="position: relative;">
                                    {move || {
                                        is_editing
                                            .get()
                                            .then(|| {
                                                view! {
                                                    <div style="position: absolute; top: 8px; right: 8px; z-index: 10; display: flex; gap: 4px; background: rgba(0,0,0,0.7); padding: 4px; border-radius: 6px; border: 1px solid var(--border);">
                                                        <button
                                                            on:click=move |_| layout.update(|l| move_widget(l, idx.get_untracked(), true))
                                                            disabled=move || idx.get() == 0
                                                            style=move || format!("background: none; border: none; color: #fff; cursor: pointer; opacity: {};", if idx.get() == 0 { "0.3" } else { "1" })
                                                        >
                                                            <Icon name="ArrowUp" size=12.0 />
                                                        </button>
                                                        <button
                                                            on:click=move |_| layout.update(|l| move_widget(l, idx.get_untracked(), false))
                                                            disabled=move || idx.get() + 1 == len.get()
                                                            style=move || format!("background: none; border: none; color: #fff; cursor: pointer; opacity: {};", if idx.get() + 1 == len.get() { "0.3" } else { "1" })
                                                        >
                                                            <Icon name="ArrowDown" size=12.0 />
                                                        </button>
                                                        <button
                                                            on:click=move |_| {
                                                                let id = id_s.get_value();
                                                                layout.update(|l| l.retain(|w| w.s("id") != id));
                                                            }
                                                            style="background: none; border: none; color: var(--danger); cursor: pointer;"
                                                        >
                                                            <Icon name="Trash2" size=12.0 />
                                                        </button>
                                                    </div>
                                                }
                                            })
                                    }}

                                    {widget_view(
                                        item.s("module_id"),
                                        item.s("widget_key"),
                                        widget_type,
                                        metrics,
                                        title,
                                        unit,
                                        color,
                                    )}
                                </div>
                            }
                        }
                    />
                </div>

                <AddModuleWidgetModal
                    is_open=show_add_modal
                    on_close=Callback::new(move |_| show_add_modal.set(false))
                    on_select_widget=handle_add_widget
                />
            </div>
        }
        .into_any()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wdef(t: &str) -> WidgetDefinition {
        WidgetDefinition {
            key: "bw".into(),
            label: "Bandwidth".into(),
            widget_type: t.into(),
            metrics: vec!["bandwidth".into()],
            unit: Some("MB/s".into()),
            ..Default::default()
        }
    }

    fn module() -> ActiveModule {
        ActiveModule {
            id: "plex".into(),
            name: "Plex Monitor".into(),
            ..Default::default()
        }
    }

    #[test]
    fn new_placement_fields_and_width() {
        let p = new_placement(&module(), &wdef("line"), 3, 1_700_000_000_123.0);
        assert_eq!(
            p,
            json!({
                "id": "plex-bw-1700000000123",
                "module_id": "plex",
                "widget_key": "bw",
                "title": "Plex Monitor: Bandwidth",
                "visible": true,
                "order": 3,
                "width": "half",
            })
        );
        assert_eq!(
            new_placement(&module(), &wdef("stat"), 0, 1.0)["width"],
            "third"
        );
        assert_eq!(
            new_placement(&module(), &wdef("gauge"), 0, 1.0)["width"],
            "third"
        );
        assert_eq!(
            new_placement(&module(), &wdef("bar"), 0, 1.0)["width"],
            "half"
        );
    }

    #[test]
    fn move_widget_swaps_and_ignores_bounds() {
        let mut l = vec![json!({"id":"a"}), json!({"id":"b"}), json!({"id":"c"})];
        move_widget(&mut l, 0, true);
        move_widget(&mut l, 2, false);
        assert_eq!(
            l.iter().map(|v| v.s("id")).collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        move_widget(&mut l, 0, false);
        assert_eq!(
            l.iter().map(|v| v.s("id")).collect::<Vec<_>>(),
            ["b", "a", "c"]
        );
        move_widget(&mut l, 2, true);
        assert_eq!(
            l.iter().map(|v| v.s("id")).collect::<Vec<_>>(),
            ["b", "c", "a"]
        );
    }

    #[test]
    fn widget_props_fallbacks() {
        let item = json!({"id":"x","module_id":"plex","widget_key":"bw"});
        let (t, m, title, unit, color) = widget_props(&item, None);
        assert_eq!(t, "line");
        assert_eq!(m, vec!["bw".to_string()]);
        assert_eq!(title, "bw");
        assert_eq!(unit, None);
        assert_eq!(color, "var(--accent)");

        let mut d = wdef("bar");
        d.color = Some("#f59e0b".into());
        let (t, m, title, unit, color) = widget_props(&item, Some(&d));
        assert_eq!(t, "bar");
        assert_eq!(m, vec!["bandwidth".to_string()]);
        assert_eq!(title, "Bandwidth");
        assert_eq!(unit.as_deref(), Some("MB/s"));
        assert_eq!(color, "#f59e0b");

        let item = json!({"id":"x","module_id":"plex","widget_key":"bw","title":"Custom"});
        assert_eq!(widget_props(&item, Some(&d)).2, "Custom");
    }
}
