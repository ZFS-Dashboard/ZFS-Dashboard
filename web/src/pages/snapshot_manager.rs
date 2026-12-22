//! Snapshot manager page — port of `components/SnapshotManager.tsx`.
//!
//! Create (optionally recursive), delete, bulk delete and rollback ZFS
//! snapshots; filter by name and by the selected pool; "Load more" paging.

use crate::api;
use crate::dom::{format_unix_timestamp, ls_get, set_target_styles};
use crate::format::format_bytes_dec;
use crate::icons::Icon;
use crate::js::{js_number, js_parse_int, js_truthy, Jv};
use crate::state::{use_app, use_is_mobile};
use crate::types::ZfsPool;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::Value;
use std::collections::BTreeSet;
use std::time::Duration;

const PAGE_SIZE: usize = 15;

const SELECT_STYLE: &str = "width: 100%; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: 6px; padding: 10px 14px; font-size: 13px; color: var(--text-primary); font-family: var(--font-ui); outline: none; cursor: pointer;";
const INPUT_STYLE: &str = "width: 100%; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: 6px; padding: 10px 14px; font-size: 13px; color: var(--text-primary); font-family: var(--font-mono); outline: none; box-sizing: border-box;";
const ACTION_BTN: &str = "width: 30px; height: 30px; display: flex; align-items: center; justify-content: center; background: transparent; border: 1px solid var(--border); border-radius: 6px; cursor: pointer; color: var(--text-muted); transition: all 0.12s;";

// ── Pure helpers ─────────────────────────────────────────────────────────────

/// `buildDefaultSnapName(dataset)` with the (local) date passed in.
pub fn build_default_snap_name(dataset: &str, year: i32, month: u32, day: u32) -> String {
    format!("{}-{year}-{month:02}-{day:02}", dataset.replace('/', "-"))
}

/// `effectivePool`: the selected pool if it exists (multi-pool), else the first pool.
pub fn effective_pool(pool_names: &[String], selected: &str) -> String {
    let first = pool_names.first().cloned().unwrap_or_default();
    if pool_names.len() > 1 && !selected.is_empty() && pool_names.iter().any(|p| p == selected) {
        selected.to_string()
    } else {
        first
    }
}

/// The snapshot's `name` when it is truthy (`s.name?.…`).
fn snap_name_field(s: &Value) -> Option<String> {
    js_truthy(s.g("name")).then(|| s.s("name"))
}

/// Dataset part of a snapshot name (`name.split('@')[0]`).
pub fn dataset_of(full: &str) -> &str {
    full.split('@').next().unwrap_or("")
}

/// Snapshot part of a snapshot name (`name.split('@').pop()`).
pub fn snapshot_part(full: &str) -> &str {
    full.rsplit('@').next().unwrap_or("")
}

/// `filtered`: search by name (case-insensitive), then by pool when multi-pool.
pub fn filter_snapshots(
    snapshots: &[Value],
    search: &str,
    multi_pool: bool,
    effective_pool: &str,
) -> Vec<Value> {
    let q = search.to_lowercase();
    snapshots
        .iter()
        .filter(|s| snap_name_field(s).is_some_and(|n| n.to_lowercase().contains(&q)))
        .filter(|s| {
            if !multi_pool || effective_pool.is_empty() {
                return true;
            }
            let name = snap_name_field(s).unwrap_or_default();
            let ds = dataset_of(&name);
            ds == effective_pool || ds.starts_with(&format!("{effective_pool}/"))
        })
        .cloned()
        .collect()
}

/// `datasetOptions`: unique dataset names from datasets + snapshots, sorted.
pub fn dataset_options(snapshots: &[Value], datasets: &[String]) -> Vec<String> {
    let mut set: BTreeSet<String> = datasets.iter().cloned().collect();
    for s in snapshots {
        if let Some(n) = snap_name_field(s) {
            let ds = dataset_of(&n);
            if !ds.is_empty() {
                set.insert(ds.to_string());
            }
        }
    }
    // JS `.sort()` compares UTF-16 code units; identical to byte order for
    // the ASCII names ZFS allows.
    set.into_iter().collect()
}

/// `datasetOptionsByPool`: options grouped by pool (None when there are no pools).
pub fn group_by_pool(pools: &[String], options: &[String]) -> Option<Vec<(String, Vec<String>)>> {
    if pools.is_empty() {
        return None;
    }
    Some(
        pools
            .iter()
            .map(|p| {
                let prefix = format!("{p}/");
                let children = options
                    .iter()
                    .filter(|n| *n == p || n.starts_with(&prefix))
                    .cloned()
                    .collect::<Vec<_>>();
                (p.clone(), children)
            })
            .filter(|(_, c)| !c.is_empty())
            .collect(),
    )
}

/// "Used" column: `Number(used) > 0 ? formatBytes(used, 2) : used || '0 B'`.
pub fn used_label(snap: &Value) -> String {
    let n = js_number(snap.g("used"));
    if n > 0.0 {
        format_bytes_dec(n, 2)
    } else if snap.t("used") {
        snap.s("used")
    } else {
        "0 B".into()
    }
}

/// `formatUnixTimestamp` input coercion (`parseInt` for strings).
fn creation_secs(v: &Value) -> f64 {
    match v {
        Value::String(_) => js_parse_int(v),
        _ => js_number(v),
    }
}

fn plural(n: usize) -> &'static str {
    if n != 1 {
        "s"
    } else {
        ""
    }
}

fn today_default_name(dataset: &str) -> String {
    let d = js_sys::Date::new_0();
    build_default_snap_name(
        dataset,
        d.get_full_year() as i32,
        d.get_month() + 1,
        d.get_date(),
    )
}

// ── Sub-components ───────────────────────────────────────────────────────────

/// Page-local modal (z-index 200, unlike the shared `Modal`).
#[component]
fn SnapModal(
    title: &'static str,
    #[prop(into)] on_close: Callback<()>,
    children: Children,
) -> impl IntoView {
    view! {
        <div
            class="fx-fade-in"
            style="position: fixed; inset: 0px; z-index: 200; display: flex; align-items: center; justify-content: center; padding: 16px; background: rgba(0,0,0,0.72); backdrop-filter: blur(6px);"
            on:click=move |_| on_close.run(())
        >
            <div
                class="card fx-modal-in"
                style="width: 100%; max-width: 440px; padding: 28px; border-radius: 14px; box-shadow: 0 8px 40px rgba(0,0,0,0.4);"
                on:click=move |ev| ev.stop_propagation()
            >
                <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 24px;">
                    <h3 style="font-size: 16px; font-weight: 700; color: var(--text-primary); font-family: var(--font-ui); margin: 0px;">
                        {title}
                    </h3>
                    <button
                        on:click=move |_| on_close.run(())
                        style="width: 28px; height: 28px; border-radius: 6px; background: transparent; border: 1px solid var(--border); display: flex; align-items: center; justify-content: center; cursor: pointer; color: var(--text-muted);"
                    >
                        <Icon name="X" size=14.0 />
                    </button>
                </div>
                {children()}
            </div>
        </div>
    }
}

#[component]
fn Field(label: &'static str, children: Children) -> impl IntoView {
    view! {
        <div>
            <div style="font-size: 10px; font-weight: 700; letter-spacing: 0.1em; text-transform: uppercase; color: var(--text-muted); font-family: var(--font-ui); margin-bottom: 8px;">
                {label}
            </div>
            {children()}
        </div>
    }
}

/// Compact pool selector shown in the header (tabs for ≤ 4 pools, else a select).
#[component]
fn PoolSelector(
    #[prop(into)] pools: Signal<Vec<ZfsPool>>,
    #[prop(into)] selected: Signal<String>,
    #[prop(into)] on_select: Callback<String>,
) -> impl IntoView {
    move || {
        let list = pools.get();
        if list.len() <= 1 {
            return ().into_any();
        }
        if list.len() > 4 {
            return view! {
                <select
                    on:change=move |ev| on_select.run(event_target_value(&ev))
                    style="height: 32px; padding: 0 28px 0 10px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); font-size: 12px; font-family: var(--font-mono); font-weight: 600; color: var(--accent); cursor: pointer; outline: none;"
                >
                    {list
                        .into_iter()
                        .map(|p| {
                            let n = p.name.clone();
                            let n2 = p.name.clone();
                            view! {
                                <option value=p.name.clone() prop:selected=move || selected.get() == n>
                                    {n2}
                                </option>
                            }
                        })
                        .collect_view()}
                </select>
            }
            .into_any();
        }
        view! {
            <div style="display: flex; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); overflow: hidden;">
                {list
                    .into_iter()
                    .map(|p| {
                        let name = p.name.clone();
                        let name_c = name.clone();
                        let active = Memo::new(move |_| selected.get() == name);
                        let dot = match p.health.as_str() {
                            "ONLINE" => "var(--success)",
                            "DEGRADED" => "var(--warning)",
                            _ => "var(--danger)",
                        };
                        view! {
                            <button
                                on:click=move |_| on_select.run(name_c.clone())
                                style=move || {
                                    let a = active.get();
                                    format!(
                                        "height: 32px; padding: 0 14px; border: none; background: {}; color: {}; font-size: 11px; font-family: var(--font-mono); font-weight: 600; letter-spacing: 0.04em; cursor: pointer; transition: all 0.12s; border-bottom: 2px solid {}; border-right: 1px solid var(--border); display: flex; align-items: center; gap: 6px;",
                                        if a { "var(--accent-dim)" } else { "transparent" },
                                        if a { "var(--accent)" } else { "var(--text-muted)" },
                                        if a { "var(--accent)" } else { "transparent" },
                                    )
                                }
                            >
                                <span style=format!(
                                    "width: 5px; height: 5px; border-radius: 50%; background: {dot}; display: inline-block; flex-shrink: 0;",
                                )></span>
                                {p.name.clone()}
                            </button>
                        }
                    })
                    .collect_view()}
            </div>
        }
        .into_any()
    }
}

// ── Main component ───────────────────────────────────────────────────────────

#[component]
pub fn SnapshotManager() -> impl IntoView {
    let app = use_app();
    let is_mobile = use_is_mobile();

    let search = RwSignal::new(String::new());
    let show_create = RwSignal::new(false);
    let create_dataset = RwSignal::new(String::new());
    let create_name = RwSignal::new(String::new());
    let create_recursive = RwSignal::new(false);
    let creating = RwSignal::new(false);
    let delete_target = RwSignal::new(None::<String>);
    let deleting = RwSignal::new(false);
    let rollback_target = RwSignal::new(None::<String>);
    let rolling = RwSignal::new(false);
    // (message, is_success)
    let toast = RwSignal::new(None::<(String, bool)>);
    // Insertion-ordered set (like the JS `Set`).
    let selected = RwSignal::new(Vec::<String>::new());
    let bulk_deleting = RwSignal::new(false);
    let visible_count = RwSignal::new(PAGE_SIZE);

    let show_toast = move |msg: String, ok: bool| {
        toast.set(Some((msg, ok)));
        set_timeout(move || toast.set(None), Duration::from_millis(3500));
    };

    let pool_names = Memo::new(move |_| {
        app.pools
            .with(|p| p.iter().map(|p| p.name.clone()).collect::<Vec<_>>())
    });
    let multi_pool = Memo::new(move |_| pool_names.with(|p| p.len() > 1));
    let eff_pool = Memo::new(move |_| {
        let sel = app.selected_pool.get();
        pool_names.with(|p| effective_pool(p, &sel))
    });

    let filtered = Memo::new(move |_| {
        let q = search.get();
        let multi = multi_pool.get();
        let eff = eff_pool.get();
        app.snapshots.with(|s| filter_snapshots(s, &q, multi, &eff))
    });

    // Reset visible count when the search changes.
    Effect::new(move |_| {
        search.track();
        visible_count.set(PAGE_SIZE);
    });

    let visible_snaps = Memo::new(move |_| {
        let n = visible_count.get();
        filtered.with(|f| f.iter().take(n).cloned().collect::<Vec<_>>())
    });

    let ds_options = Memo::new(move |_| {
        let ds = app
            .datasets
            .with(|d| d.iter().map(|d| d.name.clone()).collect::<Vec<_>>());
        app.snapshots.with(|s| dataset_options(s, &ds))
    });
    let ds_groups =
        Memo::new(move |_| pool_names.with(|p| ds_options.with(|o| group_by_pool(p, o))));

    let open_create_for = move |dataset: String| {
        create_name.set(today_default_name(&dataset));
        create_dataset.set(dataset);
        show_create.set(true);
    };
    let open_create_default = move || {
        let d = ds_options.with(|o| o.first().cloned().unwrap_or_default());
        create_name.set(if d.is_empty() {
            String::new()
        } else {
            today_default_name(&d)
        });
        create_dataset.set(d);
        show_create.set(true);
    };

    let handle_create = move || {
        let ds = create_dataset.get_untracked();
        let name = create_name.get_untracked();
        if ds.is_empty() || name.trim().is_empty() {
            return;
        }
        creating.set(true);
        let recursive = create_recursive.get_untracked();
        spawn_local(async move {
            match api::create_snapshot(&format!("{ds}@{}", name.trim()), recursive).await {
                Ok(_) => {
                    show_toast(format!("Snapshot \"{name}\" created"), true);
                    show_create.set(false);
                    create_name.set(String::new());
                    create_recursive.set(false);
                    app.refresh();
                }
                Err(e) => show_toast(
                    if e.is_empty() {
                        "Failed to create snapshot".into()
                    } else {
                        e
                    },
                    false,
                ),
            }
            creating.set(false);
        });
    };

    let handle_delete = move || {
        let Some(target) = delete_target.get_untracked() else {
            return;
        };
        deleting.set(true);
        spawn_local(async move {
            match api::delete_snapshot(&target).await {
                Ok(_) => {
                    show_toast("Snapshot deleted".into(), true);
                    delete_target.set(None);
                    app.refresh();
                }
                Err(e) => show_toast(
                    if e.is_empty() {
                        "Failed to delete snapshot".into()
                    } else {
                        e
                    },
                    false,
                ),
            }
            deleting.set(false);
        });
    };

    let handle_rollback = move || {
        let Some(target) = rollback_target.get_untracked() else {
            return;
        };
        rolling.set(true);
        spawn_local(async move {
            // The old UI called `rollbackSnapshot(name)` → force defaults to false.
            match api::rollback_snapshot(&target, false).await {
                Ok(_) => {
                    show_toast(
                        format!("Rolled back to \"{}\"", snapshot_part(&target)),
                        true,
                    );
                    rollback_target.set(None);
                    app.refresh();
                }
                Err(e) => show_toast(
                    if e.is_empty() {
                        "Rollback failed".into()
                    } else {
                        e
                    },
                    false,
                ),
            }
            rolling.set(false);
        });
    };

    let toggle_select = move |name: String| {
        selected.update(|s| {
            if let Some(i) = s.iter().position(|x| *x == name) {
                s.remove(i);
            } else {
                s.push(name);
            }
        });
    };
    let toggle_select_all = move || {
        let n = filtered.with(|f| f.len());
        if selected.with(|s| s.len()) == n {
            selected.set(vec![]);
        } else {
            let mut names: Vec<String> = Vec::new();
            for f in filtered.get_untracked() {
                let n = f.s("name");
                if !names.contains(&n) {
                    names.push(n);
                }
            }
            selected.set(names);
        }
    };

    let handle_bulk_delete = move || {
        bulk_deleting.set(true);
        let names = selected.get_untracked();
        spawn_local(async move {
            let mut deleted = 0usize;
            for name in names {
                if api::delete_snapshot(&name).await.is_ok() {
                    deleted += 1;
                }
            }
            show_toast(
                format!("{deleted} snapshot{} deleted", plural(deleted)),
                true,
            );
            selected.set(vec![]);
            bulk_deleting.set(false);
            app.refresh();
        });
    };

    let all_selected = Memo::new(move |_| {
        let n = filtered.with(|f| f.len());
        n > 0 && selected.with(|s| s.len()) == n
    });

    let anim_enabled = ls_get("page_animations").as_deref() != Some("false");
    let total = Memo::new(move |_| app.snapshots.with(|s| s.len()));

    // ── Modals ──
    let create_modal = move || {
        show_create.get().then(|| {
            view! {
                <SnapModal title="Create Snapshot" on_close=move |_| show_create.set(false)>
                    <div style="display: flex; flex-direction: column; gap: 20px;">
                        <Field label="Dataset">
                            <select
                                on:change=move |ev| {
                                    let v = event_target_value(&ev);
                                    create_name.set(today_default_name(&v));
                                    create_dataset.set(v);
                                }
                                style=SELECT_STYLE
                            >
                                <option value="" prop:selected=move || create_dataset.get().is_empty()>
                                    "Select dataset…"
                                </option>
                                {move || {
                                    let opt = |d: String| {
                                        let d2 = d.clone();
                                        let d3 = d.clone();
                                        view! {
                                            <option value=d prop:selected=move || create_dataset.get() == d2>
                                                {d3}
                                            </option>
                                        }
                                    };
                                    match ds_groups.get() {
                                        Some(groups) => groups
                                            .into_iter()
                                            .map(|(pool, children)| {
                                                view! {
                                                    <optgroup label=format!("── {pool} ──")>
                                                        {children.into_iter().map(opt).collect_view()}
                                                    </optgroup>
                                                }
                                            })
                                            .collect_view()
                                            .into_any(),
                                        None => ds_options.get().into_iter().map(opt).collect_view().into_any(),
                                    }
                                }}
                            </select>
                        </Field>

                        <Field label="Snapshot name">
                            <input
                                type="text"
                                placeholder="e.g. tank-data-2024-04-25"
                                prop:value=move || create_name.get()
                                on:input=move |ev| create_name.set(event_target_value(&ev))
                                on:keydown=move |ev| {
                                    if ev.key() == "Enter" {
                                        handle_create();
                                    }
                                }
                                style=INPUT_STYLE
                            />
                            {move || {
                                let ds = create_dataset.get();
                                let n = create_name.get();
                                (!ds.is_empty() && !n.is_empty()).then(|| view! {
                                    <p style="margin-top: 6px; font-size: 11px; font-family: var(--font-mono); color: var(--accent); opacity: 0.7;">
                                        {format!("{ds}@{n}")}
                                    </p>
                                })
                            }}
                        </Field>

                        <label style="display: flex; align-items: center; gap: 12px; cursor: pointer;">
                            <div
                                on:click=move |_| create_recursive.update(|v| *v = !*v)
                                style=move || format!(
                                    "width: 40px; height: 22px; border-radius: 11px; background: {}; border: 1px solid var(--border); position: relative; transition: background 0.2s; flex-shrink: 0;",
                                    if create_recursive.get() { "var(--accent)" } else { "var(--bg-elevated)" },
                                )
                            >
                                <div style=move || format!(
                                    "position: absolute; top: 2px; left: {}px; width: 16px; height: 16px; border-radius: 8px; background: #fff; transition: left 0.2s;",
                                    if create_recursive.get() { 19 } else { 2 },
                                )></div>
                            </div>
                            <span style="font-size: 13px; color: var(--text-secondary); font-family: var(--font-ui);">
                                "Recursive snapshot"
                            </span>
                        </label>

                        <div style="display: flex; gap: 10px; margin-top: 4px;">
                            <button class="btn btn-secondary" style="flex: 1;" on:click=move |_| show_create.set(false)>
                                "Cancel"
                            </button>
                            <button
                                class="btn btn-primary"
                                style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 8px;"
                                on:click=move |_| handle_create()
                                disabled=move || {
                                    creating.get() || create_dataset.get().is_empty()
                                        || create_name.get().trim().is_empty()
                                }
                            >
                                {move || if creating.get() {
                                    view! { <Icon name="Loader2" size=14.0 class="animate-spin" /> }.into_any()
                                } else {
                                    view! { <Icon name="Camera" size=14.0 /> }.into_any()
                                }}
                                {move || if creating.get() { "Creating…" } else { "Create" }}
                            </button>
                        </div>
                    </div>
                </SnapModal>
            }
        })
    };

    let delete_modal = move || {
        delete_target.get().map(|target| {
            view! {
                <SnapModal title="Delete Snapshot" on_close=move |_| delete_target.set(None)>
                    <div style="display: flex; flex-direction: column; gap: 20px;">
                        <div style="display: flex; gap: 14px; padding: 14px 16px; background: rgba(239,68,68,0.06); border: 1px solid rgba(239,68,68,0.16); border-radius: 8px;">
                            <Icon name="AlertTriangle" size=18.0 style="color: var(--danger); flex-shrink: 0; margin-top: 2px;" />
                            <div>
                                <p style="font-size: 13px; font-weight: 600; color: var(--text-primary); font-family: var(--font-ui); margin: 0 0 6px;">
                                    "This cannot be undone."
                                </p>
                                <p style="font-size: 11px; font-family: var(--font-mono); color: var(--text-muted); margin: 0px; word-break: break-all;">
                                    {target}
                                </p>
                            </div>
                        </div>
                        <div style="display: flex; gap: 10px;">
                            <button class="btn btn-secondary" style="flex: 1;" on:click=move |_| delete_target.set(None)>
                                "Cancel"
                            </button>
                            <button
                                class="btn btn-danger"
                                style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 8px;"
                                on:click=move |_| handle_delete()
                                disabled=move || deleting.get()
                            >
                                {move || if deleting.get() {
                                    view! { <Icon name="Loader2" size=14.0 class="animate-spin" /> }.into_any()
                                } else {
                                    view! { <Icon name="Trash2" size=14.0 /> }.into_any()
                                }}
                                {move || if deleting.get() { "Deleting…" } else { "Delete" }}
                            </button>
                        </div>
                    </div>
                </SnapModal>
            }
        })
    };

    let rollback_modal = move || {
        rollback_target.get().map(|target| {
            view! {
                <SnapModal title="Rollback Dataset" on_close=move |_| rollback_target.set(None)>
                    <div style="display: flex; flex-direction: column; gap: 20px;">
                        <div style="display: flex; gap: 14px; padding: 14px 16px; background: rgba(245,158,11,0.06); border: 1px solid rgba(245,158,11,0.16); border-radius: 8px;">
                            <Icon name="AlertTriangle" size=18.0 style="color: var(--warning); flex-shrink: 0; margin-top: 2px;" />
                            <div>
                                <p style="font-size: 13px; font-weight: 600; color: var(--text-primary); font-family: var(--font-ui); margin: 0 0 6px;">
                                    "All changes after this snapshot will be lost."
                                </p>
                                <p style="font-size: 11px; font-family: var(--font-mono); color: var(--text-muted); margin: 0px; word-break: break-all;">
                                    {target}
                                </p>
                            </div>
                        </div>
                        <div style="display: flex; gap: 10px;">
                            <button class="btn btn-secondary" style="flex: 1;" on:click=move |_| rollback_target.set(None)>
                                "Cancel"
                            </button>
                            <button
                                class="btn"
                                style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 8px; background: rgba(245,158,11,0.10); border: 1px solid rgba(245,158,11,0.22); color: var(--warning);"
                                on:click=move |_| handle_rollback()
                                disabled=move || rolling.get()
                            >
                                {move || if rolling.get() {
                                    view! { <Icon name="Loader2" size=14.0 class="animate-spin" /> }.into_any()
                                } else {
                                    view! { <Icon name="RotateCcw" size=14.0 /> }.into_any()
                                }}
                                {move || if rolling.get() { "Rolling back…" } else { "Rollback" }}
                            </button>
                        </div>
                    </div>
                </SnapModal>
            }
        })
    };

    let toast_view = move || {
        toast.get().map(|(msg, ok)| {
            let style = format!(
                "position: fixed; top: 20px; right: 20px; z-index: 300; display: flex; align-items: center; gap: 10px; padding: 10px 18px; border-radius: 8px; border: 1px solid {}; background: {}; color: {}; box-shadow: 0 8px 32px rgba(0,0,0,0.4); font-family: var(--font-ui); font-size: 13px; font-weight: 600;",
                if ok { "rgba(34,197,94,0.25)" } else { "rgba(239,68,68,0.25)" },
                if ok { "rgba(34,197,94,0.10)" } else { "rgba(239,68,68,0.10)" },
                if ok { "var(--success)" } else { "var(--danger)" },
            );
            view! {
                <div class="fx-slide-down" style=style>
                    <Icon name=if ok { "CheckCircle" } else { "XCircle" } size=15.0 stroke_width=2.5 />
                    {msg}
                </div>
            }
        })
    };

    // ── Table row ──
    let hover_btn = |color: &'static str, border: &'static str, bg: &'static str| {
        (
            move |ev: web_sys::MouseEvent| {
                set_target_styles(
                    &ev,
                    &[
                        ("color", color),
                        ("border-color", border),
                        ("background", bg),
                    ],
                )
            },
            move |ev: web_sys::MouseEvent| {
                set_target_styles(
                    &ev,
                    &[
                        ("color", "var(--text-muted)"),
                        ("border-color", "var(--border)"),
                        ("background", "transparent"),
                    ],
                )
            },
        )
    };

    let row = move |idx: usize, snap: Value| {
        let full = snap.s("name");
        let snap_name = {
            let p = snapshot_part(&full);
            if p.is_empty() {
                full.clone()
            } else {
                p.to_string()
            }
        };
        let dataset_name = {
            let d = dataset_of(&full);
            if d.is_empty() {
                "—".to_string()
            } else {
                d.to_string()
            }
        };
        let used = used_label(&snap);
        let created = if snap.t("creation") {
            format_unix_timestamp(creation_secs(snap.g("creation")))
        } else {
            "—".into()
        };
        let f1 = full.clone();
        let is_selected = Memo::new(move |_| selected.with(|s| s.contains(&f1)));
        let (cam_in, cam_out) =
            hover_btn("var(--accent)", "var(--accent-mid)", "var(--accent-dim)");
        let (rb_in, rb_out) = hover_btn(
            "var(--warning)",
            "rgba(245,158,11,0.3)",
            "rgba(245,158,11,0.08)",
        );
        let (del_in, del_out) = hover_btn(
            "var(--danger)",
            "rgba(239,68,68,0.3)",
            "rgba(239,68,68,0.08)",
        );
        let anim = if anim_enabled {
            // framer default tween for opacity: 0.3s, delay min(idx * 15ms, 300ms)
            format!(
                "animation-duration: 0.3s; animation-delay: {}ms;",
                (idx * 15).min(300)
            )
        } else {
            String::new()
        };
        let f_toggle = full.clone();
        let f_rb = full.clone();
        let f_del = full.clone();
        let ds_create = dataset_name.clone();
        view! {
            <tr
                class=if anim_enabled { "fx-fade-in" } else { "" }
                style=move || {
                    if is_selected.get() {
                        format!("{anim}background: var(--accent-dim);")
                    } else {
                        anim.clone()
                    }
                }
            >
                <td style="text-align: center;">
                    <input
                        type="checkbox"
                        prop:checked=move || is_selected.get()
                        on:change=move |_| toggle_select(f_toggle.clone())
                        style="cursor: pointer; accent-color: var(--accent);"
                    />
                </td>
                <td>
                    <div style="display: flex; align-items: center; gap: 10px;">
                        <div style="width: 28px; height: 28px; border-radius: 6px; flex-shrink: 0; background: var(--accent-dim); border: 1px solid var(--accent-mid); display: flex; align-items: center; justify-content: center;">
                            <Icon name="Camera" size=13.0 style="color: var(--accent);" stroke_width=2.0 />
                        </div>
                        <span style="font-size: 13px; font-family: var(--font-mono); color: var(--text-primary); font-weight: 500;">
                            {snap_name}
                        </span>
                    </div>
                </td>
                <td>
                    <span style="font-size: 12px; font-family: var(--font-mono); color: var(--text-muted);">
                        {dataset_name}
                    </span>
                </td>
                <td>
                    <span style="font-size: 12px; font-family: var(--font-mono); color: var(--text-secondary);">
                        {used}
                    </span>
                </td>
                <td>
                    <div style="display: flex; align-items: center; gap: 6px; color: var(--text-muted);">
                        <Icon name="Clock" size=11.0 />
                        <span style="font-size: 11px; font-family: var(--font-mono);">{created}</span>
                    </div>
                </td>
                <td style="text-align: right;">
                    <div class="row-actions" style="display: flex; justify-content: flex-end; gap: 4px;">
                        <button
                            title="Create snapshot for this dataset"
                            on:click=move |_| open_create_for(ds_create.clone())
                            style=ACTION_BTN
                            on:mouseenter=cam_in
                            on:mouseleave=cam_out
                        >
                            <Icon name="Camera" size=13.0 stroke_width=2.0 />
                        </button>
                        <button
                            title="Rollback to this snapshot"
                            on:click=move |_| rollback_target.set(Some(f_rb.clone()))
                            style=ACTION_BTN
                            on:mouseenter=rb_in
                            on:mouseleave=rb_out
                        >
                            <Icon name="RotateCcw" size=13.0 stroke_width=2.0 />
                        </button>
                        <button
                            title="Delete snapshot"
                            on:click=move |_| delete_target.set(Some(f_del.clone()))
                            style=ACTION_BTN
                            on:mouseenter=del_in
                            on:mouseleave=del_out
                        >
                            <Icon name="Trash2" size=13.0 stroke_width=2.0 />
                        </button>
                    </div>
                </td>
            </tr>
        }
    };

    view! {
        <div style="padding-bottom: 40px;">
            {toast_view}
            {create_modal}
            {delete_modal}
            {rollback_modal}

            // Page header
            <div style="display: flex; align-items: flex-start; justify-content: space-between; margin-bottom: 24px; flex-wrap: wrap; gap: 12px;">
                <div>
                    <h1 style=move || format!(
                        "font-size: {}px; font-weight: 700; color: var(--text-primary); font-family: var(--font-ui); letter-spacing: -0.01em; margin: 0px;",
                        if is_mobile.get() { 18 } else { 22 },
                    )>"Snapshots"</h1>
                    <p style="font-size: 11px; color: var(--text-muted); font-family: var(--font-ui); margin-top: 4px; letter-spacing: 0.06em; text-transform: uppercase;">
                        {move || {
                            let n = total.get();
                            format!("{n} point-in-time snapshot{}", plural(n))
                        }}
                    </p>
                </div>
                <div style=move || format!(
                    "display: flex; align-items: center; gap: 8px; flex-wrap: wrap;{} min-width: 0px;",
                    if is_mobile.get() { " flex: 1 1 0%;" } else { "" },
                )>
                    {move || multi_pool.get().then(|| view! {
                        <PoolSelector
                            pools=app.pools
                            selected=eff_pool
                            on_select=move |n: String| app.select_pool(&n)
                        />
                    })}
                    <div style=move || {
                        if is_mobile.get() {
                            "position: relative; flex: 1 1 auto; min-width: 80px;"
                        } else {
                            "position: relative; min-width: 160px;"
                        }
                    }>
                        <Icon name="Search" size=13.0 style="position: absolute; left: 11px; top: 50%; transform: translateY(-50%); color: var(--text-muted); pointer-events: none;" />
                        <input
                            type="text"
                            class="input"
                            placeholder="Filter…"
                            prop:value=move || search.get()
                            on:input=move |ev| search.set(event_target_value(&ev))
                            style="padding-left: 34px; width: 100%;"
                        />
                    </div>
                    <button
                        class="btn btn-primary"
                        style="display: flex; align-items: center; gap: 6px; white-space: nowrap; flex-shrink: 0;"
                        on:click=move |_| open_create_default()
                    >
                        <Icon name="Plus" size=14.0 stroke_width=2.5 />
                        {move || if is_mobile.get() { "New" } else { "Create Snapshot" }}
                    </button>
                </div>
            </div>

            // Main card
            <div class="card" style="overflow: hidden; padding: 0px;">
                <div style="overflow-x: auto;">
                    <table class="data-table" style="min-width: 700px;">
                        <thead>
                            <tr>
                                <th style="width: 40px;">
                                    <input
                                        type="checkbox"
                                        prop:checked=move || all_selected.get()
                                        on:change=move |_| toggle_select_all()
                                        style="cursor: pointer; accent-color: var(--accent);"
                                    />
                                </th>
                                <th>"Snapshot"</th>
                                <th>"Dataset"</th>
                                <th>"Used"</th>
                                <th>"Created"</th>
                                <th style="text-align: right;">"Actions"</th>
                            </tr>
                        </thead>
                        <tbody>
                            <For
                                each=move || visible_snaps.get().into_iter().enumerate()
                                key=|(i, s)| {
                                    let n = s.s("name");
                                    if n.is_empty() { i.to_string() } else { n }
                                }
                                children=move |(i, s)| row(i, s)
                            />
                        </tbody>
                    </table>
                </div>

                // Load more
                {move || {
                    let n = filtered.with(|f| f.len());
                    let v = visible_count.get();
                    (v < n).then(|| view! {
                        <div style="padding: 12px 20px; border-top: 1px solid var(--border); display: flex; align-items: center; justify-content: space-between; gap: 12px;">
                            <span style="font-size: 11px; font-family: var(--font-mono); color: var(--text-muted);">
                                {format!("Showing {v} of {n}")}
                            </span>
                            <button
                                class="btn btn-secondary"
                                on:click=move |_| visible_count.update(|c| *c += PAGE_SIZE)
                                style="font-size: 11px; padding: 4px 14px; height: 28px;"
                            >
                                "Load more"
                            </button>
                        </div>
                    })
                }}

                // Empty state
                {move || filtered.with(|f| f.is_empty()).then(|| {
                    let has_search = !search.get().is_empty();
                    view! {
                        <div style="padding: 80px 40px; display: flex; flex-direction: column; align-items: center; justify-content: center; text-align: center;">
                            <Icon name="Camera" size=40.0 style="color: var(--text-muted); opacity: 0.3; margin-bottom: 16px;" stroke_width=1.0 />
                            <h3 style="font-size: 16px; font-weight: 600; color: var(--text-secondary); font-family: var(--font-ui); margin-bottom: 8px;">
                                {if has_search { "No matching snapshots" } else { "No recovery points" }}
                            </h3>
                            <p style="font-size: 12px; color: var(--text-muted); font-family: var(--font-ui); max-width: 280px;">
                                {if has_search {
                                    "Try a different search term."
                                } else {
                                    "Create a snapshot to begin tracking recovery points."
                                }}
                            </p>
                            {(!has_search).then(|| view! {
                                <button
                                    class="btn btn-primary"
                                    style="margin-top: 20px; display: flex; align-items: center; gap: 6px;"
                                    on:click=move |_| open_create_default()
                                >
                                    <Icon name="Plus" size=14.0 stroke_width=2.5 />
                                    "Create First Snapshot"
                                </button>
                            })}
                        </div>
                    }
                })}

                // Footer count
                {move || {
                    let n = filtered.with(|f| f.len());
                    (n > 0).then(|| {
                        let sel = selected.with(|s| s.len());
                        view! {
                            <div style="padding: 10px 20px; border-top: 1px solid var(--border); background: rgba(255,255,255,0.01); font-size: 11px; font-family: var(--font-mono); color: var(--text-muted);">
                                {format!("{n} snapshot{}", plural(n))}
                                {(sel > 0).then(|| view! {
                                    <span style="color: var(--accent); margin-left: 8px;">
                                        {format!(" · {sel} selected")}
                                    </span>
                                })}
                            </div>
                        }
                    })
                }}
            </div>

            // Floating bulk action bar
            {move || {
                let sel = selected.with(|s| s.len());
                (sel > 0).then(|| view! {
                    <div class="bulk-bar fx-slide-up-lg">
                        <span style="font-size: 13px; font-family: var(--font-ui); color: var(--text-secondary); font-weight: 500; margin-right: 4px;">
                            {format!("{sel} selected")}
                        </span>
                        <button class="btn btn-secondary" on:click=move |_| selected.set(vec![]) style="font-size: 11px;">
                            "Clear"
                        </button>
                        <button
                            class="btn btn-danger"
                            style="display: flex; align-items: center; gap: 6px; font-size: 11px;"
                            on:click=move |_| handle_bulk_delete()
                            disabled=move || bulk_deleting.get()
                        >
                            {move || if bulk_deleting.get() {
                                view! { <Icon name="Loader2" size=13.0 class="animate-spin" /> }.into_any()
                            } else {
                                view! { <Icon name="Trash2" size=13.0 /> }.into_any()
                            }}
                            {move || if bulk_deleting.get() {
                                "Deleting…".to_string()
                            } else {
                                format!("Delete {}", selected.with(|s| s.len()))
                            }}
                        </button>
                    </div>
                })
            }}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn snaps() -> Vec<Value> {
        vec![
            json!({"name": "tank/media@daily-1", "used": "1024"}),
            json!({"name": "tank@root", "used": 0}),
            json!({"name": "backup/data@Weekly", "used": "0"}),
            json!({"name": "tankx/foo@a"}),
            json!({"used": "5"}),
        ]
    }

    #[test]
    fn default_snap_name() {
        assert_eq!(
            build_default_snap_name("tank/media/tv", 2026, 3, 7),
            "tank-media-tv-2026-03-07"
        );
    }

    #[test]
    fn effective_pool_choice() {
        let p = vec!["tank".to_string(), "backup".to_string()];
        assert_eq!(effective_pool(&p, "backup"), "backup");
        assert_eq!(effective_pool(&p, "gone"), "tank");
        assert_eq!(effective_pool(&p, ""), "tank");
        assert_eq!(effective_pool(&p[..1], "backup"), "tank");
        assert_eq!(effective_pool(&[], "x"), "");
    }

    #[test]
    fn filtering_by_search_and_pool() {
        let s = snaps();
        let names = |v: Vec<Value>| v.iter().map(|x| x.s("name")).collect::<Vec<_>>();
        assert_eq!(filter_snapshots(&s, "", false, "tank").len(), 4);
        assert_eq!(
            names(filter_snapshots(&s, "WEEK", false, "")),
            vec!["backup/data@Weekly"]
        );
        assert_eq!(
            names(filter_snapshots(&s, "", true, "tank")),
            vec!["tank/media@daily-1", "tank@root"]
        );
        assert_eq!(
            names(filter_snapshots(&s, "", true, "backup")),
            vec!["backup/data@Weekly"]
        );
    }

    #[test]
    fn options_and_groups() {
        let opts = dataset_options(&snaps(), &["tank/z".to_string(), "tank".to_string()]);
        assert_eq!(
            opts,
            vec!["backup/data", "tank", "tank/media", "tank/z", "tankx/foo"]
        );
        let g = group_by_pool(&["tank".into(), "none".into()], &opts).unwrap();
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].1, vec!["tank", "tank/media", "tank/z"]);
        assert!(group_by_pool(&[], &opts).is_none());
    }

    #[test]
    fn name_parts_and_used() {
        assert_eq!(dataset_of("a/b@c"), "a/b");
        assert_eq!(snapshot_part("a/b@c"), "c");
        assert_eq!(snapshot_part("plain"), "plain");
        assert_eq!(used_label(&json!({"used": "1024"})), "1 KiB");
        assert_eq!(used_label(&json!({"used": "0"})), "0");
        assert_eq!(used_label(&json!({"used": 0})), "0 B");
        assert_eq!(used_label(&json!({"used": "1.5M"})), "1.5M");
        assert_eq!(used_label(&json!({})), "0 B");
    }
}
