//! `<Icon>` component rendering Lucide icons as inline SVG
//! (drop-in replacement for the `lucide-react` components).

use crate::icons_data::icon_data;
use leptos::prelude::*;

/// Build the inner SVG markup (paths, circles, …) for an icon name.
pub fn icon_inner_html(name: &str) -> String {
    let Some(nodes) = icon_data(name).or_else(|| icon_data("Blocks")) else {
        return String::new();
    };
    let mut out = String::new();
    for (tag, attrs) in nodes.iter() {
        out.push('<');
        out.push_str(tag);
        for (k, v) in attrs.iter() {
            out.push_str(&format!(" {k}=\"{v}\""));
        }
        out.push_str("></");
        out.push_str(tag);
        out.push('>');
    }
    out
}

/// Lucide icon. `name` accepts the lucide-react component name ("HardDrive")
/// or its kebab-case form ("hard-drive"). Unknown names fall back to "Blocks".
///
/// Mirrors lucide-react's props: `size` (default 24), `color` (default
/// `currentColor`), `stroke_width` (default 2), plus `style` and `class`.
#[component]
pub fn Icon(
    #[prop(into)] name: Signal<String>,
    #[prop(into, optional)] size: MaybeProp<f64>,
    #[prop(into, optional)] color: MaybeProp<String>,
    #[prop(into, optional)] stroke_width: MaybeProp<f64>,
    #[prop(into, optional)] style: MaybeProp<String>,
    #[prop(into, optional)] class: MaybeProp<String>,
) -> impl IntoView {
    let size_s = move || crate::format::fmt_num(size.get().unwrap_or(24.0));
    view! {
        <svg
            xmlns="http://www.w3.org/2000/svg"
            width=size_s
            height=size_s
            viewBox="0 0 24 24"
            fill="none"
            stroke=move || color.get().unwrap_or_else(|| "currentColor".into())
            stroke-width=move || crate::format::fmt_num(stroke_width.get().unwrap_or(2.0))
            stroke-linecap="round"
            stroke-linejoin="round"
            class=move || {
                let kebab = to_kebab(&name.get());
                match class.get() {
                    Some(c) if !c.is_empty() => format!("lucide lucide-{kebab} {c}"),
                    _ => format!("lucide lucide-{kebab}"),
                }
            }
            style=move || style.get().unwrap_or_default()
            inner_html=move || icon_inner_html(&name.get())
        ></svg>
    }
}

/// "HardDrive" → "hard-drive"
pub fn to_kebab(name: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = name.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if c.is_ascii_uppercase() {
            let prev_lower =
                i > 0 && (chars[i - 1].is_ascii_lowercase() || chars[i - 1].is_ascii_digit());
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_ascii_lowercase());
            let prev_upper = i > 0 && chars[i - 1].is_ascii_uppercase();
            if i > 0 && (prev_lower || (prev_upper && next_lower)) {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(*c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_icons_render_markup() {
        let html = icon_inner_html("HardDrive");
        assert!(html.starts_with('<'));
        assert!(html.contains("d=\""));
        assert_eq!(icon_inner_html("hard-drive"), html);
    }

    #[test]
    fn unknown_icon_falls_back_to_blocks() {
        assert_eq!(icon_inner_html("DoesNotExist"), icon_inner_html("Blocks"));
    }

    #[test]
    fn kebab_case() {
        assert_eq!(to_kebab("HardDrive"), "hard-drive");
        assert_eq!(to_kebab("LayoutDashboard"), "layout-dashboard");
        assert_eq!(to_kebab("Loader2"), "loader2");
        assert_eq!(to_kebab("x"), "x");
    }
}
