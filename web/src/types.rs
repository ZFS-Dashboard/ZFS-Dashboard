//! Data models shared by the frontend (port of the old `types.ts`).
//!
//! All structs deserialize leniently (`#[serde(default)]`) because the old
//! TypeScript code never validated responses either.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A pool as displayed in the UI (mapped from `/api/v1/pools`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ZfsPool {
    pub name: String,
    pub size: String,
    pub alloc: String,
    pub free: String,
    pub cap: f64,
    pub frag: f64,
    pub dedup: String,
    pub health: String,
    pub raid_type: String,
    pub available_bytes: f64,
    pub used_bytes: f64,
    /// The untouched backend object (`_raw` in the old code).
    pub raw: Value,
}

impl ZfsPool {
    /// Factor from the ZFS size values to the corrected ones, for sizes the
    /// backend stores in ZFS terms such as growth rates. 1 when not corrected.
    pub fn capacity_factor(&self) -> f64 {
        use crate::js::Jv;
        let zfs = self.raw.n("available_bytes");
        if zfs > 0.0 && self.raw.t("usable_available_bytes") {
            self.available_bytes / zfs
        } else {
            1.0
        }
    }
}

/// A dataset as displayed in the UI (mapped from `/api/v1/datasets`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ZfsDataset {
    pub id: String,
    pub name: String,
    pub used: String,
    pub avail: String,
    pub refer: String,
    pub mountpoint: String,
    pub compression: String,
    pub dedup: String,
    pub readonly: bool,
    pub used_bytes: f64,
    pub avail_bytes: f64,
}

/// An entry of the activity log built from `zpool history`.
#[derive(Clone, Debug, PartialEq)]
pub struct ZfsLog {
    pub id: String,
    pub timestamp: String,
    /// "info" | "warning" | "error"
    pub level: String,
    pub message: String,
    pub pool: Option<String>,
}

/// One sample of the 1-second live metrics loop (session history).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct StatPoint {
    pub name: String,
    pub timestamp: String,
    pub read: f64,
    pub write: f64,
    pub iops: f64,
    pub read_iops: f64,
    pub write_iops: f64,
    pub cpu: f64,
    pub arc_hit: f64,
    pub alloc: f64,
    pub free: f64,
}

/// Current live values (`currentStats` in the old App).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct CurrentStats {
    pub read: f64,
    pub write: f64,
    pub iops: f64,
    pub read_iops: f64,
    pub write_iops: f64,
    pub cpu: f64,
    pub arc_hit: f64,
}

// ── Module system ────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StoreModule {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub icon: String,
    pub repository_url: String,
    pub registry_url: String,
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed_version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RegistryError {
    pub registry_url: String,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModuleStoreResponse {
    pub modules: Vec<StoreModule>,
    pub errors: Vec<RegistryError>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModuleConfigField {
    pub key: String,
    pub label: String,
    /// 'text' | 'textarea' | 'url' | 'secret' | 'number' | 'select' | 'multiselect' | 'schedule'
    #[serde(rename = "type")]
    pub field_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModuleLastRun {
    pub started_at: String,
    pub finished_at: Option<String>,
    pub success: Option<bool>,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WidgetDefinition {
    pub key: String,
    pub label: String,
    /// 'stat' | 'line' | 'bar' | 'gauge' | 'table'
    #[serde(rename = "type")]
    pub widget_type: String,
    pub metrics: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatusField {
    pub key: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metric: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModuleAction {
    pub key: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CustomTabWidgetPlacement {
    pub id: String,
    pub module_id: String,
    pub widget_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<f64>,
    /// 'full' | 'half' | 'third'
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CustomTab {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub icon: String,
    pub sort_order: i64,
    pub layout: Vec<CustomTabWidgetPlacement>,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModuleMetricPoint {
    pub metric_name: String,
    pub value: f64,
    pub collected_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ActiveModule {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub icon: String,
    pub repository_url: String,
    /// 'registry' | 'sideload'
    pub source: String,
    pub registry_url: Option<String>,
    pub enabled: bool,
    pub installed_at: String,
    pub config_schema: Vec<ModuleConfigField>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub widget_schema: Option<Vec<WidgetDefinition>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_fields: Option<Vec<StatusField>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<ModuleAction>>,
    pub config: serde_json::Map<String, Value>,
    pub secret_keys_set: Vec<String>,
    pub last_run: Option<ModuleLastRun>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ActiveModulesResponse {
    pub modules: Vec<ActiveModule>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModuleRun {
    pub id: i64,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub success: Option<bool>,
    pub message: String,
    pub metrics_written: i64,
    /// 'schedule' | 'manual'
    pub trigger: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_module_deserializes_leniently() {
        let m: ActiveModule = serde_json::from_str(
            r#"{"id":"immich","name":"Immich","enabled":true,"config_schema":[{"key":"url","label":"URL","type":"url","required":true}],"config":{"url":"http://x"},"last_run":null}"#,
        )
        .unwrap();
        assert_eq!(m.id, "immich");
        assert!(m.enabled);
        assert_eq!(m.config_schema[0].field_type, "url");
        assert!(m.widget_schema.is_none());
        assert_eq!(m.config["url"], "http://x");
    }

    #[test]
    fn custom_tab_round_trips() {
        let t: CustomTab = serde_json::from_str(
            r#"{"id":1,"name":"Media","slug":"media","icon":"layout","sort_order":0,"layout":[{"id":"w1","module_id":"immich","widget_key":"photos","width":"half"}],"created_at":"2024"}"#,
        )
        .unwrap();
        assert_eq!(t.layout[0].width.as_deref(), Some("half"));
        let back = serde_json::to_value(&t.layout[0]).unwrap();
        assert!(back.get("title").is_none(), "undefined fields stay omitted");
    }
}
