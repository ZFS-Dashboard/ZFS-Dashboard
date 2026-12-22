//! Application shell: authentication gate, data polling, top bar, routing.
//! Port of the old `App.tsx`.

use crate::api;
use crate::components::login::Login;
use crate::components::sidebar::Sidebar;
use crate::dom::{ls_get, ls_remove, set_target_style};
use crate::format::{classify_log_level, format_bytes, format_bytes_dec, strip_history_timestamp};
use crate::icons::Icon;
use crate::js::{js_number, js_parse_int, or0, Jv};
use crate::notifications::{
    use_notifications, NotifType, NotificationCenter, NotificationProvider,
};
use crate::pages;
use crate::state::{breakpoint_for_width, AppState, Breakpoint, WindowSize};
use crate::types::{StatPoint, ZfsDataset, ZfsLog, ZfsPool};
use leptos::prelude::*;
use leptos_router::components::{Redirect, Route, Router, Routes};
use leptos_router::hooks::use_location;
use leptos_router::path;
use serde_json::Value;
use std::time::Duration;

pub fn page_title(path: &str) -> &'static str {
    match path {
        "/dashboard" => "Dashboard",
        "/stats" => "Performance",
        "/pools" => "Storage Pools",
        "/datasets" => "Datasets",
        "/snapshots" => "Snapshots",
        "/store" => "Module Store",
        "/modules" => "Active Modules",
        "/logs" => "System Logs",
        "/notifications" => "Notifications",
        "/settings" => "Settings",
        "/filesystem" => "File System",
        "/database" => "Database",
        _ => "ZFS Dashboard",
    }
}

/// Map a raw `/api/v1/pools` entry to the UI model (same rules as App.tsx).
/// The backend adds `usable_*` where RAIDZ expansion skews the ZFS values.
pub fn map_pool(p: &Value) -> ZfsPool {
    let avail = p
        .on("usable_available_bytes")
        .unwrap_or_else(|| p.n("available_bytes"));
    let used = p
        .on("usable_used_bytes")
        .unwrap_or_else(|| p.n("used_bytes"));
    ZfsPool {
        name: p.s("name"),
        size: format_bytes_dec(avail + used, 2),
        alloc: format_bytes_dec(used, 2),
        free: format_bytes_dec(avail, 2),
        cap: or0(js_parse_int(p.g("cap"))),
        frag: or0(js_parse_int(p.g("frag"))),
        dedup: p.os("dedup").unwrap_or_else(|| "1.00x".into()),
        health: p.s("health"),
        raid_type: "ZFS Pool".into(),
        available_bytes: avail,
        used_bytes: used,
        raw: p.clone(),
    }
}

/// Map a raw `/api/v1/datasets` entry to the UI model.
pub fn map_dataset(d: &Value) -> ZfsDataset {
    // `d.available || d.avail`
    let avail_v = if crate::js::js_truthy(d.g("available")) {
        d.g("available")
    } else {
        d.g("avail")
    };
    let avail = d
        .on("usable_available_bytes")
        .unwrap_or_else(|| js_number(avail_v));
    let used = d
        .on("usable_used_bytes")
        .unwrap_or_else(|| js_number(d.g("used")));
    let refer = d
        .on("usable_refer_bytes")
        .unwrap_or_else(|| js_number(d.g("refer")));
    let ro = d.g("readonly");
    ZfsDataset {
        id: d.s("name"),
        name: d.s("name"),
        used: format_bytes(used),
        avail: format_bytes(avail),
        refer: format_bytes(refer),
        mountpoint: d.s("mountpoint"),
        compression: d.os("compression").unwrap_or_else(|| "lz4".into()),
        dedup: d.os("dedup").unwrap_or_else(|| "off".into()),
        readonly: ro.as_str() == Some("on") || ro.as_bool() == Some(true),
        used_bytes: or0(used),
        avail_bytes: or0(avail),
    }
}

/// Build the activity log from `zpool history` results.
pub fn build_logs(histories: &[(String, Vec<String>)]) -> Vec<ZfsLog> {
    let mut all = Vec::new();
    for (pool, lines) in histories {
        let filtered: Vec<&String> = lines
            .iter()
            .filter(|l| !l.trim().is_empty() && !l.starts_with("History"))
            .collect();
        let start = filtered.len().saturating_sub(100);
        for (i, line) in filtered[start..].iter().enumerate() {
            let ts: String = line.chars().take(19).collect();
            all.push(ZfsLog {
                id: format!("{pool}-{i}"),
                timestamp: if ts.is_empty() {
                    crate::dom::iso_string(crate::dom::now_ms())
                } else {
                    ts
                },
                level: classify_log_level(line).as_str().into(),
                message: strip_history_timestamp(line),
                pool: Some(pool.clone()),
            });
        }
    }
    all.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    all.truncate(300);
    all
}

/// IDs of system notifications already bridged into toasts (survives TopBar re-mounts).
#[derive(Clone, Copy)]
struct ShownSysNotifs(StoredValue<std::collections::HashSet<i64>>);

#[component]
fn TopBar(
    #[prop(into)] on_menu_open: Option<Callback<()>>,
    #[prop(into)] mobile: Signal<bool>,
) -> impl IntoView {
    let app = crate::state::use_app();
    let location = use_location();
    let notifs = use_notifications();
    let dropdown_open = RwSignal::new(false);
    let dropdown_ref = NodeRef::<leptos::html::Div>::new();
    let shown_ids = expect_context::<ShownSysNotifs>().0;

    // Bridge unread critical system notifications into the toast system.
    Effect::new(move |_| {
        for item in app.sys_notifications.get() {
            if item.t("is_read") {
                continue;
            }
            let level = item.s("level");
            if level != "error" && level != "warning" {
                continue;
            }
            let id = item.n("id") as i64;
            if shown_ids.with_value(|s| s.contains(&id)) {
                continue;
            }
            shown_ids.update_value(|s| {
                s.insert(id);
            });
            let err = level == "error";
            notifs.notify(
                if err {
                    NotifType::Error
                } else {
                    NotifType::Warning
                },
                if err {
                    "System Alert"
                } else {
                    "System Warning"
                },
                item.s("message"),
            );
        }
    });

    let total_unread = move || {
        notifs.unread_count()
            + app
                .sys_notifications
                .with(|v| v.iter().filter(|n| !n.t("is_read")).count())
    };

    // Close the dropdown on outside click.
    let handle = window_event_listener(leptos::ev::mousedown, move |e| {
        if !dropdown_open.get_untracked() {
            return;
        }
        if let (Some(el), Some(target)) = (dropdown_ref.get_untracked(), e.target()) {
            use wasm_bindgen::JsCast;
            let el: web_sys::Node = el.into();
            if let Ok(t) = target.dyn_into::<web_sys::Node>() {
                if !el.contains(Some(&t)) {
                    dropdown_open.set(false);
                }
            }
        }
    });
    on_cleanup(move || handle.remove());

    let bell_color = move || {
        if total_unread() == 0 {
            return "var(--text-muted)";
        }
        let sys = app.sys_notifications.get();
        let critical = notifs.notifications.with(|v| {
            v.iter()
                .any(|n| !n.is_read && matches!(n.kind, NotifType::Error | NotifType::Warning))
        }) || sys
            .iter()
            .any(|n| !n.t("is_read") && n.s("level") == "error");
        let warning = sys
            .iter()
            .any(|n| !n.t("is_read") && n.s("level") == "warning");
        if critical {
            "var(--danger)"
        } else if warning {
            "var(--warning)"
        } else {
            "var(--accent)"
        }
    };

    let has_menu = on_menu_open.is_some();
    let mark_read = Callback::new(move |id: i64| {
        leptos::task::spawn_local(async move {
            let _ = api::bearer_fetch(&format!("/api/v1/notifications/{id}/read"), "POST").await;
        });
        app.sys_notifications.update(|v| {
            for n in v.iter_mut().filter(|n| n.n("id") as i64 == id) {
                n["is_read"] = Value::Bool(true);
            }
        });
    });
    let mark_all = Callback::new(move |_| {
        leptos::task::spawn_local(async move {
            let _ = api::bearer_fetch("/api/v1/notifications/read", "POST").await;
        });
        app.sys_notifications
            .update(|v| v.iter_mut().for_each(|n| n["is_read"] = Value::Bool(true)));
    });
    let clear_all = Callback::new(move |_| {
        leptos::task::spawn_local(async move {
            let _ = api::bearer_fetch("/api/v1/notifications", "DELETE").await;
        });
        app.sys_notifications.set(vec![]);
    });

    view! {
        <header style=format!("height: 52px; display: flex; align-items: center; padding: {}; background: var(--bg-surface); border-bottom: 1px solid var(--border); flex-shrink: 0; gap: 12px;", if has_menu { "0 16px" } else { "0 24px" })>
            {on_menu_open.map(|cb| view! {
                <button
                    on:click=move |_| cb.run(())
                    style="width: 36px; height: 36px; display: flex; align-items: center; justify-content: center; background: transparent; border: none; cursor: pointer; color: var(--text-muted); border-radius: var(--radius); flex-shrink: 0; transition: color 0.1s;"
                    on:mouseenter=move |e| set_target_style(&e, "color", "var(--text-primary)")
                    on:mouseleave=move |e| set_target_style(&e, "color", "var(--text-muted)")
                >
                    <Icon name="Menu" size=20.0 />
                </button>
            })}

            <span style=format!("font-family: var(--font-ui); font-size: 14px; font-weight: 600; color: var(--text-primary); letter-spacing: -0.01em; flex: 1; text-align: {};", if has_menu { "center" } else { "left" })>
                {move || page_title(&location.pathname.get())}
            </span>

            <div style=format!("display: flex; align-items: center; gap: {}px;", if has_menu { 4 } else { 16 })>
                <crate::components::unit_switch::UnitSwitch />
                <div style="position: relative;" node_ref=dropdown_ref>
                    <button
                        on:click=move |_| dropdown_open.update(|o| *o = !*o)
                        style="background: transparent; border: none; cursor: pointer; display: flex; align-items: center; justify-content: center; width: 32px; height: 32px; border-radius: 50%; color: var(--text-muted); position: relative;"
                    >
                        <Icon name="Bell" size=18.0 style=Signal::derive(move || format!("color: {}; transition: color 0.25s ease", bell_color())) />
                        {move || {
                            let t = total_unread();
                            (t > 0).then(|| view! {
                                <span style="position: absolute; top: 2px; right: 2px; background: var(--danger); color: #fff; font-size: 9px; font-weight: 700; border-radius: 50%; width: 14px; height: 14px; display: flex; align-items: center; justify-content: center; font-family: var(--font-mono);">
                                    {if t > 99 { "99+".to_string() } else { t.to_string() }}
                                </span>
                            })
                        }}
                    </button>
                    {move || dropdown_open.get().then(|| view! {
                        <NotificationCenter
                            on_close=move |_| dropdown_open.set(false)
                            system_notifications=app.sys_notifications
                            on_mark_system_read=mark_read
                            on_mark_all_system_read=mark_all
                            on_clear_all_system=clear_all
                        />
                    })}
                </div>
                {move || (!mobile.get() && !has_menu).then(|| view! {
                    <div style="display: flex; align-items: center; gap: 10px;">
                        <span class=move || if app.loading.get() { "dot dot-warning" } else { "dot dot-success" } />
                        <span style="font-family: var(--font-mono); font-size: 11px; color: var(--text-muted);">
                            {move || if app.loading.get() { "Syncing" } else { "Live" }}
                        </span>
                    </div>
                })}
            </div>
        </header>
    }
}

/// "Starting ZFS Dashboard..." screen shown while the backend is unreachable.
#[component]
fn ConnectionScreen() -> impl IntoView {
    view! {
        <div style="display: flex; flex-direction: column; align-items: center; justify-content: center; height: 100vh; width: 100vw; background: radial-gradient(circle at center, #18181b, #09090b); color: #f4f4f5; font-family: var(--font-ui);">
            <div style="position: relative; width: 80px; height: 80px; margin-bottom: 24px;">
                <div style="position: absolute; inset: 0px; border-radius: 50%; border: 2px solid var(--accent); opacity: 0.1; animation: ping 2s cubic-bezier(0, 0, 0.2, 1) infinite;" />
                <div style="position: absolute; inset: 8px; border-radius: 50%; border: 3px solid transparent; border-top-color: var(--accent); animation: spin 1s linear infinite;" />
                <div style="position: absolute; inset: 16px; border-radius: 50%; background: var(--accent-dim); display: flex; align-items: center; justify-content: center; font-weight: 700; font-size: 1.2rem; color: var(--accent);">"ZFS"</div>
            </div>
            <h2 style="font-size: 1.5rem; font-weight: 600; margin-bottom: 8px; letter-spacing: -0.02em;">"Starting ZFS Dashboard..."</h2>
            <p style="color: var(--text-muted); font-size: 0.9rem; max-width: 400px; text-align: center; line-height: 1.5; margin: 0 24px 24px 24px;">
                "The backend is performing diagnostic checks and preparing ZFS pool mounts. This process completes automatically once ready."
            </p>
            <div style="width: 100%; max-width: 360px; background: #18181b; border: 1px solid var(--border-subtle); border-radius: 8px; padding: 16px; display: flex; flex-direction: column; gap: 10px; box-shadow: 0 4px 20px rgba(0,0,0,0.3);">
                <div style="display: flex; align-items: center; justify-content: space-between; font-size: 0.85rem;">
                    <span style="color: var(--text-muted);">"Infrastructure check"</span>
                    <span style="color: var(--warning); font-weight: 500; display: flex; align-items: center; gap: 4px;"><span class="dot-pulse" />" Pending"</span>
                </div>
                <div style="height: 1px; background: var(--border-subtle);" />
                <div style="display: flex; align-items: center; justify-content: space-between; font-size: 0.85rem;">
                    <span style="color: var(--text-muted);">"ZFS pool mounts & imports"</span>
                    <span style="color: var(--warning); font-weight: 500;">"Pending"</span>
                </div>
                <div style="height: 1px; background: var(--border-subtle);" />
                <div style="display: flex; align-items: center; justify-content: space-between; font-size: 0.85rem;">
                    <span style="color: var(--text-muted);">"Database connection"</span>
                    <span style="color: var(--warning); font-weight: 500;">"Connecting"</span>
                </div>
            </div>
            <div style="margin-top: 24px; font-size: 0.8rem; color: var(--text-muted); display: flex; align-items: center; gap: 8px;">
                <div class="spinner-mini" />
                "Retrying connection to backend..."
            </div>
            <style>
                "@keyframes ping { 75%, 100% { transform: scale(2); opacity: 0; } }
                @keyframes spin { to { transform: rotate(360deg); } }
                .dot-pulse { width: 8px; height: 8px; background: var(--warning); border-radius: 50%; animation: pulse 1.5s infinite; }
                @keyframes pulse { 0% { transform: scale(0.9); opacity: 0.5; } 50% { transform: scale(1.1); opacity: 1; } 100% { transform: scale(0.9); opacity: 0.5; } }
                .spinner-mini { width: 12px; height: 12px; border: 2px solid transparent; border-top-color: var(--text-muted); border-radius: 50%; animation: spin 0.8s linear infinite; }"
            </style>
        </div>
    }
}

/// Modal shown when a dataset rewrite finished.
#[component]
fn RewriteCompletedModal(data: Value, #[prop(into)] on_dismiss: Callback<()>) -> impl IntoView {
    let row = |label: &'static str, value: String, color: &'static str| {
        view! {
            <div style="display: flex; justify-content: space-between; font-size: 12px;">
                <span style="color: var(--text-muted);">{label}</span>
                <span style=format!("font-family: var(--font-mono); color: {color}; font-weight: 600;")>{value}</span>
            </div>
        }
    };
    let dur = data.n("duration_secs");
    view! {
        <div style="position: fixed; inset: 0px; background: rgba(0,0,0,0.8); display: flex; align-items: center; justify-content: center; z-index: 9999; backdrop-filter: blur(4px); animation: fadeIn 0.2s ease-out;">
            <div style="background: var(--bg-surface); padding: 28px; border-radius: var(--radius-lg); border: 1px solid var(--border); max-width: 500px; width: 90%; box-shadow: 0 20px 50px rgba(0,0,0,0.6);">
                <div style="display: flex; align-items: center; gap: 12px; margin-bottom: 16px;">
                    <div style="width: 40px; height: 40px; border-radius: 50%; background: rgba(56, 189, 248, 0.1); border: 1px solid rgba(56, 189, 248, 0.2); display: flex; align-items: center; justify-content: center; color: var(--info);">
                        <Icon name="Activity" size=20.0 />
                    </div>
                    <h3 style="margin: 0px; font-size: 16px; font-weight: 700; color: var(--text-primary);">"Dataset Rewrite Completed"</h3>
                </div>
                <p style="color: var(--text-secondary); font-size: 13px; line-height: 1.5; margin-bottom: 20px;">
                    "The sequential block rewrite for dataset "
                    <strong style="color: var(--text-primary);">{format!("\"{}\"", data.s("name"))}</strong>
                    " has finished successfully."
                </p>
                <div style="display: flex; flex-direction: column; gap: 12px; margin-bottom: 24px; padding: 16px; background: rgba(255,255,255,0.015); border-radius: var(--radius-md); border: 1px solid var(--border);">
                    {row("Duration:", crate::format::minutes_seconds(dur), "var(--text-primary)")}
                    {row("Files Processed:", data.s("total_files"), "var(--text-primary)")}
                    <div style="border-top: 1px solid var(--border); margin: 8px 0;" />
                    {row("Logical Size Before:", format_bytes(data.n("size_before_bytes")), "var(--text-primary)")}
                    {row("Logical Size After:", format_bytes(data.n("size_after_bytes")), "var(--success)")}
                    <div style="border-top: 1px solid var(--border); margin: 8px 0;" />
                    {row("Block Usage Before (du -s):", format_bytes(data.n("du_before_blocks") * 1024.0), "var(--text-primary)")}
                    {row("Block Usage After (du -s):", format_bytes(data.n("du_after_blocks") * 1024.0), "var(--success)")}
                </div>
                <div style="display: flex; justify-content: flex-end;">
                    <button class="btn btn-primary" on:click=move |_| on_dismiss.run(()) style="padding: 8px 24px; font-size: 13px;">"Dismiss"</button>
                </div>
            </div>
        </div>
    }
}

/// Fetch pools, snapshots, datasets, … and update the global state.
async fn fetch_data(
    app: AppState,
    is_authenticated: RwSignal<bool>,
    global_error: RwSignal<Option<String>>,
) {
    use futures::future::join;
    let ((pools, snaps), ((stats, datasets), (volumes, health))) = join(
        join(api::get_pools(), api::get_snapshots()),
        join(
            join(api::get_system_stats(), api::get_datasets()),
            join(api::get_volumes(), api::get_health()),
        ),
    )
    .await;
    let result: Result<(), String> = async {
        let pools_res = pools?;
        let snapshot_res = snaps?;
        let datasets_res = datasets?;
        let volumes_res = volumes?;

        // Notifications are fetched without failing the whole refresh.
        leptos::task::spawn_local(async move {
            if let Ok((_, Value::Array(a))) =
                api::raw_json("/api/v1/notifications", "GET", None).await
            {
                app.sys_notifications.set(a);
            }
        });

        if let Ok(s) = stats {
            app.system_stats.set(Some(s));
        }
        if let Ok(h) = health {
            app.health_data.set(Some(h));
        }

        let raw_pools = pools_res.arr("pools");
        let mapped: Vec<ZfsPool> = raw_pools.iter().map(map_pool).collect();
        let logical_cap: f64 = mapped
            .iter()
            .map(|p| p.used_bytes + p.available_bytes)
            .sum();
        let logical_used: f64 = mapped.iter().map(|p| p.used_bytes).sum();
        let raw_cap: f64 = raw_pools.iter().map(|p| p.n("size")).sum();
        let raw_used: f64 = raw_pools.iter().map(|p| p.n("alloc")).sum();

        app.pools.set(mapped.clone());
        app.total_capacity.set(logical_cap);
        app.total_used_storage.set(logical_used);
        app.total_raw_capacity.set(raw_cap);
        app.total_raw_used.set(raw_used);
        app.snapshots.set(snapshot_res.arr("snapshots"));
        app.datasets.set(
            datasets_res
                .arr("datasets")
                .iter()
                .map(map_dataset)
                .collect(),
        );
        app.volumes.set(
            volumes_res
                .arr("volumes")
                .into_iter()
                .map(|mut v| {
                    for k in ["used", "avail", "volsize", "refer"] {
                        let f = format_bytes(js_number(v.g(k)));
                        v[k] = Value::String(f);
                    }
                    v
                })
                .collect(),
        );

        if !mapped.is_empty() {
            let futs = mapped.iter().map(|p| {
                let name = p.name.clone();
                async move {
                    let lines: Vec<String> = match api::get_pool_history(&name).await {
                        Ok(h) => h.arr("history").iter().map(crate::js::js_string).collect(),
                        Err(_) => vec![],
                    };
                    (name, lines)
                }
            });
            let histories = futures::future::join_all(futs).await;
            app.logs.set(build_logs(&histories));
        }

        app.loading.set(false);
        global_error.set(None);
        Ok(())
    }
    .await;
    if let Err(msg) = result {
        if msg.contains("401") {
            ls_remove(api::TOKEN_KEY);
            is_authenticated.set(false);
        } else {
            global_error.set(Some(format!("Backend connection failed: {msg}")));
        }
        app.loading.set(false);
    }
}

#[component]
pub fn App() -> impl IntoView {
    let app = AppState::new();
    provide_context(app);
    provide_context(ShownSysNotifs(StoredValue::new(Default::default())));
    let window_width = RwSignal::new(crate::dom::inner_width());
    provide_context(WindowSize {
        width: window_width,
    });
    let resize = window_event_listener(leptos::ev::resize, move |_| {
        window_width.set(crate::dom::inner_width())
    });
    on_cleanup(move || resize.remove());

    let is_authenticated = RwSignal::new(ls_get(api::TOKEN_KEY).is_some_and(|t| !t.is_empty()));
    let global_error = RwSignal::new(None::<String>);
    let completed_rewrite = RwSignal::new(None::<Value>);
    let pools_initialized = StoredValue::new(false);

    let breakpoint = Memo::new(move |_| breakpoint_for_width(window_width.get()));
    let mobile_sidebar_open = RwSignal::new(false);
    let sidebar_collapsed = RwSignal::new(match breakpoint_for_width(crate::dom::inner_width()) {
        Breakpoint::Desktop => ls_get("sidebar_collapsed").as_deref() == Some("true"),
        Breakpoint::Tablet => true,
        Breakpoint::Mobile => false,
    });
    Effect::new(move |prev: Option<Breakpoint>| {
        let bp = breakpoint.get();
        if prev != Some(bp) {
            match bp {
                Breakpoint::Tablet => sidebar_collapsed.set(true),
                Breakpoint::Desktop => {
                    sidebar_collapsed.set(ls_get("sidebar_collapsed").as_deref() == Some("true"))
                }
                Breakpoint::Mobile => mobile_sidebar_open.set(false),
            }
        }
        bp
    });
    let toggle_collapse = Callback::new(move |_| {
        let next = !sidebar_collapsed.get_untracked();
        sidebar_collapsed.set(next);
        if breakpoint.get_untracked() == Breakpoint::Desktop {
            crate::dom::ls_set("sidebar_collapsed", &next.to_string());
        }
    });
    let sidebar_width = move || match breakpoint.get() {
        Breakpoint::Mobile => 0,
        Breakpoint::Tablet => 56,
        Breakpoint::Desktop => {
            if sidebar_collapsed.get() {
                56
            } else {
                220
            }
        }
    };

    let handle_login = Callback::new(move |res: Value| {
        api::set_api_key(&res.s("token"));
        app.is_default_password.set(res.t("is_default_password"));
        is_authenticated.set(true);
    });

    // Sync selected pool when pools load.
    Effect::new(move |_| {
        let pools = app.pools.get();
        if pools.is_empty() {
            return;
        }
        let names: Vec<String> = pools.iter().map(|p| p.name.clone()).collect();
        let selected = app.selected_pool.get_untracked();
        if !pools_initialized.get_value() || !names.contains(&selected) {
            pools_initialized.set_value(true);
            let saved = ls_get("zfs_default_pool").unwrap_or_default();
            let resolved = names
                .iter()
                .find(|n| **n == saved)
                .cloned()
                .unwrap_or_else(|| names[0].clone());
            app.selected_pool.set(resolved);
        }
    });

    // Global backend connection health check (every 5 s).
    let check_connection = move || {
        leptos::task::spawn_local(async move {
            match api::get_health().await {
                Ok(_) => global_error.set(None),
                Err(m) => {
                    if m.contains("401") || m.contains("403") {
                        global_error.set(None);
                    } else {
                        global_error.set(Some(format!("Backend connection failed: {m}")));
                    }
                }
            }
        });
    };
    check_connection();
    if let Ok(h) = set_interval_with_handle(check_connection, Duration::from_secs(5)) {
        on_cleanup(move || h.clear());
    }

    // Authenticated loops: server time, live metrics (1 s), data refresh (5 s).
    Effect::new(move |prev: Option<Vec<IntervalHandle>>| {
        if let Some(hs) = prev {
            hs.into_iter().for_each(|h| h.clear());
        }
        if !is_authenticated.get() {
            return vec![];
        }
        leptos::task::spawn_local(async move {
            if let Ok(t) = api::get_server_time().await {
                let now = crate::dom::parse_date_ms(&t.s("now"));
                app.server_time_offset_ms.set(now - crate::dom::now_ms());
            }
        });
        leptos::task::spawn_local(async move {
            if let Ok(me) = api::get_me().await {
                app.is_default_password.set(me.t("is_default_password"));
            }
        });
        let live = set_interval_with_handle(
            move || {
                leptos::task::spawn_local(async move {
                    if let Ok(m) = api::get_live_metrics().await {
                        let time = crate::dom::locale_time_string(
                            crate::dom::now_ms(),
                            Some("de-DE"),
                            &[
                                ("hour", "2-digit"),
                                ("minute", "2-digit"),
                                ("second", "2-digit"),
                            ],
                        );
                        let ri = m.on("read_iops").unwrap_or(0.0);
                        let wi = m.on("write_iops").unwrap_or(0.0);
                        let point = StatPoint {
                            name: time.clone(),
                            timestamp: time,
                            read: m.n("read_bw_mb"),
                            write: m.n("write_bw_mb"),
                            iops: ri + wi,
                            read_iops: ri,
                            write_iops: wi,
                            cpu: m.on("cpu_percent").unwrap_or(0.0),
                            arc_hit: m.on("arc_hit_ratio").unwrap_or(0.0),
                            alloc: 0.0,
                            free: 0.0,
                        };
                        app.live_metrics.set(Some(m));
                        app.stats.update(|s| {
                            if s.len() >= 300 {
                                let drop = s.len() - 299;
                                s.drain(..drop);
                            }
                            s.push(point);
                        });
                    }
                });
            },
            Duration::from_secs(1),
        );
        let poll_completed = move || {
            leptos::task::spawn_local(async move {
                if let Ok(r) = api::get_completed_rewrites().await {
                    if let Some(first) = r.arr("completed").into_iter().next() {
                        completed_rewrite.set(Some(first));
                    }
                }
            });
        };
        leptos::task::spawn_local(fetch_data(app, is_authenticated, global_error));
        poll_completed();
        let data = set_interval_with_handle(
            move || {
                leptos::task::spawn_local(fetch_data(app, is_authenticated, global_error));
                poll_completed();
            },
            Duration::from_secs(5),
        );
        [live, data].into_iter().flatten().collect()
    });

    // Manual refresh requests from pages (`onRefresh`).
    Effect::new(move |prev: Option<u64>| {
        let t = app.refresh_tick.get();
        if prev.is_some() && is_authenticated.get_untracked() {
            leptos::task::spawn_local(fetch_data(app, is_authenticated, global_error));
        }
        t
    });

    // Which top-level screen to show. A Memo only notifies on change, so the
    // periodic health check does not re-mount the whole router every 5 s.
    #[derive(Clone, Copy, PartialEq)]
    enum Screen {
        Connecting,
        Login,
        Main,
    }
    let screen = Memo::new(move |_| {
        let issue = global_error.get().is_some_and(|e| {
            let l = e.to_lowercase();
            l.contains("failed")
                || l.contains("connection")
                || l.contains("network")
                || l.contains("refused")
        });
        if issue {
            Screen::Connecting
        } else if !is_authenticated.get() {
            Screen::Login
        } else {
            Screen::Main
        }
    });

    let main_view = move || {
        view! {
            <Router>
                <div style="display: flex; height: 100vh; background: var(--bg-base); overflow: hidden;">
                    {move || (breakpoint.get() == Breakpoint::Mobile && mobile_sidebar_open.get()).then(|| view! {
                        <div on:click=move |_| mobile_sidebar_open.set(false) style="position: fixed; inset: 0px; z-index: 99; background: rgba(0,0,0,0.5);" />
                    })}
                    <div style=move || format!("width: {}px; flex-shrink: 0; position: relative; height: 100%; overflow: visible; transition: width 0.2s ease;", sidebar_width())>
                        <Sidebar
                            mobile_open=mobile_sidebar_open
                            on_close=move |_| mobile_sidebar_open.set(false)
                            collapsed=sidebar_collapsed
                            on_toggle_collapse=toggle_collapse
                            breakpoint=breakpoint
                        />
                    </div>
                    <div style="flex: 1; display: flex; flex-direction: column; overflow: hidden; min-width: 0px;">
                        {move || {
                            let mobile = breakpoint.get() == Breakpoint::Mobile;
                            let cb = mobile.then(|| Callback::new(move |_| mobile_sidebar_open.set(true)));
                            view! { <TopBar on_menu_open=cb mobile=Signal::derive(move || breakpoint.get() == Breakpoint::Mobile) /> }
                        }}
                        <main
                            style=move || format!("flex: 1; overflow-y: auto; overflow-x: hidden; padding: {};", if breakpoint.get() == Breakpoint::Mobile { "16px" } else { "24px" })
                            class="no-scrollbar"
                        >
                            {move || global_error.get().map(|e| view! {
                                <div style="margin-bottom: 24px; padding: 12px 16px; border-radius: var(--radius); background: rgba(239, 68, 68, 0.1); border: 1px solid rgba(239, 68, 68, 0.3); color: #ef4444; display: flex; align-items: center; gap: 12px; font-size: 0.85rem;">
                                    <span style="font-weight: 600;">"Connection Issue:"</span>
                                    <span>{e}</span>
                                </div>
                            })}
                            {move || app.is_default_password.get().then(|| view! {
                                <div style="margin-bottom: 24px; padding: 12px 16px; border-radius: var(--radius); background: rgba(245, 158, 11, 0.1); border: 1px solid rgba(245, 158, 11, 0.3); color: var(--warning); display: flex; align-items: center; gap: 12px; font-size: 0.85rem;">
                                    <span style="font-weight: 600;">"Security Warning:"</span>
                                    <span>"You are using the default password. Please change it in " <a href="/settings" style="color: var(--warning); text-decoration: underline;">"Settings"</a>"."</span>
                                </div>
                            })}
                            <Routes fallback=|| ()>
                                <Route path=path!("/") view=|| view! { <Redirect path="/dashboard" /> } />
                                <Route path=path!("/dashboard") view=pages::dashboard::Dashboard />
                                <Route path=path!("/stats") view=pages::performance::Performance />
                                <Route path=path!("/pools") view=pages::storage_pools::StoragePools />
                                <Route path=path!("/datasets") view=pages::dataset_list::DatasetList />
                                <Route path=path!("/snapshots") view=pages::snapshot_manager::SnapshotManager />
                                <Route path=path!("/logs") view=pages::system_logs::SystemLogs />
                                <Route path=path!("/settings") view=pages::settings::Settings />
                                <Route path=path!("/store") view=pages::module_store::ModuleStore />
                                <Route path=path!("/modules") view=pages::active_modules::ActiveModules />
                                <Route path=path!("/filesystem") view=pages::file_system::FileSystemPage />
                                <Route path=path!("/database") view=pages::database::DatabasePage />
                                <Route path=path!("/custom/:slug") view=pages::custom_tab::CustomTabPage />
                                <Route path=path!("/notifications") view=pages::notifications::Notifications />
                                <Route path=path!("/login") view=|| view! { <Redirect path="/dashboard" /> } />
                            </Routes>
                        </main>
                    </div>
                </div>
                {move || completed_rewrite.get().map(|d| view! {
                    <RewriteCompletedModal data=d on_dismiss=move |_| completed_rewrite.set(None) />
                })}
            </Router>
        }
    };

    view! {
        <NotificationProvider>
            {move || match screen.get() {
                Screen::Connecting => view! { <ConnectionScreen /> }.into_any(),
                Screen::Login => view! { <Login on_login=handle_login /> }.into_any(),
                Screen::Main => {
                    app.decimal_units.track();
                    main_view().into_any()
                }
            }}
        </NotificationProvider>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pool_mapping_matches_old_app() {
        let p = map_pool(
            &json!({"name": "tank", "available_bytes": "1073741824", "used_bytes": 1073741824u64, "cap": "50%", "frag": "3", "health": "ONLINE"}),
        );
        assert_eq!(p.size, "2 GiB");
        assert_eq!(p.alloc, "1 GiB");
        assert_eq!(p.cap, 50.0);
        assert_eq!(p.frag, 3.0);
        assert_eq!(p.dedup, "1.00x");
        assert_eq!(p.raid_type, "ZFS Pool");
    }

    #[test]
    fn corrected_capacity_wins_over_zfs_values() {
        let p = map_pool(
            &json!({"name": "tank", "available_bytes": 1024, "used_bytes": 1024, "usable_available_bytes": 3072, "usable_used_bytes": 2048}),
        );
        assert_eq!((p.used_bytes, p.available_bytes), (2048.0, 3072.0));
        assert_eq!(p.size, "5 KiB");
        assert_eq!(p.capacity_factor(), 3.0);
        let d = map_dataset(
            &json!({"name": "tank/a", "used": "1024", "available": "1024", "refer": "1024", "usable_used_bytes": 2048, "usable_available_bytes": 3072, "usable_refer_bytes": 1536}),
        );
        assert_eq!((d.used_bytes, d.avail_bytes), (2048.0, 3072.0));
        assert_eq!(d.refer, "1.5 KiB");
    }

    #[test]
    fn dataset_mapping_matches_old_app() {
        let d = map_dataset(
            &json!({"name": "tank/a", "used": "1024", "avail": "2048", "refer": 0, "mountpoint": "/tank/a", "readonly": "on"}),
        );
        assert_eq!(d.used, "1 KiB");
        assert_eq!(d.avail, "2 KiB");
        assert_eq!(d.refer, "0 B");
        assert_eq!(d.compression, "lz4");
        assert_eq!(d.dedup, "off");
        assert!(d.readonly);
        assert_eq!(d.avail_bytes, 2048.0);
    }

    #[test]
    fn logs_are_built_sorted_and_capped() {
        let lines = vec![
            "History for 'tank':".to_string(),
            "2024-01-01.10:00:00 zpool create tank sda".to_string(),
            "".to_string(),
            "2024-01-02.10:00:00 zpool scrub tank".to_string(),
        ];
        let logs = build_logs(&[("tank".into(), lines)]);
        assert_eq!(logs.len(), 2);
        assert_eq!(logs[0].timestamp, "2024-01-02.10:00:00");
        assert_eq!(logs[0].message, "zpool scrub tank");
        assert_eq!(logs[0].id, "tank-1");
        assert_eq!(logs[1].level, "info");
    }

    #[test]
    fn titles() {
        assert_eq!(page_title("/stats"), "Performance");
        assert_eq!(page_title("/custom/x"), "ZFS Dashboard");
    }
}
