//! Datasets page — port of `components/DatasetList.tsx`.
//!
//! Tree table of all filesystems grouped by pool (search, sort, expand /
//! collapse), create / destroy (with force) / persistent-mount modals, the
//! "Rewrite Data" action with 4-second status polling, the per-dataset
//! settings slide-over (property editing) and the ZVOL cards.

mod settings;

use crate::api;
use crate::dom::{ls_get, set_target_styles};
use crate::format::fmt_num;
use crate::icons::Icon;
use crate::js::{js_parse_float, Jv};
use crate::notifications::{use_notifications, NotifType};
use crate::state::use_app;
use crate::types::ZfsDataset;
use leptos::ev::KeyboardEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::Value;
use settings::DatasetSettingsPopout;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

// ── Pure helpers (no browser calls, unit-tested) ─────────────────────────────

/// `a.localeCompare(b)`. Uses the browser's collation in WASM; native builds
/// (unit tests) fall back to plain string ordering.
pub fn locale_cmp(a: &str, b: &str) -> Ordering {
    #[cfg(target_arch = "wasm32")]
    {
        let r = js_sys::JsString::from(a).locale_compare(
            b,
            &js_sys::Array::new(),
            &js_sys::Object::new(),
        );
        r.cmp(&0)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        a.cmp(b)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortField {
    Name,
    Used,
    Avail,
    Type,
    Compression,
    Mountpoint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortDir {
    Asc,
    Desc,
}

/// `handleSort`: same field toggles direction; a new field starts ascending
/// for `name`, descending otherwise.
pub fn next_sort(field: SortField, cur_field: SortField, cur_dir: SortDir) -> (SortField, SortDir) {
    if field == cur_field {
        let d = if cur_dir == SortDir::Asc {
            SortDir::Desc
        } else {
            SortDir::Asc
        };
        (cur_field, d)
    } else {
        let d = if field == SortField::Name {
            SortDir::Asc
        } else {
            SortDir::Desc
        };
        (field, d)
    }
}

/// One visible row of the flattened dataset tree.
#[derive(Clone, Debug, PartialEq)]
pub struct FlatItem {
    pub dataset: ZfsDataset,
    pub depth: usize,
    pub has_children: bool,
}

/// `filtered` memo: case-insensitive substring search on the full name.
pub fn filter_datasets(datasets: &[ZfsDataset], search: &str) -> Vec<ZfsDataset> {
    if search.is_empty() {
        return datasets.to_vec();
    }
    let q = search.to_lowercase();
    datasets
        .iter()
        .filter(|d| d.name.to_lowercase().contains(&q))
        .cloned()
        .collect()
}

/// `flattenTree(buildTree(datasets), expanded)`.
pub fn build_flat(datasets: &[ZfsDataset], expanded: &HashSet<String>) -> Vec<FlatItem> {
    let mut sorted: Vec<&ZfsDataset> = datasets.iter().collect();
    sorted.sort_by(|a, b| locale_cmp(&a.name, &b.name));
    // name → node index (a later duplicate overwrites, like Map.set)
    let mut index: HashMap<&str, usize> = HashMap::new();
    for (i, d) in sorted.iter().enumerate() {
        index.insert(d.name.as_str(), i);
    }
    let mut depth = vec![0usize; sorted.len()];
    let mut children: Vec<Vec<usize>> = vec![vec![]; sorted.len()];
    let mut roots = vec![];
    for (i, d) in sorted.iter().enumerate() {
        let node = index[d.name.as_str()];
        let parent_name = match d.name.rfind('/') {
            Some(p) => &d.name[..p],
            None => "",
        };
        match index.get(parent_name) {
            Some(&p) if !parent_name.is_empty() => {
                depth[node] = depth[p] + 1;
                children[p].push(i);
            }
            _ => roots.push(i),
        }
    }
    fn walk(
        nodes: &[usize],
        sorted: &[&ZfsDataset],
        depth: &[usize],
        children: &[Vec<usize>],
        expanded: &HashSet<String>,
        out: &mut Vec<FlatItem>,
    ) {
        for &n in nodes {
            let ds = sorted[n];
            out.push(FlatItem {
                dataset: ds.clone(),
                depth: depth[n],
                has_children: !children[n].is_empty(),
            });
            if expanded.contains(&ds.name) && !children[n].is_empty() {
                walk(&children[n], sorted, depth, children, expanded, out);
            }
        }
    }
    let mut out = Vec::with_capacity(sorted.len());
    walk(&roots, &sorted, &depth, &children, expanded, &mut out);
    out
}

/// `sortedFlat` memo (stable sort; descending negates the comparison).
pub fn sort_flat(items: &[FlatItem], field: SortField, dir: SortDir) -> Vec<FlatItem> {
    let mut v = items.to_vec();
    v.sort_by(|a, b| {
        let (da, db) = (&a.dataset, &b.dataset);
        let cmp = match field {
            SortField::Name => locale_cmp(&da.name, &db.name),
            SortField::Used => da
                .used_bytes
                .partial_cmp(&db.used_bytes)
                .unwrap_or(Ordering::Equal),
            SortField::Avail => da
                .avail_bytes
                .partial_cmp(&db.avail_bytes)
                .unwrap_or(Ordering::Equal),
            // The UI model has no `type`, so every row is "filesystem".
            SortField::Type => Ordering::Equal,
            SortField::Compression => locale_cmp(&da.compression, &db.compression),
            SortField::Mountpoint => locale_cmp(&da.mountpoint, &db.mountpoint),
        };
        if dir == SortDir::Asc {
            cmp
        } else {
            cmp.reverse()
        }
    });
    v
}

/// `poolGroups` memo: rows grouped by their pool, in first-seen order.
pub fn group_by_pool(items: &[FlatItem]) -> Vec<(String, Vec<FlatItem>)> {
    let mut groups: Vec<(String, Vec<FlatItem>)> = vec![];
    for it in items {
        let pool = it.dataset.name.split('/').next().unwrap_or("").to_string();
        match groups.iter_mut().find(|(p, _)| *p == pool) {
            Some((_, v)) => v.push(it.clone()),
            None => groups.push((pool, vec![it.clone()])),
        }
    }
    groups
}

/// `parentOptionsByPool` memo.
pub fn parent_options(pools: &[String], datasets: &[String]) -> Vec<(String, Vec<String>)> {
    pools
        .iter()
        .map(|p| {
            let prefix = format!("{p}/");
            let mut c: Vec<String> = datasets
                .iter()
                .filter(|n| n.starts_with(&prefix))
                .cloned()
                .collect();
            c.sort();
            (p.clone(), c)
        })
        .collect()
}

/// Whether a delete error offers "Force".
pub fn can_force(msg: &str) -> bool {
    let m = msg.to_lowercase();
    m.contains("busy") || m.contains("children") || m.contains("dependent") || m.contains("mount")
}

/// First line of a rewrite error, truncated to 120 characters + "…".
pub fn rewrite_error_text(raw: &str) -> String {
    let first = raw.split('\n').next().unwrap_or("");
    if first.chars().count() > 120 {
        format!("{}…", first.chars().take(120).collect::<String>())
    } else {
        first.to_string()
    }
}

/// `'/mnt/' + name.replace(/\//g, '-')`
pub fn default_mountpoint(name: &str) -> String {
    format!("/mnt/{}", name.replace('/', "-"))
}

/// ZVOL fill: `Math.min(parseFloat(used) / parseFloat(volsize) * 100, 100) || 0`.
pub fn vol_pct(used: f64, volsize: f64) -> f64 {
    let p = used / volsize * 100.0;
    if p.is_nan() {
        return 0.0;
    }
    let m = p.min(100.0);
    if m == 0.0 {
        0.0
    } else {
        m
    }
}

fn plural(n: usize) -> &'static str {
    if n != 1 {
        "s"
    } else {
        ""
    }
}

/// `ds.name.split('/').pop()`
pub fn leaf_name(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

// ── Shared styles ────────────────────────────────────────────────────────────

const FIELD_LABEL: &str = "font-size: 10px; font-weight: 700; letter-spacing: 0.08em; text-transform: uppercase; color: var(--text-muted); font-family: var(--font-ui); display: block; margin-bottom: 8px;";

const FIELD_INPUT: &str = "width: 100%; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); padding: 10px 14px; font-size: 13px; color: var(--text-primary); font-family: var(--font-ui); outline: none; box-sizing: border-box;";

const FIELD_INPUT_MONO: &str = "width: 100%; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); padding: 10px 14px; font-size: 13px; color: var(--text-primary); font-family: var(--font-mono); outline: none; box-sizing: border-box;";

const FIELD_SELECT_EXTRA: &str = "cursor: pointer; font-family: var(--font-ui); appearance: none; background-image: url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='12' height='12' viewBox='0 0 24 24' fill='none' stroke='%2371717a' stroke-width='2'%3E%3Cpath d='M6 9l6 6 6-6'/%3E%3C/svg%3E\"); background-repeat: no-repeat; background-position: right 12px center; padding-right: 36px;";

const ACT_BTN: &str = "width: 28px; height: 28px; border-radius: var(--radius-sm); display: flex; align-items: center; justify-content: center; background: transparent; border: 1px solid var(--border); cursor: pointer; color: var(--text-muted); transition: all 0.12s;";

const ERR_BOX: &str = "display: flex; gap: 10px; padding: 10px 14px; background: var(--danger-dim); border: 1px solid rgba(239,68,68,0.2); border-radius: var(--radius);";

// ── Local modal (DatasetList had its own variant: z-index 200, 90vh) ─────────

#[component]
fn DsModal(
    #[prop(into)] title: String,
    #[prop(into)] on_close: Callback<()>,
    #[prop(default = 440.0)] max_width: f64,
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
                style=format!(
                    "animation-duration: 0.22s; width: 100%; max-width: {}px; padding: 28px; border-radius: 14px; box-shadow: 0 8px 40px rgba(0,0,0,0.4); overflow-y: auto; max-height: 90vh;",
                    fmt_num(max_width),
                )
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

/// Spinner icon (`<Loader2 className="animate-spin" />`).
fn spinner(size: f64) -> AnyView {
    view! { <Icon name="Loader2" size=size class="animate-spin" /> }.into_any()
}

// ── Page state shared by the row renderers ───────────────────────────────────

#[derive(Clone, Copy)]
struct Page {
    sorted_flat: Memo<Vec<FlatItem>>,
    expanded: RwSignal<HashSet<String>>,
    rewrite_state: RwSignal<HashMap<String, bool>>,
    settings_open_for: RwSignal<Option<String>>,
    confirm_rewrite: RwSignal<Option<String>>,
    open_mount: Callback<String>,
    open_delete: Callback<String>,
    sort_field: RwSignal<SortField>,
    sort_dir: RwSignal<SortDir>,
    anim_enabled: bool,
}

impl Page {
    fn toggle_expand(&self, name: &str) {
        self.expanded.update(|s| {
            if !s.remove(name) {
                s.insert(name.to_string());
            }
        });
    }

    fn handle_sort(&self, field: SortField) {
        let (f, d) = next_sort(field, self.sort_field.get(), self.sort_dir.get());
        self.sort_field.set(f);
        self.sort_dir.set(d);
    }
}

/// Sortable `<th>` with the active arrow.
fn sort_th(
    page: Page,
    field: SortField,
    label: &'static str,
    extra: &'static str,
) -> impl IntoView {
    let active = move || page.sort_field.get() == field;
    view! {
        <th
            style=format!("{extra}cursor: pointer;")
            class=move || if active() { "sort-active" } else { "" }
            on:click=move |_| page.handle_sort(field)
        >
            {label}
            " "
            {move || {
                active()
                    .then(|| {
                        let n = if page.sort_dir.get() == SortDir::Asc { "ArrowUp" } else { "ArrowDown" };
                        view! { <Icon name=n size=10.0 style="display: inline;" /> }
                    })
            }}
        </th>
    }
}

/// Action button with the hover colours of the old `onMouseEnter/Leave`.
fn act_btn(
    title: &'static str,
    hover_color: &'static str,
    hover_border: &'static str,
    on_click: impl Fn() + 'static,
    disabled: Signal<bool>,
    icon: impl IntoView + 'static,
) -> impl IntoView {
    view! {
        <button
            title=title
            on:click=move |_| on_click()
            disabled=move || disabled.get()
            style=ACT_BTN
            on:mouseenter=move |ev| {
                set_target_styles(&ev, &[("color", hover_color), ("border-color", hover_border)])
            }
            on:mouseleave=move |ev| {
                set_target_styles(
                    &ev,
                    &[("color", "var(--text-muted)"), ("border-color", "var(--border)")],
                )
            }
        >
            {icon}
        </button>
    }
}

/// One dataset row. The `<tr>` is created once per dataset name (so the entry
/// animation plays only on mount); its content follows the live data.
fn dataset_row(page: Page, name: String, idx: usize) -> impl IntoView {
    let lookup = name.clone();
    let item = Memo::new(move |_| {
        page.sorted_flat
            .with(|v| v.iter().find(|i| i.dataset.name == lookup).cloned())
    });
    let ds = move || item.get().map(|i| i.dataset).unwrap_or_default();
    let depth = move || item.with(|i| i.as_ref().map(|i| i.depth).unwrap_or(0));
    let has_children = move || item.with(|i| i.as_ref().is_some_and(|i| i.has_children));
    let name_c = StoredValue::new(name.clone());
    let is_expanded = move || name_c.with_value(|n| page.expanded.with(|s| s.contains(n)));
    let rewriting = Signal::derive(move || {
        name_c.with_value(|n| {
            page.rewrite_state
                .with(|s| s.get(n).copied().unwrap_or(false))
        })
    });

    let (cls, anim_style) = if page.anim_enabled {
        (
            "fx-slide-down",
            format!(
                "animation-duration: 0.18s; animation-delay: {}s;",
                fmt_num(idx.min(20) as f64 * 30.0 / 1000.0)
            ),
        )
    } else {
        ("", String::new())
    };

    view! {
        <tr class=cls style=anim_style>
            <td style=move || format!("padding-left: {}px;", 8 + depth() * 18)>
                <div style="display: flex; align-items: center; gap: 6px;">
                    {move || {
                        (depth() > 0)
                            .then(|| {
                                view! {
                                    <div style="width: 10px; height: 1px; background: var(--border); flex-shrink: 0;" />
                                }
                            })
                    }}
                    {move || {
                        if has_children() {
                            view! {
                                <button
                                    on:click=move |_| name_c.with_value(|n| page.toggle_expand(n))
                                    style="width: 16px; height: 16px; display: flex; align-items: center; justify-content: center; background: none; border: none; cursor: pointer; color: var(--text-muted); padding: 0px; flex-shrink: 0;"
                                >
                                    <Icon
                                        name=Signal::derive(move || {
                                            if is_expanded() { "ChevronDown" } else { "ChevronRight" }
                                                .to_string()
                                        })
                                        size=11.0
                                    />
                                </button>
                            }
                                .into_any()
                        } else {
                            view! { <div style="width: 16px; flex-shrink: 0;" /> }.into_any()
                        }
                    }}
                    <div style="width: 24px; height: 24px; border-radius: var(--radius-sm); flex-shrink: 0; background: var(--bg-elevated); border: 1px solid var(--border); display: flex; align-items: center; justify-content: center; color: var(--text-muted);">
                        <Icon
                            name=Signal::derive(move || {
                                if has_children() {
                                    if is_expanded() { "FolderOpen" } else { "Folder" }
                                } else {
                                    "HardDrive"
                                }
                                    .to_string()
                            })
                            size=12.0
                            stroke_width=1.5
                        />
                    </div>
                    <div style="min-width: 0px;">
                        <div style="display: flex; align-items: center; gap: 5px;">
                            <span style="font-family: var(--font-mono); font-size: 13px; color: var(--text-primary); font-weight: 500;">
                                {leaf_name(&name).to_string()}
                            </span>
                            {move || {
                                ds()
                                    .readonly
                                    .then(|| {
                                        view! {
                                            <Icon
                                                name="Lock"
                                                size=9.0
                                                style="color: var(--warning); flex-shrink: 0;"
                                            />
                                        }
                                    })
                            }}
                        </div>
                        <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono); margin-top: 1px;">
                            {name.clone()}
                        </div>
                    </div>
                </div>
            </td>
            <td>
                <span class="badge badge-fs">"FS"</span>
            </td>
            <td>
                <span style="font-family: var(--font-mono); font-size: 12px; color: var(--text-secondary);">
                    {move || ds().used}
                </span>
            </td>
            <td>
                <span style="font-family: var(--font-mono); font-size: 12px; color: var(--text-muted);">
                    {move || ds().avail}
                </span>
            </td>
            <td>
                <span style="font-family: var(--font-mono); font-size: 12px; color: var(--text-secondary);">
                    {move || ds().refer}
                </span>
            </td>
            <td>
                <span class="badge">{move || ds().compression}</span>
            </td>
            <td>
                <span style="font-family: var(--font-mono); font-size: 11px; color: var(--text-muted);">
                    {move || {
                        let mp = ds().mountpoint;
                        if !mp.is_empty() && mp != "none" { mp } else { "—".to_string() }
                    }}
                </span>
            </td>
            <td>
                <div class="row-actions" style="display: flex; justify-content: flex-end; gap: 4px;">
                    {act_btn(
                        "Mount (persistent)",
                        "var(--success)",
                        "rgba(34,197,94,0.3)",
                        move || name_c.with_value(|n| page.open_mount.run(n.clone())),
                        Signal::stored(false),
                        view! { <Icon name="Download" size=12.0 /> },
                    )}
                    {act_btn(
                        "Rewrite Data (rebalance)",
                        "var(--info)",
                        "rgba(56,189,248,0.3)",
                        move || name_c.with_value(|n| page.confirm_rewrite.set(Some(n.clone()))),
                        rewriting,
                        move || {
                            if rewriting.get() {
                                spinner(12.0)
                            } else {
                                view! { <Icon name="RotateCcw" size=12.0 /> }.into_any()
                            }
                        },
                    )}
                    {act_btn(
                        "Dataset Settings",
                        "var(--text-primary)",
                        "rgba(255,255,255,0.15)",
                        move || name_c.with_value(|n| page.settings_open_for.set(Some(n.clone()))),
                        Signal::stored(false),
                        view! { <Icon name="Settings" size=12.0 /> },
                    )}
                    {act_btn(
                        "Destroy",
                        "var(--danger)",
                        "rgba(239,68,68,0.3)",
                        move || name_c.with_value(|n| page.open_delete.run(n.clone())),
                        Signal::stored(false),
                        view! { <Icon name="Trash2" size=12.0 /> },
                    )}
                </div>
            </td>
        </tr>
    }
}

// ── Page component ───────────────────────────────────────────────────────────

#[component]
pub fn DatasetList() -> impl IntoView {
    let app = use_app();
    let notifs = use_notifications();
    let datasets = app.datasets;
    let volumes = app.volumes;
    let pools = app.pools;

    let search = RwSignal::new(String::new());
    let sort_field = RwSignal::new(SortField::Name);
    let sort_dir = RwSignal::new(SortDir::Asc);
    let show_create = RwSignal::new(false);
    let new_name = RwSignal::new(String::new());
    let parent_pool = RwSignal::new(String::new());
    let creating = RwSignal::new(false);
    let delete_target = RwSignal::new(None::<String>);
    let delete_error = RwSignal::new(String::new());
    let can_force_sig = RwSignal::new(false);
    let deleting = RwSignal::new(false);
    let expanded = RwSignal::new(HashSet::<String>::new());
    let rewrite_state = RwSignal::new(HashMap::<String, bool>::new());
    let settings_open_for = RwSignal::new(None::<String>);
    let confirm_rewrite = RwSignal::new(None::<String>);
    let mount_target = RwSignal::new(None::<String>);
    let mountpoint = RwSignal::new(String::new());
    let mount_encrypted = RwSignal::new(false);
    let mounting = RwSignal::new(false);
    let mount_result = RwSignal::new(None::<Vec<String>>);
    let mount_error = RwSignal::new(String::new());
    let anim_enabled = ls_get("page_animations").as_deref() != Some("false");

    // Expand every node whenever the number of datasets changes.
    Effect::new(move |prev: Option<usize>| {
        let (len, all) = datasets.with(|d| {
            let names: HashSet<String> = d.iter().map(|x| x.name.clone()).collect();
            (d.len(), names)
        });
        if prev != Some(len) {
            expanded.set(all);
        }
        len
    });

    // Rewrite status polling (every 4 s, restarted when the dataset list changes).
    Effect::new(move |_| {
        let names: Vec<String> = datasets.with(|d| d.iter().map(|x| x.name.clone()).collect());
        let poll = move |names: Vec<String>| {
            for name in names {
                spawn_local(async move {
                    if let Ok(res) = api::get_rewrite_status(&name).await {
                        let v = res.t("in_progress");
                        let _ = rewrite_state.try_update(|s| {
                            s.insert(name, v);
                        });
                    }
                });
            }
        };
        poll(names.clone());
        if let Ok(h) =
            set_interval_with_handle(move || poll(names.clone()), Duration::from_millis(4000))
        {
            on_cleanup(move || h.clear());
        }
    });

    let show_toast = move |msg: String, ok: bool| {
        if ok {
            notifs.notify(NotifType::Success, "Success", msg);
        } else {
            notifs.notify(NotifType::Error, "Error", msg);
        }
    };

    let filtered = Memo::new(move |_| datasets.with(|d| search.with(|q| filter_datasets(d, q))));
    let flat_items = Memo::new(move |_| filtered.with(|f| expanded.with(|e| build_flat(f, e))));
    let sorted_flat =
        Memo::new(move |_| flat_items.with(|f| sort_flat(f, sort_field.get(), sort_dir.get())));
    let pool_groups = Memo::new(move |_| sorted_flat.with(|s| group_by_pool(s)));
    let pool_names = Memo::new(move |_| {
        pool_groups.with(|g| g.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>())
    });
    let parent_opts = Memo::new(move |_| {
        let p: Vec<String> = pools.with(|p| p.iter().map(|x| x.name.clone()).collect());
        let d: Vec<String> = datasets.with(|d| d.iter().map(|x| x.name.clone()).collect());
        parent_options(&p, &d)
    });

    // ── Actions ──
    let handle_create = move || {
        let parent = parent_pool.get_untracked();
        let nm = new_name.get_untracked();
        if parent.is_empty() || nm.trim().is_empty() {
            return;
        }
        let full = format!("{}/{}", parent, nm.trim());
        creating.set(true);
        spawn_local(async move {
            match api::create_dataset(&full, vec![]).await {
                Ok(_) => {
                    show_toast(format!("Dataset \"{full}\" created"), true);
                    let _ = show_create.try_set(false);
                    let _ = new_name.try_set(String::new());
                    app.refresh();
                }
                Err(e) => show_toast(
                    if e.is_empty() {
                        "Failed to create dataset".into()
                    } else {
                        e
                    },
                    false,
                ),
            }
            let _ = creating.try_set(false);
        });
    };

    let open_delete = Callback::new(move |name: String| {
        delete_target.set(Some(name));
        delete_error.set(String::new());
        can_force_sig.set(false);
    });

    let handle_delete = move |force: bool| {
        let Some(target) = delete_target.get_untracked() else {
            return;
        };
        deleting.set(true);
        delete_error.set(String::new());
        spawn_local(async move {
            match api::delete_dataset(&target, force, force).await {
                Ok(_) => {
                    show_toast("Dataset deleted".into(), true);
                    let _ = delete_target.try_set(None);
                    app.refresh();
                }
                Err(e) => {
                    let msg = if e.is_empty() {
                        "Failed to delete dataset".to_string()
                    } else {
                        e
                    };
                    let _ = can_force_sig.try_set(can_force(&msg));
                    let _ = delete_error.try_set(msg);
                }
            }
            let _ = deleting.try_set(false);
        });
    };

    let open_mount = Callback::new(move |name: String| {
        mountpoint.set(default_mountpoint(&name));
        mount_target.set(Some(name));
        mount_encrypted.set(false);
        mounting.set(false);
        mount_result.set(None);
        mount_error.set(String::new());
    });

    let handle_mount = move || {
        let Some(target) = mount_target.get_untracked() else {
            return;
        };
        let mp = mountpoint.get_untracked();
        if mp.trim().is_empty() {
            return;
        }
        let mp = mp.trim().to_string();
        let enc = mount_encrypted.get_untracked();
        mounting.set(true);
        mount_error.set(String::new());
        mount_result.set(None);
        spawn_local(async move {
            match api::mount_dataset_persistent(&target, &mp, enc).await {
                Ok(res) => {
                    let steps: Vec<String> =
                        res.arr("steps").iter().map(crate::js::js_string).collect();
                    let _ = mount_result.try_set(Some(steps));
                    show_toast(format!("Mounted {target}"), true);
                    app.refresh();
                }
                Err(e) => {
                    let _ = mount_error.try_set(if e.is_empty() {
                        "Mount failed".into()
                    } else {
                        e
                    });
                }
            }
            let _ = mounting.try_set(false);
        });
    };

    let start_rewrite = move |name: String| {
        rewrite_state.update(|s| {
            s.insert(name.clone(), true);
        });
        spawn_local(async move {
            match api::rewrite_dataset(&name).await {
                Ok(_) => show_toast(format!("Rewrite started on \"{name}\""), true),
                Err(e) => {
                    let raw = if e.is_empty() {
                        "Rewrite failed".to_string()
                    } else {
                        e
                    };
                    show_toast(rewrite_error_text(&raw), false);
                    let _ = rewrite_state.try_update(|s| {
                        s.insert(name, false);
                    });
                }
            }
        });
    };

    let page = Page {
        sorted_flat,
        expanded,
        rewrite_state,
        settings_open_for,
        confirm_rewrite,
        open_mount,
        open_delete,
        sort_field,
        sort_dir,
        anim_enabled,
    };

    // ── Modals ──
    let create_modal = move || {
        show_create.get().then(|| {
            view! {
                <DsModal title="Create Dataset" on_close=move |_| show_create.set(false)>
                    <div style="display: flex; flex-direction: column; gap: 18px;">
                        <div>
                            <label style=FIELD_LABEL>"Parent Pool / Dataset"</label>
                            <select
                                prop:value=move || parent_pool.get()
                                on:change=move |ev| parent_pool.set(event_target_value(&ev))
                                style=format!("{FIELD_INPUT}{FIELD_SELECT_EXTRA}")
                            >
                                <option value="" selected=move || parent_pool.get().is_empty()>
                                    "Select parent…"
                                </option>
                                {move || {
                                    parent_opts
                                        .get()
                                        .into_iter()
                                        .map(|(pool, children)| {
                                            let p2 = pool.clone();
                                            view! {
                                                <optgroup label=format!("── {pool} ──")>
                                                    <option
                                                        value=pool.clone()
                                                        selected=move || parent_pool.get() == p2
                                                    >
                                                        {format!("{pool}  (pool root)")}
                                                    </option>
                                                    {children
                                                        .into_iter()
                                                        .map(|n| {
                                                            let n2 = n.clone();
                                                            view! {
                                                                <option
                                                                    value=n.clone()
                                                                    selected=move || parent_pool.get() == n2
                                                                >
                                                                    {n.clone()}
                                                                </option>
                                                            }
                                                        })
                                                        .collect_view()}
                                                </optgroup>
                                            }
                                        })
                                        .collect_view()
                                }}
                            </select>
                        </div>
                        <div>
                            <label style=FIELD_LABEL>"Dataset Name"</label>
                            <input
                                type="text"
                                placeholder="e.g. mydata"
                                prop:value=move || new_name.get()
                                on:input=move |ev| new_name.set(event_target_value(&ev))
                                on:keydown=move |ev: KeyboardEvent| {
                                    if ev.key() == "Enter" {
                                        handle_create();
                                    }
                                }
                                style=FIELD_INPUT_MONO
                            />
                            {move || {
                                let (p, n) = (parent_pool.get(), new_name.get());
                                (!p.is_empty() && !n.is_empty())
                                    .then(|| {
                                        view! {
                                            <p style="margin-top: 6px; font-size: 11px; font-family: var(--font-mono); color: var(--accent); opacity: 0.7;">
                                                {format!("{p}/{n}")}
                                            </p>
                                        }
                                    })
                            }}
                        </div>
                        <div style="display: flex; gap: 10px; padding-top: 4px;">
                            <button
                                class="btn btn-secondary"
                                style="flex: 1;"
                                on:click=move |_| show_create.set(false)
                            >
                                "Cancel"
                            </button>
                            <button
                                class="btn btn-primary"
                                style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 6px;"
                                on:click=move |_| handle_create()
                                disabled=move || {
                                    creating.get() || parent_pool.get().is_empty()
                                        || new_name.get().trim().is_empty()
                                }
                            >
                                {move || {
                                    if creating.get() {
                                        spinner(14.0)
                                    } else {
                                        view! { <Icon name="Plus" size=14.0 /> }.into_any()
                                    }
                                }}
                                {move || if creating.get() { "Creating..." } else { "Create" }}
                            </button>
                        </div>
                    </div>
                </DsModal>
            }
        })
    };

    let delete_modal = move || {
        delete_target.get().map(|target| {
            view! {
                <DsModal title="Delete Dataset" on_close=move |_| delete_target.set(None)>
                    <div style="display: flex; flex-direction: column; gap: 18px;">
                        <div style="display: flex; gap: 12px; padding: 12px 14px; background: var(--danger-dim); border: 1px solid rgba(239,68,68,0.2); border-radius: var(--radius);">
                            <Icon
                                name="AlertTriangle"
                                size=18.0
                                style="color: var(--danger); flex-shrink: 0; margin-top: 1px;"
                            />
                            <div>
                                <p style="font-size: 13px; font-weight: 600; color: var(--text-primary); font-family: var(--font-ui); margin: 0px 0px 4px;">
                                    "This will permanently destroy the dataset and all data."
                                </p>
                                <p style="font-size: 11px; font-family: var(--font-mono); color: var(--text-muted); margin: 0px; word-break: break-all;">
                                    {target}
                                </p>
                            </div>
                        </div>
                        {move || {
                            let err = delete_error.get();
                            (!err.is_empty())
                                .then(|| {
                                    view! {
                                        <div style=ERR_BOX>
                                            <Icon
                                                name="XCircle"
                                                size=14.0
                                                style="color: var(--danger); flex-shrink: 0; margin-top: 1px;"
                                            />
                                            <div>
                                                <p style="font-size: 12px; color: var(--danger); margin: 0px;">
                                                    {err}
                                                </p>
                                                {move || {
                                                    can_force_sig
                                                        .get()
                                                        .then(|| {
                                                            view! {
                                                                <p style="font-size: 10px; color: var(--danger); opacity: 0.7; margin: 4px 0px 0px;">
                                                                    "Has open handles or children — use Force Delete to override."
                                                                </p>
                                                            }
                                                        })
                                                }}
                                            </div>
                                        </div>
                                    }
                                })
                        }}
                        <div style="display: flex; gap: 10px;">
                            <button
                                class="btn btn-secondary"
                                style="flex: 1;"
                                on:click=move |_| delete_target.set(None)
                            >
                                "Cancel"
                            </button>
                            {move || {
                                can_force_sig
                                    .get()
                                    .then(|| {
                                        view! {
                                            <button
                                                class="btn"
                                                style="display: flex; align-items: center; gap: 6px; background: var(--warning-dim); border: 1px solid rgba(245,158,11,0.25); color: var(--warning);"
                                                on:click=move |_| handle_delete(true)
                                                disabled=move || deleting.get()
                                            >
                                                {move || {
                                                    if deleting.get() {
                                                        spinner(13.0)
                                                    } else {
                                                        view! { <Icon name="AlertTriangle" size=13.0 /> }
                                                            .into_any()
                                                    }
                                                }}
                                                "Force"
                                            </button>
                                        }
                                    })
                            }}
                            <button
                                class="btn btn-danger"
                                style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 6px;"
                                on:click=move |_| handle_delete(false)
                                disabled=move || deleting.get()
                            >
                                {move || {
                                    if deleting.get() {
                                        spinner(14.0)
                                    } else {
                                        view! { <Icon name="Trash2" size=14.0 /> }.into_any()
                                    }
                                }}
                                {move || if deleting.get() { "Deleting..." } else { "Destroy" }}
                            </button>
                        </div>
                    </div>
                </DsModal>
            }
        })
    };

    let close_mount = move || {
        mount_target.set(None);
        mount_result.set(None);
    };
    let mount_modal = move || {
        mount_target.get().map(|target| {
            let form = move || {
                view! {
                    <div>
                        <label style=FIELD_LABEL>"Mountpoint"</label>
                        <input
                            type="text"
                            prop:value=move || mountpoint.get()
                            on:input=move |ev| mountpoint.set(event_target_value(&ev))
                            placeholder="/mnt/tank-data"
                            style=FIELD_INPUT_MONO
                            on:keydown=move |ev: KeyboardEvent| {
                                if ev.key() == "Enter" {
                                    handle_mount();
                                }
                            }
                        />
                        <div style="font-size: 10px; color: var(--text-muted); margin-top: 4px;">
                            "Sets "
                            <code style="font-family: var(--font-mono);">"mountpoint"</code>
                            " and "
                            <code style="font-family: var(--font-mono);">"canmount=on"</code>
                            " permanently. Auto-mounted at every boot."
                        </div>
                    </div>
                    <label style="display: flex; align-items: center; gap: 12px; cursor: pointer;">
                        <button
                            on:click=move |_| mount_encrypted.update(|v| *v = !*v)
                            style=move || {
                                let on = mount_encrypted.get();
                                format!(
                                    "width: 36px; height: 20px; border-radius: 10px; background: {}; border: 1px solid {}; position: relative; cursor: pointer; transition: all 0.2s; flex-shrink: 0;",
                                    if on { "var(--accent)" } else { "var(--bg-elevated)" },
                                    if on { "var(--accent)" } else { "var(--border)" },
                                )
                            }
                        >
                            <div style=move || {
                                format!(
                                    "position: absolute; top: 2px; left: {}px; width: 14px; height: 14px; border-radius: 7px; background: rgb(255, 255, 255); transition: left 0.2s;",
                                    if mount_encrypted.get() { 17 } else { 2 },
                                )
                            } />
                        </button>
                        <div>
                            <div style="font-size: 12px; color: var(--text-primary); font-family: var(--font-ui);">
                                "Encrypted dataset"
                            </div>
                            <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-ui); margin-top: 1px;">
                                "Generates a keyfile and registers early-boot key loading"
                            </div>
                        </div>
                    </label>
                    {move || {
                        let err = mount_error.get();
                        (!err.is_empty())
                            .then(|| {
                                view! {
                                    <div style=ERR_BOX>
                                        <Icon
                                            name="XCircle"
                                            size=14.0
                                            style="color: var(--danger); flex-shrink: 0; margin-top: 1px;"
                                        />
                                        <span style="font-size: 12px; color: var(--danger);">{err}</span>
                                    </div>
                                }
                            })
                    }}
                    <div style="display: flex; gap: 10px; padding-top: 4px;">
                        <button
                            class="btn btn-secondary"
                            style="flex: 1;"
                            on:click=move |_| mount_target.set(None)
                        >
                            "Cancel"
                        </button>
                        <button
                            class="btn btn-primary"
                            style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 6px;"
                            on:click=move |_| handle_mount()
                            disabled=move || mounting.get() || mountpoint.get().trim().is_empty()
                        >
                            {move || {
                                if mounting.get() {
                                    spinner(14.0)
                                } else {
                                    view! { <Icon name="Download" size=14.0 /> }.into_any()
                                }
                            }}
                            {move || if mounting.get() { "Mounting…" } else { "Mount" }}
                        </button>
                    </div>
                }
            };
            view! {
                <DsModal
                    title="Mount Dataset Persistently"
                    on_close=move |_| close_mount()
                    max_width=500.0
                >
                    <div style="display: flex; flex-direction: column; gap: 16px;">
                        <div style="padding: 8px 12px; background: var(--bg-elevated); border-radius: var(--radius); border: 1px solid var(--border);">
                            <span style="font-family: var(--font-mono); font-size: 12px; color: var(--accent);">
                                {target}
                            </span>
                        </div>
                        {move || match mount_result.get() {
                            Some(steps) => {
                                view! {
                                    <div style="padding: 12px 14px; background: rgba(34,197,94,0.06); border: 1px solid rgba(34,197,94,0.25); border-radius: var(--radius);">
                                        <div style="font-size: 12px; font-weight: 600; color: var(--success); margin-bottom: 8px;">
                                            "Mount successful"
                                        </div>
                                        <ul style="margin: 0px; padding: 0px 0px 0px 16px;">
                                            {steps
                                                .into_iter()
                                                .map(|s| {
                                                    view! {
                                                        <li style="font-size: 11px; color: var(--text-muted); font-family: var(--font-mono); margin-bottom: 3px;">
                                                            {s}
                                                        </li>
                                                    }
                                                })
                                                .collect_view()}
                                        </ul>
                                    </div>
                                    <button class="btn btn-secondary" on:click=move |_| close_mount()>
                                        "Close"
                                    </button>
                                }
                                    .into_any()
                            }
                            None => form().into_any(),
                        }}
                    </div>
                </DsModal>
            }
        })
    };

    let settings_popout = move || {
        settings_open_for.get().map(|name| {
            let saved_name = name.clone();
            view! {
                <DatasetSettingsPopout
                    dataset_name=name
                    on_close=move |_| settings_open_for.set(None)
                    on_saved=move |_| {
                        show_toast(format!("Settings saved for {saved_name}"), true);
                        app.refresh();
                    }
                />
            }
        })
    };

    let confirm_modal = move || {
        confirm_rewrite.get().map(|name| {
            let message = format!(
                "Are you sure you want to start a ZFS rewrite on dataset \"{name}\"? This operation sequentially rewrites all blocks to clear fragmentation or defragment the dataset. It cannot be cancelled once started and may severely degrade I/O performance until completion."
            );
            view! {
                <div style="position: fixed; inset: 0px; background: rgba(0,0,0,0.8); display: flex; align-items: center; justify-content: center; z-index: 1100; backdrop-filter: blur(4px); animation: fadeIn 0.2s ease-out;">
                    <div style="background: var(--bg-surface); padding: 24px; border-radius: var(--radius-lg); border: 1px solid var(--border); max-width: 400px; width: 100%; box-shadow: 0 20px 50px rgba(0,0,0,0.6);">
                        <div style="display: flex; align-items: center; gap: 12px; margin-bottom: 16px;">
                            <div style="width: 40px; height: 40px; border-radius: 50%; background: rgba(239, 68, 68, 0.1); border: 1px solid rgba(239, 68, 68, 0.2); display: flex; align-items: center; justify-content: center; color: var(--danger);">
                                <Icon name="AlertTriangle" size=20.0 />
                            </div>
                            <h4 style="margin: 0px; font-size: 16px; font-weight: 700; color: var(--text-primary);">
                                "Start Dataset Rewrite"
                            </h4>
                        </div>
                        <p style="color: var(--text-muted); font-size: 13px; line-height: 1.5; margin: 0px 0px 20px;">
                            {message}
                        </p>
                        <div style="display: flex; justify-content: flex-end; gap: 12px;">
                            <button
                                class="btn btn-secondary"
                                on:click=move |_| confirm_rewrite.set(None)
                                style="padding: 8px 16px; font-size: 13px;"
                            >
                                "Cancel"
                            </button>
                            <button
                                class="btn btn-primary"
                                on:click=move |_| {
                                    start_rewrite(name.clone());
                                    confirm_rewrite.set(None);
                                }
                                style="padding: 8px 16px; font-size: 13px; background: var(--danger); border-color: var(--danger);"
                            >
                                "Confirm"
                            </button>
                        </div>
                    </div>
                </div>
            }
        })
    };

    // ── Table ──
    let table = move || {
        if pool_groups.with(|g| g.is_empty()) {
            view! {
                <div style="padding: 80px 40px; display: flex; flex-direction: column; align-items: center; text-align: center;">
                    <Icon
                        name="Layers"
                        size=36.0
                        style="color: var(--text-muted); opacity: 0.2; margin-bottom: 16px;"
                        stroke_width=1.0
                    />
                    <p style="font-size: 13px; color: var(--text-muted); font-family: var(--font-ui);">
                        {move || {
                            if search.get().is_empty() { "No datasets found" } else { "No matching datasets" }
                        }}
                    </p>
                </div>
            }
                .into_any()
        } else {
            view! {
                <div style="overflow-x: auto;">
                    <table class="data-table" style="min-width: 820px;">
                        <thead>
                            <tr>
                                {sort_th(page, SortField::Name, "Name", "min-width: 240px; ")}
                                {sort_th(page, SortField::Type, "Type", "")}
                                {sort_th(page, SortField::Used, "Used", "")}
                                {sort_th(page, SortField::Avail, "Available", "")}
                                <th>"Referenced"</th>
                                {sort_th(page, SortField::Compression, "Compression", "")}
                                {sort_th(page, SortField::Mountpoint, "Mount Point", "min-width: 180px; ")}
                                <th style="text-align: right;">"Actions"</th>
                            </tr>
                        </thead>
                        <tbody>
                            <For
                                each=move || pool_names.get()
                                key=|p| p.clone()
                                children=move |pool_name| {
                                    let pn = StoredValue::new(pool_name.clone());
                                    let pool = Memo::new(move |_| {
                                        pn.with_value(|n| {
                                            pools.with(|p| p.iter().find(|x| x.name == *n).cloned())
                                        })
                                    });
                                    let rows = move || {
                                        pn.with_value(|n| {
                                            pool_groups
                                                .with(|g| {
                                                    g.iter()
                                                        .find(|(p, _)| p == n)
                                                        .map(|(_, items)| {
                                                            items
                                                                .iter()
                                                                .enumerate()
                                                                .map(|(i, it)| (i, it.dataset.name.clone()))
                                                                .collect::<Vec<_>>()
                                                        })
                                                        .unwrap_or_default()
                                                })
                                        })
                                    };
                                    view! {
                                        <tr>
                                            <td
                                                colspan="8"
                                                style="padding: 8px 16px; background: var(--bg-elevated); border-bottom: 1px solid var(--border);"
                                            >
                                                <div style="display: flex; align-items: center; gap: 10px;">
                                                    <Icon
                                                        name="Database"
                                                        size=13.0
                                                        style="color: var(--info); flex-shrink: 0;"
                                                    />
                                                    <span style="font-family: var(--font-mono); font-size: 12px; font-weight: 600; color: var(--info); text-transform: uppercase; letter-spacing: 0.05em;">
                                                        {pool_name}
                                                    </span>
                                                    {move || {
                                                        pool.get()
                                                            .map(|p| {
                                                                let badge = if p.health == "ONLINE" {
                                                                    "badge badge-success"
                                                                } else {
                                                                    "badge badge-warning"
                                                                };
                                                                view! {
                                                                    <span style="font-size: 11px; color: var(--text-muted); font-family: var(--font-ui);">
                                                                        {format!(
                                                                            "{} / {} · {}% used",
                                                                            p.alloc,
                                                                            p.size,
                                                                            fmt_num(p.cap),
                                                                        )}
                                                                    </span>
                                                                    <span class=badge>{p.health.clone()}</span>
                                                                }
                                                            })
                                                    }}
                                                </div>
                                            </td>
                                        </tr>
                                        <For
                                            each=rows
                                            key=|(_, n)| n.clone()
                                            children=move |(idx, name)| dataset_row(page, name, idx)
                                        />
                                    }
                                }
                            />
                        </tbody>
                    </table>
                </div>
            }
                .into_any()
        }
    };

    let volumes_section = move || {
        let vols = volumes.get();
        (!vols.is_empty()).then(|| {
            view! {
                <div style="margin-top: 32px;">
                    <h3 style="font-size: 11px; font-weight: 600; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.06em; margin-bottom: 16px; font-family: var(--font-ui);">
                        "ZVOL Volumes"
                    </h3>
                    <div style="display: grid; grid-template-columns: repeat(auto-fill, minmax(260px, 1fr)); gap: 14px;">
                        {vols.into_iter().enumerate().map(|(i, v)| volume_card(i, v)).collect_view()}
                    </div>
                </div>
            }
        })
    };

    view! {
        <div style="padding-bottom: 40px;">
            {create_modal}
            {delete_modal}
            {mount_modal}
            {settings_popout}

            // Page header
            <div style="display: flex; align-items: flex-start; justify-content: space-between; margin-bottom: 24px; flex-wrap: wrap; gap: 16px;">
                <div>
                    <h1 style="font-size: 22px; font-weight: 700; color: var(--text-primary); font-family: var(--font-ui); letter-spacing: -0.01em; margin: 0px;">
                        "Datasets"
                    </h1>
                    <p style="font-size: 11px; color: var(--text-muted); font-family: var(--font-ui); margin-top: 4px; letter-spacing: 0.06em; text-transform: uppercase;">
                        {move || {
                            let d = datasets.with(|d| d.len());
                            let v = volumes.with(|v| v.len());
                            format!("{d} filesystem{} · {v} zvol{}", plural(d), plural(v))
                        }}
                    </p>
                </div>
                <div style="display: flex; align-items: center; gap: 10px;">
                    <div style="position: relative;">
                        <Icon
                            name="Search"
                            size=13.0
                            style="position: absolute; left: 11px; top: 50%; transform: translateY(-50%); color: var(--text-muted); pointer-events: none;"
                        />
                        <input
                            type="text"
                            placeholder="Search datasets..."
                            prop:value=move || search.get()
                            on:input=move |ev| search.set(event_target_value(&ev))
                            class="input"
                            style="padding-left: 34px; width: 220px;"
                        />
                    </div>
                    <button
                        class="btn btn-primary"
                        style="display: flex; align-items: center; gap: 6px; white-space: nowrap;"
                        on:click=move |_| {
                            show_create.set(true);
                            parent_pool
                                .set(pools.with_untracked(|p| p.first().map(|x| x.name.clone()).unwrap_or_default()));
                        }
                    >
                        <Icon name="Plus" size=14.0 stroke_width=2.5 />
                        "Add Dataset"
                    </button>
                </div>
            </div>

            // Main table
            <div class="card" style="overflow: hidden; padding: 0px;">
                {table}
            </div>

            {volumes_section}
            {confirm_modal}
        </div>
    }
}

/// One ZVOL card (`volumes` entries are already formatted by the App).
fn volume_card(i: usize, v: Value) -> impl IntoView {
    let pct = vol_pct(js_parse_float(v.g("used")), js_parse_float(v.g("volsize")));
    let cells = [
        ("Size", js_val_text(v.g("volsize"))),
        ("Used", js_val_text(v.g("used"))),
    ];
    view! {
        <div
            class="card fx-slide-up"
            style=format!(
                "animation-delay: {}s; padding: 16px 18px;",
                fmt_num(i as f64 * 0.04),
            )
        >
            <div style="display: flex; justify-content: space-between; align-items: flex-start; margin-bottom: 14px;">
                <span style="font-family: var(--font-mono); font-size: 13px; font-weight: 600; color: var(--text-primary);">
                    {js_val_text(v.g("name"))}
                </span>
                <span class="badge badge-vol">"VOL"</span>
            </div>
            <div style="display: grid; grid-template-columns: 1fr 1fr; gap: 10px; margin-bottom: 12px;">
                {cells
                    .into_iter()
                    .map(|(label, value)| {
                        view! {
                            <div>
                                <div style="font-size: 10px; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.06em; font-family: var(--font-ui); margin-bottom: 2px;">
                                    {label}
                                </div>
                                <div style="font-family: var(--font-mono); font-size: 13px; font-weight: 600; color: var(--text-secondary);">
                                    {value}
                                </div>
                            </div>
                        }
                    })
                    .collect_view()}
            </div>
            <div class="progress-track" style="height: 4px; margin-bottom: 4px;">
                <div
                    class="progress-fill"
                    style=format!("width: {}%; background: var(--info);", fmt_num(pct))
                />
            </div>
        </div>
    }
}

/// React renders `null`/`undefined` as nothing, strings/numbers as text.
fn js_val_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        _ => crate::js::js_string(v),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ds(name: &str, used: f64) -> ZfsDataset {
        ZfsDataset {
            id: name.into(),
            name: name.into(),
            used_bytes: used,
            compression: "lz4".into(),
            ..Default::default()
        }
    }

    fn names(v: &[FlatItem]) -> Vec<(&str, usize, bool)> {
        v.iter()
            .map(|i| (i.dataset.name.as_str(), i.depth, i.has_children))
            .collect()
    }

    #[test]
    fn tree_flatten_respects_expansion() {
        let data = vec![
            ds("tank/media", 1.0),
            ds("tank", 2.0),
            ds("tank/media/a", 3.0),
            ds("backup", 4.0),
        ];
        let all: HashSet<String> = data.iter().map(|d| d.name.clone()).collect();
        let flat = build_flat(&data, &all);
        assert_eq!(
            names(&flat),
            vec![
                ("backup", 0, false),
                ("tank", 0, true),
                ("tank/media", 1, true),
                ("tank/media/a", 2, false)
            ]
        );
        let mut some = all.clone();
        some.remove("tank/media");
        let flat = build_flat(&data, &some);
        assert_eq!(
            names(&flat),
            vec![
                ("backup", 0, false),
                ("tank", 0, true),
                ("tank/media", 1, true)
            ]
        );
        let flat = build_flat(&data, &HashSet::new());
        assert_eq!(names(&flat), vec![("backup", 0, false), ("tank", 0, true)]);
    }

    #[test]
    fn orphan_becomes_root_after_filter() {
        let data = vec![ds("tank", 0.0), ds("tank/media", 0.0)];
        let f = filter_datasets(&data, "MED");
        assert_eq!(f.len(), 1);
        let flat = build_flat(&f, &HashSet::new());
        assert_eq!(names(&flat), vec![("tank/media", 0, false)]);
        assert_eq!(filter_datasets(&data, "").len(), 2);
    }

    #[test]
    fn sorting_and_toggle() {
        assert_eq!(
            next_sort(SortField::Name, SortField::Name, SortDir::Asc),
            (SortField::Name, SortDir::Desc)
        );
        assert_eq!(
            next_sort(SortField::Used, SortField::Name, SortDir::Asc),
            (SortField::Used, SortDir::Desc)
        );
        assert_eq!(
            next_sort(SortField::Name, SortField::Used, SortDir::Desc),
            (SortField::Name, SortDir::Asc)
        );
        let items: Vec<FlatItem> = [("a", 5.0), ("b", 1.0), ("c", 5.0)]
            .iter()
            .map(|(n, u)| FlatItem {
                dataset: ds(n, *u),
                depth: 0,
                has_children: false,
            })
            .collect();
        let s = sort_flat(&items, SortField::Used, SortDir::Desc);
        // stable: equal values keep their original order
        assert_eq!(
            names(&s).iter().map(|x| x.0).collect::<Vec<_>>(),
            vec!["a", "c", "b"]
        );
        let s = sort_flat(&items, SortField::Used, SortDir::Asc);
        assert_eq!(
            names(&s).iter().map(|x| x.0).collect::<Vec<_>>(),
            vec!["b", "a", "c"]
        );
        let s = sort_flat(&items, SortField::Type, SortDir::Desc);
        assert_eq!(
            names(&s).iter().map(|x| x.0).collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );
    }

    #[test]
    fn grouping_and_parent_options() {
        let items: Vec<FlatItem> = ["tank/a", "backup", "tank"]
            .iter()
            .map(|n| FlatItem {
                dataset: ds(n, 0.0),
                depth: 0,
                has_children: false,
            })
            .collect();
        let g = group_by_pool(&items);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].0, "tank");
        assert_eq!(g[0].1.len(), 2);
        assert_eq!(g[1].0, "backup");
        let opts = parent_options(
            &["tank".into(), "backup".into()],
            &[
                "tank".into(),
                "tank/z".into(),
                "tank/a".into(),
                "tankx/b".into(),
            ],
        );
        assert_eq!(
            opts[0],
            (
                "tank".to_string(),
                vec!["tank/a".to_string(), "tank/z".to_string()]
            )
        );
        assert!(opts[1].1.is_empty());
    }

    #[test]
    fn small_helpers() {
        assert!(can_force("cannot destroy: dataset is BUSY"));
        assert!(can_force("filesystem has children"));
        assert!(can_force("cannot unmount"));
        assert!(!can_force("permission denied"));
        assert_eq!(rewrite_error_text("first\nsecond"), "first");
        let long = "x".repeat(130);
        assert_eq!(rewrite_error_text(&long), format!("{}…", "x".repeat(120)));
        assert_eq!(default_mountpoint("tank/media/x"), "/mnt/tank-media-x");
        assert_eq!(vol_pct(32.0, 64.0), 50.0);
        assert_eq!(vol_pct(128.0, 64.0), 100.0);
        assert_eq!(vol_pct(f64::NAN, 64.0), 0.0);
        assert_eq!(vol_pct(0.0, 0.0), 0.0);
        assert_eq!(leaf_name("tank/media"), "media");
        assert_eq!(leaf_name("tank"), "tank");
        assert_eq!(plural(1), "");
        assert_eq!(plural(0), "s");
    }
}
