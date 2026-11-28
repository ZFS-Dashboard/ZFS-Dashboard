//! Accent color management (port of the old `utils/themeColor.ts`).

use crate::dom::{ls_get, ls_set};

const STORAGE_KEY: &str = "zfs_accent_color";
pub const DEFAULT_ACCENT: &str = "#6366f1";

/// Preset colors for the picker.
pub const ACCENT_PRESETS: [&str; 14] = [
    "#6366f1", // Indigo (default)
    "#8b5cf6", // Violet
    "#a855f7", // Purple
    "#ec4899", // Pink
    "#ef4444", // Red
    "#f97316", // Orange
    "#f59e0b", // Amber
    "#eab308", // Yellow
    "#22c55e", // Green
    "#10b981", // Emerald
    "#14b8a6", // Teal
    "#06b6d4", // Cyan
    "#3b82f6", // Blue
    "#64748b", // Slate
];

/// Convert `#rrggbb` to (r, g, b).
pub fn hex_to_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.replace('#', "");
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(&h, 16).ok()?;
    Some(((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

/// Darken a hex color by a factor (0-1, lower = darker).
pub fn darken(hex: &str, factor: f64) -> String {
    match hex_to_rgb(hex) {
        Some((r, g, b)) => {
            // JavaScript Math.round rounds .5 up.
            let f = |c: u8| (c as f64 * factor + 0.5).floor() as u32;
            format!("#{:02x}{:02x}{:02x}", f(r), f(g), f(b))
        }
        None => hex.to_string(),
    }
}

/// CSS variables derived from an accent color.
pub fn accent_variables(hex: &str) -> Option<Vec<(&'static str, String)>> {
    let (r, g, b) = hex_to_rgb(hex)?;
    Some(vec![
        ("--accent", hex.to_string()),
        ("--accent-hover", darken(hex, 0.8)),
        ("--accent-dim", format!("rgba({r},{g},{b},0.10)")),
        ("--accent-mid", format!("rgba({r},{g},{b},0.20)")),
        ("--border-focus", format!("rgba({r},{g},{b},0.5)")),
    ])
}

/// Apply the accent color to CSS variables on `:root`.
pub fn apply_accent_color(hex: &str) {
    let Some(vars) = accent_variables(hex) else {
        return;
    };
    if let Some(root) = crate::dom::document().document_element() {
        use wasm_bindgen::JsCast;
        if let Ok(el) = root.dyn_into::<web_sys::HtmlElement>() {
            let style = el.style();
            for (k, v) in vars {
                let _ = style.set_property(k, &v);
            }
        }
    }
}

pub fn get_accent_color() -> String {
    ls_get(STORAGE_KEY)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_ACCENT.to_string())
}

/// Save to localStorage, apply, and persist to the backend (best effort).
pub async fn set_accent_color(hex: &str) {
    ls_set(STORAGE_KEY, hex);
    apply_accent_color(hex);
    let _ = crate::api::set_accent_color(hex).await;
}

/// Apply the stored color on startup, then sync from the backend when idle.
pub fn init_accent_color() {
    let color = get_accent_color();
    apply_accent_color(&color);
    let sync = move || {
        leptos::task::spawn_local(async move {
            if let Ok(r) = crate::api::get_accent_color().await {
                if let Some(c) = r.get("color").and_then(|c| c.as_str()) {
                    if !c.is_empty() && c.to_lowercase() != color.to_lowercase() {
                        ls_set(STORAGE_KEY, c);
                        apply_accent_color(c);
                    }
                }
            }
        });
    };
    // requestIdleCallback is not universally available; a 0 ms timeout keeps it off the critical path.
    leptos::prelude::set_timeout(sync, std::time::Duration::from_millis(0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parsing() {
        assert_eq!(hex_to_rgb("#6366f1"), Some((0x63, 0x66, 0xf1)));
        assert_eq!(hex_to_rgb("6366F1"), Some((0x63, 0x66, 0xf1)));
        assert_eq!(hex_to_rgb("#fff"), None);
        assert_eq!(hex_to_rgb("#zzzzzz"), None);
    }

    #[test]
    fn darken_matches_js() {
        // Math.round(99*0.8)=79 (0x4f), Math.round(102*0.8)=82 (0x52), Math.round(241*0.8)=193 (0xc1)
        assert_eq!(darken("#6366f1", 0.8), "#4f52c1");
        assert_eq!(darken("bad", 0.8), "bad");
    }

    #[test]
    fn variables() {
        let v = accent_variables("#22c55e").unwrap();
        assert_eq!(v[2], ("--accent-dim", "rgba(34,197,94,0.10)".to_string()));
        assert!(accent_variables("nope").is_none());
    }
}
