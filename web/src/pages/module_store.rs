//! Module Store page (port of `pages/ModuleStore.tsx`): community module
//! listing with cache, registry management (add / discover / remove),
//! duplicate-source resolution and version-picking install / switch.

use crate::api;
use crate::components::common::Modal;
use crate::dom::{console_warn, locale_date_string, ls_get, ls_set, parse_date_ms};
use crate::icons::Icon;
use crate::js::Jv;
use crate::module_cache::{
    clear_module_cache, get_module_store_cached, is_update_available, update_module_store_cache,
};
use crate::notifications::{use_notifications, NotifType, Notifications};
use crate::types::{RegistryError, StoreModule};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

const CARD_STYLE: &str = "background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); padding: 18px; display: flex; flex-direction: column; gap: 10px;";

const SELECTION_STORAGE_KEY: &str = "zfs_registry_selections";
const TITLE: &str = "Module Store";

/// module id → selected registry URL (`Record<string, string>` of the old code).
type Selections = BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq, Deserialize, Default)]
#[serde(default)]
struct Registry {
    id: i64,
    url: String,
    is_default: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Default)]
#[serde(default)]
struct Release {
    tag_name: String,
    name: String,
    published_at: String,
    wasm_url: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Default)]
#[serde(default)]
struct DiscoveryEntry {
    url: String,
    modules: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq)]
struct DuplicateGroup {
    id: String,
    name: String,
    instances: Vec<StoreModule>,
}

// ── Pure helpers ─────────────────────────────────────────────────────────────

/// `v` + version without any leading `v`/`V` (empty input → empty string).
fn format_version(version: &str) -> String {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    format!("v{}", trimmed.trim_start_matches(['v', 'V']))
}

fn format_registry_error(error: &str) -> String {
    if error.contains("invalid registry index")
        || error.contains("expected value")
        || error.contains("syntax error")
    {
        return "Invalid registry URL: no valid index.json file detected".into();
    }
    error.to_string()
}

/// Parse the stored selections (`JSON.parse(raw)`, `{}` on failure).
fn parse_selections(raw: Option<&str>) -> Selections {
    raw.and_then(|r| serde_json::from_str::<serde_json::Map<String, Value>>(r).ok())
        .map(|m| {
            m.into_iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// Drop selections whose module/registry pair no longer exists. Returns the
/// cleaned map and whether anything was removed.
fn clean_selections(raw: &[StoreModule], selections: &Selections) -> (Selections, bool) {
    let mut valid: HashMap<&str, HashSet<&str>> = HashMap::new();
    for m in raw {
        valid
            .entry(m.id.as_str())
            .or_default()
            .insert(m.registry_url.as_str());
    }
    let cleaned: Selections = selections
        .iter()
        .filter(|(id, url)| {
            valid
                .get(id.as_str())
                .is_some_and(|set| set.contains(url.as_str()))
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let changed = cleaned.len() != selections.len();
    (cleaned, changed)
}

/// One entry per module id: the selected registry's instance, or the first.
fn filter_modules(raw: &[StoreModule], selections: &Selections) -> Vec<StoreModule> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for m in raw {
        let pick = match selections.get(&m.id) {
            Some(sel) => &m.registry_url == sel,
            None => true,
        };
        if pick && seen.insert(m.id.clone()) {
            result.push(m.clone());
        }
    }
    result
}

/// Group modules by id (first-seen order), keep groups with more than one
/// instance and resolve missing/invalid selections to the first instance.
/// Returns `(groups, selections, has_unresolved)`.
fn find_duplicates(
    mods: &[StoreModule],
    stored: &Selections,
) -> (Vec<DuplicateGroup>, Selections, bool) {
    let mut order: Vec<String> = Vec::new();
    let mut grouped: HashMap<String, Vec<StoreModule>> = HashMap::new();
    for m in mods {
        grouped
            .entry(m.id.clone())
            .or_insert_with(|| {
                order.push(m.id.clone());
                Vec::new()
            })
            .push(m.clone());
    }
    let mut current = stored.clone();
    let mut unresolved = false;
    let mut dups = Vec::new();
    for id in order {
        let list = grouped.remove(&id).unwrap_or_default();
        if list.len() > 1 {
            let valid = current
                .get(&id)
                .is_some_and(|sel| !sel.is_empty() && list.iter().any(|m| &m.registry_url == sel));
            if !valid {
                current.insert(id.clone(), list[0].registry_url.clone());
                unresolved = true;
            }
            dups.push(DuplicateGroup {
                id,
                name: list[0].name.clone(),
                instances: list,
            });
        }
    }
    (dups, current, unresolved)
}

fn matches_search(m: &StoreModule, query: &str) -> bool {
    let q = query.to_lowercase();
    m.name.to_lowercase().contains(&q)
        || m.id.to_lowercase().contains(&q)
        || (!m.author.is_empty() && m.author.to_lowercase().contains(&q))
        || m.description.to_lowercase().contains(&q)
}

fn has_update(m: &StoreModule) -> bool {
    m.installed && is_update_available(m.installed_version.as_deref(), Some(&m.version))
}

/// `{...m, registry_url, installed: false}` for discovered registry modules.
fn candidate_module(m: &Value, registry_url: &str) -> StoreModule {
    let mut obj = m.as_object().cloned().unwrap_or_default();
    obj.insert("registry_url".into(), json!(registry_url));
    obj.insert("installed".into(), json!(false));
    serde_json::from_value(Value::Object(obj)).unwrap_or_default()
}

fn install_success_message(name: &str, tag: &str) -> String {
    let tag_part = if tag.is_empty() {
        String::new()
    } else {
        format!("({tag}) ")
    };
    format!("Module \"{name}\" {tag_part}installed")
}

fn update_all_message(success: usize, fail: usize) -> (NotifType, String) {
    if success == 0 {
        return (NotifType::Error, "All updates failed".into());
    }
    if fail > 0 {
        (
            NotifType::Error,
            format!("{success} updated, {fail} failed"),
        )
    } else {
        let s = if success == 1 { "" } else { "s" };
        (NotifType::Success, format!("{success} module{s} updated"))
    }
}

fn registry_number(regs: &[Registry], url: &str) -> Option<usize> {
    regs.iter().position(|r| r.url == url).map(|i| i + 1)
}

// ── Browser-side helpers ─────────────────────────────────────────────────────

fn get_stored_registry_selections() -> Selections {
    parse_selections(ls_get(SELECTION_STORAGE_KEY).as_deref())
}

fn set_stored_registry_selections(sel: &Selections) {
    match serde_json::to_string(sel) {
        Ok(s) => ls_set(SELECTION_STORAGE_KEY, &s),
        Err(e) => console_warn(&format!("Failed to save registry selections: {e}")),
    }
}

/// `api.switchModuleVersion(id, version, wasmUrl || undefined)`: the shared
/// `api::switch_module_version` always sends `wasm_url`, so the omitted case
/// is issued directly with the generic request helper.
async fn switch_version(id: &str, version: &str, wasm_url: &str) -> api::ApiResult<Value> {
    if !wasm_url.is_empty() {
        return api::switch_module_version(id, version, wasm_url).await;
    }
    let r = api::request::<Value>(
        &format!(
            "/modules/{}/switch-version",
            crate::format::encode_uri_component(id)
        ),
        "POST",
        Some(json!({ "version": version })),
    )
    .await?;
    clear_module_cache();
    Ok(r)
}

/// All page state (Copy handles) so async handlers can share it.
#[derive(Clone, Copy)]
struct St {
    notif: Notifications,
    modules: RwSignal<Vec<StoreModule>>,
    errors: RwSignal<Vec<RegistryError>>,
    registries: RwSignal<Vec<Registry>>,
    new_registry_url: RwSignal<String>,
    search_query: RwSignal<String>,
    loading: RwSignal<bool>,
    refreshing: RwSignal<bool>,
    busy_id: RwSignal<Option<String>>,
    updating_all: RwSignal<bool>,
    // Version picker modal
    version_modal: RwSignal<Option<StoreModule>>,
    releases: RwSignal<Vec<Release>>,
    loading_releases: RwSignal<bool>,
    selected_tag: RwSignal<String>,
    selected_wasm: RwSignal<String>,
    // Duplicate modal
    duplicate_groups: RwSignal<Vec<DuplicateGroup>>,
    selected_registry_for_mod: RwSignal<Selections>,
    raw_store_modules: RwSignal<Vec<StoreModule>>,
    show_duplicate_modal: RwSignal<bool>,
    pending_add_url: RwSignal<Option<String>>,
    // Registry discovery
    discovering: RwSignal<bool>,
    discovery_results: RwSignal<Option<Vec<DiscoveryEntry>>>,
    discovery_input: RwSignal<String>,
    show_discovery_modal: RwSignal<bool>,
    selected_discovery_url: RwSignal<String>,
    selected_discovery_modules: RwSignal<Vec<Value>>,
    adding_registry: RwSignal<bool>,
    initial_mount: StoredValue<bool>,
}

impl St {
    fn new() -> Self {
        Self {
            notif: use_notifications(),
            modules: RwSignal::new(vec![]),
            errors: RwSignal::new(vec![]),
            registries: RwSignal::new(vec![]),
            new_registry_url: RwSignal::new(String::new()),
            search_query: RwSignal::new(String::new()),
            loading: RwSignal::new(true),
            refreshing: RwSignal::new(false),
            busy_id: RwSignal::new(None),
            updating_all: RwSignal::new(false),
            version_modal: RwSignal::new(None),
            releases: RwSignal::new(vec![]),
            loading_releases: RwSignal::new(false),
            selected_tag: RwSignal::new(String::new()),
            selected_wasm: RwSignal::new(String::new()),
            duplicate_groups: RwSignal::new(vec![]),
            selected_registry_for_mod: RwSignal::new(Selections::new()),
            raw_store_modules: RwSignal::new(vec![]),
            show_duplicate_modal: RwSignal::new(false),
            pending_add_url: RwSignal::new(None),
            discovering: RwSignal::new(false),
            discovery_results: RwSignal::new(None),
            discovery_input: RwSignal::new(String::new()),
            show_discovery_modal: RwSignal::new(false),
            selected_discovery_url: RwSignal::new(String::new()),
            selected_discovery_modules: RwSignal::new(vec![]),
            adding_registry: RwSignal::new(false),
            initial_mount: StoredValue::new(true),
        }
    }

    fn toast(&self, kind: NotifType, msg: impl Into<String>) {
        self.notif.notify(kind, TITLE, msg);
    }

    fn filter_and_set_modules(&self, raw: &[StoreModule], selections: &Selections) {
        let (cleaned, changed) = clean_selections(raw, selections);
        if changed {
            set_stored_registry_selections(&cleaned);
            self.selected_registry_for_mod.set(cleaned.clone());
        }
        self.modules.set(filter_modules(raw, &cleaned));
    }

    async fn reload(self, is_new_add: bool, force_refresh: bool) {
        let is_initial = self.initial_mount.get_value();
        if is_initial {
            self.initial_mount.set_value(false);
        }
        let is_manual = force_refresh && !is_new_add && !is_initial;
        if is_manual {
            self.refreshing.set(true);
        }
        self.loading.set(true);

        // Registries and store listing are fetched in parallel.
        let store_fut = async {
            if force_refresh {
                let s = api::refresh_module_store().await?;
                update_module_store_cache(&s);
                Ok(s)
            } else {
                get_module_store_cached(false).await
            }
        };
        let (store, regs) = futures::join!(store_fut, api::get_registries());
        let result: Result<(), String> = (|| {
            let store = store?;
            let regs = regs?;
            let regs: Vec<Registry> =
                serde_json::from_value(regs.g("registries").clone()).unwrap_or_default();
            let errs: Vec<RegistryError> =
                serde_json::from_value(store.g("errors").clone()).unwrap_or_default();
            let mods: Vec<StoreModule> =
                serde_json::from_value(store.g("modules").clone()).unwrap_or_default();
            self.registries.set(regs);
            let err_count = errs.len();
            self.errors.set(errs);
            self.raw_store_modules.set(mods.clone());

            if is_manual {
                let n = mods.len();
                if err_count > 0 {
                    self.toast(
                        NotifType::Error,
                        format!("Updated: {n} modules, {err_count} registry errors"),
                    );
                } else {
                    self.toast(NotifType::Success, format!("Updated: {n} modules loaded"));
                }
            }

            let (dups, current, unresolved) =
                find_duplicates(&mods, &get_stored_registry_selections());
            self.filter_and_set_modules(&mods, &current);
            self.selected_registry_for_mod.set(current);
            let show = !dups.is_empty() && (is_new_add || unresolved);
            self.duplicate_groups.set(dups);
            self.show_duplicate_modal.set(show);
            Ok(())
        })();
        if let Err(e) = result {
            self.toast(NotifType::Error, format!("Failed to load: {e}"));
        }
        self.loading.set(false);
        self.refreshing.set(false);
    }

    async fn open_install_modal(self, m: StoreModule) {
        let repo = m.repository_url.clone();
        self.version_modal.set(Some(m));
        self.selected_tag.set(String::new());
        self.selected_wasm.set(String::new());
        self.releases.set(vec![]);
        if repo.is_empty() {
            return;
        }
        self.loading_releases.set(true);
        match api::get_module_releases(&repo).await {
            Ok(res) => {
                let rels: Vec<Release> =
                    serde_json::from_value(res.g("releases").clone()).unwrap_or_default();
                if let Some(first) = rels.first() {
                    self.selected_tag.set(first.tag_name.clone());
                    self.selected_wasm.set(first.wasm_url.clone());
                }
                self.releases.set(rels);
            }
            Err(e) => console_warn(&format!("Failed to fetch releases: {e}")),
        }
        self.loading_releases.set(false);
    }

    async fn confirm_install_with_version(self) {
        let Some(m) = self.version_modal.get_untracked() else {
            return;
        };
        self.busy_id.set(Some(m.id.clone()));
        let tag = self.selected_tag.get_untracked();
        let wasm = self.selected_wasm.get_untracked();
        let res = if m.installed {
            let version = if tag.is_empty() { &m.version } else { &tag };
            switch_version(&m.id, version, &wasm)
                .await
                .map(|_| format!("Switched \"{}\" to version {}", m.name, tag))
        } else {
            api::install_module(
                &m.registry_url,
                &m.id,
                (!tag.is_empty()).then_some(tag.as_str()),
                (!wasm.is_empty()).then_some(wasm.as_str()),
            )
            .await
            .map(|_| install_success_message(&m.name, &tag))
        };
        match res {
            Ok(msg) => {
                self.toast(NotifType::Success, msg);
                self.version_modal.set(None);
                clear_module_cache();
                self.reload(false, false).await;
            }
            Err(e) => self.toast(NotifType::Error, format!("Operation failed: {e}")),
        }
        self.busy_id.set(None);
    }

    async fn update_all(self) {
        let to_update: Vec<StoreModule> = self
            .modules
            .get_untracked()
            .into_iter()
            .filter(has_update)
            .collect();
        if to_update.is_empty() {
            return;
        }
        self.updating_all.set(true);
        let (mut ok, mut fail) = (0usize, 0usize);
        for m in &to_update {
            let res = async {
                // Fetch releases to get the wasm_url of the latest version.
                let res = api::get_module_releases(&m.repository_url).await?;
                let rels: Vec<Release> =
                    serde_json::from_value(res.g("releases").clone()).unwrap_or_default();
                let Some(latest) = rels
                    .iter()
                    .find(|r| r.tag_name == m.version)
                    .or_else(|| rels.first())
                    .cloned()
                else {
                    return Err(String::new());
                };
                switch_version(&m.id, &latest.tag_name, &latest.wasm_url).await
            }
            .await;
            match res {
                Ok(_) => ok += 1,
                Err(_) => fail += 1,
            }
        }
        self.updating_all.set(false);
        let (kind, msg) = update_all_message(ok, fail);
        self.toast(kind, msg);
        clear_module_cache();
        self.reload(false, false).await;
    }

    async fn add_registry_and_reload(self, url: String) {
        match api::add_registry(&url).await {
            Ok(_) => {
                self.new_registry_url.set(String::new());
                self.toast(NotifType::Success, "Registry added");
                self.reload(false, true).await;
            }
            Err(e) => self.toast(NotifType::Error, format!("Adding registry failed: {e}")),
        }
    }

    async fn confirm_duplicate_selections(self) {
        let sel = self.selected_registry_for_mod.get_untracked();
        set_stored_registry_selections(&sel);
        if let Some(url) = self.pending_add_url.get_untracked() {
            self.pending_add_url.set(None);
            self.show_duplicate_modal.set(false);
            self.add_registry_and_reload(url).await;
        } else {
            self.filter_and_set_modules(&self.raw_store_modules.get_untracked(), &sel);
            self.show_duplicate_modal.set(false);
        }
    }

    fn cancel_duplicate_selections(self) {
        if self.pending_add_url.get_untracked().is_some() {
            self.toast(NotifType::Info, "Adding registry cancelled.");
            self.pending_add_url.set(None);
        }
        self.show_duplicate_modal.set(false);
    }

    async fn add_registry(self) {
        let url = self.new_registry_url.get_untracked().trim().to_string();
        if url.is_empty() {
            return;
        }
        if self
            .registries
            .with_untracked(|r| r.iter().any(|r| r.url == url))
        {
            self.toast(
                NotifType::Warning,
                "This registry URL is already in the list.",
            );
            return;
        }
        // Always use the discovery endpoint — it handles both direct .json URLs
        // and repo URLs and returns the module data (no browser CORS requests).
        self.discovering.set(true);
        self.discovery_input.set(url.clone());
        match api::discover_registry(&url).await {
            Ok(res) => {
                let found: Vec<DiscoveryEntry> =
                    serde_json::from_value(res.g("found").clone()).unwrap_or_default();
                if let Some(first) = found.first() {
                    self.selected_discovery_url.set(first.url.clone());
                    self.selected_discovery_modules.set(first.modules.clone());
                    self.discovery_results.set(Some(found));
                    self.show_discovery_modal.set(true);
                } else {
                    self.toast(
                        NotifType::Error,
                        format!(
                            "No valid registry index found. Checked {} candidate locations.",
                            crate::js::js_string(res.g("candidates_checked"))
                        ),
                    );
                }
            }
            Err(e) => self.toast(NotifType::Error, format!("Discovery failed: {e}")),
        }
        self.discovering.set(false);
    }

    /// Adds a registry after discovery confirmation, using the discovered module
    /// data for the duplicate check.
    async fn add_registry_direct(self, url: String, modules: Vec<Value>) {
        self.adding_registry.set(true);
        self.loading.set(true);
        let mut combined = self.raw_store_modules.get_untracked();
        combined.extend(modules.iter().map(|m| candidate_module(m, &url)));
        let (dups, current, _) = find_duplicates(&combined, &get_stored_registry_selections());
        if !dups.is_empty() {
            // Duplicates: prompt the user BEFORE saving the URL to the DB.
            self.pending_add_url.set(Some(url));
            self.duplicate_groups.set(dups);
            self.selected_registry_for_mod.set(current);
            self.show_duplicate_modal.set(true);
        } else {
            self.add_registry_and_reload(url).await;
        }
        self.loading.set(false);
        self.adding_registry.set(false);
    }

    async fn confirm_discovery_selection(self) {
        let url = self.selected_discovery_url.get_untracked();
        if url.is_empty() {
            return;
        }
        let modules = self.selected_discovery_modules.get_untracked();
        self.show_discovery_modal.set(false);
        self.discovery_results.set(None);
        self.add_registry_direct(url, modules).await;
    }

    fn cancel_discovery(self) {
        self.show_discovery_modal.set(false);
        self.discovery_results.set(None);
        self.selected_discovery_url.set(String::new());
        self.selected_discovery_modules.set(vec![]);
        self.toast(NotifType::Info, "Registry discovery cancelled.");
    }

    async fn remove_registry(self, id: i64) {
        match api::remove_registry(id).await {
            Ok(_) => {
                self.toast(NotifType::Success, "Registry removed");
                self.reload(false, false).await;
            }
            Err(e) => self.toast(NotifType::Error, format!("Removing registry failed: {e}")),
        }
    }
}

#[component]
pub fn ModuleStore() -> impl IntoView {
    let st = St::new();
    spawn_local(st.reload(false, true));

    let update_count = Memo::new(move |_| {
        st.modules
            .with(|m| m.iter().filter(|m| has_update(m)).count())
    });
    let visible_modules = Memo::new(move |_| {
        let q = st.search_query.get();
        st.modules.with(|m| {
            m.iter()
                .filter(|m| matches_search(m, &q))
                .cloned()
                .collect::<Vec<_>>()
        })
    });

    view! {
        <div style="display: flex; flex-direction: column; gap: 24px;">
            <div style="display: flex; align-items: flex-start; justify-content: space-between; flex-wrap: wrap; gap: 12px;">
                <div>
                    <h1 style="font-family: var(--font-ui); font-size: 22px; font-weight: 700; color: var(--text-primary); letter-spacing: -0.01em; margin: 0px;">
                        "Module Store"
                    </h1>
                    <p style="font-family: var(--font-ui); font-size: 11px; color: var(--text-muted); margin-top: 4px; letter-spacing: 0.06em; text-transform: uppercase;">
                        "Community modules · sandboxed"
                    </p>
                </div>
                <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap;">
                    <div style="position: relative; min-width: 180px;">
                        <Icon name="Search" size=13.0 style="position: absolute; left: 11px; top: 50%; transform: translateY(-50%); color: var(--text-muted); pointer-events: none;" />
                        <input
                            type="text"
                            class="input"
                            placeholder="Filter…"
                            prop:value=move || st.search_query.get()
                            on:input=move |ev| st.search_query.set(event_target_value(&ev))
                            style="padding-left: 34px; width: 100%;"
                        />
                    </div>
                    {move || {
                        let n = st.duplicate_groups.with(|d| d.len());
                        (n > 0).then(|| view! {
                            <button
                                class="btn"
                                style="border-color: rgba(245, 158, 11, 0.4); background: rgba(245, 158, 11, 0.1); color: var(--warning); display: flex; align-items: center; gap: 6px;"
                                on:click=move |_| st.show_duplicate_modal.set(true)
                                title="Resolve duplicate module sources"
                            >
                                <Icon name="AlertTriangle" size=14.0 />
                                " Duplicates ("{n}")"
                            </button>
                        })
                    }}
                    <button
                        class="btn btn-secondary"
                        style="display: flex; align-items: center; gap: 6px;"
                        on:click=move |_| spawn_local(st.reload(false, true))
                        disabled=move || st.refreshing.get()
                        title="Clear cache & re-fetch registries"
                    >
                        <Icon name="RefreshCw" size=14.0 class=Signal::derive(move || if st.refreshing.get() { "spin".to_string() } else { String::new() }) />
                        {move || if st.refreshing.get() { " Refreshing…" } else { " Refresh" }}
                    </button>
                    {move || {
                        let n = update_count.get();
                        (n > 1).then(|| view! {
                            <button
                                class="btn"
                                style=move || format!("display: flex; align-items: center; gap: 6px; border-color: rgba(245, 158, 11, 0.4); background: rgba(245, 158, 11, 0.1); color: var(--warning); opacity: {};", if st.updating_all.get() { "0.6" } else { "1" })
                                on:click=move |_| spawn_local(st.update_all())
                                disabled=move || st.updating_all.get()
                                title="Update all modules with available updates"
                            >
                                {move || if st.updating_all.get() {
                                    view! { <Icon name="Loader2" size=14.0 class="spin" /> }.into_any()
                                } else {
                                    view! { <Icon name="ArrowUpCircle" size=14.0 /> }.into_any()
                                }}
                                {move || if st.updating_all.get() { "Updating…".to_string() } else { format!("Update All ({n})") }}
                            </button>
                        })
                    }}
                </div>
            </div>

            {move || st.errors.get().into_iter().map(|e| view! {
                <div style="display: flex; align-items: center; gap: 8px; padding: 10px 14px; background: rgba(245, 158, 11, 0.1); border: 1px solid rgba(245, 158, 11, 0.3); border-radius: var(--radius); color: var(--warning); font-size: 12px; font-family: var(--font-ui);">
                    <Icon name="AlertTriangle" size=14.0 style="flex-shrink: 0;" />
                    <span>{format!("{}: {}", e.registry_url, format_registry_error(&e.error))}</span>
                </div>
            }).collect_view()}

            <div style="display: grid; gap: 16px; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));">
                {move || visible_modules.get().into_iter().map(|m| view! { <ModuleCard st=st m=m /> }).collect_view()}
                {move || (!st.loading.get() && st.modules.with(|m| m.is_empty())).then(|| view! {
                    <div style="color: var(--text-muted); font-family: var(--font-ui); font-size: 13px;">
                        "No modules available. Check your registries below."
                    </div>
                })}
            </div>

            <RegistriesCard st=st />
            <DiscoveryModal st=st />
            <DuplicateModal st=st />
            <VersionModal st=st />
        </div>
    }
}

#[component]
fn ModuleCard(st: St, m: StoreModule) -> impl IntoView {
    let reg_number = {
        let url = m.registry_url.clone();
        move || st.registries.with(|r| registry_number(r, &url))
    };
    let upd = has_update(&m);
    let id = m.id.clone();
    let is_busy = move || st.busy_id.with(|b| b.as_deref() == Some(id.as_str()));
    let author = if m.author.is_empty() {
        "Community Module".to_string()
    } else {
        m.author.clone()
    };
    let reg_url = m.registry_url.clone();
    let open = {
        let m = m.clone();
        move |_| spawn_local(st.open_install_modal(m.clone()))
    };
    let action = if m.installed {
        let installed_label = match m.installed_version.as_deref() {
            Some(v) if !v.is_empty() => format!("Installed ({})", format_version(v)),
            _ => "Installed ".to_string(),
        };
        let is_busy = is_busy.clone();
        let is_busy2 = is_busy.clone();
        view! {
            <div style="display: flex; align-items: center; justify-content: space-between; margin-top: 4px;">
                <div style="display: flex; align-items: center; gap: 6px; color: var(--success, #22c55e); font-size: 12px; font-family: var(--font-ui); font-weight: 600;">
                    <Icon name="CheckCircle" size=14.0 />
                    <span>{installed_label}</span>
                </div>
                <button
                    class="btn btn-secondary"
                    style=move || format!(
                        "opacity: {}; padding: 0 10px; height: 28px; font-size: 11px; display: flex; align-items: center; gap: 6px; color: {}; border-color: {};",
                        if is_busy() { "0.6" } else { "1" },
                        if upd { "var(--warning)" } else { "var(--text-secondary)" },
                        if upd { "rgba(245, 158, 11, 0.4)" } else { "var(--border)" },
                    )
                    disabled=is_busy2
                    on:click=open
                >
                    <Icon name="RefreshCw" size=12.0 />
                    {if upd { " Update / Switch" } else { " Switch Version" }}
                </button>
            </div>
        }
        .into_any()
    } else {
        let is_busy2 = is_busy.clone();
        let is_busy3 = is_busy.clone();
        view! {
            <button
                class="btn btn-primary"
                style=move || format!("opacity: {}; display: flex; align-items: center; justify-content: center; gap: 6px;", if is_busy() { "0.6" } else { "1" })
                disabled=is_busy2
                on:click=open
            >
                <Icon name="Download" size=14.0 />
                {move || if is_busy3() { " Installing…" } else { " Install" }}
            </button>
        }
        .into_any()
    };

    view! {
        <div style=CARD_STYLE>
            <div style="display: flex; align-items: center; justify-content: space-between; gap: 10px;">
                <div style="display: flex; align-items: center; gap: 10px; flex: 1; overflow: hidden;">
                    <div style="width: 36px; height: 36px; background: var(--accent-dim); border: 1px solid var(--accent-mid); border-radius: var(--radius); display: flex; align-items: center; justify-content: center; flex-shrink: 0;">
                        <Icon name="Package" size=18.0 color="var(--accent)" />
                    </div>
                    <div style="overflow: hidden;">
                        <div style="font-family: var(--font-ui); font-size: 14px; font-weight: 600; color: var(--text-primary); white-space: nowrap; text-overflow: ellipsis; overflow: hidden;">
                            {m.name.clone()}
                        </div>
                        <div style="font-family: var(--font-mono); font-size: 11px; color: var(--text-muted);">
                            {author}
                        </div>
                    </div>
                </div>
                <div style="display: flex; align-items: center; gap: 6px;">
                    {upd.then(|| view! {
                        <span style="display: inline-flex; align-items: center; gap: 4px; background: rgba(245, 158, 11, 0.15); color: var(--warning, #f59e0b); border: 1px solid rgba(245, 158, 11, 0.35); border-radius: 4px; padding: 2px 7px; font-size: 10px; font-weight: 700; font-family: var(--font-ui); text-transform: uppercase; letter-spacing: 0.04em;">
                            <Icon name="ArrowUpCircle" size=11.0 />
                            " Update Available"
                        </span>
                    })}
                    {move || reg_number().map(|n| view! {
                        <div
                            title=format!("Registry #{n}: {reg_url}")
                            style="width: 24px; height: 24px; border-radius: 50%; background: var(--accent-dim); border: 1px solid var(--accent-mid); color: var(--accent); font-family: var(--font-mono); font-size: 11px; font-weight: 700; display: flex; align-items: center; justify-content: center; flex-shrink: 0; cursor: help;"
                        >
                            {n}
                        </div>
                    })}
                </div>
            </div>
            <p style="font-family: var(--font-ui); font-size: 12.5px; color: var(--text-secondary); margin: 0px; line-height: 1.5; flex: 1;">
                {m.description.clone()}
            </p>
            {action}
        </div>
    }
}

#[component]
fn RegistriesCard(st: St) -> impl IntoView {
    let busy = move || st.discovering.get() || st.adding_registry.get();
    view! {
        <div class="card" style="overflow: hidden;">
            <div style="padding: 14px 18px; border-bottom: 1px solid var(--border); display: flex; align-items: center; justify-content: space-between; gap: 12px;">
                <div>
                    <h3 style="font-family: var(--font-ui); font-size: 14px; font-weight: 700; color: var(--text-primary); margin: 0px;">
                        "Registries"
                    </h3>
                    <p style="font-family: var(--font-ui); font-size: 12px; color: var(--text-muted); margin: 2px 0 0;">
                        "Sources from which community modules are loaded"
                    </p>
                </div>
                <span class="badge">{move || st.registries.with(|r| r.len())}</span>
            </div>
            <div style="padding: 14px; display: flex; flex-direction: column; gap: 8px;">
                {move || st.registries.get().into_iter().enumerate().map(|(idx, reg)| {
                    let id = reg.id;
                    view! {
                        <div style="display: flex; align-items: center; gap: 10px; padding: 8px 12px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius);">
                            <span style="width: 22px; height: 22px; border-radius: 50%; background: var(--accent-dim); border: 1px solid var(--accent-mid); color: var(--accent); font-family: var(--font-mono); font-size: 11px; font-weight: 700; display: inline-flex; align-items: center; justify-content: center; flex-shrink: 0;">
                                {idx + 1}
                            </span>
                            <span style="font-family: var(--font-mono); font-size: 12px; color: var(--text-secondary); flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;">
                                {reg.url.clone()}
                            </span>
                            {if reg.is_default {
                                view! {
                                    <span style="font-size: 10px; font-weight: 700; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.06em;">
                                        "default"
                                    </span>
                                }.into_any()
                            } else {
                                view! {
                                    <button
                                        on:click=move |_| spawn_local(st.remove_registry(id))
                                        title="Remove registry"
                                        style="background: transparent; border: none; cursor: pointer; color: var(--text-muted); display: flex;"
                                    >
                                        <Icon name="Trash2" size=15.0 />
                                    </button>
                                }.into_any()
                            }}
                        </div>
                    }
                }).collect_view()}
                <div style="display: flex; gap: 8px;">
                    <input
                        class="input"
                        style="flex: 1;"
                        placeholder="https://github.com/example/repo or https://example.com/registry/index.json"
                        prop:value=move || st.new_registry_url.get()
                        on:input=move |ev| st.new_registry_url.set(event_target_value(&ev))
                        on:keydown=move |ev: web_sys::KeyboardEvent| {
                            if ev.key() == "Enter" {
                                spawn_local(st.add_registry());
                            }
                        }
                    />
                    <button
                        class="btn btn-primary"
                        style=move || format!("flex-shrink: 0; display: flex; align-items: center; gap: 6px; opacity: {};", if busy() { "0.6" } else { "1" })
                        on:click=move |_| spawn_local(st.add_registry())
                        disabled=busy
                    >
                        {move || if st.discovering.get() {
                            view! { <Icon name="Loader2" size=14.0 class="spin" /> }.into_any()
                        } else {
                            view! { <Icon name="Plus" size=14.0 /> }.into_any()
                        }}
                        {move || if st.discovering.get() {
                            "Searching…"
                        } else if st.adding_registry.get() {
                            "Adding…"
                        } else {
                            "Add registry"
                        }}
                    </button>
                </div>
                <p style="font-family: var(--font-ui); font-size: 11px; color: var(--text-muted); margin: 4px 0 0;">
                    "You can enter a direct "
                    <code style="font-family: var(--font-mono);">"index.json"</code>
                    " URL or just a GitHub repo URL — the dashboard will automatically search for the registry index file."
                </p>
            </div>
        </div>
    }
}

#[component]
fn DiscoveryModal(st: St) -> impl IntoView {
    move || {
        if !st.show_discovery_modal.get() {
            return None;
        }
        let results = st.discovery_results.get()?;
        let multi = results.len() > 1;
        let title = if multi {
            "Multiple Registry Index Files Found"
        } else {
            "Registry Index Found"
        };
        let input = st.discovery_input.get_untracked();
        let intro = if multi {
            format!(
                "Found {} valid registry index files for \"{input}\". Select which one to use:",
                results.len()
            )
        } else {
            format!("Found a valid registry index file for \"{input}\". Please confirm to add it:")
        };
        let entries = results
            .into_iter()
            .map(|entry| {
                let url = entry.url.clone();
                let url2 = entry.url.clone();
                let count = entry.modules.len();
                let sel = move || st.selected_discovery_url.with(|s| *s == url);
                let (sel_a, sel_b) = (sel.clone(), sel.clone());
                let modules = entry.modules.clone();
                view! {
                    <div
                        on:click=move |_| {
                            st.selected_discovery_url.set(url2.clone());
                            st.selected_discovery_modules.set(modules.clone());
                        }
                        style={
                            move || {
                                let s = sel_a();
                                format!(
                                    "display: flex; align-items: center; gap: 10px; padding: 12px 14px; background: {}; border: 1px solid {}; border-radius: var(--radius); cursor: pointer; transition: all 0.15s ease;",
                                    if s { "var(--accent-dim)" } else { "var(--bg-elevated)" },
                                    if s { "var(--accent)" } else { "var(--border)" },
                                )
                            }
                        }
                    >
                        <div style={
                            move || {
                                let s = sel_b();
                                format!(
                                    "width: 18px; height: 18px; border-radius: 50%; border: 2px solid {}; background: {}; flex-shrink: 0; display: flex; align-items: center; justify-content: center;",
                                    if s { "var(--accent)" } else { "var(--border)" },
                                    if s { "var(--accent)" } else { "transparent" },
                                )
                            }
                        }>
                            {move || sel().then(|| view! { <Icon name="CheckCircle" size=12.0 color="#fff" /> })}
                        </div>
                        <div style="display: flex; flex-direction: column; gap: 2px; overflow: hidden;">
                            <span style="font-family: var(--font-mono); font-size: 12px; color: var(--text-secondary); word-break: break-all;">
                                {entry.url}
                            </span>
                            <span style="font-family: var(--font-ui); font-size: 10px; color: var(--text-muted);">
                                {format!("{count} module{}", if count != 1 { "s" } else { "" })}
                            </span>
                        </div>
                    </div>
                }
            })
            .collect_view();
        Some(view! {
            <Modal title=title.to_string() on_close=move |_| st.cancel_discovery() max_width=560.0>
                <div style="display: flex; flex-direction: column; gap: 18px;">
                    <div style="display: flex; gap: 14px; padding: 14px 16px; background: rgba(59, 130, 246, 0.08); border: 1px solid rgba(59, 130, 246, 0.2); border-radius: 8px;">
                        <Icon name="FileSearch" size=18.0 style="color: var(--accent); flex-shrink: 0; margin-top: 2px;" />
                        <div>
                            <p style="margin: 0px; font-family: var(--font-ui); font-size: 13px; color: var(--text-secondary); line-height: 1.5;">
                                {intro}
                            </p>
                        </div>
                    </div>
                    <div style="display: flex; flex-direction: column; gap: 8px;">{entries}</div>
                    <div style="display: flex; gap: 10px; margin-top: 4px;">
                        <button class="btn btn-secondary" style="flex: 1;" on:click=move |_| st.cancel_discovery()>
                            "Cancel"
                        </button>
                        <button
                            class="btn btn-primary"
                            style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 8px;"
                            on:click=move |_| spawn_local(st.confirm_discovery_selection())
                        >
                            <Icon name="CheckCircle" size=14.0 />
                            " Confirm & Add"
                        </button>
                    </div>
                </div>
            </Modal>
        })
    }
}

#[component]
fn DuplicateModal(st: St) -> impl IntoView {
    move || {
        if !st.show_duplicate_modal.get() {
            return None;
        }
        let groups = st.duplicate_groups.get();
        if groups.is_empty() {
            return None;
        }
        let group_views = groups
            .into_iter()
            .map(|dup| {
                let dup_id = dup.id.clone();
                let instances = dup
                    .instances
                    .into_iter()
                    .map(|inst| {
                        let url = inst.registry_url.clone();
                        let gid = dup_id.clone();
                        let sel = {
                            let (gid, url) = (gid.clone(), url.clone());
                            move || {
                                st.selected_registry_for_mod
                                    .with(|s| s.get(&gid) == Some(&url))
                            }
                        };
                        let reg_label = {
                            let url = url.clone();
                            move || {
                                st.registries
                                    .with(|r| registry_number(r, &url))
                                    .map_or_else(|| "?".to_string(), |n| n.to_string())
                            }
                        };
                        let reg_label2 = reg_label.clone();
                        let (s1, s2, s3) = (sel.clone(), sel.clone(), sel.clone());
                        let on_click = {
                            let (gid, url) = (gid.clone(), url.clone());
                            move |_| {
                                let mut next = st.selected_registry_for_mod.get_untracked();
                                next.insert(gid.clone(), url.clone());
                                st.selected_registry_for_mod.set(next.clone());
                                st.filter_and_set_modules(
                                    &st.raw_store_modules.get_untracked(),
                                    &next,
                                );
                            }
                        };
                        let version = (!inst.version.is_empty()).then(|| format_version(&inst.version));
                        view! {
                            <div
                                on:click=on_click
                                style=move || {
                                    let s = s1();
                                    format!(
                                        "display: flex; flex-direction: column; gap: 6px; padding: 10px 12px; background: {}; border: 1px solid {}; border-radius: var(--radius); cursor: pointer; transition: all 0.15s ease;",
                                        if s { "var(--accent-dim)" } else { "var(--bg-elevated)" },
                                        if s { "var(--accent)" } else { "var(--border)" },
                                    )
                                }
                            >
                                <div style="display: flex; align-items: center; justify-content: space-between;">
                                    <div style="display: flex; align-items: center; gap: 8px;">
                                        <span style=move || {
                                            let s = s2();
                                            format!(
                                                "width: 20px; height: 20px; border-radius: 50%; background: {}; color: {}; font-family: var(--font-mono); font-size: 11px; font-weight: 700; display: inline-flex; align-items: center; justify-content: center; flex-shrink: 0;",
                                                if s { "var(--accent)" } else { "var(--bg-hover)" },
                                                if s { "#fff" } else { "var(--text-muted)" },
                                            )
                                        }>
                                            {reg_label}
                                        </span>
                                        <span style="font-family: var(--font-ui); font-size: 12.5px; font-weight: 600; color: var(--text-primary);">
                                            "Registry #"{reg_label2}
                                        </span>
                                        {version.map(|v| view! {
                                            <span style="font-family: var(--font-mono); font-size: 11px; color: var(--text-muted);">
                                                {format!("({v})")}
                                            </span>
                                        })}
                                    </div>
                                    <span style=move || format!(
                                        "font-family: var(--font-ui); font-size: 12px; font-weight: 600; color: {}; display: flex; align-items: center; gap: 4px;",
                                        if s3() { "var(--accent)" } else { "var(--text-muted)" },
                                    )>
                                        {move || if sel() { "✓ Selected" } else { "Select" }}
                                    </span>
                                </div>
                                <div style="font-family: var(--font-mono); font-size: 11px; color: var(--text-secondary); word-break: break-all; line-height: 1.4; padding-left: 28px;">
                                    {url}
                                </div>
                            </div>
                        }
                    })
                    .collect_view();
                view! {
                    <div style="background: var(--bg-hover); border: 1px solid var(--border); border-radius: var(--radius); padding: 14px; display: flex; flex-direction: column; gap: 10px;">
                        <div style="display: flex; align-items: center; justify-content: space-between;">
                            <span style="font-weight: 700; font-family: var(--font-ui); font-size: 14px; color: var(--text-primary);">
                                {dup.name}
                            </span>
                            <span style="font-family: var(--font-mono); font-size: 11px; color: var(--text-muted); background: var(--bg-elevated); padding: 2px 6px; border-radius: 4px; border: 1px solid var(--border);">
                                "ID: "{dup.id}
                            </span>
                        </div>
                        <div style="display: flex; flex-direction: column; gap: 8px;">{instances}</div>
                    </div>
                }
            })
            .collect_view();
        Some(view! {
            <Modal title="Doppelte Module in Registries" on_close=move |_| st.cancel_duplicate_selections() max_width=560.0>
                <div style="display: flex; flex-direction: column; gap: 18px;">
                    <div style="display: flex; gap: 14px; padding: 14px 16px; background: rgba(245,158,11,0.06); border: 1px solid rgba(245,158,11,0.16); border-radius: 8px;">
                        <Icon name="AlertTriangle" size=18.0 style="color: var(--warning); flex-shrink: 0; margin-top: 2px;" />
                        <p style="margin: 0px; font-family: var(--font-ui); font-size: 13px; color: var(--text-secondary); line-height: 1.5;">
                            "The following modules are present in multiple registries. Choose which registry each module should be sourced from:"
                        </p>
                    </div>
                    <div style="display: flex; flex-direction: column; gap: 16px; max-height: 340px; overflow-y: auto; padding-right: 4px;">
                        {group_views}
                    </div>
                    <div style="display: flex; gap: 10px; margin-top: 4px;">
                        <button class="btn btn-secondary" style="flex: 1;" on:click=move |_| st.cancel_duplicate_selections()>
                            "Cancel"
                        </button>
                        <button
                            class="btn btn-primary"
                            style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 8px;"
                            on:click=move |_| spawn_local(st.confirm_duplicate_selections())
                        >
                            {move || if st.pending_add_url.with(|p| p.is_some()) { "Apply selection & add registry" } else { "Apply selection" }}
                        </button>
                    </div>
                </div>
            </Modal>
        })
    }
}

#[component]
fn VersionModal(st: St) -> impl IntoView {
    move || {
        let m = st.version_modal.get()?;
        let title = if m.installed {
            format!("Switch Version: {}", m.name)
        } else {
            format!("Install {}", m.name)
        };
        let installed = m.installed;
        let id = m.id.clone();
        let is_busy = move || st.busy_id.with(|b| b.as_deref() == Some(id.as_str()));
        let is_busy2 = is_busy.clone();
        Some(view! {
            <Modal title=title on_close=move |_| st.version_modal.set(None)>
                <div style="display: flex; flex-direction: column; gap: 20px;">
                    <p style="margin: 0px; font-family: var(--font-ui); font-size: 13px; color: var(--text-secondary);">
                        "Select a version from GitHub Releases:"
                    </p>
                    <div style="display: flex; align-items: center; gap: 8px; padding: 10px 14px; background: rgba(59, 130, 246, 0.08); border: 1px solid rgba(59, 130, 246, 0.2); border-radius: var(--radius); font-size: 11.5px; font-family: var(--font-ui); color: var(--text-secondary);">
                        <Icon name="Info" size=14.0 style="color: var(--accent); flex-shrink: 0;" />
                        <span>"Version list is cached and refreshed every 6 hours. Click the Refresh button in the Store to update it manually."</span>
                    </div>
                    {move || {
                        if st.loading_releases.get() {
                            view! {
                                <div style="font-family: var(--font-ui); font-size: 13px; color: var(--text-muted); padding: 12px 0;">
                                    "Fetching available releases from GitHub..."
                                </div>
                            }.into_any()
                        } else if st.releases.with(|r| r.is_empty()) {
                            view! {
                                <div style="font-family: var(--font-ui); font-size: 13px; color: var(--text-muted); padding: 12px 0;">
                                    "No specific releases found. Default version will be installed."
                                </div>
                            }.into_any()
                        } else {
                            view! {
                                <div style="display: flex; flex-direction: column; gap: 8px; max-height: 260px; overflow-y: auto;">
                                    {st.releases.get().into_iter().map(|rel| view! { <ReleaseRow st=st rel=rel /> }).collect_view()}
                                </div>
                            }.into_any()
                        }
                    }}
                    <div style="display: flex; gap: 10px; margin-top: 4px;">
                        <button class="btn btn-secondary" style="flex: 1;" on:click=move |_| st.version_modal.set(None)>
                            "Cancel"
                        </button>
                        <button
                            class="btn btn-primary"
                            style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 8px;"
                            disabled=is_busy2
                            on:click=move |_| spawn_local(st.confirm_install_with_version())
                        >
                            {move || match (is_busy(), installed) {
                                (true, true) => "Switching…",
                                (true, false) => "Installing…",
                                (false, true) => "Switch Version",
                                (false, false) => "Install Version",
                            }}
                        </button>
                    </div>
                </div>
            </Modal>
        })
    }
}

#[component]
fn ReleaseRow(st: St, rel: Release) -> impl IntoView {
    let tag = rel.tag_name.clone();
    let sel = move || st.selected_tag.with(|t| *t == tag);
    let (s1, s2) = (sel.clone(), sel.clone());
    let (tag2, wasm) = (rel.tag_name.clone(), rel.wasm_url.clone());
    let date = (!rel.published_at.is_empty())
        .then(|| locale_date_string(parse_date_ms(&rel.published_at), None, &[]));
    view! {
        <label style=move || {
            let s = s1();
            format!(
                "display: flex; align-items: center; justify-content: space-between; padding: 10px 12px; border: 1px solid {}; border-radius: var(--radius); background: {}; cursor: pointer; font-family: var(--font-ui); font-size: 13px;",
                if s { "var(--accent)" } else { "var(--border)" },
                if s { "var(--accent-dim)" } else { "transparent" },
            )
        }>
            <div style="display: flex; align-items: center; gap: 8px;">
                <input
                    type="radio"
                    name="release_version"
                    prop:checked=s2
                    on:change=move |_| {
                        st.selected_tag.set(tag2.clone());
                        st.selected_wasm.set(wasm.clone());
                    }
                />
                <span style="font-weight: 600; color: var(--text-primary);">{format_version(&rel.tag_name)}</span>
            </div>
            {date.map(|d| view! {
                <span style="font-size: 11px; color: var(--text-muted); font-family: var(--font-mono);">{d}</span>
            })}
        </label>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: &str, reg: &str) -> StoreModule {
        StoreModule {
            id: id.into(),
            name: format!("{id}-{reg}"),
            registry_url: reg.into(),
            ..Default::default()
        }
    }

    fn sel(pairs: &[(&str, &str)]) -> Selections {
        pairs
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn format_version_strips_v() {
        assert_eq!(format_version(""), "");
        assert_eq!(format_version("   "), "");
        assert_eq!(format_version("1.2.0"), "v1.2.0");
        assert_eq!(format_version(" vV1.0 "), "v1.0");
        assert_eq!(format_version("V2"), "v2");
    }

    #[test]
    fn registry_error_mapping() {
        let msg = "Invalid registry URL: no valid index.json file detected";
        assert_eq!(format_registry_error("invalid registry index: x"), msg);
        assert_eq!(format_registry_error("expected value at line 1"), msg);
        assert_eq!(format_registry_error("JSON syntax error"), msg);
        assert_eq!(format_registry_error("timeout"), "timeout");
    }

    #[test]
    fn parse_selections_tolerates_garbage() {
        assert!(parse_selections(None).is_empty());
        assert!(parse_selections(Some("not json")).is_empty());
        assert!(parse_selections(Some("5")).is_empty());
        assert_eq!(
            parse_selections(Some(r#"{"a":"r1","b":3}"#)),
            sel(&[("a", "r1")])
        );
    }

    #[test]
    fn clean_and_filter() {
        let raw = vec![m("a", "r1"), m("a", "r2"), m("b", "r1")];
        let (cleaned, changed) =
            clean_selections(&raw, &sel(&[("a", "r2"), ("b", "r9"), ("x", "r1")]));
        assert!(changed);
        assert_eq!(cleaned, sel(&[("a", "r2")]));
        let out = filter_modules(&raw, &cleaned);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].registry_url, "r2");
        assert_eq!(out[1].id, "b");
        // Without selection the first instance wins.
        let out = filter_modules(&raw, &Selections::new());
        assert_eq!(out[0].registry_url, "r1");
        let (_, changed) = clean_selections(&raw, &sel(&[("a", "r1")]));
        assert!(!changed);
    }

    #[test]
    fn duplicates_detection() {
        let raw = vec![
            m("b", "r1"),
            m("a", "r1"),
            m("a", "r2"),
            m("b", "r2"),
            m("c", "r1"),
        ];
        let (dups, current, unresolved) = find_duplicates(&raw, &sel(&[("a", "r2")]));
        assert_eq!(
            dups.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(),
            vec!["b", "a"]
        );
        assert_eq!(dups[0].name, "b-r1");
        assert_eq!(dups[1].instances.len(), 2);
        assert!(unresolved);
        assert_eq!(current, sel(&[("a", "r2"), ("b", "r1")]));
        let (_, _, unresolved) = find_duplicates(&raw, &sel(&[("a", "r2"), ("b", "r2")]));
        assert!(!unresolved);
    }

    #[test]
    fn search_matching() {
        let mut x = m("smart-mon", "r");
        x.name = "SMART Monitor".into();
        x.description = "Disk health".into();
        assert!(matches_search(&x, ""));
        assert!(matches_search(&x, "smart"));
        assert!(matches_search(&x, "HEALTH"));
        assert!(!matches_search(&x, "alice"));
        x.author = "Alice".into();
        assert!(matches_search(&x, "alice"));
    }

    #[test]
    fn update_detection() {
        let mut x = m("a", "r");
        x.version = "1.4.0".into();
        x.installed_version = Some("1.2.0".into());
        assert!(!has_update(&x));
        x.installed = true;
        assert!(has_update(&x));
        x.installed_version = Some("v1.4.0".into());
        assert!(!has_update(&x));
    }

    #[test]
    fn candidate_module_fields() {
        let c = candidate_module(&json!({"id": "a", "name": "A", "installed": true}), "u");
        assert_eq!(c.id, "a");
        assert_eq!(c.registry_url, "u");
        assert!(!c.installed);
    }

    #[test]
    fn messages() {
        assert_eq!(install_success_message("X", ""), "Module \"X\" installed");
        assert_eq!(
            install_success_message("X", "v1"),
            "Module \"X\" (v1) installed"
        );
        assert_eq!(update_all_message(0, 2).1, "All updates failed");
        assert_eq!(update_all_message(1, 0).1, "1 module updated");
        assert_eq!(update_all_message(3, 0).1, "3 modules updated");
        assert_eq!(update_all_message(2, 1).1, "2 updated, 1 failed");
        let regs = vec![
            Registry {
                url: "a".into(),
                ..Default::default()
            },
            Registry {
                url: "b".into(),
                ..Default::default()
            },
        ];
        assert_eq!(registry_number(&regs, "b"), Some(2));
        assert_eq!(registry_number(&regs, "z"), None);
    }
}
