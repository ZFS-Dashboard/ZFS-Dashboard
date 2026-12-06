//! HTTP client for the ZFS Dashboard REST API (`/api/v1`).
//!
//! Port of the old `api.ts`. Every call keeps the exact path, HTTP method,
//! headers and JSON body of the TypeScript version. Responses are returned as
//! `serde_json::Value` (the TypeScript code used `any` for most of them) or as
//! typed structs where the old code had a typed contract.

use crate::dom::{console_error, js_error_message, ls_get, ls_remove, ls_set};
use crate::format::encode_uri_component as enc;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::cell::RefCell;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

pub const API_BASE_URL: &str = "/api/v1";
pub const TOKEN_KEY: &str = "zfs_access_token";

/// Result type used by all API calls; the error is the human readable message
/// (`body.error || body.message || "Request failed with status N"`).
pub type ApiResult<T> = Result<T, String>;

thread_local! {
    static API_KEY: RefCell<String> = RefCell::new(
        ls_get(TOKEN_KEY)
            .filter(|s| !s.is_empty())
            .or_else(|| option_env!("VITE_API_KEY").map(str::to_string))
            .unwrap_or_default(),
    );
}

pub fn api_key() -> String {
    API_KEY.with(|k| k.borrow().clone())
}

pub fn set_api_key(key: &str) {
    API_KEY.with(|k| *k.borrow_mut() = key.to_string());
    ls_set(TOKEN_KEY, key);
}

pub fn clear_api_key() {
    API_KEY.with(|k| k.borrow_mut().clear());
    ls_remove(TOKEN_KEY);
}

/// Low-level fetch returning the `Response` (network errors become `Err(message)`).
pub async fn fetch_raw(
    url: &str,
    method: &str,
    headers: &[(&str, String)],
    body: Option<String>,
) -> ApiResult<web_sys::Response> {
    let init = web_sys::RequestInit::new();
    init.set_method(method);
    let h = web_sys::Headers::new().map_err(|e| js_error_message(&e))?;
    for (k, v) in headers {
        let _ = h.set(k, v);
    }
    init.set_headers(&h);
    if let Some(b) = body {
        init.set_body(&wasm_bindgen::JsValue::from_str(&b));
    }
    let window = crate::dom::window();
    let resp = JsFuture::from(window.fetch_with_str_and_init(url, &init))
        .await
        .map_err(|e| js_error_message(&e))?;
    resp.dyn_into::<web_sys::Response>()
        .map_err(|e| js_error_message(&e))
}

/// Read the whole response body as text.
pub async fn response_text(resp: &web_sys::Response) -> ApiResult<String> {
    let p = resp.text().map_err(|e| js_error_message(&e))?;
    let v = JsFuture::from(p).await.map_err(|e| js_error_message(&e))?;
    Ok(v.as_string().unwrap_or_default())
}

/// Parse an error body the way `response.json().catch(() => ({}))` did.
async fn error_body(resp: &web_sys::Response) -> Value {
    match response_text(resp).await {
        Ok(t) => serde_json::from_str(&t).unwrap_or(json!({})),
        Err(_) => json!({}),
    }
}

fn error_from_body(body: &Value, status: u16) -> String {
    for k in ["error", "message"] {
        if let Some(v) = body.get(k) {
            if crate::js::js_truthy(v) {
                return crate::js::js_string(v);
            }
        }
    }
    format!("Request failed with status {status}")
}

fn auth_headers(mut headers: Vec<(&'static str, String)>) -> Vec<(&'static str, String)> {
    let key = api_key();
    if !key.is_empty() {
        headers.push(("X-API-Key", key.clone()));
        headers.push(("Authorization", format!("Bearer {key}")));
    }
    headers
}

/// The generic `request<T>()` helper of the old client.
pub async fn request<T: DeserializeOwned>(
    path: &str,
    method: &str,
    body: Option<Value>,
) -> ApiResult<T> {
    let headers = auth_headers(vec![("Content-Type", "application/json".to_string())]);
    let url = format!("{API_BASE_URL}{path}");
    let result: ApiResult<T> = async {
        let resp = fetch_raw(&url, method, &headers, body.map(|b| b.to_string())).await?;
        if !resp.ok() {
            let b = error_body(&resp).await;
            let msg = error_from_body(&b, resp.status());
            console_error(&format!("API Error [{path}]: {msg}"));
            return Err(msg);
        }
        let text = response_text(&resp).await?;
        serde_json::from_str::<T>(&text).map_err(|e| e.to_string())
    }
    .await;
    if let Err(e) = &result {
        console_error(&format!("Network Error [{path}]: {e}"));
    }
    result
}

async fn get(path: &str) -> ApiResult<Value> {
    request(path, "GET", None).await
}
async fn post(path: &str, body: Option<Value>) -> ApiResult<Value> {
    request(path, "POST", body).await
}
async fn put(path: &str, body: Value) -> ApiResult<Value> {
    request(path, "PUT", Some(body)).await
}
async fn delete(path: &str, body: Option<Value>) -> ApiResult<Value> {
    request(path, "DELETE", body).await
}

/// Variant of `fetch(url, {headers: {Authorization: Bearer <token>}})` that the
/// old App used for the notification endpoints (token read from localStorage).
pub async fn bearer_fetch(path: &str, method: &str) -> ApiResult<web_sys::Response> {
    let token = ls_get(TOKEN_KEY).unwrap_or_else(|| "null".into());
    fetch_raw(
        path,
        method,
        &[("Authorization", format!("Bearer {token}"))],
        None,
    )
    .await
}

// ── Auth ─────────────────────────────────────────────────────────────────────

pub async fn login(password: &str) -> ApiResult<Value> {
    let resp = fetch_raw(
        &format!("{API_BASE_URL}/auth/login"),
        "POST",
        &[("Content-Type", "application/json".into())],
        Some(json!({"username": "admin", "password": password}).to_string()),
    )
    .await?;
    if !resp.ok() {
        let b = error_body(&resp).await;
        for k in ["error", "message"] {
            if let Some(v) = b.get(k) {
                if crate::js::js_truthy(v) {
                    return Err(crate::js::js_string(v));
                }
            }
        }
        return Err("Login failed".into());
    }
    let text = response_text(&resp).await?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

pub async fn logout() {
    let _ = request::<Value>("/auth/logout", "POST", None).await;
    clear_api_key();
}

pub async fn get_me() -> ApiResult<Value> {
    get("/auth/me").await
}

// ── Settings ─────────────────────────────────────────────────────────────────

pub async fn get_api_keys() -> ApiResult<Value> {
    get("/settings/api-keys").await
}
pub async fn create_api_key(name: &str, permissions: &str) -> ApiResult<Value> {
    post(
        "/settings/api-keys",
        Some(json!({"name": name, "permissions": permissions})),
    )
    .await
}
pub async fn revoke_api_key(id: i64) -> ApiResult<Value> {
    delete(&format!("/settings/api-keys/{id}"), None).await
}
pub async fn change_password(current: &str, new: &str, confirm: &str) -> ApiResult<Value> {
    post(
        "/settings/password",
        Some(
            json!({"current_password": current, "new_password": new, "confirm_password": confirm}),
        ),
    )
    .await
}
pub async fn get_github_interval() -> ApiResult<Value> {
    get("/settings/github-interval").await
}
pub async fn set_github_interval(hours: f64) -> ApiResult<Value> {
    put("/settings/github-interval", json!({"hours": hours})).await
}
pub async fn get_github_token() -> ApiResult<Value> {
    get("/settings/github-token").await
}
pub async fn set_github_token(token: &str) -> ApiResult<Value> {
    put("/settings/github-token", json!({"token": token})).await
}
pub async fn get_accent_color() -> ApiResult<Value> {
    get("/settings/accent-color").await
}
pub async fn set_accent_color(color: &str) -> ApiResult<Value> {
    put("/settings/accent-color", json!({"color": color})).await
}

// ── Advanced mode ────────────────────────────────────────────────────────────

pub async fn get_advanced_mode() -> ApiResult<Value> {
    get("/settings/advanced-mode").await
}
pub async fn set_advanced_mode(enabled: bool) -> ApiResult<Value> {
    put("/settings/advanced-mode", json!({"enabled": enabled})).await
}

// ── File system (advanced) ───────────────────────────────────────────────────

pub async fn fs_list(path: &str) -> ApiResult<Value> {
    get(&format!("/advanced/fs?path={}", enc(path))).await
}
pub async fn fs_read(path: &str) -> ApiResult<String> {
    let headers = auth_headers(vec![("Accept", "text/plain".to_string())]);
    let resp = fetch_raw(
        &format!("{API_BASE_URL}/advanced/fs/content?path={}", enc(path)),
        "GET",
        &headers,
        None,
    )
    .await?;
    if !resp.ok() {
        let b = error_body(&resp).await;
        if let Some(v) = b.get("error") {
            if crate::js::js_truthy(v) {
                return Err(crate::js::js_string(v));
            }
        }
        return Err(format!("Request failed with status {}", resp.status()));
    }
    response_text(&resp).await
}
pub async fn fs_write(path: &str, content: &str) -> ApiResult<Value> {
    put(
        "/advanced/fs/content",
        json!({"path": path, "content": content}),
    )
    .await
}
pub async fn fs_delete(path: &str) -> ApiResult<Value> {
    delete(&format!("/advanced/fs?path={}", enc(path)), None).await
}
pub async fn fs_upload(path: &str, content_base64: &str) -> ApiResult<Value> {
    post(
        "/advanced/fs",
        Some(json!({"path": path, "content_base64": content_base64})),
    )
    .await
}

// ── Database (advanced) ──────────────────────────────────────────────────────

pub async fn db_tables() -> ApiResult<Value> {
    get("/advanced/db/tables").await
}
pub async fn db_table_rows(name: &str, limit: u32, offset: u32) -> ApiResult<Value> {
    get(&format!(
        "/advanced/db/table/{}?limit={limit}&offset={offset}",
        enc(name)
    ))
    .await
}
pub async fn db_query(sql: &str, read_only: bool) -> ApiResult<Value> {
    post(
        "/advanced/db/query",
        Some(json!({"sql": sql, "read_only": read_only})),
    )
    .await
}
pub async fn db_insert_row(table: &str, values: Value) -> ApiResult<Value> {
    post(
        &format!("/advanced/db/table/{}/row", enc(table)),
        Some(json!({"values": values})),
    )
    .await
}
pub async fn db_update_row(table: &str, values: Value, row_id: Value) -> ApiResult<Value> {
    put(
        &format!("/advanced/db/table/{}/row", enc(table)),
        json!({"values": values, "rowId": row_id}),
    )
    .await
}
pub async fn db_delete_row(table: &str, row_id: Value) -> ApiResult<Value> {
    delete(
        &format!("/advanced/db/table/{}/row", enc(table)),
        Some(json!({"rowId": row_id})),
    )
    .await
}

// ── Per-module database settings ─────────────────────────────────────────────

pub async fn get_module_database(id: &str) -> ApiResult<Value> {
    get(&format!("/modules/{}/database", enc(id))).await
}
/// `data` = `{mode, external?: {host, port, username, database, password?}}`
pub async fn update_module_database(id: &str, data: Value) -> ApiResult<Value> {
    put(&format!("/modules/{}/database", enc(id)), data).await
}
/// `data` = `{host?, port?, username?, database?, password?}`
pub async fn test_module_database(id: &str, data: Value) -> ApiResult<Value> {
    post(&format!("/modules/{}/database/test", enc(id)), Some(data)).await
}

// ── Pools ────────────────────────────────────────────────────────────────────

pub async fn get_pools() -> ApiResult<Value> {
    get("/pools").await
}
pub async fn get_pool(name: &str) -> ApiResult<Value> {
    get(&format!("/pools/{name}")).await
}
pub async fn get_pool_status(name: &str) -> ApiResult<Value> {
    get(&format!("/pools/{name}/status")).await
}
pub async fn get_pool_history(name: &str) -> ApiResult<Value> {
    get(&format!("/pools/{name}/history")).await
}
pub async fn get_pool_events(name: &str) -> ApiResult<Value> {
    get(&format!("/pools/{name}/events")).await
}
pub async fn get_pool_io_stat(name: &str) -> ApiResult<Value> {
    get(&format!("/pools/{name}/iostat")).await
}
pub async fn get_pool_vdevs(name: &str) -> ApiResult<Value> {
    get(&format!("/pools/{name}/vdevs")).await
}
pub async fn get_importable_pools() -> ApiResult<Value> {
    get("/pools/importable").await
}
pub async fn get_scrub_status(name: &str) -> ApiResult<Value> {
    get(&format!("/pools/{name}/scrub-status")).await
}
pub async fn start_scrub(name: &str) -> ApiResult<Value> {
    post(&format!("/pools/{name}/scrub"), None).await
}
pub async fn stop_scrub(name: &str) -> ApiResult<Value> {
    delete(&format!("/pools/{name}/scrub"), None).await
}
pub async fn resilver_pool(name: &str) -> ApiResult<Value> {
    post(&format!("/pools/{name}/resilver"), None).await
}
/// `vdev_type` / `target_vdev` are omitted from the JSON when `None`
/// (`JSON.stringify` drops `undefined`).
pub async fn expand_pool(
    name: &str,
    disks: Vec<String>,
    vdev_type: Option<&str>,
    force: bool,
    target_vdev: Option<&str>,
) -> ApiResult<Value> {
    let mut body = json!({"disks": disks, "force": force});
    if let Some(v) = vdev_type {
        body["vdev_type"] = json!(v);
    }
    if let Some(v) = target_vdev {
        body["target_vdev"] = json!(v);
    }
    post(&format!("/pools/{name}/expand"), Some(body)).await
}
pub async fn replace_disk(
    pool: &str,
    old_disk: &str,
    new_disk: &str,
    force: bool,
) -> ApiResult<Value> {
    post(
        &format!("/pools/{pool}/replace"),
        Some(json!({"old_disk": old_disk, "new_disk": new_disk, "force": force})),
    )
    .await
}
pub async fn remove_device(pool: &str, device: &str) -> ApiResult<Value> {
    post(
        &format!("/pools/{pool}/remove-device"),
        Some(json!({"device": device})),
    )
    .await
}
/// `dir` omitted from the JSON when `None`.
pub async fn import_pool(name: &str, dir: Option<&str>) -> ApiResult<Value> {
    let body = match dir {
        Some(d) => json!({"dir": d}),
        None => json!({}),
    };
    post(&format!("/pools/{name}/import"), Some(body)).await
}
pub async fn import_pool_by_id(name: &str, dir: Option<&str>) -> ApiResult<Value> {
    import_pool(name, dir).await
}
pub async fn create_pool(name: &str, vdevs: Vec<String>, options: Vec<String>) -> ApiResult<Value> {
    post(
        "/pools",
        Some(json!({"name": name, "vdevs": vdevs, "options": options})),
    )
    .await
}
pub async fn destroy_pool(name: &str) -> ApiResult<Value> {
    delete(&format!("/pools/{name}"), None).await
}

// ── Datasets ─────────────────────────────────────────────────────────────────

pub async fn get_datasets() -> ApiResult<Value> {
    get("/datasets").await
}
pub async fn create_dataset(name: &str, options: Vec<String>) -> ApiResult<Value> {
    post("/datasets", Some(json!({"name": name, "options": options}))).await
}
pub async fn delete_dataset(name: &str, force: bool, recursive: bool) -> ApiResult<Value> {
    delete(
        &format!("/datasets/{name}?force={force}&recursive={recursive}"),
        None,
    )
    .await
}
pub async fn rewrite_dataset(name: &str) -> ApiResult<Value> {
    post("/datasets/rewrite", Some(json!({"name": name}))).await
}
pub async fn get_rewrite_status(name: &str) -> ApiResult<Value> {
    get(&format!("/datasets/rewrite/status?name={}", enc(name))).await
}
pub async fn get_active_rewrites() -> ApiResult<Value> {
    get("/datasets/rewrite/active").await
}
pub async fn get_completed_rewrites() -> ApiResult<Value> {
    get("/datasets/rewrite/completed").await
}
pub async fn mount_dataset_persistent(
    name: &str,
    mountpoint: &str,
    encrypted: bool,
) -> ApiResult<Value> {
    post(
        "/datasets/persistent-mount",
        Some(json!({"name": name, "mountpoint": mountpoint, "encrypted": encrypted})),
    )
    .await
}

// ── Dataset properties ───────────────────────────────────────────────────────

pub async fn get_dataset_properties(name: &str, props: Option<&str>) -> ApiResult<Value> {
    match props.filter(|p| !p.is_empty()) {
        Some(p) => get(&format!("/properties/{name}?prop={}", enc(p))).await,
        None => get(&format!("/properties/{name}")).await,
    }
}
pub async fn set_dataset_property(name: &str, prop: &str, value: &str) -> ApiResult<Value> {
    put(
        &format!("/properties/{name}"),
        json!({"prop": prop, "value": value}),
    )
    .await
}
pub async fn inherit_dataset_property(name: &str, prop: &str) -> ApiResult<Value> {
    delete(&format!("/properties/{name}"), Some(json!({"prop": prop}))).await
}

// ── Snapshots ────────────────────────────────────────────────────────────────

pub async fn get_snapshots() -> ApiResult<Value> {
    get("/snapshots").await
}
pub async fn create_snapshot(full_name: &str, recursive: bool) -> ApiResult<Value> {
    post(
        "/snapshots",
        Some(json!({"name": full_name, "recursive": recursive})),
    )
    .await
}
pub async fn delete_snapshot(full_name: &str) -> ApiResult<Value> {
    delete(&format!("/snapshots/{full_name}"), None).await
}
pub async fn rollback_snapshot(full_name: &str, force: bool) -> ApiResult<Value> {
    post(
        "/snapshots/rollback",
        Some(json!({"name": full_name, "force": force})),
    )
    .await
}

// ── Volumes / system ─────────────────────────────────────────────────────────

pub async fn get_volumes() -> ApiResult<Value> {
    get("/volumes").await
}
pub async fn get_system_stats() -> ApiResult<Value> {
    get("/stats/system").await
}
pub async fn get_disks() -> ApiResult<Value> {
    get("/system/disks").await
}
pub async fn get_smart_data(device: &str) -> ApiResult<Value> {
    get(&format!("/system/smart/{}", enc(device))).await
}
pub async fn get_enriched_disks() -> ApiResult<Value> {
    get("/disks").await
}

// ── Metrics ──────────────────────────────────────────────────────────────────

pub async fn get_metrics_history(interval: &str) -> ApiResult<Value> {
    get(&format!("/metrics/history?interval={interval}")).await
}
pub async fn get_live_metrics() -> ApiResult<Value> {
    get("/metrics/live").await
}
pub async fn get_fill_prediction(window: &str) -> ApiResult<Value> {
    get(&format!("/metrics/fill-prediction?window={}", enc(window))).await
}
pub async fn get_server_time() -> ApiResult<Value> {
    get("/time").await
}
pub async fn get_health() -> ApiResult<Value> {
    get("/health").await
}
pub async fn get_latest_release() -> ApiResult<Value> {
    get("/health/latest-release").await
}

// ── Module store ─────────────────────────────────────────────────────────────

pub async fn refresh_module_store() -> ApiResult<Value> {
    post("/modules/store/refresh", None).await
}
pub async fn discover_registry(url: &str) -> ApiResult<Value> {
    post("/modules/registries/discover", Some(json!({"url": url}))).await
}

// ── Pool settings / features ─────────────────────────────────────────────────

pub async fn get_pool_settings(name: &str) -> ApiResult<Value> {
    get(&format!("/pools/{}/settings", enc(name))).await
}
pub async fn set_pool_setting(
    name: &str,
    scope: &str,
    prop: &str,
    value: &str,
) -> ApiResult<Value> {
    put(
        &format!("/pools/{}/settings", enc(name)),
        json!({"scope": scope, "prop": prop, "value": value}),
    )
    .await
}
// ── Pool disk spindown ───────────────────────────────────────────────────────

/// `{pool, minutes (0 = off), hdparm_available, disks: [{device, name,
/// rotational, supported, power_state, applied_minutes, error, pending}], warnings?}`
pub async fn get_pool_spindown(name: &str) -> ApiResult<Value> {
    get(&format!("/pools/{}/spindown", enc(name))).await
}
pub async fn set_pool_spindown(name: &str, minutes: u32) -> ApiResult<Value> {
    put(
        &format!("/pools/{}/spindown", enc(name)),
        json!({ "minutes": minutes }),
    )
    .await
}
pub async fn get_pool_features(name: &str) -> ApiResult<Value> {
    get(&format!("/pools/{}/features", enc(name))).await
}
pub async fn toggle_pool_feature(name: &str, feature: &str, enabled: bool) -> ApiResult<Value> {
    put(
        &format!("/pools/{}/feature/{}", enc(name), enc(feature)),
        json!({"enabled": enabled}),
    )
    .await
}
pub async fn get_raidz_expansion_feature(name: &str) -> ApiResult<Value> {
    get(&format!("/pools/{}/feature/raidz_expansion", enc(name))).await
}
pub async fn enable_raidz_expansion_feature(name: &str) -> ApiResult<Value> {
    post(
        &format!("/pools/{}/feature/raidz_expansion/enable", enc(name)),
        None,
    )
    .await
}

// ── Pool import configs ──────────────────────────────────────────────────────

pub async fn get_import_configs() -> ApiResult<Value> {
    get("/pools/import-configs").await
}
/// `config` = `{name, key_file?, encrypted, import_on_startup, enabled, bind_mounts}`
pub async fn save_import_config(config: Value) -> ApiResult<Value> {
    post("/pools/import-configs", Some(config)).await
}
pub async fn update_import_config(name: &str, config: Value) -> ApiResult<Value> {
    put(&format!("/pools/import-configs/{}", enc(name)), config).await
}
pub async fn delete_import_config(name: &str) -> ApiResult<Value> {
    delete(&format!("/pools/import-configs/{}", enc(name)), None).await
}
pub async fn run_import_config(name: &str) -> ApiResult<Value> {
    post(&format!("/pools/import-configs/{}/run", enc(name)), None).await
}

// ── Module system ────────────────────────────────────────────────────────────

pub async fn get_module_store() -> ApiResult<Value> {
    get("/modules/store").await
}
pub async fn get_registries() -> ApiResult<Value> {
    get("/modules/registries").await
}
pub async fn add_registry(url: &str) -> ApiResult<Value> {
    let r = post("/modules/registries", Some(json!({"url": url}))).await?;
    crate::module_cache::clear_module_cache();
    Ok(r)
}
pub async fn remove_registry(id: i64) -> ApiResult<Value> {
    let r = delete(&format!("/modules/registries/{id}"), None).await?;
    crate::module_cache::clear_module_cache();
    Ok(r)
}
pub async fn get_module_releases(repository_url: &str) -> ApiResult<Value> {
    get(&format!(
        "/modules/releases?repository_url={}",
        enc(repository_url)
    ))
    .await
}
/// `version` / `wasm_url` are omitted from the JSON when `None`.
pub async fn install_module(
    registry_url: &str,
    id: &str,
    version: Option<&str>,
    wasm_url: Option<&str>,
) -> ApiResult<Value> {
    let mut body = json!({"registry_url": registry_url, "id": id});
    if let Some(v) = version {
        body["version"] = json!(v);
    }
    if let Some(v) = wasm_url {
        body["wasm_url"] = json!(v);
    }
    let r = post("/modules/install", Some(body)).await?;
    crate::module_cache::clear_module_cache();
    Ok(r)
}
pub async fn get_active_modules() -> ApiResult<Value> {
    get("/modules/active").await
}
pub async fn uninstall_module(id: &str) -> ApiResult<Value> {
    let r = delete(&format!("/modules/{}", enc(id)), None).await?;
    crate::module_cache::clear_module_cache();
    Ok(r)
}
/// `secrets` values: string = set, null = clear.
pub async fn update_module_config(id: &str, config: Value, secrets: Value) -> ApiResult<Value> {
    put(
        &format!("/modules/{}/config", enc(id)),
        json!({"config": config, "secrets": secrets}),
    )
    .await
}
pub async fn set_module_enabled(id: &str, enabled: bool) -> ApiResult<Value> {
    let action = if enabled { "enable" } else { "disable" };
    post(&format!("/modules/{}/{action}", enc(id)), None).await
}
pub async fn run_module(id: &str) -> ApiResult<Value> {
    post(&format!("/modules/{}/run", enc(id)), None).await
}
pub async fn get_module_runs(id: &str, limit: u32) -> ApiResult<Value> {
    get(&format!("/modules/{}/runs?limit={limit}", enc(id))).await
}

// ── Per-disk metrics ─────────────────────────────────────────────────────────

pub async fn get_pool_disk_metrics(pool: &str) -> ApiResult<Value> {
    get(&format!("/pools/{}/disks", enc(pool))).await
}

// ── Custom tabs ──────────────────────────────────────────────────────────────

pub async fn get_custom_tabs() -> ApiResult<Value> {
    get("/custom-tabs").await
}
pub async fn get_custom_tab(slug: &str) -> ApiResult<Value> {
    get(&format!("/custom-tabs/{}", enc(slug))).await
}
pub async fn create_custom_tab(name: &str, icon: &str) -> ApiResult<Value> {
    post("/custom-tabs", Some(json!({"name": name, "icon": icon}))).await
}
/// `data` = `{name?, icon?, sort_order?}`
pub async fn update_custom_tab(slug: &str, data: Value) -> ApiResult<Value> {
    put(&format!("/custom-tabs/{}", enc(slug)), data).await
}
pub async fn delete_custom_tab(slug: &str) -> ApiResult<Value> {
    delete(&format!("/custom-tabs/{}", enc(slug)), None).await
}
pub async fn save_custom_tab_layout(slug: &str, layout: Value) -> ApiResult<Value> {
    put(&format!("/custom-tabs/{}/layout", enc(slug)), layout).await
}

// ── Module metrics & actions ─────────────────────────────────────────────────

pub async fn get_module_metrics(
    id: &str,
    metric: Option<&str>,
    interval: &str,
) -> ApiResult<Value> {
    let m = match metric.filter(|m| !m.is_empty()) {
        Some(m) => format!("&metric={}", enc(m)),
        None => String::new(),
    };
    get(&format!(
        "/modules/{}/metrics?interval={interval}{m}",
        enc(id)
    ))
    .await
}
/// `metrics` = `[{metric_name, value}]`
pub async fn push_module_metrics(id: &str, metrics: Value) -> ApiResult<Value> {
    post(
        &format!("/modules/{}/metrics", enc(id)),
        Some(json!({"metrics": metrics})),
    )
    .await
}
/// `wasm_url` is omitted from the JSON when `None` (`undefined` in the old client).
pub async fn switch_module_version(
    id: &str,
    version: &str,
    wasm_url: Option<&str>,
) -> ApiResult<Value> {
    let mut body = json!({"version": version});
    if let Some(u) = wasm_url {
        body["wasm_url"] = json!(u);
    }
    let r = post(&format!("/modules/{}/switch-version", enc(id)), Some(body)).await?;
    crate::module_cache::clear_module_cache();
    Ok(r)
}
pub async fn execute_module_action(id: &str, action_key: &str) -> ApiResult<Value> {
    post(
        &format!("/modules/{}/action/{}", enc(id), enc(action_key)),
        None,
    )
    .await
}

// ── Raw helpers used by pages that called `fetch()` directly ─────────────────

/// `fetch(path, {method, headers: {'Content-Type': 'application/json', Authorization: Bearer}, body})`
/// returning the parsed JSON body (or `{}`) together with the HTTP status.
pub async fn raw_json(path: &str, method: &str, body: Option<Value>) -> ApiResult<(u16, Value)> {
    let token = ls_get(TOKEN_KEY).unwrap_or_else(|| "null".into());
    let mut headers = vec![("Authorization", format!("Bearer {token}"))];
    if body.is_some() {
        headers.push(("Content-Type", "application/json".into()));
    }
    let resp = fetch_raw(path, method, &headers, body.map(|b| b.to_string())).await?;
    let status = resp.status();
    let text = response_text(&resp).await.unwrap_or_default();
    Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
}
