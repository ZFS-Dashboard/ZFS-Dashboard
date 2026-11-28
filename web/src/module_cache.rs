//! localStorage cache for module store / active modules / latest release
//! (port of the old `utils/moduleCache.ts`, same keys and TTLs).

use crate::api::{self, ApiResult};
use crate::dom::{console_warn, ls_get, ls_remove, ls_set, now_ms};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

pub use crate::format::is_update_available;

pub const STORE_CACHE_KEY: &str = "zfs_module_store_cache";
pub const ACTIVE_CACHE_KEY: &str = "zfs_active_modules_cache";
pub const LATEST_RELEASE_CACHE_KEY: &str = "zfs_latest_release_cache";
const CACHE_TTL_MS: f64 = 60.0 * 60.0 * 1000.0; // 1 hour
const STORE_TTL_FOR_UPDATE_CHECK_MS: f64 = 5.0 * 60.0 * 1000.0; // 5 minutes
const LATEST_RELEASE_TTL_MS: f64 = 30.0 * 60.0 * 1000.0; // 30 minutes

/// Read a `{timestamp, data}` cache entry if it is younger than `ttl_ms`.
fn read_cache<T: DeserializeOwned>(key: &str, ttl_ms: f64) -> Option<T> {
    let raw = ls_get(key)?;
    let entry: Value = serde_json::from_str(&raw).ok()?;
    let ts = entry.get("timestamp")?.as_f64()?;
    if now_ms() - ts < ttl_ms {
        serde_json::from_value(entry.get("data")?.clone()).ok()
    } else {
        None
    }
}

fn write_cache<T: Serialize>(key: &str, data: &T, what: &str) {
    match serde_json::to_string(&json!({"timestamp": now_ms(), "data": data})) {
        Ok(s) => ls_set(key, &s),
        Err(e) => console_warn(&format!("Failed to cache {what} data: {e}")),
    }
}

pub async fn get_module_store_cached(force_refresh: bool) -> ApiResult<Value> {
    get_module_store_cached_with_ttl(force_refresh, CACHE_TTL_MS).await
}

/// Used by the Active Modules page — shorter TTL so update badges appear quickly.
pub async fn get_module_store_for_update_check(force_refresh: bool) -> ApiResult<Value> {
    get_module_store_cached_with_ttl(force_refresh, STORE_TTL_FOR_UPDATE_CHECK_MS).await
}

async fn get_module_store_cached_with_ttl(force_refresh: bool, ttl_ms: f64) -> ApiResult<Value> {
    if !force_refresh {
        if let Some(d) = read_cache::<Value>(STORE_CACHE_KEY, ttl_ms) {
            return Ok(d);
        }
    }
    let fresh = api::get_module_store().await?;
    write_cache(STORE_CACHE_KEY, &fresh, "module store");
    Ok(fresh)
}

/// Updates the cache with fresh data from the refresh endpoint.
pub fn update_module_store_cache(data: &Value) {
    write_cache(STORE_CACHE_KEY, data, "module store");
}

pub async fn get_active_modules_cached(force_refresh: bool) -> ApiResult<Value> {
    if !force_refresh {
        if let Some(d) = read_cache::<Value>(ACTIVE_CACHE_KEY, CACHE_TTL_MS) {
            return Ok(d);
        }
    }
    let fresh = api::get_active_modules().await?;
    write_cache(ACTIVE_CACHE_KEY, &fresh, "active modules");
    Ok(fresh)
}

pub fn clear_module_cache() {
    ls_remove(STORE_CACHE_KEY);
    ls_remove(ACTIVE_CACHE_KEY);
    ls_remove(LATEST_RELEASE_CACHE_KEY);
}

/// Cached version of `api::get_latest_release()`.
pub async fn get_latest_release_cached() -> ApiResult<Value> {
    if let Some(d) = read_cache::<Value>(LATEST_RELEASE_CACHE_KEY, LATEST_RELEASE_TTL_MS) {
        return Ok(d);
    }
    let fresh = api::get_latest_release().await?;
    if let Ok(s) = serde_json::to_string(&json!({"timestamp": now_ms(), "data": fresh})) {
        ls_set(LATEST_RELEASE_CACHE_KEY, &s);
    }
    Ok(fresh)
}
