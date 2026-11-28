//! Sidebar navigation layout persisted in localStorage (`zfs_nav_layout`).
//! Port of the old `utils/navStorage.ts` with identical JSON shape.

use crate::types::CustomTab;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashSet;

pub const NAV_STORAGE_KEY: &str = "zfs_nav_layout";
pub const NAV_UPDATED_EVENT: &str = "zfs_nav_updated";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NavItem {
    pub id: String,
    pub label: String,
    pub path: String,
    pub icon_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_custom: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_slug: Option<String>,
}

impl NavItem {
    fn new(id: &str, label: &str, icon: &str, path: &str) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            path: path.into(),
            icon_name: icon.into(),
            is_custom: None,
            custom_slug: None,
        }
    }
    pub fn custom(&self) -> bool {
        self.is_custom.unwrap_or(false)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NavCategory {
    pub id: String,
    pub label: String,
    pub items: Vec<NavItem>,
}

pub fn default_nav_groups() -> Vec<NavCategory> {
    let cat = |id: &str, label: &str, items: Vec<NavItem>| NavCategory {
        id: id.into(),
        label: label.into(),
        items,
    };
    vec![
        cat(
            "cat_overview",
            "Overview",
            vec![
                NavItem::new("dashboard", "Dashboard", "LayoutDashboard", "/dashboard"),
                NavItem::new("stats", "Performance", "Activity", "/stats"),
            ],
        ),
        cat(
            "cat_storage",
            "Storage",
            vec![
                NavItem::new("pools", "Storage Pools", "Database", "/pools"),
                NavItem::new("datasets", "Datasets", "Layers", "/datasets"),
                NavItem::new("snapshots", "Snapshots", "Camera", "/snapshots"),
            ],
        ),
        cat(
            "cat_modules",
            "Modules",
            vec![
                NavItem::new("store", "Store", "Store", "/store"),
                NavItem::new("modules", "Active Modules", "Blocks", "/modules"),
            ],
        ),
        cat(
            "cat_system",
            "System",
            vec![
                NavItem::new("logs", "System Logs", "FileText", "/logs"),
                NavItem::new("notifications", "Notifications", "Bell", "/notifications"),
                NavItem::new("settings", "Settings", "Settings", "/settings"),
            ],
        ),
    ]
}

/// Parse a stored layout; falls back to the defaults like the old code did.
pub fn parse_nav_layout(raw: Option<&str>) -> Vec<NavCategory> {
    if let Some(raw) = raw {
        match serde_json::from_str::<Vec<NavCategory>>(raw) {
            Ok(v) if !v.is_empty() => return v,
            Ok(_) => {}
            Err(e) => {
                #[cfg(target_arch = "wasm32")]
                crate::dom::console_warn(&format!(
                    "Failed to parse nav layout from localStorage: {e}"
                ));
                #[cfg(not(target_arch = "wasm32"))]
                let _ = e;
            }
        }
    }
    default_nav_groups()
}

pub fn get_nav_layout() -> Vec<NavCategory> {
    parse_nav_layout(crate::dom::ls_get(NAV_STORAGE_KEY).as_deref())
}

pub fn save_nav_layout(layout: &[NavCategory]) {
    if let Ok(s) = serde_json::to_string(layout) {
        crate::dom::ls_set(NAV_STORAGE_KEY, &s);
    }
    crate::dom::dispatch_window_event(NAV_UPDATED_EVENT);
}

pub fn reset_nav_layout() {
    crate::dom::ls_remove(NAV_STORAGE_KEY);
    crate::dom::dispatch_window_event(NAV_UPDATED_EVENT);
}

thread_local! {
    /// Slugs of custom tabs whose deletion is in flight (flicker fix).
    static PENDING_DELETIONS: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

pub fn mark_custom_tab_deleting(slug: &str) {
    PENDING_DELETIONS.with(|p| p.borrow_mut().insert(slug.to_string()));
}

pub fn unmark_custom_tab_deleting(slug: &str) {
    PENDING_DELETIONS.with(|p| p.borrow_mut().remove(slug));
}

/// Pure part of `syncCustomTabsToLayout`: returns the new layout and whether
/// it was modified.
pub fn merge_custom_tabs(
    current: Vec<NavCategory>,
    all_tabs: &[CustomTab],
    pending: &HashSet<String>,
) -> (Vec<NavCategory>, bool) {
    let custom_tabs: Vec<&CustomTab> = all_tabs
        .iter()
        .filter(|t| !pending.contains(&t.slug))
        .collect();
    let valid: HashSet<&str> = custom_tabs.iter().map(|t| t.slug.as_str()).collect();
    let mut modified = false;

    // 1. Remove deleted custom tabs from the layout
    let mut cleaned: Vec<NavCategory> = current
        .into_iter()
        .map(|mut cat| {
            cat.items.retain(|item| {
                if item.custom() {
                    let keep = item
                        .custom_slug
                        .as_deref()
                        .is_some_and(|s| !s.is_empty() && valid.contains(s));
                    if !keep {
                        modified = true;
                    }
                    keep
                } else {
                    true
                }
            });
            cat
        })
        .collect();

    let present: HashSet<String> = cleaned
        .iter()
        .flat_map(|c| c.items.iter())
        .filter(|i| i.custom())
        .filter_map(|i| i.custom_slug.clone())
        .collect();

    // 2. Add missing custom tabs
    let missing: Vec<&&CustomTab> = custom_tabs
        .iter()
        .filter(|t| !present.contains(&t.slug))
        .collect();
    if !missing.is_empty() {
        modified = true;
        let idx = cleaned
            .iter()
            .position(|c| c.label.to_lowercase().contains("custom"))
            .or(if cleaned.is_empty() { None } else { Some(0) });
        let idx = match idx {
            Some(i) => i,
            None => {
                cleaned.push(NavCategory {
                    id: "cat_custom".into(),
                    label: "Tabs".into(),
                    items: vec![],
                });
                cleaned.len() - 1
            }
        };
        for t in missing {
            cleaned[idx].items.push(NavItem {
                id: format!("custom_{}", t.slug),
                label: t.name.clone(),
                path: format!("/custom/{}", t.slug),
                icon_name: "Blocks".into(),
                is_custom: Some(true),
                custom_slug: Some(t.slug.clone()),
            });
        }
    }
    (cleaned, modified)
}

/// Port of `syncCustomTabsToLayout`.
pub fn sync_custom_tabs_to_layout(all_tabs: &[CustomTab]) -> Vec<NavCategory> {
    let pending = PENDING_DELETIONS.with(|p| p.borrow().clone());
    let (layout, modified) = merge_custom_tabs(get_nav_layout(), all_tabs, &pending);
    if modified {
        save_nav_layout(&layout);
    }
    layout
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(slug: &str, name: &str) -> CustomTab {
        CustomTab {
            slug: slug.into(),
            name: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn stored_layout_json_is_compatible() {
        let json = r#"[{"id":"c","label":"Overview","items":[{"id":"x","label":"X","path":"/x","iconName":"Activity","isCustom":true,"customSlug":"x"}]}]"#;
        let l = parse_nav_layout(Some(json));
        assert_eq!(l[0].items[0].icon_name, "Activity");
        assert_eq!(l[0].items[0].custom_slug.as_deref(), Some("x"));
        assert_eq!(serde_json::to_string(&l).unwrap(), json);
    }

    #[test]
    fn invalid_or_empty_layout_falls_back_to_defaults() {
        assert_eq!(parse_nav_layout(None), default_nav_groups());
        assert_eq!(parse_nav_layout(Some("[]")), default_nav_groups());
        assert_eq!(parse_nav_layout(Some("{bad")), default_nav_groups());
        assert_eq!(default_nav_groups().len(), 4);
    }

    #[test]
    fn custom_tabs_are_added_and_removed() {
        let (l, m) = merge_custom_tabs(
            default_nav_groups(),
            &[tab("media", "Media")],
            &HashSet::new(),
        );
        assert!(m);
        let item = l[0].items.last().unwrap();
        assert_eq!(item.path, "/custom/media");
        assert_eq!(item.id, "custom_media");

        // Already present → unchanged
        let (l2, m2) = merge_custom_tabs(l.clone(), &[tab("media", "Media")], &HashSet::new());
        assert!(!m2);
        assert_eq!(l2, l);

        // Deleted on backend → removed
        let (l3, m3) = merge_custom_tabs(l, &[], &HashSet::new());
        assert!(m3);
        assert_eq!(l3, default_nav_groups());
    }

    #[test]
    fn pending_deletions_are_not_resurrected_and_custom_category_preferred() {
        let mut layout = default_nav_groups();
        layout.push(NavCategory {
            id: "c".into(),
            label: "My Custom Tabs".into(),
            items: vec![],
        });
        let pending: HashSet<String> = ["gone".to_string()].into();
        let (l, _) = merge_custom_tabs(layout, &[tab("gone", "Gone"), tab("new", "New")], &pending);
        assert_eq!(l[4].items.len(), 1);
        assert_eq!(l[4].items[0].custom_slug.as_deref(), Some("new"));
    }

    #[test]
    fn empty_layout_gets_tabs_category() {
        let (l, m) = merge_custom_tabs(vec![], &[tab("a", "A")], &HashSet::new());
        assert!(m);
        assert_eq!(l[0].id, "cat_custom");
        assert_eq!(l[0].label, "Tabs");
    }
}
