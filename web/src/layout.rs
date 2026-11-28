//! Per-page widget layout (port of the old `hooks/useLayout.ts`).
//!
//! The layout is cached in localStorage (`layout:<page>`) and synced with
//! `GET/POST /api/v1/layout/<page>` (debounced by 400 ms).

use leptos::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WidgetConfig {
    pub id: String,
    pub visible: bool,
    /// Serialized like a JavaScript number (`0`, not `0.0`).
    #[serde(serialize_with = "serialize_js_number")]
    pub order: f64,
}

fn serialize_js_number<S: serde::Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    if v.fract() == 0.0 && v.abs() < 9e15 {
        s.serialize_i64(*v as i64)
    } else {
        s.serialize_f64(*v)
    }
}

fn w(id: &str, order: f64) -> WidgetConfig {
    WidgetConfig {
        id: id.into(),
        visible: true,
        order,
    }
}

pub fn defaults(page: &str) -> Vec<WidgetConfig> {
    match page {
        "dashboard" => vec![
            w("stats-row", 0.0),
            w("io-activity", 1.0),
            w("disk-io", 2.0),
            w("pool-cards", 3.0),
            w("system-resources", 4.0),
            w("activity-log", 5.0),
        ],
        "performance" => vec![
            w("live-read-speed", 0.0),
            w("live-write-speed", 1.0),
            w("live-read-iops", 2.0),
            w("live-write-iops", 3.0),
            w("live-total-read", 4.0),
            w("live-total-write", 5.0),
            w("disk-io", 6.0),
            w("io-chart", 7.0),
            w("storage-history", 8.0),
            w("smart-health", 9.0),
        ],
        _ => vec![],
    }
}

/// Expand the legacy `live-gauges` widget of the performance page.
pub fn normalize_widgets(page: &str, list: Vec<WidgetConfig>) -> Vec<WidgetConfig> {
    if page != "performance" || !list.iter().any(|w| w.id == "live-gauges") {
        return list;
    }
    let legacy_visible = list
        .iter()
        .find(|w| w.id == "live-gauges")
        .map(|w| w.visible)
        .unwrap_or(true);
    let ids = [
        "live-read-speed",
        "live-write-speed",
        "live-read-iops",
        "live-write-iops",
        "live-total-read",
        "live-total-write",
    ];
    let mut out: Vec<WidgetConfig> = Vec::new();
    for item in list {
        if item.id == "live-gauges" {
            for id in ids {
                let order = out.len() as f64;
                out.push(WidgetConfig {
                    id: id.into(),
                    visible: legacy_visible,
                    order,
                });
            }
        } else {
            let order = out.len() as f64;
            out.push(WidgetConfig { order, ..item });
        }
    }
    out
}

/// Merge server widgets with defaults (new widgets are appended).
pub fn merge_with_defaults(page: &str, server: Vec<WidgetConfig>) -> Vec<WidgetConfig> {
    let norm = normalize_widgets(page, server);
    let ids: std::collections::HashSet<String> = norm.iter().map(|w| w.id.clone()).collect();
    let n = norm.len();
    let mut merged = norm;
    for (i, d) in defaults(page)
        .into_iter()
        .filter(|d| !ids.contains(&d.id))
        .enumerate()
    {
        merged.push(WidgetConfig {
            order: (n + i) as f64,
            ..d
        });
    }
    merged
}

/// Move `from_id` to the position of `to_id`; `None` when nothing changes.
pub fn reorder_widgets(
    list: &[WidgetConfig],
    from_id: &str,
    to_id: &str,
) -> Option<Vec<WidgetConfig>> {
    let mut arr = list.to_vec();
    arr.sort_by(|a, b| {
        a.order
            .partial_cmp(&b.order)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let from = arr.iter().position(|w| w.id == from_id)?;
    let to = arr.iter().position(|w| w.id == to_id)?;
    if from == to {
        return None;
    }
    let item = arr.remove(from);
    arr.insert(to, item);
    Some(
        arr.into_iter()
            .enumerate()
            .map(|(i, w)| WidgetConfig {
                order: i as f64,
                ..w
            })
            .collect(),
    )
}

fn local_layout(page: &str) -> Vec<WidgetConfig> {
    if let Some(raw) = crate::dom::ls_get(&format!("layout:{page}")) {
        if let Ok(v) = serde_json::from_str::<Vec<WidgetConfig>>(&raw) {
            return normalize_widgets(page, v);
        }
    }
    defaults(page)
}

fn store_local(page: &str, widgets: &[WidgetConfig]) {
    if let Ok(s) = serde_json::to_string(widgets) {
        crate::dom::ls_set(&format!("layout:{page}"), &s);
    }
}

/// Handle returned by [`use_layout`].
#[derive(Clone, Copy)]
pub struct Layout {
    pub widgets: RwSignal<Vec<WidgetConfig>>,
    pub loaded: RwSignal<bool>,
    pub toast: RwSignal<Option<String>>,
    page: StoredValue<String>,
    save_gen: RwSignal<u64>,
}

impl Layout {
    fn show_toast(&self, msg: &str) {
        self.toast.set(Some(msg.to_string()));
        let t = self.toast;
        set_timeout(move || t.set(None), Duration::from_millis(3000));
    }

    /// Persist a new widget list (localStorage now, backend after 400 ms).
    pub fn save(&self, new_widgets: Vec<WidgetConfig>) {
        let page = self.page.get_value();
        self.widgets.set(new_widgets.clone());
        store_local(&page, &new_widgets);
        // Debounce: only the latest scheduled save is sent.
        self.save_gen.update(|g| *g += 1);
        let gen = self.save_gen.get_untracked();
        let me = *self;
        set_timeout(
            move || {
                if me.save_gen.get_untracked() != gen {
                    return;
                }
                leptos::task::spawn_local(async move {
                    let key = crate::dom::ls_get(crate::api::TOKEN_KEY).unwrap_or_default();
                    let body = json!({"page": page, "widgets": new_widgets}).to_string();
                    let r = crate::api::fetch_raw(
                        &format!("/api/v1/layout/{page}"),
                        "POST",
                        &[
                            ("Content-Type", "application/json".into()),
                            ("X-API-Key", key),
                        ],
                        Some(body),
                    )
                    .await;
                    if r.is_err() {
                        me.show_toast("Layout could not be saved");
                    }
                });
            },
            Duration::from_millis(400),
        );
    }

    pub fn set_visible(&self, id: &str, visible: bool) {
        let next: Vec<WidgetConfig> = self
            .widgets
            .get_untracked()
            .into_iter()
            .map(|w| {
                if w.id == id {
                    WidgetConfig { visible, ..w }
                } else {
                    w
                }
            })
            .collect();
        self.save(next);
    }

    pub fn reorder(&self, from_id: &str, to_id: &str) {
        if let Some(next) = reorder_widgets(&self.widgets.get_untracked(), from_id, to_id) {
            self.save(next);
        }
    }
}

/// `useLayout(page)`
pub fn use_layout(page: &str) -> Layout {
    let layout = Layout {
        widgets: RwSignal::new(local_layout(page)),
        loaded: RwSignal::new(true),
        toast: RwSignal::new(None),
        page: StoredValue::new(page.to_string()),
        save_gen: RwSignal::new(0),
    };
    let page = page.to_string();
    leptos::task::spawn_local(async move {
        let key = crate::dom::ls_get(crate::api::TOKEN_KEY).unwrap_or_default();
        let res = crate::api::fetch_raw(
            &format!("/api/v1/layout/{page}"),
            "GET",
            &[("X-API-Key", key)],
            None,
        )
        .await;
        let data = match res {
            Ok(r) if r.ok() => crate::api::response_text(&r)
                .await
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()),
            _ => None,
        };
        match data {
            Some(d) => {
                if let Some(list) = d
                    .get("widgets")
                    .and_then(|w| serde_json::from_value::<Vec<WidgetConfig>>(w.clone()).ok())
                {
                    if !list.is_empty() {
                        let merged = merge_with_defaults(&page, list);
                        store_local(&page, &merged);
                        layout.widgets.set(merged);
                    }
                }
            }
            None => layout.show_toast("Could not load saved layout"),
        }
        layout.loaded.set(true);
    });
    layout
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_gauges_are_expanded() {
        let list = vec![
            WidgetConfig {
                id: "live-gauges".into(),
                visible: false,
                order: 0.0,
            },
            WidgetConfig {
                id: "io-chart".into(),
                visible: true,
                order: 1.0,
            },
        ];
        let n = normalize_widgets("performance", list.clone());
        assert_eq!(n.len(), 7);
        assert!(n[..6].iter().all(|w| !w.visible));
        assert_eq!(n[6].id, "io-chart");
        assert_eq!(n[6].order, 6.0);
        assert_eq!(normalize_widgets("dashboard", list.clone()), list);
    }

    #[test]
    fn merge_appends_new_defaults() {
        let server = vec![WidgetConfig {
            id: "pool-cards".into(),
            visible: false,
            order: 0.0,
        }];
        let m = merge_with_defaults("dashboard", server);
        assert_eq!(m.len(), 6);
        assert_eq!(m[0].id, "pool-cards");
        assert!(!m[0].visible);
        assert_eq!(m[1].id, "stats-row");
        assert_eq!(m[1].order, 1.0);
    }

    #[test]
    fn reorder_moves_and_renumbers() {
        let d = defaults("dashboard");
        let r = reorder_widgets(&d, "activity-log", "stats-row").unwrap();
        assert_eq!(r[0].id, "activity-log");
        assert_eq!(r[1].id, "stats-row");
        assert!(r.iter().enumerate().all(|(i, w)| w.order == i as f64));
        assert!(reorder_widgets(&d, "x", "stats-row").is_none());
        assert!(reorder_widgets(&d, "stats-row", "stats-row").is_none());
    }

    #[test]
    fn widget_json_compatible() {
        let s = r#"[{"id":"a","visible":true,"order":0}]"#;
        let v: Vec<WidgetConfig> = serde_json::from_str(s).unwrap();
        assert_eq!(serde_json::to_string(&v).unwrap(), s);
    }
}
