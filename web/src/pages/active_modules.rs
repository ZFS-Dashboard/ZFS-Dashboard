//! Active Modules page (port of the old `pages/ActiveModules.tsx`): installed
//! modules with schedule toggle, run now, custom actions, uninstall,
//! configuration and run history.

use crate::api;
use crate::components::common::ConfirmDialog;
use crate::components::module_config_form::{ModuleConfigForm, SaveFuture};
use crate::icons::Icon;
use crate::js::{js_string, Jv};
use crate::module_cache::{
    get_active_modules_cached, get_module_store_for_update_check, is_update_available,
};
use crate::notifications::{use_notifications, NotifType, Notifications, NotifyOpts};
use crate::types::{ActiveModule, ModuleAction, ModuleRun};
use leptos::prelude::*;
use serde_json::{Map, Value};
use std::collections::HashMap;

const BUTTON_STYLE: &str = "display: inline-flex; align-items: center; gap: 6px; height: 32px; padding: 0px 12px; border: 1px solid var(--border); border-radius: var(--radius); background: transparent; color: var(--text-secondary); font-family: var(--font-ui); font-size: 12px; font-weight: 600; cursor: pointer;";

/// `formatVersion`: "1.2.0" / "v1.2.0" / "vv1.2.0" → "v1.2.0"; blank → "".
pub fn format_version(version: &str) -> String {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    format!("v{}", trimmed.trim_start_matches(['v', 'V']))
}

/// Run messages longer than 300 (UTF-16) characters are cut with "…".
pub fn truncate_message(msg: &str) -> String {
    let units: Vec<u16> = msg.encode_utf16().collect();
    if units.len() > 300 {
        format!("{}…", String::from_utf16_lossy(&units[..300]))
    } else {
        msg.to_string()
    }
}

/// Filter by name, id or description (case-insensitive substring).
pub fn matches_query(m: &ActiveModule, query: &str) -> bool {
    let q = query.to_lowercase();
    m.name.to_lowercase().contains(&q)
        || m.id.to_lowercase().contains(&q)
        || m.description.to_lowercase().contains(&q)
}

/// `String(x)` for a value that may be missing (`undefined`).
fn js_display(v: &Value, present: bool) -> String {
    if present {
        js_string(v)
    } else {
        "undefined".into()
    }
}

/// `new Date(iso).toLocaleString('de-DE', {...})`, "—" when empty.
fn format_time(iso: Option<&str>) -> String {
    match iso {
        None | Some("") => "—".into(),
        Some(s) => crate::dom::locale_string(
            crate::dom::parse_date_ms(s),
            Some("de-DE"),
            &[
                ("day", "2-digit"),
                ("month", "2-digit"),
                ("year", "numeric"),
                ("hour", "2-digit"),
                ("minute", "2-digit"),
            ],
        ),
    }
}

fn run_status(success: Option<bool>) -> impl IntoView {
    match success {
        None => view! { <Icon name="Clock" size=14.0 style="color: var(--warning);" /> },
        Some(true) => {
            view! { <Icon name="CheckCircle" size=14.0 style="color: var(--success, #22c55e);" /> }
        }
        Some(false) => view! { <Icon name="XCircle" size=14.0 style="color: var(--danger);" /> },
    }
}

/// Page state shared by the async handlers (all `Copy`).
#[derive(Clone, Copy)]
struct Page {
    notify: Notifications,
    modules: RwSignal<Vec<ActiveModule>>,
    /// Store module id → latest store version (for update badges).
    store_versions: RwSignal<HashMap<String, String>>,
    expanded: RwSignal<Option<String>>,
    runs: RwSignal<HashMap<String, Vec<ModuleRun>>>,
    busy: RwSignal<Option<String>>,
    loading: RwSignal<bool>,
    uninstall_target: RwSignal<Option<ActiveModule>>,
}

impl Page {
    async fn reload(self, force_refresh: bool, silent: bool) {
        let _ = self.loading.try_set(true);
        let (active, store) = futures::join!(
            get_active_modules_cached(force_refresh),
            get_module_store_for_update_check(force_refresh)
        );
        match (active, store) {
            (Ok(active), Ok(store)) => {
                let mods: Vec<ActiveModule> =
                    serde_json::from_value(active.g("modules").clone()).unwrap_or_default();
                let _ = self.modules.try_set(mods);
                let map = store
                    .arr("modules")
                    .iter()
                    .map(|m| (m.s("id"), m.s("version")))
                    .collect();
                let _ = self.store_versions.try_set(map);
                if force_refresh && !silent {
                    self.notify.notify_with(
                        NotifType::Success,
                        "Active Modules",
                        "Module cache updated successfully.",
                        NotifyOpts {
                            toast_only: true,
                            ..Default::default()
                        },
                    );
                }
            }
            (Err(e), _) | (_, Err(e)) => {
                self.notify
                    .error("Modules", format!("Failed to load modules: {e}"));
            }
        }
        let _ = self.loading.try_set(false);
    }

    async fn load_runs(self, id: String) {
        // run history is non-critical
        if let Ok(res) = api::get_module_runs(&id, 50).await {
            let runs: Vec<ModuleRun> =
                serde_json::from_value(res.g("runs").clone()).unwrap_or_default();
            let _ = self.runs.try_update(|r| {
                r.insert(id, runs);
            });
        }
    }

    fn toggle_expand(self, id: String) {
        let next = if self.expanded.get_untracked().as_deref() == Some(id.as_str()) {
            None
        } else {
            Some(id)
        };
        self.expanded.set(next.clone());
        if let Some(id) = next {
            leptos::task::spawn_local(self.load_runs(id));
        }
    }

    fn toggle_enabled(self, m: ActiveModule) {
        leptos::task::spawn_local(async move {
            match api::set_module_enabled(&m.id, !m.enabled).await {
                Ok(_) => self.reload(true, true).await,
                Err(e) => self.notify.error("Modules", format!("Toggle failed: {e}")),
            }
        });
    }

    fn run_now(self, m: ActiveModule) {
        self.busy.set(Some(m.id.clone()));
        leptos::task::spawn_local(async move {
            match api::run_module(&m.id).await {
                Ok(result) => {
                    let ok = result.t("success");
                    let message = if ok {
                        format!(
                            "Run finished: {} metrics written",
                            js_display(
                                result.g("metrics_written"),
                                result.get("metrics_written").is_some()
                            )
                        )
                    } else {
                        let err = match result.g("error") {
                            Value::Null => "unknown error".to_string(),
                            v => js_string(v),
                        };
                        format!("Run failed: {err}")
                    };
                    self.notify.notify(
                        if ok {
                            NotifType::Success
                        } else {
                            NotifType::Error
                        },
                        m.name.clone(),
                        message,
                    );
                    self.reload(true, true).await;
                    self.load_runs(m.id.clone()).await;
                }
                Err(e) => self
                    .notify
                    .error(m.name.clone(), format!("Run failed: {e}")),
            }
            let _ = self.busy.try_set(None);
        });
    }

    fn run_action(self, m: ActiveModule, act: ModuleAction) {
        leptos::task::spawn_local(async move {
            self.busy.set(Some(m.id.clone()));
            match api::execute_module_action(&m.id, &act.key).await {
                Ok(res) => {
                    let ok = res.t("success");
                    let message = res.os("message").unwrap_or_else(|| {
                        if ok {
                            "Action executed".into()
                        } else {
                            "Action failed".into()
                        }
                    });
                    self.notify.notify(
                        if ok {
                            NotifType::Success
                        } else {
                            NotifType::Error
                        },
                        format!("{}: {}", m.name, act.label),
                        message,
                    );
                    self.reload(false, false).await;
                    self.load_runs(m.id.clone()).await;
                }
                Err(e) => self
                    .notify
                    .error(m.name.clone(), format!("Action failed: {e}")),
            }
            let _ = self.busy.try_set(None);
        });
    }

    fn confirm_uninstall(self) {
        let Some(m) = self.uninstall_target.get_untracked() else {
            return;
        };
        self.uninstall_target.set(None);
        // Optimistic update: remove the module from the list immediately so the
        // UI stays fluid instead of waiting for the backend round-trip.
        self.modules.update(|v| v.retain(|x| x.id != m.id));
        self.expanded.set(None);
        leptos::task::spawn_local(async move {
            match api::uninstall_module(&m.id).await {
                Ok(_) => {
                    self.notify
                        .success("Modules", format!("\"{}\" uninstalled", m.name));
                    self.reload(true, true).await;
                }
                Err(e) => {
                    self.notify
                        .error("Modules", format!("Uninstall failed: {e}"));
                    self.reload(true, true).await; // restore consistent state on failure
                }
            }
        });
    }

    fn save_config(
        self,
        m: ActiveModule,
        config: Map<String, Value>,
        secrets: Map<String, Value>,
    ) -> SaveFuture {
        Box::pin(async move {
            match api::update_module_config(&m.id, Value::Object(config), Value::Object(secrets))
                .await
            {
                Ok(_) => {
                    self.notify.success(m.name.clone(), "Configuration saved");
                    self.reload(true, true).await;
                    Ok(())
                }
                Err(e) => {
                    self.notify
                        .error(m.name.clone(), format!("Saving failed: {e}"));
                    Err(e)
                }
            }
        })
    }
}

#[component]
pub fn ActiveModules() -> impl IntoView {
    let page = Page {
        notify: use_notifications(),
        modules: RwSignal::new(vec![]),
        store_versions: RwSignal::new(HashMap::new()),
        expanded: RwSignal::new(None),
        runs: RwSignal::new(HashMap::new()),
        busy: RwSignal::new(None),
        loading: RwSignal::new(true),
        uninstall_target: RwSignal::new(None),
    };
    let search_query = RwSignal::new(String::new());

    leptos::task::spawn_local(page.reload(false, false));

    let filtered = move || {
        let q = search_query.get();
        page.modules.with(|v| {
            v.iter()
                .filter(|m| matches_query(m, &q))
                .cloned()
                .collect::<Vec<_>>()
        })
    };

    view! {
        <div style="display: flex; flex-direction: column; gap: 16px;">
            <div style="display: flex; align-items: flex-start; justify-content: space-between; flex-wrap: wrap; gap: 12px;">
                <div>
                    <h1 style="font-family: var(--font-ui); font-size: 22px; font-weight: 700; color: var(--text-primary); letter-spacing: -0.01em; margin: 0px;">
                        "Active Modules"
                    </h1>
                    <p style="font-family: var(--font-ui); font-size: 11px; color: var(--text-muted); margin-top: 4px; letter-spacing: 0.06em; text-transform: uppercase;">
                        {move || page.modules.with(|v| v.len())}
                        " installed · schedules · configuration · run history"
                    </p>
                </div>
                <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap;">
                    <div style="position: relative; min-width: 180px;">
                        <Icon
                            name="Search"
                            size=13.0
                            style="position: absolute; left: 11px; top: 50%; transform: translateY(-50%); color: var(--text-muted); pointer-events: none;"
                        />
                        <input
                            type="text"
                            class="input"
                            placeholder="Filter…"
                            prop:value=move || search_query.get()
                            on:input=move |ev| search_query.set(event_target_value(&ev))
                            style="padding-left: 34px; width: 100%;"
                        />
                    </div>
                    <button
                        class="btn btn-secondary"
                        style="display: flex; align-items: center; gap: 6px;"
                        on:click=move |_| leptos::task::spawn_local(page.reload(true, false))
                        disabled=move || page.loading.get()
                        title="Clear cache & re-fetch registries"
                    >
                        <Icon
                            name="RefreshCw"
                            size=14.0
                            class=Signal::derive(move || {
                                if page.loading.get() { "spin".to_string() } else { String::new() }
                            })
                        />
                        " Refresh"
                    </button>
                </div>
            </div>

            {move || {
                (!page.loading.get() && page.modules.with(|v| v.is_empty()))
                    .then(|| {
                        view! {
                            <div style="color: var(--text-muted); font-family: var(--font-ui); font-size: 13px;">
                                "No modules installed yet — visit the Store to install one."
                            </div>
                        }
                    })
            }}

            <For
                each=filtered
                key=|m| m.id.clone()
                children=move |m| view! { <ModuleCard page=page initial=m /> }
            />

            {move || {
                page.uninstall_target
                    .get()
                    .map(|t| {
                        view! {
                            <ConfirmDialog
                                title="Uninstall module"
                                message=format!(
                                    "Really uninstall module \"{}\"? Configuration and run history will be deleted.",
                                    t.name,
                                )
                                confirm_label="Uninstall"
                                variant="danger"
                                on_confirm=move |_| page.confirm_uninstall()
                                on_cancel=move |_| page.uninstall_target.set(None)
                            />
                        }
                    })
            }}
        </div>
    }
}

/// One module card (header row + expandable details).
#[component]
fn ModuleCard(page: Page, initial: ActiveModule) -> impl IntoView {
    let id = initial.id.clone();
    // Live view of this module (updates after reloads, keeps the card mounted).
    let module = {
        let id = id.clone();
        Memo::new(move |_| {
            page.modules.with(|v| {
                v.iter()
                    .find(|x| x.id == id)
                    .cloned()
                    .unwrap_or_else(|| initial.clone())
            })
        })
    };
    let is_open = {
        let id = id.clone();
        Memo::new(move |_| page.expanded.with(|e| e.as_deref() == Some(id.as_str())))
    };
    let is_busy = {
        let id = id.clone();
        Memo::new(move |_| page.busy.with(|b| b.as_deref() == Some(id.as_str())))
    };
    let has_update = Memo::new(move |_| {
        module.with(|m| {
            page.store_versions.with(|s| {
                s.get(&m.id)
                    .is_some_and(|latest| is_update_available(Some(&m.version), Some(latest)))
            })
        })
    });
    let enabled = Memo::new(move |_| module.with(|m| m.enabled));

    let header_click = {
        let id = id.clone();
        move |_| page.toggle_expand(id.clone())
    };

    let details = move || {
        let runs_for = {
            let id = module.with_untracked(|m| m.id.clone());
            move || page.runs.with(|r| r.get(&id).cloned().unwrap_or_default())
        };
        let runs_for2 = runs_for.clone();
        view! {
            <div style="border-top: 1px solid var(--border); padding: 16px; display: flex; flex-direction: column; gap: 20px;">
                <p style="font-family: var(--font-ui); font-size: 12.5px; color: var(--text-secondary); margin: 0px;">
                    {move || module.with(|m| m.description.clone())}
                </p>

                // Dynamic Actions & Execution Buttons
                <div style="display: flex; gap: 8px; flex-wrap: wrap;">
                    <button
                        style=BUTTON_STYLE
                        disabled=move || is_busy.get()
                        on:click=move |_| page.run_now(module.get_untracked())
                    >
                        <Icon name="Play" size=13.0 />
                        " "
                        {move || if is_busy.get() { "Running…" } else { "Run now" }}
                    </button>
                    {move || {
                        module
                            .with(|m| m.actions.clone().unwrap_or_default())
                            .into_iter()
                            .map(|act| {
                                let label = act.label.clone();
                                view! {
                                    <button
                                        style=format!(
                                            "{BUTTON_STYLE} border-color: var(--accent-mid); color: var(--accent);",
                                        )
                                        disabled=move || is_busy.get()
                                        on:click=move |_| {
                                            page.run_action(module.get_untracked(), act.clone())
                                        }
                                    >
                                        <Icon name="Play" size=13.0 />
                                        " "
                                        {label}
                                    </button>
                                }
                            })
                            .collect_view()
                    }}
                    <button
                        style=format!("{BUTTON_STYLE} color: var(--danger);")
                        on:click=move |_| page.uninstall_target.set(Some(module.get_untracked()))
                    >
                        <Icon name="Trash2" size=13.0 />
                        " Uninstall"
                    </button>
                </div>

                <ModuleConfigForm
                    module=Signal::derive(move || module.get())
                    on_save=move |(config, secrets)| {
                        page.save_config(module.get_untracked(), config, secrets)
                    }
                />

                <div>
                    <div style="display: flex; align-items: center; gap: 6px; margin-bottom: 8px;">
                        <Icon name="History" size=13.0 color="var(--text-muted)" />
                        <span style="font-family: var(--font-ui); font-size: 12px; font-weight: 700; color: var(--text-primary);">
                            "Run history"
                        </span>
                    </div>
                    <div style="display: flex; flex-direction: column; gap: 4px; max-height: 260px; overflow-y: auto;">
                        {move || {
                            runs_for()
                                .into_iter()
                                .map(|run| {
                                    let message = (!run.message.is_empty())
                                        .then(|| truncate_message(&run.message));
                                    view! {
                                        <div style="display: flex; align-items: flex-start; gap: 8px; padding: 6px 10px; background: rgba(255, 255, 255, 0.02); border-radius: var(--radius); font-family: var(--font-mono); font-size: 11.5px; color: var(--text-secondary);">
                                            {run_status(run.success)}
                                            <span style="white-space: nowrap;">
                                                {format_time(Some(&run.started_at))}
                                            </span>
                                            <span style="color: var(--text-muted);">{run.trigger}</span>
                                            <span style="color: var(--text-muted);">
                                                {run.metrics_written} " metrics"
                                            </span>
                                            {message
                                                .map(|msg| {
                                                    view! {
                                                        <span style="white-space: pre-wrap; word-break: break-word; flex: 1 1 0%;">
                                                            {msg}
                                                        </span>
                                                    }
                                                })}
                                        </div>
                                    }
                                })
                                .collect_view()
                        }}
                        {move || {
                            runs_for2()
                                .is_empty()
                                .then(|| {
                                    view! {
                                        <span style="font-family: var(--font-ui); font-size: 12px; color: var(--text-muted);">
                                            "No runs yet."
                                        </span>
                                    }
                                })
                        }}
                    </div>
                </div>
            </div>
        }
    };

    view! {
        <div class="card" style="overflow: hidden;">
            <div
                style="display: flex; align-items: center; gap: 12px; padding: 14px 18px; cursor: pointer;"
                on:click=header_click
            >
                <div style="width: 34px; height: 34px; background: var(--accent-dim); border: 1px solid var(--accent-mid); border-radius: var(--radius); display: flex; align-items: center; justify-content: center; flex-shrink: 0;">
                    <Icon name="Package" size=16.0 color="var(--accent)" />
                </div>
                <div style="flex: 1 1 0%; min-width: 0px;">
                    <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap;">
                        <span style="font-family: var(--font-ui); font-size: 14px; font-weight: 600; color: var(--text-primary);">
                            {move || module.with(|m| m.name.clone())}
                        </span>
                        <span style="font-family: var(--font-mono); font-size: 11px; color: var(--text-muted);">
                            {move || {
                                module
                                    .with(|m| {
                                        format!(
                                            "{}{}",
                                            format_version(&m.version),
                                            if m.source == "sideload" { " · sideloaded" } else { "" },
                                        )
                                    })
                            }}
                        </span>
                        {move || {
                            has_update
                                .get()
                                .then(|| {
                                    view! {
                                        <span style="display: inline-flex; align-items: center; gap: 4px; background: rgba(245, 158, 11, 0.15); color: var(--warning, #f59e0b); border: 1px solid rgba(245, 158, 11, 0.35); border-radius: 4px; padding: 2px 7px; font-size: 10px; font-weight: 700; font-family: var(--font-ui); text-transform: uppercase; letter-spacing: 0.04em;">
                                            <Icon name="ArrowUpCircle" size=11.0 />
                                            " Update Available"
                                        </span>
                                    }
                                })
                        }}
                    </div>
                    <div style="display: flex; align-items: center; gap: 6px; font-family: var(--font-ui); font-size: 12px; color: var(--text-muted);">
                        {move || match module.with(|m| m.last_run.clone()) {
                            Some(lr) => {
                                view! {
                                    {run_status(lr.success)}
                                    " Last run "
                                    {format_time(Some(&lr.started_at))}
                                }
                                    .into_any()
                            }
                            None => "Never ran".into_any(),
                        }}
                    </div>
                </div>

                <button
                    on:click=move |ev| {
                        ev.stop_propagation();
                        page.toggle_enabled(module.get_untracked());
                    }
                    title=move || if enabled.get() { "Disable schedule" } else { "Enable schedule" }
                    style=move || {
                        format!(
                            "width: 40px; height: 22px; border-radius: 11px; border: none; cursor: pointer; background: {}; position: relative; transition: background 0.15s; flex-shrink: 0;",
                            if enabled.get() { "var(--accent)" } else { "var(--border)" },
                        )
                    }
                >
                    <span style=move || {
                        format!(
                            "position: absolute; top: 3px; left: {}px; width: 16px; height: 16px; border-radius: 50%; background: rgb(255, 255, 255); transition: left 0.15s;",
                            if enabled.get() { 21 } else { 3 },
                        )
                    }></span>
                </button>
                <Icon
                    name=Signal::derive(move || {
                        if is_open.get() { "ChevronUp".to_string() } else { "ChevronDown".to_string() }
                    })
                    size=16.0
                    color="var(--text-muted)"
                />
            </div>
            {move || is_open.get().then(details)}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_formatting() {
        assert_eq!(format_version(""), "");
        assert_eq!(format_version("   "), "");
        assert_eq!(format_version("1.2.0"), "v1.2.0");
        assert_eq!(format_version(" v1.2.0 "), "v1.2.0");
        assert_eq!(format_version("VV2.0"), "v2.0");
    }

    #[test]
    fn message_truncation() {
        assert_eq!(truncate_message("short"), "short");
        let long = "x".repeat(301);
        let t = truncate_message(&long);
        assert_eq!(t.chars().count(), 301);
        assert!(t.ends_with('…'));
        assert_eq!(truncate_message(&"y".repeat(300)), "y".repeat(300));
    }

    #[test]
    fn query_matching() {
        let m = ActiveModule {
            id: "immich".into(),
            name: "Immich Stats".into(),
            description: "Photo library metrics".into(),
            ..Default::default()
        };
        assert!(matches_query(&m, ""));
        assert!(matches_query(&m, "IMMICH"));
        assert!(matches_query(&m, "library"));
        assert!(!matches_query(&m, "plex"));
    }
}
