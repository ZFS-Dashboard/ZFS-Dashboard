//! Dataset settings slide-over (`DatasetSettingsPopout` + `PopoutPropRow`).

use crate::api;
use crate::icons::Icon;
use crate::js::{js_string, Jv};
use crate::notifications::{use_notifications, NotifType};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropKind {
    Toggle,
    Select(&'static [&'static str]),
    Text,
}

#[derive(Clone, Copy, Debug)]
pub struct PropDef {
    pub name: &'static str,
    pub label: &'static str,
    pub desc: &'static str,
    pub group: &'static str,
    pub kind: PropKind,
}

pub const DATASET_PROP_DEFS: &[PropDef] = &[
    // Compression & I/O
    PropDef {
        name: "compression",
        label: "Compression",
        desc: "Compression algorithm for new blocks — lz4 is fastest with minimal overhead",
        group: "Compression & I/O",
        kind: PropKind::Select(&["off", "lz4", "zstd", "gzip", "zle"]),
    },
    PropDef {
        name: "recordsize",
        label: "Record Size",
        desc: "Suggested block size; tune to workload — 4K–16K for DBs, 128K for media",
        group: "Compression & I/O",
        kind: PropKind::Select(&[
            "512", "1K", "2K", "4K", "8K", "16K", "32K", "64K", "128K", "1M",
        ]),
    },
    PropDef {
        name: "xattr",
        label: "Extended Attrs",
        desc: "Storage method for extended attributes — sa avoids extra znodes on ZFS",
        group: "Compression & I/O",
        kind: PropKind::Select(&["on", "off", "sa"]),
    },
    PropDef {
        name: "sync",
        label: "Sync Mode",
        desc:
            "Controls fsync() behavior — disabled improves throughput at risk of data loss on crash",
        group: "Compression & I/O",
        kind: PropKind::Select(&["standard", "always", "disabled"]),
    },
    // Access
    PropDef {
        name: "atime",
        label: "Access Time",
        desc: "Update last-access timestamp on every read — disable for better read performance",
        group: "Access",
        kind: PropKind::Toggle,
    },
    PropDef {
        name: "relatime",
        label: "Relative Atime",
        desc: "Only update atime if older than mtime — compromise between on and off",
        group: "Access",
        kind: PropKind::Toggle,
    },
    PropDef {
        name: "dedup",
        label: "Deduplication",
        desc: "Eliminate duplicate blocks — requires roughly 5 GB RAM per 1 TB of data",
        group: "Access",
        kind: PropKind::Toggle,
    },
    PropDef {
        name: "readonly",
        label: "Read-Only",
        desc: "Mount dataset in read-only mode — prevents any writes or modifications",
        group: "Access",
        kind: PropKind::Toggle,
    },
    // Quotas
    PropDef {
        name: "quota",
        label: "Quota",
        desc: "Hard size limit including descendants and snapshots (e.g. 100G)",
        group: "Quotas",
        kind: PropKind::Text,
    },
    PropDef {
        name: "reservation",
        label: "Reservation",
        desc: "Minimum space guaranteed from pool free space (e.g. 10G)",
        group: "Quotas",
        kind: PropKind::Text,
    },
    // Visibility
    PropDef {
        name: "snapdir",
        label: "Snapshot Dir",
        desc: "Controls visibility of the .zfs/snapshot directory to regular users",
        group: "Visibility",
        kind: PropKind::Select(&["hidden", "visible"]),
    },
];

/// Distinct groups in definition order.
pub fn prop_groups() -> Vec<&'static str> {
    let mut g: Vec<&'static str> = vec![];
    for d in DATASET_PROP_DEFS {
        if !g.contains(&d.group) {
            g.push(d.group);
        }
    }
    g
}

/// Insertion-ordered string map (mirrors a JS object `Record<string,string>`).
pub type PropMap = Vec<(String, String)>;

pub fn map_get<'a>(m: &'a PropMap, k: &str) -> Option<&'a str> {
    m.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str())
}

pub fn map_set(m: &mut PropMap, k: &str, v: String) {
    match m.iter_mut().find(|(key, _)| key == k) {
        Some(e) => e.1 = v,
        None => m.push((k.to_string(), v)),
    }
}

/// `Object.entries(edits).filter(([k, v]) => v !== (props[k] ?? ''))`
pub fn pending_changes(props: &PropMap, edits: &PropMap) -> Vec<(String, String)> {
    edits
        .iter()
        .filter(|(k, v)| v.as_str() != map_get(props, k).unwrap_or(""))
        .cloned()
        .collect()
}

/// Footer save-button label.
pub fn save_label(saving: bool, pending: usize) -> String {
    if saving {
        "Saving…".into()
    } else if pending > 0 {
        format!(
            "Save {pending} Change{}",
            if pending != 1 { "s" } else { "" }
        )
    } else {
        "Save Changes".into()
    }
}

fn prop_row(def: PropDef, edits: RwSignal<PropMap>, props: RwSignal<PropMap>) -> impl IntoView {
    let value = move || edits.with(|e| map_get(e, def.name).unwrap_or("").to_string());
    let changed = move || value() != props.with(|p| map_get(p, def.name).unwrap_or("").to_string());
    let set = move |v: String| edits.update(|e| map_set(e, def.name, v));
    let input_style = move || {
        format!(
            "width: 120px; height: 30px; padding: 0px 8px; flex-shrink: 0; background: var(--bg-elevated); border: 1px solid {}; border-radius: var(--radius-sm); color: var(--text-primary); font-family: var(--font-mono); font-size: 11px; outline: none;",
            if changed() { "var(--accent)" } else { "var(--border)" }
        )
    };
    let control = match def.kind {
        PropKind::Toggle => view! {
            <button
                on:click=move |_| set(if value() == "on" { "off".into() } else { "on".into() })
                style=move || {
                    let on = value() == "on";
                    format!(
                        "width: 44px; height: 22px; border-radius: 11px; flex-shrink: 0; background: {}; border: 1px solid {}; position: relative; cursor: pointer; transition: all 0.2s;",
                        if on { "var(--success)" } else { "var(--bg-elevated)" },
                        if on {
                            "var(--success)"
                        } else if changed() {
                            "var(--accent)"
                        } else {
                            "var(--border)"
                        },
                    )
                }
            >
                <div style=move || {
                    format!(
                        "position: absolute; top: 2px; left: {}px; width: 16px; height: 16px; border-radius: 8px; background: rgb(255, 255, 255); transition: left 0.2s;",
                        if value() == "on" { 22 } else { 2 },
                    )
                } />
            </button>
        }
        .into_any(),
        PropKind::Select(options) => view! {
            <select
                prop:value=value
                on:change=move |ev| set(event_target_value(&ev))
                style=move || format!("{}cursor: pointer;", input_style())
            >
                {options
                    .iter()
                    .map(|opt| {
                        let o = *opt;
                        view! {
                            <option value=o selected=move || value() == o>
                                {o}
                            </option>
                        }
                    })
                    .collect_view()}
            </select>
        }
        .into_any(),
        PropKind::Text => view! {
            <input
                type="text"
                prop:value=value
                on:input=move |ev| set(event_target_value(&ev))
                placeholder="value"
                style=input_style
            />
        }
        .into_any(),
    };
    view! {
        <div style="display: flex; align-items: center; gap: 12px; padding: 10px 0px; border-bottom: 1px solid var(--border-subtle);">
            <div style="flex: 1; min-width: 0px;">
                <div style=move || {
                    format!(
                        "font-size: 12px; font-weight: 500; color: {}; font-family: var(--font-ui);",
                        if changed() { "var(--accent)" } else { "var(--text-primary)" },
                    )
                }>{def.label}</div>
                <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-ui); margin-top: 2px; line-height: 1.4;">
                    {def.desc}
                </div>
            </div>
            {control}
        </div>
    }
}

#[component]
pub fn DatasetSettingsPopout(
    #[prop(into)] dataset_name: String,
    #[prop(into)] on_close: Callback<()>,
    #[prop(into)] on_saved: Callback<()>,
) -> impl IntoView {
    let notifs = use_notifications();
    let visible = RwSignal::new(false);
    let loading = RwSignal::new(true);
    let saving = RwSignal::new(false);
    let props = RwSignal::new(PropMap::new());
    let edits = RwSignal::new(PropMap::new());
    let error = RwSignal::new(None::<String>);
    let name = StoredValue::new(dataset_name.clone());

    request_animation_frame(move || {
        let _ = visible.try_set(true);
    });

    let close = move || {
        let _ = visible.try_set(false);
        set_timeout(move || on_close.run(()), Duration::from_millis(310));
    };

    let load = move || {
        loading.set(true);
        error.set(None);
        let n = name.get_value();
        spawn_local(async move {
            match api::get_dataset_properties(&n, None).await {
                Ok(res) => {
                    let mut map = PropMap::new();
                    for p in res.arr("properties") {
                        map_set(&mut map, &p.s("name"), js_string(p.g("value")));
                    }
                    let _ = edits.try_set(map.clone());
                    let _ = props.try_set(map);
                }
                Err(e) => {
                    let _ = error.try_set(Some(if e.is_empty() {
                        "Failed to load properties".into()
                    } else {
                        e
                    }));
                }
            }
            let _ = loading.try_set(false);
        });
    };
    load();

    let pending_count =
        Memo::new(move |_| props.with(|p| edits.with(|e| pending_changes(p, e).len())));

    let handle_save = move || {
        let changed = props.with_untracked(|p| edits.with_untracked(|e| pending_changes(p, e)));
        if changed.is_empty() {
            close();
            return;
        }
        saving.set(true);
        let n = name.get_value();
        spawn_local(async move {
            let mut result = Ok(());
            for (k, v) in changed {
                if let Err(e) = api::set_dataset_property(&n, &k, &v).await {
                    result = Err(e);
                    break;
                }
            }
            match result {
                Ok(()) => {
                    on_saved.run(());
                    close();
                }
                Err(e) => notifs.notify(
                    NotifType::Error,
                    "Save Failed",
                    if e.is_empty() {
                        "Save failed".to_string()
                    } else {
                        e
                    },
                ),
            }
            let _ = saving.try_set(false);
        });
    };

    let key_handle = window_event_listener(leptos::ev::keydown, move |e| {
        if e.key() == "Escape" {
            close();
        }
    });
    on_cleanup(move || key_handle.remove());

    let leaf = super::leaf_name(&dataset_name).to_string();

    let body = move || {
        if loading.get() {
            view! {
                <div style="display: flex; flex-direction: column; gap: 10px; padding-top: 20px;">
                    {(0..6)
                        .map(|_| {
                            view! {
                                <div
                                    class="skeleton"
                                    style="height: 48px; border-radius: var(--radius);"
                                />
                            }
                        })
                        .collect_view()}
                </div>
            }
            .into_any()
        } else if let Some(err) = error.get() {
            view! {
                <div style="padding-top: 32px; text-align: center;">
                    <div style="font-size: 13px; color: var(--danger); font-family: var(--font-ui); margin-bottom: 16px;">
                        {err}
                    </div>
                    <button class="btn btn-secondary" on:click=move |_| load()>
                        "Retry"
                    </button>
                </div>
            }
            .into_any()
        } else {
            view! {
                <div style="padding-top: 8px; padding-bottom: 20px;">
                    {prop_groups()
                        .into_iter()
                        .map(|group| {
                            view! {
                                <div>
                                    <div style="display: flex; align-items: center; margin-top: 16px; margin-bottom: 2px; padding-bottom: 8px; border-bottom: 1px solid var(--border);">
                                        <span style="font-size: 10px; font-weight: 700; letter-spacing: 0.1em; text-transform: uppercase; color: var(--text-muted); font-family: var(--font-ui);">
                                            {group}
                                        </span>
                                    </div>
                                    {DATASET_PROP_DEFS
                                        .iter()
                                        .filter(|d| d.group == group)
                                        .map(|d| prop_row(*d, edits, props))
                                        .collect_view()}
                                </div>
                            }
                        })
                        .collect_view()}
                </div>
            }
            .into_any()
        }
    };

    let compression_notice = move || {
        let e = edits.with(|m| map_get(m, "compression").unwrap_or("").to_string());
        let p = props.with(|m| map_get(m, "compression").unwrap_or("").to_string());
        (!e.is_empty() && !p.is_empty() && e != p).then(|| {
            view! {
                <div style="background: rgba(234,179,8,0.06); border: 1px solid rgba(234,179,8,0.25); border-radius: var(--radius-sm); padding: 10px 12px; margin-bottom: 12px; display: flex; gap: 8px; align-items: flex-start;">
                    <Icon
                        name="AlertTriangle"
                        size=15.0
                        style="color: var(--warning); flex-shrink: 0; margin-top: 1px;"
                    />
                    <span style="font-size: 11px; color: var(--warning); font-family: var(--font-ui); line-height: 1.4;">
                        <strong>"Notice:"</strong>
                        " Changing compression only affects newly written data. To compress existing files, you should run a "
                        <strong>"Dataset Rewrite (rebalance)"</strong>
                        " after saving."
                    </span>
                </div>
            }
        })
    };

    view! {
        <div
            on:click=move |_| close()
            style=move || {
                format!(
                    "position: fixed; inset: 0px; z-index: 400; background: rgba(0,0,0,0.4); opacity: {}; transition: opacity 300ms;",
                    if visible.get() { 1 } else { 0 },
                )
            }
        />
        <div style=move || {
            format!(
                "position: fixed; top: 0px; right: 0px; bottom: 0px; z-index: 401; width: 400px; max-width: 100vw; background: var(--bg-surface); border-left: 1px solid var(--border); display: flex; flex-direction: column; transform: {}; transition: transform 300ms; box-shadow: -8px 0 40px rgba(0,0,0,0.5);",
                if visible.get() { "translateX(0)" } else { "translateX(100%)" },
            )
        }>
            <div style="display: flex; align-items: center; justify-content: space-between; padding: 16px 20px; border-bottom: 1px solid var(--border); flex-shrink: 0;">
                <div>
                    <div style="font-family: var(--font-mono); font-size: 14px; font-weight: 700; color: var(--text-primary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 300px;">
                        {leaf}
                    </div>
                    <div style="font-family: var(--font-ui); font-size: 11px; color: var(--text-muted); margin-top: 2px;">
                        {format!("Dataset Settings · {dataset_name}")}
                    </div>
                </div>
                <button
                    on:click=move |_| close()
                    style="background: none; border: none; cursor: pointer; color: var(--text-muted); padding: 4px; display: flex; align-items: center;"
                >
                    <Icon name="X" size=16.0 />
                </button>
            </div>

            <div style="flex: 1; overflow-y: auto; padding: 0px 20px;" class="no-scrollbar">
                {body}
            </div>

            <div style="border-top: 1px solid var(--border); padding: 14px 20px; flex-shrink: 0; background: var(--bg-elevated);">
                {compression_notice}
                {move || {
                    let n = pending_count.get();
                    (n > 0)
                        .then(|| {
                            view! {
                                <div style="font-size: 11px; color: var(--accent); font-family: var(--font-ui); margin-bottom: 10px;">
                                    {format!("{n} pending change{}", if n != 1 { "s" } else { "" })}
                                </div>
                            }
                        })
                }}
                <button
                    class="btn btn-primary"
                    style="width: 100%; display: flex; align-items: center; justify-content: center; gap: 6px; margin-bottom: 8px;"
                    on:click=move |_| handle_save()
                    disabled=move || saving.get() || loading.get()
                >
                    {move || {
                        saving
                            .get()
                            .then(|| {
                                view! {
                                    <Icon
                                        name="Loader2"
                                        size=13.0
                                        style="animation: 1s linear 0s infinite normal none running spin;"
                                    />
                                }
                            })
                    }}
                    {move || save_label(saving.get(), pending_count.get())}
                </button>
                <button class="btn btn-secondary" style="width: 100%;" on:click=move |_| close()>
                    "Cancel"
                </button>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(pairs: &[(&str, &str)]) -> PropMap {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn pending_changes_in_insertion_order() {
        let props = m(&[("compression", "lz4"), ("atime", "on")]);
        let mut edits = props.clone();
        assert!(pending_changes(&props, &edits).is_empty());
        map_set(&mut edits, "quota", "100G".into());
        map_set(&mut edits, "atime", "off".into());
        assert_eq!(
            pending_changes(&props, &edits),
            m(&[("atime", "off"), ("quota", "100G")])
        );
        // a new key set back to "" counts as unchanged (props[k] ?? '')
        map_set(&mut edits, "quota", String::new());
        assert_eq!(pending_changes(&props, &edits).len(), 1);
    }

    #[test]
    fn labels_and_groups() {
        assert_eq!(save_label(true, 3), "Saving…");
        assert_eq!(save_label(false, 1), "Save 1 Change");
        assert_eq!(save_label(false, 2), "Save 2 Changes");
        assert_eq!(save_label(false, 0), "Save Changes");
        assert_eq!(
            prop_groups(),
            vec!["Compression & I/O", "Access", "Quotas", "Visibility"]
        );
    }
}
