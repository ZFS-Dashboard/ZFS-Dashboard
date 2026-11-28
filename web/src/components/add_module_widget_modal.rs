//! Port of `components/AddModuleWidgetModal.tsx`: a searchable picker of the
//! widgets declared by all active modules.

use crate::components::common::Modal;
use crate::dom::set_target_styles;
use crate::icons::Icon;
use crate::types::{ActiveModule, ActiveModulesResponse, WidgetDefinition};
use leptos::prelude::*;

/// Grafana-style accent color per widget visualization type.
pub(crate) fn widget_type_color(widget_type: &str) -> &'static str {
    match widget_type {
        "gauge" => "var(--warning)",
        "stat" => "var(--success)",
        "bar" => "var(--accent)",
        _ => "var(--info)",
    }
}

/// Lucide icon name per widget visualization type.
pub(crate) fn widget_type_icon(widget_type: &str) -> &'static str {
    match widget_type {
        "gauge" => "Gauge",
        "stat" => "Hash",
        "bar" => "BarChart3",
        _ => "LineChart",
    }
}

/// Modules with their widgets filtered by the search query (`widgetPickerModules`).
/// Without a query every module is kept (even ones without widgets).
pub(crate) fn filter_widget_picker(
    modules: &[ActiveModule],
    search: &str,
) -> Vec<(ActiveModule, Vec<WidgetDefinition>)> {
    let q = search.trim().to_lowercase();
    modules
        .iter()
        .map(|m| {
            let widgets = m
                .widget_schema
                .as_deref()
                .unwrap_or_default()
                .iter()
                .filter(|w| {
                    q.is_empty()
                        || w.label.to_lowercase().contains(&q)
                        || w.widget_type.to_lowercase().contains(&q)
                        || m.name.to_lowercase().contains(&q)
                        || w.metrics.iter().any(|x| x.to_lowercase().contains(&q))
                })
                .cloned()
                .collect::<Vec<_>>();
            (m.clone(), widgets)
        })
        .filter(|(_, w)| q.is_empty() || !w.is_empty())
        .collect()
}

/// Sum of all declared widgets (`totalAvailableWidgets`).
pub(crate) fn total_widgets(modules: &[ActiveModule]) -> usize {
    modules
        .iter()
        .map(|m| m.widget_schema.as_ref().map_or(0, |w| w.len()))
        .sum()
}

const CHIP: &str = "background: var(--bg-base); border: 1px solid var(--border); border-radius: 3px; padding: 1px 5px;";

/// Modal listing the widgets of all active modules.
#[component]
pub fn AddModuleWidgetModal(
    #[prop(into)] is_open: Signal<bool>,
    #[prop(into)] on_close: Callback<()>,
    #[prop(into)] on_select_widget: Callback<(ActiveModule, WidgetDefinition)>,
) -> impl IntoView {
    let active_modules = RwSignal::new(Vec::<ActiveModule>::new());
    let widget_search = RwSignal::new(String::new());
    let loading = RwSignal::new(false);
    // Bumped whenever `is_open` changes; a stale load (cancelled) is ignored.
    let generation = StoredValue::new(0u64);

    Effect::new(move |_| {
        let open = is_open.get();
        generation.update_value(|g| *g += 1);
        if !open {
            widget_search.set(String::new());
            return;
        }
        let my_gen = generation.get_value();
        loading.set(true);
        leptos::task::spawn_local(async move {
            let res = crate::module_cache::get_active_modules_cached(false).await;
            let cancelled = generation.try_get_value() != Some(my_gen);
            match res {
                Ok(v) => {
                    if !cancelled {
                        let r: ActiveModulesResponse =
                            serde_json::from_value(v).unwrap_or_default();
                        active_modules.try_set(r.modules);
                    }
                }
                Err(err) => crate::dom::console_warn(&format!(
                    "Failed to load active modules for widget picker: {err}"
                )),
            }
            if !cancelled {
                loading.try_set(false);
            }
        });
    });

    let picker = Memo::new(move |_| {
        active_modules.with(|m| widget_search.with(|q| filter_widget_picker(m, q)))
    });
    let total = Memo::new(move |_| active_modules.with(|m| total_widgets(m)));

    move || {
        if !is_open.get() {
            return None;
        }
        let input_ref = NodeRef::<leptos::html::Input>::new();
        // React `autoFocus`
        Effect::new(move |_| {
            if let Some(el) = input_ref.get() {
                let _ = el.focus();
            }
        });
        Some(view! {
            <Modal title="Add module widget" on_close=on_close max_width=560.0>
                <div style="display: flex; flex-direction: column; gap: 16px;">
                    <div style="position: relative;">
                        <Icon
                            name="Search"
                            size=14.0
                            style="position: absolute; left: 11px; top: 50%; transform: translateY(-50%); color: var(--text-muted); pointer-events: none;"
                        />
                        <input
                            node_ref=input_ref
                            type="text"
                            class="input"
                            placeholder="Search modules or metrics…"
                            prop:value=move || widget_search.get()
                            on:input=move |ev| widget_search.set(event_target_value(&ev))
                            style="padding-left: 34px; width: 100%;"
                        />
                    </div>

                    {move || {
                        if loading.get() {
                            view! {
                                <div style="padding: 24px 0px; text-align: center; color: var(--text-muted); font-family: var(--font-ui); font-size: 13px;">
                                    "Loading modules…"
                                </div>
                            }
                                .into_any()
                        } else if total.get() == 0 {
                            view! {
                                <div style="background: var(--bg-elevated); border: 1px dashed var(--border); border-radius: var(--radius); padding: 32px; text-align: center; display: flex; flex-direction: column; align-items: center; gap: 10px;">
                                    <Icon name="Blocks" size=28.0 color="var(--text-muted)" />
                                    <div style="font-family: var(--font-ui); font-size: 13px; font-weight: 600; color: var(--text-primary);">
                                        "No module widgets available"
                                    </div>
                                    <div style="font-family: var(--font-ui); font-size: 12px; color: var(--text-muted); max-width: 360px; line-height: 1.5;">
                                        "Install community modules in the Module Store to add custom charts, stat cards, and visualizations here."
                                    </div>
                                </div>
                            }
                                .into_any()
                        } else {
                            view! {
                                <div style="display: flex; flex-direction: column; gap: 14px; max-height: 420px; overflow-y: auto; padding-right: 4px;">
                                    {move || {
                                        picker
                                            .get()
                                            .into_iter()
                                            .map(|(m, widgets)| module_group(m, widgets, on_select_widget, on_close))
                                            .collect_view()
                                    }}
                                </div>
                            }
                                .into_any()
                        }
                    }}
                </div>
            </Modal>
        })
    }
}

/// One module section of the picker (header + widget buttons).
fn module_group(
    m: ActiveModule,
    widgets: Vec<WidgetDefinition>,
    on_select_widget: Callback<(ActiveModule, WidgetDefinition)>,
    on_close: Callback<()>,
) -> impl IntoView {
    let declares_none = m.widget_schema.as_ref().is_none_or(|w| w.is_empty());
    let count = widgets.len();
    let name = m.name.clone();
    let body = if declares_none {
        Some(
            view! {
                <div style="font-family: var(--font-ui); font-size: 11px; color: var(--text-muted); font-style: italic; padding: 4px 2px;">
                    "No widgets declared in manifest."
                </div>
            }
            .into_any(),
        )
    } else if widgets.is_empty() {
        None
    } else {
        Some(
            view! {
                <div style="display: flex; flex-direction: column; gap: 6px;">
                    {widgets
                        .into_iter()
                        .map(|w| widget_button(m.clone(), w, on_select_widget, on_close))
                        .collect_view()}
                </div>
            }
            .into_any(),
        )
    };
    view! {
        <div style="display: flex; flex-direction: column; gap: 8px;">
            <div style="display: flex; align-items: center; gap: 8px; padding-bottom: 2px; border-bottom: 1px solid var(--border-subtle);">
                <Icon name="Package" size=13.0 style="color: var(--accent);" />
                <span style="font-family: var(--font-ui); font-size: 12px; font-weight: 700; color: var(--text-primary);">
                    {name}
                </span>
                <span style="font-family: var(--font-mono); font-size: 10px; color: var(--text-muted);">
                    {format!("({count})")}
                </span>
            </div>
            {body}
        </div>
    }
}

fn widget_button(
    m: ActiveModule,
    w: WidgetDefinition,
    on_select_widget: Callback<(ActiveModule, WidgetDefinition)>,
    on_close: Callback<()>,
) -> impl IntoView {
    let color = widget_type_color(&w.widget_type);
    let icon = widget_type_icon(&w.widget_type);
    let label = w.label.clone();
    let wtype = w.widget_type.clone();
    let metrics = w.metrics.clone();
    let selected = StoredValue::new((m, w));
    view! {
        <button
            on:click=move |_| {
                on_select_widget.run(selected.get_value());
                on_close.run(());
            }
            style="display: flex; align-items: center; gap: 12px; text-align: left; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); padding: 10px 12px; cursor: pointer; transition: border-color 0.12s ease, background 0.12s ease;"
            on:mouseenter=move |ev| {
                set_target_styles(&ev, &[("border-color", "var(--accent-mid)"), ("background", "var(--bg-hover)")])
            }
            on:mouseleave=move |ev| {
                set_target_styles(&ev, &[("border-color", "var(--border)"), ("background", "var(--bg-elevated)")])
            }
        >
            <div style="width: 34px; height: 34px; border-radius: var(--radius); flex-shrink: 0; background: var(--bg-base); border: 1px solid var(--border); display: flex; align-items: center; justify-content: center;">
                <Icon name=icon size=15.0 style=format!("color: {color};") />
            </div>
            <div style="flex: 1; min-width: 0px;">
                <div style="font-family: var(--font-ui); font-size: 13px; font-weight: 600; color: var(--text-primary);">
                    {label}
                </div>
                <div style="display: flex; align-items: center; gap: 6px; margin-top: 4px; flex-wrap: wrap;">
                    <span style=format!("font-family: var(--font-ui); font-size: 9px; font-weight: 800; text-transform: uppercase; letter-spacing: 0.05em; color: {color}; {CHIP}")>
                        {wtype}
                    </span>
                    {metrics
                        .into_iter()
                        .map(|x| {
                            view! {
                                <span style=format!("font-family: var(--font-mono); font-size: 10px; color: var(--text-muted); {CHIP}")>
                                    {x}
                                </span>
                            }
                        })
                        .collect_view()}
                </div>
            </div>
            <div style="width: 26px; height: 26px; border-radius: var(--radius); flex-shrink: 0; background: var(--accent-dim); border: 1px solid var(--accent-mid); display: flex; align-items: center; justify-content: center;">
                <Icon name="Plus" size=13.0 style="color: var(--accent);" />
            </div>
        </button>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(key: &str, label: &str, t: &str, metrics: &[&str]) -> WidgetDefinition {
        WidgetDefinition {
            key: key.into(),
            label: label.into(),
            widget_type: t.into(),
            metrics: metrics.iter().map(|m| m.to_string()).collect(),
            ..Default::default()
        }
    }

    fn mods() -> Vec<ActiveModule> {
        vec![
            ActiveModule {
                id: "plex".into(),
                name: "Plex Monitor".into(),
                widget_schema: Some(vec![
                    w("streams", "Active Streams", "stat", &["active_streams"]),
                    w("bw", "Bandwidth", "line", &["bandwidth"]),
                ]),
                ..Default::default()
            },
            ActiveModule {
                id: "ups".into(),
                name: "UPS".into(),
                widget_schema: Some(vec![w("load", "Load", "gauge", &["load_pct"])]),
                ..Default::default()
            },
            ActiveModule {
                id: "empty".into(),
                name: "Empty".into(),
                ..Default::default()
            },
        ]
    }

    #[test]
    fn picker_without_query_keeps_all_modules() {
        let r = filter_widget_picker(&mods(), "  ");
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].1.len(), 2);
        assert!(r[2].1.is_empty());
        assert_eq!(total_widgets(&mods()), 3);
    }

    #[test]
    fn picker_filters_by_label_type_module_and_metric() {
        let ids = |q: &str| {
            filter_widget_picker(&mods(), q)
                .into_iter()
                .map(|(m, ws)| (m.id, ws.into_iter().map(|w| w.key).collect::<Vec<_>>()))
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("BAND"), vec![("plex".into(), vec!["bw".to_string()])]);
        assert_eq!(ids("gauge"), vec![("ups".into(), vec!["load".to_string()])]);
        assert_eq!(
            ids("plex"),
            vec![("plex".into(), vec!["streams".to_string(), "bw".to_string()])]
        );
        assert_eq!(
            ids("load_pct"),
            vec![("ups".into(), vec!["load".to_string()])]
        );
        assert!(ids("nothing").is_empty());
    }

    #[test]
    fn type_colors_and_icons() {
        assert_eq!(widget_type_color("gauge"), "var(--warning)");
        assert_eq!(widget_type_color("stat"), "var(--success)");
        assert_eq!(widget_type_color("bar"), "var(--accent)");
        assert_eq!(widget_type_color("table"), "var(--info)");
        assert_eq!(widget_type_icon("line"), "LineChart");
        assert_eq!(widget_type_icon("bar"), "BarChart3");
    }
}
