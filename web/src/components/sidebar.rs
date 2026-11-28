//! Navigation sidebar (port of the old `components/Sidebar.tsx`).

use crate::dom::set_target_styles;
use crate::icons::Icon;
use crate::js::Jv;
use crate::nav_storage::{
    get_nav_layout, sync_custom_tabs_to_layout, NavCategory, NavItem, NAV_UPDATED_EVENT,
};
use crate::state::{use_app, Breakpoint};
use crate::types::CustomTab;
use leptos::prelude::*;
use leptos_router::hooks::use_location;

/// Icons available for nav items (unknown names fall back to `Blocks`).
const ICON_NAMES: [&str; 12] = [
    "LayoutDashboard",
    "Activity",
    "Database",
    "Layers",
    "Camera",
    "Store",
    "Blocks",
    "FileText",
    "Bell",
    "Settings",
    "FolderTree",
    "Terminal",
];

fn nav_icon(name: &str) -> String {
    if ICON_NAMES.contains(&name) {
        name.to_string()
    } else {
        "Blocks".into()
    }
}

#[component]
pub fn Sidebar(
    #[prop(into)] mobile_open: Signal<bool>,
    #[prop(into)] on_close: Callback<()>,
    #[prop(into)] collapsed: Signal<bool>,
    #[prop(into)] on_toggle_collapse: Callback<()>,
    #[prop(into)] breakpoint: Signal<Breakpoint>,
) -> impl IntoView {
    let app = use_app();
    let location = use_location();
    let hover_expanded = RwSignal::new(false);
    let github_version = RwSignal::new(None::<String>);
    let nav_layout = RwSignal::new(Vec::<NavCategory>::new());
    let advanced_mode = RwSignal::new(false);

    let load_nav = move || {
        // Render the cached layout instantly, then sync with the backend.
        nav_layout.set(get_nav_layout());
        leptos::task::spawn_local(async move {
            if let Ok(res) = crate::api::get_custom_tabs().await {
                let tabs: Vec<CustomTab> =
                    serde_json::from_value(res.g("tabs").clone()).unwrap_or_default();
                nav_layout.set(sync_custom_tabs_to_layout(&tabs));
            }
            if let Ok(adv) = crate::api::get_advanced_mode().await {
                advanced_mode.set(adv.t("enabled"));
            }
        });
    };

    leptos::task::spawn_local(async move {
        if let Ok(d) = crate::module_cache::get_latest_release_cached().await {
            if let Some(t) = d.os("tag_name") {
                github_version.set(Some(t));
            }
        }
    });
    load_nav();
    let handle = window_event_listener_untyped(NAV_UPDATED_EVENT, move |_| load_nav());
    on_cleanup(move || handle.remove());

    let is_mobile = move || breakpoint.get() == Breakpoint::Mobile;
    let is_tablet = move || breakpoint.get() == Breakpoint::Tablet;
    let is_collapsed = Memo::new(move |_| {
        if is_mobile() {
            false
        } else if is_tablet() {
            collapsed.get() && !hover_expanded.get()
        } else {
            collapsed.get()
        }
    });

    let health_version = move || app.health_data.get().and_then(|h| h.os("version"));
    let update_available = move || {
        crate::format::is_dashboard_update_available(
            github_version.get().as_deref(),
            health_version().as_deref(),
        )
    };

    let handle_logout = move |_| {
        crate::dom::ls_remove(crate::api::TOKEN_KEY);
        crate::dom::hard_navigate("/login");
    };
    let handle_nav_click = move || {
        if is_mobile() {
            on_close.run(());
        }
        if is_tablet() {
            hover_expanded.set(false);
        }
    };

    let aside_style = move || {
        let width = if is_collapsed.get() { 56 } else { 220 };
        if is_mobile() {
            let open = mobile_open.get();
            format!(
                "position: fixed; left: 0px; top: 0px; bottom: 0px; z-index: 100; width: 220px; transform: translateX({}px); transition: transform 0.25s ease; background: var(--bg-sidebar); border-right: 1px solid var(--border); display: flex; flex-direction: column; overflow: hidden; box-shadow: {};",
                if open { 0 } else { -220 },
                if open { "4px 0 32px rgba(0,0,0,0.5)" } else { "none" }
            )
        } else if is_tablet() {
            let hx = hover_expanded.get();
            format!(
                "position: absolute; left: 0px; top: 0px; bottom: 0px; z-index: {}; width: {width}px; transition: width 0.2s ease, box-shadow 0.2s ease; background: var(--bg-sidebar); border-right: 1px solid var(--border); display: flex; flex-direction: column; overflow: hidden; box-shadow: {};",
                if hx { 50 } else { 1 },
                if hx && !is_collapsed.get() { "4px 0 24px rgba(0,0,0,0.4)" } else { "none" }
            )
        } else {
            format!("position: relative; height: 100%; width: {width}px; transition: width 0.2s ease; background: var(--bg-sidebar); border-right: 1px solid var(--border); display: flex; flex-direction: column; overflow: hidden; flex-shrink: 0;")
        }
    };

    let nav_item = move |item: NavItem| {
        let path = item.path.clone();
        let path2 = item.path.clone();
        let label = item.label.clone();
        let icon = nav_icon(&item.icon_name);
        let is_active = Memo::new(move |_| {
            let p = location.pathname.get();
            p == path || (path != "/dashboard" && p.starts_with(&format!("{path}/")))
        });
        let label2 = label.clone();
        view! {
            <a
                href=path2
                on:click=move |_| handle_nav_click()
                title=move || is_collapsed.get().then(|| label2.clone())
                style=move || {
                    let c = is_collapsed.get();
                    let a = is_active.get();
                    format!(
                        "display: flex; align-items: center; gap: {}px; height: 40px; padding: {}; justify-content: {}; border-radius: var(--radius); margin-bottom: 2px; color: {}; background: {}; border-left: {}; outline: {}; outline-offset: 2px; font-family: var(--font-ui); font-size: 13px; font-weight: {}; text-decoration: none; transition: all 0.1s ease; cursor: pointer; white-space: nowrap; overflow: hidden;",
                        if c { 0 } else { 10 },
                        if c { "0" } else { "0 10px" },
                        if c { "center" } else { "flex-start" },
                        if a { "var(--text-primary)" } else { "var(--text-muted)" },
                        if a { "var(--accent-dim)" } else { "transparent" },
                        if c { "none" } else if a { "3px solid var(--accent)" } else { "3px solid transparent" },
                        if c && a { "2px solid var(--accent)" } else { "none" },
                        if a { 500 } else { 400 },
                    )
                }
                on:mouseenter=move |e| if !is_active.get_untracked() { set_target_styles(&e, &[("color", "var(--text-secondary)"), ("background", "var(--bg-hover)")]) }
                on:mouseleave=move |e| if !is_active.get_untracked() { set_target_styles(&e, &[("color", "var(--text-muted)"), ("background", "transparent")]) }
            >
                <Icon name=icon size=18.0 stroke_width=Signal::derive(move || if is_active.get() { 2.0 } else { 1.75 }) style="flex-shrink: 0" />
                {move || (!is_collapsed.get()).then(|| label.clone())}
            </a>
        }
    };

    let groups = move || {
        let mut layout = nav_layout.get();
        if advanced_mode.get() {
            layout.push(NavCategory {
                id: "cat_advanced".into(),
                label: "Advanced".into(),
                items: vec![
                    NavItem {
                        id: "filesystem".into(),
                        label: "File System".into(),
                        path: "/filesystem".into(),
                        icon_name: "FolderTree".into(),
                        is_custom: None,
                        custom_slug: None,
                    },
                    NavItem {
                        id: "database".into(),
                        label: "Database".into(),
                        path: "/database".into(),
                        icon_name: "Terminal".into(),
                        is_custom: None,
                        custom_slug: None,
                    },
                ],
            });
        }
        let len = layout.len();
        layout
            .into_iter()
            .enumerate()
            .filter(|(_, g)| !g.items.is_empty())
            .map(|(gi, group)| {
                let label = group.label.clone();
                view! {
                    <div style=format!("margin-bottom: {}px;", if gi + 1 < len { 24 } else { 0 })>
                        {move || (!is_collapsed.get()).then(|| view! {
                            <div style="font-family: var(--font-ui); font-size: 10px; font-weight: 600; letter-spacing: 0.12em; text-transform: uppercase; color: var(--text-muted); padding: 0 10px 6px;">{label.clone()}</div>
                        })}
                        {group.items.into_iter().map(nav_item).collect_view()}
                    </div>
                }
            })
            .collect_view()
    };

    let info_box = move || {
        let stats = app.system_stats.get();
        let hostname = stats.as_ref().and_then(|s| s.os("hostname"));
        let zfs = stats.as_ref().and_then(|s| s.os("zfs_version"));
        let uptime = stats.as_ref().and_then(|s| s.os("uptime"));
        if is_collapsed.get() || (hostname.is_none() && zfs.is_none() && uptime.is_none()) {
            return None;
        }
        let gh = github_version.get();
        let version = health_version().or(gh.clone());
        let upd = update_available();
        let collapsed_now = is_collapsed.get();
        Some(view! {
            <div style="padding: 8px 10px; margin-bottom: 8px; background: rgba(255,255,255,0.02); border-radius: var(--radius); border: 1px solid var(--border);">
                {hostname.map(|h| view! {
                    <div style="display: flex; align-items: center; gap: 6px; margin-bottom: 4px;">
                        <Icon name="Server" size=10.0 style="color: var(--text-muted); flex-shrink: 0" />
                        <span style="font-size: 11px; color: var(--text-secondary); font-family: var(--font-mono); font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;">{h}</span>
                    </div>
                })}
                {version.map(|v| {
                    let gh1 = gh.clone().unwrap_or_default();
                    let gh2 = gh1.clone();
                    view! {
                        <div style="display: flex; flex-direction: column; gap: 6px; margin-bottom: 4px;">
                            <div style="display: flex; justify-content: space-between; align-items: center;">
                                <span style="font-size: 11px; color: var(--text-secondary); font-family: var(--font-ui); font-weight: 600;">"ZFS Dashboard"</span>
                                <span style="display: flex; align-items: center; gap: 5px;">
                                    <span style="font-size: 11px; color: var(--text-secondary); font-family: var(--font-mono); font-weight: 600;">{v}</span>
                                </span>
                            </div>
                            {(upd && !collapsed_now).then(|| view! {
                                <div style="background: rgba(245, 158, 11, 0.15); color: var(--warning); font-size: 10px; padding: 4px 6px; border-radius: 4px; text-align: center; font-weight: 600; font-family: var(--font-ui); border: 1px solid rgba(245, 158, 11, 0.3);">
                                    {format!("Update available ({gh1})")}
                                </div>
                            })}
                            {(upd && collapsed_now).then(|| view! {
                                <div style="display: flex; justify-content: center;">
                                    <span title=format!("Update available ({gh2})") style="width: 8px; height: 8px; border-radius: 50%; background: var(--warning); box-shadow: 0 0 6px var(--warning);" />
                                </div>
                            })}
                        </div>
                    }
                })}
                {zfs.map(|z| view! {
                    <div style="display: flex; justify-content: space-between;">
                        <span style="font-size: 11px; color: var(--text-secondary); font-family: var(--font-ui); font-weight: 600;">"ZFS"</span>
                        <span style="font-size: 11px; color: var(--text-secondary); font-family: var(--font-mono); font-weight: 600;">{z.replacen("zfs-", "", 1)}</span>
                    </div>
                })}
                {uptime.map(|u| view! {
                    <div style="display: flex; justify-content: space-between; margin-top: 4px;">
                        <span style="font-size: 11px; color: var(--text-secondary); font-family: var(--font-ui); font-weight: 600;">"Uptime"</span>
                        <span style="font-size: 11px; color: var(--text-secondary); font-family: var(--font-mono); font-weight: 600;">{u}</span>
                    </div>
                })}
            </div>
        })
    };

    view! {
        <aside
            style=aside_style
            on:mouseenter=move |_| if is_tablet() { hover_expanded.set(true) }
            on:mouseleave=move |_| if is_tablet() { hover_expanded.set(false) }
        >
            <div style=move || {
                let c = is_collapsed.get();
                format!("height: 52px; display: flex; align-items: center; gap: 10px; padding: {}; justify-content: {}; border-bottom: 1px solid var(--border); flex-shrink: 0; overflow: hidden;",
                    if c { "0 14px" } else { "0 16px" }, if c { "center" } else { "flex-start" })
            }>
                <div style="width: 28px; height: 28px; background: var(--accent-dim); border: 1px solid var(--accent-mid); border-radius: var(--radius); display: flex; align-items: center; justify-content: center; flex-shrink: 0;">
                    <Icon name="HardDrive" size=14.0 color="var(--accent)" stroke_width=2.0 />
                </div>
                {move || (!is_collapsed.get()).then(|| view! {
                    <div style="overflow: hidden;">
                        <div style="font-family: var(--font-ui); font-size: 13px; font-weight: 600; color: var(--text-primary); letter-spacing: -0.01em; white-space: nowrap;">"ZFS Dashboard"</div>
                        <div style="font-family: var(--font-mono); font-size: 9px; color: var(--text-muted); letter-spacing: 0.03em;">"Storage Platform"</div>
                    </div>
                })}
            </div>

            <nav
                style=move || format!("flex: 1; overflow-y: auto; overflow-x: hidden; padding: {};", if is_collapsed.get() { "12px 6px" } else { "12px 8px" })
                class="no-scrollbar"
            >
                {groups}
            </nav>

            <div style=move || format!("padding: {}; border-top: 1px solid var(--border); flex-shrink: 0;", if is_collapsed.get() { "12px 6px" } else { "12px 8px" })>
                {info_box}
                <button
                    on:click=handle_logout
                    title=move || is_collapsed.get().then_some("Sign Out")
                    style=move || {
                        let c = is_collapsed.get();
                        format!("display: flex; align-items: center; gap: {}px; height: 40px; padding: {}; justify-content: {}; border-radius: var(--radius); width: 100%; border: none; background: transparent; cursor: pointer; color: var(--text-muted); font-family: var(--font-ui); font-size: 13px; font-weight: 400; transition: all 0.1s;",
                            if c { 0 } else { 9 }, if c { "0" } else { "0 10px" }, if c { "center" } else { "flex-start" })
                    }
                    on:mouseenter=move |e| set_target_styles(&e, &[("color", "var(--danger)"), ("background", "var(--danger-dim)")])
                    on:mouseleave=move |e| set_target_styles(&e, &[("color", "var(--text-muted)"), ("background", "transparent")])
                >
                    <Icon name="LogOut" size=16.0 stroke_width=1.75 style="flex-shrink: 0" />
                    {move || (!is_collapsed.get()).then_some("Sign Out")}
                </button>

                {move || (!is_mobile()).then(|| view! {
                    <button
                        on:click=move |_| on_toggle_collapse.run(())
                        title=move || if is_collapsed.get() { "Expand sidebar" } else { "Collapse sidebar" }
                        style="display: flex; align-items: center; justify-content: center; gap: 6px; height: 40px; padding: 0px; width: 100%; border: none; background: transparent; cursor: pointer; color: var(--text-muted); font-family: var(--font-ui); font-size: 11px; font-weight: 400; transition: all 0.1s; margin-top: 4px; border-radius: var(--radius);"
                        on:mouseenter=move |e| set_target_styles(&e, &[("color", "var(--text-secondary)"), ("background", "var(--bg-hover)")])
                        on:mouseleave=move |e| set_target_styles(&e, &[("color", "var(--text-muted)"), ("background", "transparent")])
                    >
                        {move || if is_collapsed.get() {
                            view! { <Icon name="ChevronRight" size=14.0 /> }.into_any()
                        } else {
                            view! { <Icon name="ChevronLeft" size=14.0 /><span style="white-space: nowrap;">"Collapse"</span> }.into_any()
                        }}
                    </button>
                })}
            </div>
        </aside>
    }
}
