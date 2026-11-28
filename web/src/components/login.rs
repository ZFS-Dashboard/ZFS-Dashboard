//! Login screen (port of `components/Login.tsx`).
//!
//! Unlike the old component (which awaited an async `onLogin(password)` from
//! App), this one calls `api::login` itself and hands the successful response
//! JSON to `on_login`; App then stores the token.

use crate::dom::set_target_style;
use crate::icons::Icon;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::Value;
use wasm_bindgen::JsCast;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BackendStatus {
    Checking,
    Online,
    Offline,
}

impl BackendStatus {
    /// (pill background, pill border colour, text colour, label)
    pub fn pill(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::Online => (
                "rgba(34,197,94,0.1)",
                "rgba(34,197,94,0.2)",
                "var(--success)",
                "Backend Online",
            ),
            Self::Offline => (
                "rgba(239,68,68,0.1)",
                "rgba(239,68,68,0.2)",
                "var(--danger)",
                "Backend Offline",
            ),
            Self::Checking => (
                "rgba(156,163,175,0.1)",
                "rgba(156,163,175,0.2)",
                "var(--text-muted)",
                "Checking...",
            ),
        }
    }
}

/// Radial glow spots: (top, left, size, delay, duration).
const GLOWS: [(&str, &str, u32, &str, &str); 5] = [
    ("10%", "15%", 480, "0s", "4s"),
    ("65%", "5%", 360, "1s", "5s"),
    ("20%", "75%", 400, "2s", "4.5s"),
    ("80%", "60%", 320, "0.5s", "6s"),
    ("45%", "40%", 280, "1.5s", "3.5s"),
];

const STATS: [(&str, &str); 3] = [
    ("ZFS Native", "Kernel module"),
    ("OpenZFS", "Compatible"),
    ("REST API", "v1 — stable"),
];

const KEYFRAMES: &str = r#"
        @keyframes spin { to { transform: rotate(360deg); } }
        @keyframes glowPulse {
          0%, 100% { opacity: 0.03; transform: translate(-50%, -50%) scale(1); }
          50%       { opacity: 0.07; transform: translate(-50%, -50%) scale(1.15); }
        }
        .glow-pulse { animation: glowPulse 4s ease-in-out infinite; }
      "#;

async fn check_health() -> BackendStatus {
    match crate::api::fetch_raw("/api/v1/health", "GET", &[], None).await {
        Ok(r) if r.ok() => BackendStatus::Online,
        _ => BackendStatus::Offline,
    }
}

/// Style the password input's parent box (React `onFocus`/`onBlur` handlers).
fn style_parent(ev: &web_sys::FocusEvent, border_color: &str, shadow: &str) {
    if let Some(parent) = ev
        .current_target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .and_then(|e| e.parent_element())
        .and_then(|p| p.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let s = parent.style();
        let _ = s.set_property("border-color", border_color);
        let _ = s.set_property("box-shadow", shadow);
    }
}

#[component]
pub fn Login(#[prop(into)] on_login: Callback<Value>) -> impl IntoView {
    let is_mobile = crate::state::use_is_mobile();
    let password = RwSignal::new(String::new());
    let is_error = RwSignal::new(false);
    let is_loading = RwSignal::new(false);
    let backend_status = RwSignal::new(BackendStatus::Checking);

    // Health check every 10 s.
    let poll = move || {
        spawn_local(async move {
            let s = check_health().await;
            backend_status.try_set(s);
        })
    };
    poll();
    if let Ok(h) = set_interval_with_handle(poll, std::time::Duration::from_secs(10)) {
        on_cleanup(move || h.clear());
    }

    let on_submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        is_loading.set(true);
        is_error.set(false);
        let pw = password.get_untracked();
        spawn_local(async move {
            match crate::api::login(&pw).await {
                // Loading stays on: App switches away from the login screen.
                Ok(res) => on_login.run(res),
                Err(_) => {
                    is_error.try_set(true);
                    is_loading.try_set(false);
                }
            }
        });
    };

    let btn_disabled = move || is_loading.get() || password.with(|p| p.is_empty());

    let glows = GLOWS
        .iter()
        .map(|(top, left, size, delay, dur)| {
            view! {
                <div class="glow-pulse" style=format!(
                    "position: absolute; top: {top}; left: {left}; width: {size}px; height: {size}px; border-radius: 50%; background: radial-gradient(circle, rgba(99,102,241,0.07) 0%, transparent 70%); transform: translate(-50%, -50%); pointer-events: none; z-index: 0; animation-delay: {delay}; animation-duration: {dur};"
                )></div>
            }
        })
        .collect_view();

    let stats = STATS
        .iter()
        .enumerate()
        .map(|(i, (label, sub))| {
            view! {
                {(i > 0).then(|| view! { <div style="width: 1px; height: 28px; background: var(--border);"></div> })}
                <div>
                    <div style="font-family: var(--font-ui); font-size: 13px; font-weight: 600; color: var(--text-primary);">
                        {*label}
                    </div>
                    <div style="font-family: var(--font-ui); font-size: 10px; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.08em; margin-top: 2px;">
                        {*sub}
                    </div>
                </div>
            }
        })
        .collect_view();

    view! {
        <div style="position: fixed; inset: 0px; display: flex; background: var(--bg-base); overflow: hidden;">
            // Animated grid background
            <div style="position: absolute; inset: 0px; pointer-events: none; z-index: 0; background-image: linear-gradient(rgba(99,102,241,0.06) 1px, transparent 1px), linear-gradient(90deg, rgba(99,102,241,0.06) 1px, transparent 1px); background-size: 48px 48px;"></div>
            {glows}

            // ── Left panel ──
            <div style="display: none; width: 52%; flex-direction: column; justify-content: space-between; padding: 48px 56px; border-right: 1px solid var(--border); background: var(--bg-surface); position: relative; overflow: hidden; z-index: 1;" class="lg:flex">
                <div style="position: absolute; inset: 0px; opacity: 0.4; background-image: linear-gradient(var(--border-subtle) 1px, transparent 1px), linear-gradient(90deg, var(--border-subtle) 1px, transparent 1px); background-size: 32px 32px;"></div>

                <div style="position: relative; display: flex; align-items: center; gap: 10px;">
                    <div style="width: 34px; height: 34px; background: var(--accent-dim); border: 1px solid var(--accent-mid); border-radius: var(--radius); display: flex; align-items: center; justify-content: center;">
                        <Icon name="HardDrive" size=16.0 style="color: var(--accent);" />
                    </div>
                    <span style="font-family: var(--font-ui); font-size: 14px; font-weight: 600; color: var(--text-secondary); letter-spacing: -0.01em;">
                        "ZFS Dashboard"
                    </span>
                </div>

                <div style="position: relative;">
                    <p style="font-family: var(--font-mono); font-size: 10px; font-weight: 600; color: var(--accent); text-transform: uppercase; letter-spacing: 0.2em; margin-bottom: 20px;">
                        "Infrastructure Control"
                    </p>
                    <h1 style="font-family: var(--font-ui); font-size: 52px; font-weight: 700; color: var(--text-primary); letter-spacing: -0.03em; line-height: 1.08; margin-bottom: 20px;">
                        "Storage"<br />
                        <span style="color: var(--text-muted); font-weight: 300;">"at scale."</span>
                    </h1>
                    <p style="font-family: var(--font-ui); font-size: 14px; color: var(--text-muted); line-height: 1.7; max-width: 340px;">
                        "Real-time ZFS pool management, performance telemetry, and storage analytics for production infrastructure."
                    </p>
                </div>

                <div style="position: relative; display: flex; align-items: center; gap: 40px;">
                    {stats}
                </div>
            </div>

            // ── Right panel (login form) ──
            <div style=move || format!(
                "flex: 1; display: flex; align-items: center; justify-content: center; padding: {}px; position: relative; z-index: 1; min-height: 0px; overflow-y: auto;",
                if is_mobile.get() { 16 } else { 32 }
            )>
                // Status pill top-right
                <div style=move || {
                    let (bg, border, _, _) = backend_status.get().pill();
                    format!("position: absolute; top: 24px; right: 24px; display: flex; align-items: center; gap: 8px; padding: 6px 12px; border-radius: 20px; background: {bg}; border: 1px solid; border-color: {border}; transition: all 0.3s ease;")
                }>
                    {move || match backend_status.get() {
                        BackendStatus::Online => view! { <Icon name="Wifi" size=12.0 style="color: var(--success);" /> }.into_any(),
                        s => view! { <Icon name="WifiOff" size=12.0 style=format!("color: {};", s.pill().2) /> }.into_any(),
                    }}
                    <span style=move || format!(
                        "font-family: var(--font-mono); font-size: 10px; font-weight: 600; color: {}; letter-spacing: 0.05em; text-transform: uppercase;",
                        backend_status.get().pill().2
                    )>
                        {move || backend_status.get().pill().3}
                    </span>
                </div>

                <div class="fx-login-in" style="width: 100%; max-width: 420px;">
                    <div style=move || format!(
                        "background: var(--bg-surface); border: 1px solid var(--border); border-radius: 14px; padding: {}px; box-shadow: 0 8px 40px rgba(0,0,0,0.4);",
                        if is_mobile.get() { 24 } else { 40 }
                    )>
                        // Logo inside card — always visible
                        <div style="display: flex; align-items: center; gap: 10px; margin-bottom: 32px;">
                            <div style="width: 32px; height: 32px; background: var(--accent-dim); border: 1px solid var(--accent-mid); border-radius: var(--radius); display: flex; align-items: center; justify-content: center;">
                                <Icon name="HardDrive" size=15.0 style="color: var(--accent);" />
                            </div>
                            <span style="font-family: var(--font-ui); font-size: 14px; font-weight: 600; color: var(--text-secondary);">
                                "ZFS Dashboard"
                            </span>
                        </div>

                        <h2 style="font-family: var(--font-ui); font-size: 24px; font-weight: 700; color: var(--text-primary); letter-spacing: -0.02em; margin-bottom: 6px;">
                            "Welcome back"
                        </h2>
                        <p style="font-family: var(--font-ui); font-size: 13px; color: var(--text-muted); margin-bottom: 32px;">
                            "Enter your access key to continue"
                        </p>

                        {move || (backend_status.get() == BackendStatus::Offline).then(|| view! {
                            <div class="fx-expand" style="margin-bottom: 24px; padding: 10px 14px; border-radius: var(--radius); background: rgba(239, 68, 68, 0.1); border: 1px solid rgba(239, 68, 68, 0.2); color: #ef4444; display: flex; align-items: center; gap: 10px; font-size: 0.85rem;">
                                <Icon name="WifiOff" size=16.0 />
                                <span>"Cannot reach backend server. Check connection."</span>
                            </div>
                        })}

                        <form on:submit=on_submit>
                            <div style="margin-bottom: 16px;">
                                <label style="display: block; font-family: var(--font-ui); font-size: 11px; font-weight: 500; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.08em; margin-bottom: 8px;">
                                    "Password"
                                </label>
                                // Only `border` is reactive so the focus box-shadow
                                // set imperatively survives an error re-render (as in React).
                                <div
                                    style="display: flex; align-items: center; gap: 10px; background: var(--bg-elevated); border-radius: var(--radius); padding: 0px 12px; transition: border-color 0.12s;"
                                    style:border=move || format!("1px solid {}", if is_error.get() { "rgba(239,68,68,0.5)" } else { "var(--border)" })
                                >
                                    <Icon name="Lock" size=14.0 style=Signal::derive(move || format!(
                                        "color: {}; flex-shrink: 0;",
                                        if is_error.get() { "var(--danger)" } else { "var(--text-muted)" }
                                    )) />
                                    <input
                                        type="password"
                                        placeholder="Enter password"
                                        prop:value=move || password.get()
                                        on:input=move |ev| password.set(event_target_value(&ev))
                                        autofocus=true
                                        style="flex: 1; height: 40px; background: transparent; border: none; outline: none; font-family: var(--font-ui); font-size: 14px; color: var(--text-primary);"
                                        on:focus=move |ev| style_parent(&ev, "var(--accent)", "0 0 0 3px var(--accent-dim)")
                                        on:blur=move |ev| style_parent(
                                            &ev,
                                            if is_error.try_get_untracked().unwrap_or(false) { "rgba(239,68,68,0.5)" } else { "var(--border)" },
                                            "none",
                                        )
                                    />
                                </div>
                                {move || is_error.get().then(|| view! {
                                    <p class="fx-login-err" style="display: flex; align-items: center; gap: 6px; margin-top: 8px; font-size: 12px; color: var(--danger); font-family: var(--font-ui);">
                                        <Icon name="AlertCircle" size=12.0 />
                                        "Incorrect password — access denied"
                                    </p>
                                })}
                            </div>

                            <button
                                type="submit"
                                disabled=btn_disabled
                                style="width: 100%; height: 40px; background: var(--accent); border: none; border-radius: var(--radius); font-family: var(--font-ui); font-size: 14px; font-weight: 600; color: #fff; transition: all 0.12s; display: flex; align-items: center; justify-content: center; gap: 8px;"
                                style:cursor=move || if btn_disabled() { "not-allowed" } else { "pointer" }
                                style:opacity=move || if btn_disabled() { "0.5" } else { "1" }
                                on:mouseenter=move |ev| if !(is_loading.try_get_untracked().unwrap_or(true) || password.try_with_untracked(|p| p.is_empty()).unwrap_or(true)) { set_target_style(&ev, "background", "#4f52e8") }
                                on:mouseleave=move |ev| set_target_style(&ev, "background", "var(--accent)")
                            >
                                {move || if is_loading.get() {
                                    view! {
                                        <div style="width: 16px; height: 16px; border-radius: 50%; border: 2px solid rgba(255,255,255,0.3); border-top-color: #fff; animation: spin 0.7s linear infinite;"></div>
                                    }.into_any()
                                } else {
                                    view! {
                                        "Continue"
                                        <Icon name="ArrowRight" size=15.0 stroke_width=2.5 />
                                    }.into_any()
                                }}
                            </button>
                        </form>

                        <p style="margin-top: 24px; text-align: center; font-family: var(--font-ui); font-size: 11px; color: var(--text-muted);">
                            "Password-protected · TLS encrypted"
                        </p>
                    </div>
                </div>
            </div>

            <style>{KEYFRAMES}</style>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pill_texts() {
        assert_eq!(BackendStatus::Online.pill().3, "Backend Online");
        assert_eq!(BackendStatus::Offline.pill().3, "Backend Offline");
        assert_eq!(BackendStatus::Checking.pill().3, "Checking...");
        assert_eq!(BackendStatus::Offline.pill().2, "var(--danger)");
    }
}
