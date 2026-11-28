//! Pure helpers of the Settings page (no browser calls, unit-tested natively).

use crate::nav_storage::NavCategory;

/// Settings tabs (`type Tab` of the old page).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Security,
    Modules,
    CustomTabs,
    Api,
    Appearance,
    General,
}

pub struct TabDef {
    pub id: Tab,
    pub label: &'static str,
    pub icon: &'static str,
    pub desc: &'static str,
}

/// `TABS` in display order.
pub const TABS: [TabDef; 6] = [
    TabDef {
        id: Tab::Security,
        label: "Security",
        icon: "Lock",
        desc: "Password & authentication",
    },
    TabDef {
        id: Tab::Modules,
        label: "Modules",
        icon: "Package",
        desc: "Module updates & GitHub token",
    },
    TabDef {
        id: Tab::CustomTabs,
        label: "Tabs",
        icon: "Zap",
        desc: "Modular dashboard tabs & navigation",
    },
    TabDef {
        id: Tab::Api,
        label: "API Keys",
        icon: "Key",
        desc: "Programmatic access tokens",
    },
    TabDef {
        id: Tab::Appearance,
        label: "Appearance",
        icon: "Monitor",
        desc: "Interface preferences & theme color",
    },
    TabDef {
        id: Tab::General,
        label: "General",
        icon: "Database",
        desc: "Application defaults",
    },
];

pub fn tab_def(id: Tab) -> &'static TabDef {
    TABS.iter().find(|t| t.id == id).unwrap_or(&TABS[0])
}

/// `TABS.filter(t => t.id !== 'general' || pools.length > 1)`
pub fn visible_tabs(pool_count: usize) -> Vec<&'static TabDef> {
    TABS.iter()
        .filter(|t| t.id != Tab::General || pool_count > 1)
        .collect()
}

/// Password strength meter: (label, color, percent). `None` for empty input.
pub fn password_strength(pw: &str) -> Option<(&'static str, &'static str, u32)> {
    // JS `length` counts UTF-16 code units.
    let len = pw.encode_utf16().count();
    if len == 0 {
        return None;
    }
    if len < 12 {
        return Some(("Too short", "var(--danger)", 20));
    }
    let mut score = 0;
    if pw.chars().any(|c| c.is_ascii_lowercase()) {
        score += 1;
    }
    if pw.chars().any(|c| c.is_ascii_uppercase()) {
        score += 1;
    }
    if pw.chars().any(|c| c.is_ascii_digit()) {
        score += 1;
    }
    if pw.chars().any(|c| !c.is_ascii_alphanumeric()) {
        score += 1;
    }
    if len >= 16 {
        score += 1;
    }
    Some(match score {
        0..=2 => ("Weak", "var(--warning)", 40),
        3 => ("Fair", "#f59e0b", 65),
        4 => ("Strong", "var(--success)", 85),
        _ => ("Very strong", "var(--success)", 100),
    })
}

/// Client-side validation before `changePassword`.
pub fn password_change_error(next: &str, confirm: &str) -> Option<&'static str> {
    if next != confirm {
        return Some("New passwords do not match");
    }
    if next.encode_utf16().count() < 12 {
        return Some("Password must be at least 12 characters");
    }
    None
}

/// `Math.max(1, Math.min(168, parseInt(v, 10) || 6))`
pub fn clamp_github_hours(input: &str) -> f64 {
    let n = crate::js::js_parse_int(&serde_json::Value::String(input.to_string()));
    let n = if n.is_nan() || n == 0.0 { 6.0 } else { n };
    n.clamp(1.0, 168.0)
}

/// `/^#[0-9a-fA-F]{0,6}$/`
pub fn is_partial_hex(v: &str) -> bool {
    match v.strip_prefix('#') {
        Some(rest) => rest.len() <= 6 && rest.chars().all(|c| c.is_ascii_hexdigit()),
        None => false,
    }
}

/// `"(N Tab)"` / `"(N Tabs)"`
pub fn tab_count_label(n: usize) -> String {
    format!("({} {})", n, if n == 1 { "Tab" } else { "Tabs" })
}

/// Category drag & drop: move category `src` to index `target`.
pub fn move_category(
    layout: &[NavCategory],
    src: usize,
    target: usize,
) -> Option<Vec<NavCategory>> {
    if src == target || src >= layout.len() {
        return None;
    }
    let mut next = layout.to_vec();
    let moved = next.remove(src);
    let at = target.min(next.len());
    next.insert(at, moved);
    Some(next)
}

/// Item drag & drop (port of `handleItemDrop`). `target_item = None` appends
/// to the target category. Returns `None` when nothing changes.
pub fn move_item(
    layout: &[NavCategory],
    src_cat: usize,
    src_item: usize,
    target_cat: usize,
    target_item: Option<usize>,
) -> Option<Vec<NavCategory>> {
    if src_cat == target_cat && Some(src_item) == target_item {
        return None;
    }
    let mut next = layout.to_vec();
    if src_cat >= next.len() || target_cat >= next.len() || src_item >= next[src_cat].items.len() {
        return None;
    }
    let item = next[src_cat].items.remove(src_item);
    let items = &mut next[target_cat].items;
    match target_item {
        // Array.prototype.splice clamps the index to the length.
        Some(i) => items.insert(i.min(items.len()), item),
        None => items.push(item),
    }
    Some(next)
}

/// Delete a category; its items move to the first remaining category.
pub fn delete_category(layout: &[NavCategory], cat_id: &str) -> Option<Vec<NavCategory>> {
    let target_id = layout.iter().find(|c| c.id != cat_id)?.id.clone();
    let orphaned = layout
        .iter()
        .find(|c| c.id == cat_id)
        .map(|c| c.items.clone())
        .unwrap_or_default();
    Some(
        layout
            .iter()
            .filter(|c| c.id != cat_id)
            .cloned()
            .map(|mut c| {
                if c.id == target_id {
                    c.items.extend(orphaned.iter().cloned());
                }
                c
            })
            .collect(),
    )
}

pub fn rename_category(layout: &[NavCategory], cat_id: &str, label: &str) -> Vec<NavCategory> {
    layout
        .iter()
        .cloned()
        .map(|mut c| {
            if c.id == cat_id {
                c.label = label.to_string();
            }
            c
        })
        .collect()
}

/// Optimistically remove a custom tab from the nav layout.
pub fn remove_custom_tab(layout: &[NavCategory], slug: &str) -> Vec<NavCategory> {
    layout
        .iter()
        .cloned()
        .map(|mut c| {
            c.items.retain(|i| i.custom_slug.as_deref() != Some(slug));
            c
        })
        .collect()
}

/// Initial value of the default-pool select.
pub fn initial_default_pool(selected: &str, stored: Option<&str>, pools: &[String]) -> String {
    if !selected.is_empty() {
        return selected.to_string();
    }
    if let Some(s) = stored.filter(|s| !s.is_empty()) {
        return s.to_string();
    }
    pools.first().cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav_storage::default_nav_groups;

    fn ids(l: &[NavCategory]) -> Vec<&str> {
        l.iter().map(|c| c.id.as_str()).collect()
    }

    #[test]
    fn strength_levels() {
        assert_eq!(password_strength(""), None);
        assert_eq!(password_strength("short").unwrap().0, "Too short");
        assert_eq!(password_strength("aaaaaaaaaaaa").unwrap().0, "Weak");
        assert_eq!(password_strength("aaaaaaaaaaA1").unwrap().0, "Fair");
        assert_eq!(password_strength("aaaaaaaaaA1!").unwrap().0, "Strong");
        assert_eq!(
            password_strength("aaaaaaaaaaaaaA1!").unwrap(),
            ("Very strong", "var(--success)", 100)
        );
        // Non-ASCII counts as a symbol, like [^a-zA-Z0-9].
        assert_eq!(password_strength("äaaaaaaaaaA1").unwrap().0, "Strong");
    }

    #[test]
    fn password_validation() {
        assert_eq!(
            password_change_error("abc", "abd"),
            Some("New passwords do not match")
        );
        assert_eq!(
            password_change_error("abc", "abc"),
            Some("Password must be at least 12 characters")
        );
        assert_eq!(password_change_error("abcdefghijkl", "abcdefghijkl"), None);
    }

    #[test]
    fn github_hours() {
        assert_eq!(clamp_github_hours("12"), 12.0);
        assert_eq!(clamp_github_hours(""), 6.0);
        assert_eq!(clamp_github_hours("0"), 6.0);
        assert_eq!(clamp_github_hours("-5"), 1.0);
        assert_eq!(clamp_github_hours("500"), 168.0);
        assert_eq!(clamp_github_hours("7.9"), 7.0);
    }

    #[test]
    fn hex_input() {
        assert!(is_partial_hex("#"));
        assert!(is_partial_hex("#6366F1"));
        assert!(!is_partial_hex("#6366f1a"));
        assert!(!is_partial_hex("6366f1"));
        assert!(!is_partial_hex("#zz"));
    }

    #[test]
    fn tabs() {
        assert_eq!(visible_tabs(1).len(), 5);
        assert_eq!(visible_tabs(2).len(), 6);
        assert_eq!(tab_def(Tab::Api).label, "API Keys");
        assert_eq!(tab_count_label(1), "(1 Tab)");
        assert_eq!(tab_count_label(0), "(0 Tabs)");
    }

    #[test]
    fn category_moves() {
        let l = default_nav_groups();
        let m = move_category(&l, 0, 2).unwrap();
        assert_eq!(
            ids(&m),
            ["cat_storage", "cat_modules", "cat_overview", "cat_system"]
        );
        let m = move_category(&l, 3, 0).unwrap();
        assert_eq!(
            ids(&m),
            ["cat_system", "cat_overview", "cat_storage", "cat_modules"]
        );
        assert!(move_category(&l, 1, 1).is_none());
    }

    #[test]
    fn item_moves_match_splice() {
        let l = default_nav_groups();
        // Same category, onto a later row (index shifts after removal like JS).
        let m = move_item(&l, 1, 0, 1, Some(2)).unwrap();
        let labels: Vec<_> = m[1].items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(labels, ["datasets", "snapshots", "pools"]);
        // Dropped on the area → append to the end.
        let m = move_item(&l, 0, 0, 1, None).unwrap();
        assert_eq!(m[0].items.len(), 1);
        assert_eq!(m[1].items.last().unwrap().id, "dashboard");
        // Dropped onto itself → no-op.
        assert!(move_item(&l, 0, 1, 0, Some(1)).is_none());
    }

    #[test]
    fn category_delete_and_rename() {
        let l = default_nav_groups();
        let d = delete_category(&l, "cat_overview").unwrap();
        assert_eq!(d.len(), 3);
        assert_eq!(d[0].id, "cat_storage");
        assert_eq!(d[0].items.len(), 5);
        let d = delete_category(&l, "cat_system").unwrap();
        assert_eq!(d[0].items.len(), 5);
        assert!(delete_category(&l[..1], "cat_overview").is_none());
        let r = rename_category(&l, "cat_storage", "Disks");
        assert_eq!(r[1].label, "Disks");
    }

    #[test]
    fn custom_tab_removal_keeps_builtin_items() {
        let mut l = default_nav_groups();
        let mut item = l[0].items[0].clone();
        item.is_custom = Some(true);
        item.custom_slug = Some("media".into());
        l[0].items.push(item);
        let r = remove_custom_tab(&l, "media");
        assert_eq!(r, default_nav_groups());
    }

    #[test]
    fn default_pool_choice() {
        let pools = vec!["tank".to_string(), "backup".to_string()];
        assert_eq!(
            initial_default_pool("backup", Some("tank"), &pools),
            "backup"
        );
        assert_eq!(initial_default_pool("", Some("backup"), &pools), "backup");
        assert_eq!(initial_default_pool("", None, &pools), "tank");
        assert_eq!(initial_default_pool("", None, &[]), "");
    }
}
