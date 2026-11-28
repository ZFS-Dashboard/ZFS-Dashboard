//! Settings page (port of the old `components/Settings.tsx`).

mod custom_tabs;
mod logic;

use crate::components::common::ConfirmDialog;
use crate::dom::{ls_get, ls_set, set_target_styles};
use crate::icons::Icon;
use crate::js::Jv;
use crate::state::{use_app, use_is_mobile};
use crate::theme::{get_accent_color, set_accent_color, ACCENT_PRESETS, DEFAULT_ACCENT};
use custom_tabs::CustomTabsTab;
use leptos::prelude::*;
use leptos::task::spawn_local;
use logic::{
    clamp_github_hours, initial_default_pool, is_partial_hex, password_change_error,
    password_strength, tab_def, visible_tabs, Tab,
};
use serde_json::Value;
use std::time::Duration;
use web_sys::{FocusEvent, KeyboardEvent};

/* ── Shared styles ── */

pub(crate) const INPUT_STYLE: &str = "height: 40px; padding: 0 12px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); color: var(--text-primary); font-family: var(--font-ui); font-size: 14px; outline: none; box-sizing: border-box; transition: border-color 0.12s;";

pub(crate) const LABEL_STYLE: &str = "display: block; font-family: var(--font-ui); font-size: 11px; font-weight: 500; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.08em; margin-bottom: 8px;";

const INFO_CARD_STYLE: &str = "display: flex; gap: 12px; padding: 14px 16px; background: rgba(99,179,237,0.06); border: 1px solid rgba(99,179,237,0.18); border-radius: var(--radius);";

/* ── Toasts (page-local, like the old ToastContainer) ── */

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToastKind {
    Success,
    Error,
}

/// `addToast(msg, type)`
pub(crate) type AddToast = Callback<(String, ToastKind)>;

#[derive(Clone)]
struct ToastEntry {
    id: u64,
    msg: String,
    kind: ToastKind,
}

#[component]
fn ToastItem(
    entry: ToastEntry,
    #[prop(into)] on_close: Callback<()>,
    render_tick: RwSignal<u64>,
) -> impl IntoView {
    // The old ToastItem re-armed its 5 s timer on every re-render of the
    // Settings page (its `onClose` prop was a new closure each time), so a
    // toast only auto-dismissed after 5 s without re-renders. `render_tick`
    // mirrors those re-renders.
    let handle = StoredValue::new(None::<TimeoutHandle>);
    Effect::new(move |_| {
        render_tick.track();
        if let Some(h) = handle.get_value() {
            h.clear();
        }
        let h = set_timeout_with_handle(move || on_close.run(()), Duration::from_millis(5000)).ok();
        handle.set_value(h);
    });
    on_cleanup(move || {
        if let Some(h) = handle.get_value() {
            h.clear();
        }
    });
    let ok = entry.kind == ToastKind::Success;
    let col = if ok {
        "var(--success)"
    } else {
        "var(--danger)"
    };
    let dim = if ok {
        "var(--success-dim)"
    } else {
        "var(--danger-dim)"
    };
    let bdr = if ok {
        "rgba(34,197,94,0.25)"
    } else {
        "rgba(239,68,68,0.25)"
    };
    view! {
        <div style=format!("display: flex; align-items: center; gap: 10px; padding: 10px 18px; border-radius: var(--radius-lg); border: 1px solid {bdr}; background: {dim}; color: {col}; box-shadow: 0 8px 32px rgba(0,0,0,0.4); font-family: var(--font-ui); font-size: 13px; font-weight: 600; min-width: 260px; animation: toastSlideIn 0.2s ease;")>
            <Icon name=if ok { "CheckCircle" } else { "XCircle" } size=15.0 />
            {entry.msg}
            <button
                on:click=move |_| on_close.run(())
                style=format!("margin-left: 6px; background: none; border: none; cursor: pointer; color: {col}; opacity: 0.6; font-size: 16px; line-height: 1;")
            >
                "×"
            </button>
        </div>
    }
}

#[component]
fn ToastContainer(toasts: RwSignal<Vec<ToastEntry>>, render_tick: RwSignal<u64>) -> impl IntoView {
    let has = Memo::new(move |_| toasts.with(|t| !t.is_empty()));
    move || {
        has.get().then(|| {
            view! {
                <style>"@keyframes toastSlideIn { from { opacity: 0; transform: translateX(24px); } to { opacity: 1; transform: translateX(0); } }"</style>
                <div style="position: fixed; top: 70px; right: 16px; z-index: 9999; display: flex; flex-direction: column; gap: 8px;">
                    <For
                        each=move || toasts.get()
                        key=|t| t.id
                        children=move |t| {
                            let id = t.id;
                            view! {
                                <ToastItem
                                    entry=t
                                    render_tick=render_tick
                                    on_close=move |_| toasts.update(|v| v.retain(|x| x.id != id))
                                />
                            }
                        }
                    />
                </div>
            }
        })
    }
}

/* ── Shared row layout ── */

#[component]
fn SettingRow(
    #[prop(into)] label: String,
    #[prop(into, optional)] description: Option<String>,
    children: Children,
) -> impl IntoView {
    view! {
        <div style="display: flex; align-items: center; justify-content: space-between; gap: 24px; padding: 16px 0; border-bottom: 1px solid var(--border-subtle);">
            <div style="min-width: 0px;">
                <div style="font-family: var(--font-ui); font-size: 13px; font-weight: 500; color: var(--text-primary);">{label}</div>
                {description.filter(|d| !d.is_empty()).map(|d| view! {
                    <div style="font-family: var(--font-ui); font-size: 12px; color: var(--text-muted); margin-top: 3px; line-height: 1.4;">{d}</div>
                })}
            </div>
            <div style="flex-shrink: 0;">{children()}</div>
        </div>
    }
}

#[component]
fn Toggle(
    #[prop(into)] value: Signal<bool>,
    #[prop(into)] on_change: Callback<bool>,
    #[prop(into, optional)] disabled: Signal<bool>,
) -> impl IntoView {
    view! {
        <button
            on:click=move |_| if !disabled.get_untracked() { on_change.run(!value.get_untracked()) }
            disabled=move || disabled.get()
            style=move || {
                let v = value.get();
                let d = disabled.get();
                format!(
                    "width: 44px; height: 22px; border-radius: 11px; flex-shrink: 0; background: {}; border: 1px solid {}; position: relative; cursor: {}; transition: all 0.2s; opacity: {};",
                    if v { "var(--success)" } else { "var(--bg-elevated)" },
                    if v { "var(--success)" } else { "var(--border)" },
                    if d { "not-allowed" } else { "pointer" },
                    if d { "0.5" } else { "1" },
                )
            }
        >
            <div style=move || format!(
                "position: absolute; top: 2px; left: {}px; width: 16px; height: 16px; border-radius: 8px; background: rgb(255, 255, 255); transition: left 0.2s;",
                if value.get() { 22 } else { 2 }
            ) />
        </button>
    }
}

fn focus_in(ev: &FocusEvent) {
    set_target_styles(
        ev,
        &[
            ("border-color", "var(--accent)"),
            ("box-shadow", "0 0 0 3px var(--accent-dim)"),
        ],
    );
}

fn focus_out(ev: &FocusEvent) {
    set_target_styles(
        ev,
        &[("border-color", "var(--border)"), ("box-shadow", "none")],
    );
}

/// Keep a controlled input's DOM value in sync when the state did not change
/// (React re-applies `value` after a rejected/normalized edit).
fn force_input_value(ev: &web_sys::Event, value: &str) {
    use wasm_bindgen::JsCast;
    if let Some(input) = ev
        .target()
        .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
    {
        if input.value() != value {
            input.set_value(value);
        }
    }
}

fn err_or(e: String, fallback: &str) -> String {
    if e.is_empty() {
        fallback.to_string()
    } else {
        e
    }
}

/* ── Security tab ── */

#[component]
fn SecurityTab(#[prop(into)] on_success: Callback<()>) -> impl IntoView {
    let current = RwSignal::new(String::new());
    let next = RwSignal::new(String::new());
    let confirm = RwSignal::new(String::new());
    let show_current = RwSignal::new(false);
    let show_new = RwSignal::new(false);
    let loading = RwSignal::new(false);
    let error = RwSignal::new(String::new());

    let strength = Memo::new(move |_| next.with(|n| password_strength(n)));
    let submit_disabled = move || {
        loading.get()
            || current.with(|c| c.is_empty())
            || next.with(|n| n.is_empty())
            || confirm.with(|c| c.is_empty())
            || next.get() != confirm.get()
    };
    // Only re-applied when the value changes, so the focus border survives typing.
    let confirm_border = Memo::new(move |_| {
        let c = confirm.get();
        if !c.is_empty() && c != next.get() {
            "rgba(239,68,68,0.5)"
        } else {
            "var(--border)"
        }
    });

    let on_submit = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        error.set(String::new());
        let (cur, nx, cf) = (
            current.get_untracked(),
            next.get_untracked(),
            confirm.get_untracked(),
        );
        if let Some(msg) = password_change_error(&nx, &cf) {
            error.set(msg.to_string());
            return;
        }
        loading.set(true);
        spawn_local(async move {
            match crate::api::change_password(&cur, &nx, &cf).await {
                Ok(_) => {
                    current.set(String::new());
                    next.set(String::new());
                    confirm.set(String::new());
                    on_success.run(());
                }
                Err(e) => error.set(err_or(e, "Failed to change password")),
            }
            loading.set(false);
        });
    };

    let eye_btn = move |shown: RwSignal<bool>| {
        view! {
            <button
                type="button"
                on:click=move |_| shown.update(|v| *v = !*v)
                style="position: absolute; right: 10px; top: 50%; transform: translateY(-50%); background: none; border: none; cursor: pointer; color: var(--text-muted);"
            >
                <Icon name=Signal::derive(move || if shown.get() { "EyeOff".to_string() } else { "Eye".to_string() }) size=14.0 />
            </button>
        }
    };

    view! {
        <div style="display: flex; flex-direction: column; gap: 24px;">
            // Info card
            <div style=INFO_CARD_STYLE>
                <Icon name="Shield" size=16.0 style="color: var(--accent); flex-shrink: 0; margin-top: 1px;" />
                <p style="font-size: 12px; color: var(--text-secondary); margin: 0px; line-height: 1.6;">
                    "Use a password of at least "
                    <strong style="color: var(--text-primary);">"12 characters"</strong>
                    " with a mix of uppercase, lowercase, numbers, and symbols for best security."
                </p>
            </div>

            <form on:submit=on_submit style="display: flex; flex-direction: column; gap: 0px;">
                <SettingRow label="Current Password">
                    <div style="position: relative;">
                        <input
                            type=move || if show_current.get() { "text" } else { "password" }
                            prop:value=move || current.get()
                            on:input=move |ev| current.set(event_target_value(&ev))
                            style=format!("{INPUT_STYLE} width: 280px; padding-right: 44px;")
                            placeholder="Current password"
                            on:focus=move |ev| focus_in(&ev)
                            on:blur=move |ev| focus_out(&ev)
                        />
                        {eye_btn(show_current)}
                    </div>
                </SettingRow>

                <SettingRow label="New Password" description="Minimum 12 characters">
                    <div>
                        <div style=move || format!("position: relative; margin-bottom: {}px;", if strength.with(|s| s.is_some()) { 8 } else { 0 })>
                            <input
                                type=move || if show_new.get() { "text" } else { "password" }
                                prop:value=move || next.get()
                                on:input=move |ev| next.set(event_target_value(&ev))
                                style=format!("{INPUT_STYLE} width: 280px; padding-right: 44px;")
                                placeholder="New password"
                                on:focus=move |ev| focus_in(&ev)
                                on:blur=move |ev| focus_out(&ev)
                            />
                            {eye_btn(show_new)}
                        </div>
                        {move || strength.get().map(|(label, color, pct)| view! {
                            <div>
                                <div style="height: 3px; background: var(--bg-elevated); border-radius: 9999px; overflow: hidden; margin-bottom: 4px; width: 280px;">
                                    <div style=format!("height: 100%; width: {pct}%; background: {color}; border-radius: 9999px; transition: all 0.3s;") />
                                </div>
                                <span style=format!("font-family: var(--font-ui); font-size: 11px; color: {color};")>{label}</span>
                            </div>
                        })}
                    </div>
                </SettingRow>

                <SettingRow label="Confirm New Password">
                    <input
                        type="password"
                        prop:value=move || confirm.get()
                        on:input=move |ev| confirm.set(event_target_value(&ev))
                        style=format!("{INPUT_STYLE} width: 280px;")
                        style:border-color=move || confirm_border.get()
                        placeholder="Repeat new password"
                        on:focus=move |ev| focus_in(&ev)
                        on:blur=move |ev| focus_out(&ev)
                    />
                </SettingRow>

                {move || {
                    let e = error.get();
                    (!e.is_empty()).then(|| view! {
                        <div style="margin: 12px 0; padding: 10px 14px; border-radius: var(--radius); background: var(--danger-dim); border: 1px solid rgba(239,68,68,0.25); color: var(--danger); font-size: 13px; font-family: var(--font-ui);">
                            {e}
                        </div>
                    })
                }}

                <div style="padding-top: 20px;">
                    <button
                        type="submit"
                        disabled=submit_disabled
                        class="btn btn-primary"
                        style=move || format!("height: 40px; font-size: 14px; padding: 0 24px; opacity: {};", if submit_disabled() { "0.5" } else { "1" })
                    >
                        {move || if loading.get() { "Updating…" } else { "Update Password" }}
                    </button>
                </div>
            </form>
        </div>
    }
}

/* ── Modules tab ── */

#[component]
fn ModulesTab() -> impl IntoView {
    let github_hours = RwSignal::new(6.0_f64);
    let github_saving = RwSignal::new(false);
    let github_saved = RwSignal::new(false);

    let github_token = RwSignal::new(String::new());
    let token_configured = RwSignal::new(false);
    let token_saving = RwSignal::new(false);
    let token_saved = RwSignal::new(false);

    spawn_local(async move {
        if let Ok(r) = crate::api::get_github_interval().await {
            github_hours.set(r.n("hours"));
        }
    });
    spawn_local(async move {
        if let Ok(r) = crate::api::get_github_token().await {
            token_configured.set(r.t("configured"));
        }
    });

    let save_interval = move || {
        github_saving.set(true);
        github_saved.set(false);
        spawn_local(async move {
            if let Ok(r) = crate::api::set_github_interval(github_hours.get_untracked()).await {
                github_hours.set(r.n("hours"));
                github_saved.set(true);
                set_timeout(move || github_saved.set(false), Duration::from_millis(3000));
            }
            github_saving.set(false);
        });
    };

    // `token` is passed explicitly: the old "Remove" handler called
    // saveGithubToken() right after setGithubToken(''), so it sent the value
    // the closure captured (the current input), not ''.
    let save_token = move |token: String| {
        token_saving.set(true);
        token_saved.set(false);
        spawn_local(async move {
            if let Ok(r) = crate::api::set_github_token(&token).await {
                token_configured.set(r.t("configured"));
                github_token.set(String::new());
                token_saved.set(true);
                set_timeout(move || token_saved.set(false), Duration::from_millis(3000));
            }
            token_saving.set(false);
        });
    };

    let token_disabled = move || {
        token_saving.get() || (github_token.with(|t| t.is_empty()) && !token_configured.get())
    };

    view! {
        <div style="display: flex; flex-direction: column; gap: 24px;">
            // Module update check
            <div>
                <div style="display: flex; align-items: center; gap: 10px; margin-bottom: 12px;">
                    <Icon name="RefreshCw" size=16.0 style="color: var(--accent);" />
                    <div>
                        <div style="font-family: var(--font-ui); font-size: 14px; font-weight: 700; color: var(--text-primary);">
                            "Module Update Check"
                        </div>
                        <div style="font-family: var(--font-ui); font-size: 12px; color: var(--text-muted); margin-top: 2px;">
                            "How often the background job fetches latest releases from GitHub for all modules. Page loads never call GitHub — they read from cache only."
                        </div>
                    </div>
                </div>

                <div style="display: flex; align-items: center; gap: 12px; flex-wrap: wrap;">
                    <label style=LABEL_STYLE>"Every"</label>
                    <input
                        type="number"
                        min="1"
                        max="168"
                        prop:value=move || crate::format::fmt_num(github_hours.get())
                        on:input=move |ev| {
                            let v = clamp_github_hours(&event_target_value(&ev));
                            github_hours.set(v);
                            force_input_value(&ev, &crate::format::fmt_num(v));
                        }
                        style=format!("{INPUT_STYLE} width: 80px;")
                    />
                    <span style="font-family: var(--font-ui); font-size: 13px; color: var(--text-secondary);">
                        {move || if github_hours.get() == 1.0 { "hour" } else { "hours" }}
                    </span>
                    <button
                        on:click=move |_| save_interval()
                        disabled=move || github_saving.get()
                        class="btn btn-primary"
                        style=move || format!("height: 36px; font-size: 13px; padding: 0 18px; opacity: {}; display: flex; align-items: center; gap: 6px;", if github_saving.get() { "0.6" } else { "1" })
                    >
                        {move || if github_saving.get() { "Saving…" } else if github_saved.get() { "Saved!" } else { "Save" }}
                    </button>
                </div>
                <p style="font-family: var(--font-ui); font-size: 11px; color: var(--text-muted); margin: 8px 0 0; line-height: 1.4;">
                    "Range: 1–168 hours. Lower values mean faster update detection but more GitHub API calls (rate limit: 60/hour unauthenticated)."
                </p>
            </div>

            // GitHub token
            <div style="padding-top: 8px; border-top: 1px solid var(--border);">
                <div style="display: flex; align-items: center; gap: 10px; margin-bottom: 12px;">
                    <Icon name="Key" size=16.0 style="color: var(--accent);" />
                    <div>
                        <div style="font-family: var(--font-ui); font-size: 14px; font-weight: 700; color: var(--text-primary);">
                            "GitHub Token"
                        </div>
                        <div style="font-family: var(--font-ui); font-size: 12px; color: var(--text-muted); margin-top: 2px;">
                            "Personal Access Token for GitHub API auth. Increases rate limit from 60 to 5000 req/hour and enables private repo modules."
                        </div>
                    </div>
                </div>

                {move || token_saved.get().then(|| view! {
                    <div style="display: flex; align-items: center; gap: 8px; margin-bottom: 10px; padding: 8px 12px; background: rgba(34,197,94,0.1); border: 1px solid rgba(34,197,94,0.3); border-radius: var(--radius);">
                        <Icon name="CheckCircle" size=14.0 style="color: var(--green);" />
                        <span style="font-family: var(--font-ui); font-size: 12px; color: var(--text-secondary);">"Token saved."</span>
                    </div>
                })}

                // Status indicator: shows whether a token is configured
                {move || {
                    let ok = token_configured.get();
                    view! {
                        <div style=format!(
                            "display: flex; align-items: center; gap: 8px; margin-bottom: 10px; padding: 8px 12px; background: {}; border: 1px solid {}; border-radius: var(--radius);",
                            if ok { "rgba(34,197,94,0.06)" } else { "rgba(239,68,68,0.06)" },
                            if ok { "rgba(34,197,94,0.2)" } else { "rgba(239,68,68,0.2)" },
                        )>
                            {if ok {
                                view! { <Icon name="CheckCircle" size=14.0 style="color: var(--success);" /> }
                            } else {
                                view! { <Icon name="XCircle" size=14.0 style="color: var(--danger);" /> }
                            }}
                            <span style="font-family: var(--font-ui); font-size: 12px; color: var(--text-secondary);">
                                {if ok { "Token configured" } else { "No token configured" }}
                            </span>
                        </div>
                    }
                }}

                <div style="display: flex; align-items: center; gap: 12px; flex-wrap: wrap;">
                    <input
                        type="password"
                        prop:value=move || github_token.get()
                        on:input=move |ev| github_token.set(event_target_value(&ev))
                        placeholder=move || if token_configured.get() { "Enter new token to replace…" } else { "ghp_xxxxxxxxxxxx…" }
                        style=format!("{INPUT_STYLE} flex: 1; min-width: 250px; font-family: var(--font-mono); font-size: 12px;")
                    />
                    <button
                        on:click=move |_| save_token(github_token.get_untracked())
                        disabled=token_disabled
                        class="btn btn-primary"
                        style=move || format!("height: 36px; font-size: 13px; padding: 0 18px; opacity: {}; display: flex; align-items: center; gap: 6px;", if token_disabled() { "0.6" } else { "1" })
                    >
                        {move || if token_saving.get() { "Saving…" } else if token_configured.get() { "Replace" } else { "Save" }}
                    </button>
                    {move || token_configured.get().then(|| view! {
                        <button
                            on:click=move |_| {
                                let captured = github_token.get_untracked();
                                github_token.set(String::new());
                                save_token(captured);
                            }
                            disabled=move || token_saving.get()
                            class="btn btn-secondary"
                            style="height: 36px; font-size: 13px; padding: 0 18px; color: var(--danger);"
                        >
                            "Remove"
                        </button>
                    })}
                </div>
                <p style="font-family: var(--font-ui); font-size: 11px; color: var(--text-muted); margin: 8px 0 0; line-height: 1.4;">
                    "Create a token at GitHub → Settings → Developer settings → Personal access tokens → Fine-grained tokens. Needs "
                    <code style="font-family: var(--font-mono);">"repo"</code>
                    " scope for private repos, or just public read for rate limit increase."
                </p>
            </div>
        </div>
    }
}

/* ── API Keys tab ── */

#[derive(Clone)]
struct ApiKeyRow {
    id: i64,
    name: String,
    prefix: String,
    created_at: String,
    last_used_at: Option<String>,
}

impl ApiKeyRow {
    fn from_value(v: &Value) -> Self {
        Self {
            id: v.n("id") as i64,
            name: v.s("name"),
            prefix: v.s("prefix"),
            created_at: v.s("created_at"),
            last_used_at: v.os("last_used_at"),
        }
    }
}

fn format_key_date(iso: &str) -> String {
    crate::dom::locale_date_string(
        crate::dom::parse_date_ms(iso),
        Some("de-DE"),
        &[
            ("day", "2-digit"),
            ("month", "2-digit"),
            ("year", "numeric"),
        ],
    )
}

#[component]
fn ApiKeysTab(add_toast: AddToast) -> impl IntoView {
    let keys = RwSignal::new(Vec::<ApiKeyRow>::new());
    let loading = RwSignal::new(true);
    let new_key_name = RwSignal::new(String::new());
    let new_key_permission = RwSignal::new("read".to_string());
    let creating = RwSignal::new(false);
    let new_key_value = RwSignal::new(None::<String>);
    let copied = RwSignal::new(false);
    let confirm_state = RwSignal::new(None::<(i64, String)>);

    let load = move || async move {
        if let Ok(res) = crate::api::get_api_keys().await {
            keys.set(res.arr("keys").iter().map(ApiKeyRow::from_value).collect());
        }
        loading.set(false);
    };
    spawn_local(load());

    let handle_create = move || {
        let name = new_key_name.get_untracked();
        if name.trim().is_empty() {
            return;
        }
        creating.set(true);
        spawn_local(async move {
            match crate::api::create_api_key(name.trim(), &new_key_permission.get_untracked()).await
            {
                Ok(res) => {
                    new_key_value.set(res.os("key"));
                    new_key_name.set(String::new());
                    new_key_permission.set("read".into());
                    load().await;
                }
                Err(e) => add_toast.run((err_or(e, "Failed to create API key"), ToastKind::Error)),
            }
            creating.set(false);
        });
    };

    let revoke = move |id: i64, name: String| {
        spawn_local(async move {
            match crate::api::revoke_api_key(id).await {
                Ok(_) => {
                    add_toast.run((format!("Key \"{name}\" revoked"), ToastKind::Success));
                    load().await;
                }
                Err(e) => add_toast.run((err_or(e, "Failed to revoke key"), ToastKind::Error)),
            }
        });
    };

    let handle_copy = move |_| {
        let Some(v) = new_key_value.get_untracked() else {
            return;
        };
        spawn_local(async move {
            let p = crate::dom::window().navigator().clipboard().write_text(&v);
            if wasm_bindgen_futures::JsFuture::from(p).await.is_ok() {
                copied.set(true);
                set_timeout(move || copied.set(false), Duration::from_millis(2000));
            }
        });
    };

    let create_disabled = move || creating.get() || new_key_name.with(|n| n.trim().is_empty());

    view! {
        <div style="display: flex; flex-direction: column; gap: 20px;">
            // Info card
            <div style=INFO_CARD_STYLE>
                <Icon name="Key" size=16.0 style="color: var(--accent); flex-shrink: 0; margin-top: 1px;" />
                <p style="font-size: 12px; color: var(--text-secondary); margin: 0px; line-height: 1.6;">
                    "API keys grant programmatic access to the ZFS Dashboard API. Store them securely — they are "
                    <strong style="color: var(--text-primary);">"only shown once"</strong>
                    "."
                </p>
            </div>

            // New key created banner
            {move || new_key_value.get().map(|key| view! {
                <div style="padding: 16px; border-radius: var(--radius); background: rgba(34,197,94,0.08); border: 1px solid rgba(34,197,94,0.25);">
                    <p style="font-family: var(--font-ui); font-size: 13px; font-weight: 600; color: var(--success); margin-bottom: 10px;">
                        "Key created — copy it now, it will not be shown again"
                    </p>
                    <div style="display: flex; align-items: center; gap: 10px;">
                        <code style="flex: 1; font-family: var(--font-mono); font-size: 12px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); padding: 8px 12px; color: var(--success); word-break: break-all;">
                            {key}
                        </code>
                        <button on:click=handle_copy class="btn btn-secondary" style="flex-shrink: 0;">
                            <Icon name="Copy" size=13.0 />
                            " "
                            {move || if copied.get() { "Copied!" } else { "Copy" }}
                        </button>
                    </div>
                    <button
                        on:click=move |_| new_key_value.set(None)
                        style="margin-top: 10px; background: none; border: none; cursor: pointer; font-size: 12px; color: var(--text-muted); font-family: var(--font-ui);"
                    >
                        "Dismiss"
                    </button>
                </div>
            })}

            // Create new key
            <div>
                <label style=LABEL_STYLE>"Create New Key"</label>
                <div style="display: flex; gap: 8px;">
                    <input
                        type="text"
                        prop:value=move || new_key_name.get()
                        on:input=move |ev| new_key_name.set(event_target_value(&ev))
                        placeholder="Key name (e.g. ci-deploy)"
                        style=format!("{INPUT_STYLE} flex: 1;")
                        on:keydown=move |e: KeyboardEvent| if e.key() == "Enter" { handle_create() }
                        on:focus=move |ev| focus_in(&ev)
                        on:blur=move |ev| focus_out(&ev)
                    />
                    <select
                        prop:value=move || new_key_permission.get()
                        on:change=move |ev| new_key_permission.set(event_target_value(&ev))
                        style=format!("{INPUT_STYLE} width: 140px; cursor: pointer;")
                    >
                        {[("read", "Read only"), ("readwrite", "Read / Write"), ("admin", "Admin")]
                            .into_iter()
                            .map(|(v, l)| view! {
                                <option value=v prop:selected=move || new_key_permission.get() == v>{l}</option>
                            })
                            .collect_view()}
                    </select>
                    <button
                        on:click=move |_| handle_create()
                        disabled=create_disabled
                        class="btn btn-primary"
                        style=move || format!("flex-shrink: 0; height: 40px; opacity: {};", if create_disabled() { "0.5" } else { "1" })
                    >
                        <Icon name="Plus" size=14.0 />
                        " "
                        {move || if creating.get() { "Creating…" } else { "Create Key" }}
                    </button>
                </div>
            </div>

            // Keys list
            {move || {
                if loading.get() {
                    view! {
                        <div style="height: 80px; display: flex; align-items: center; justify-content: center;">
                            <span style="font-size: 13px; color: var(--text-muted); font-family: var(--font-ui);">"Loading…"</span>
                        </div>
                    }
                    .into_any()
                } else if keys.with(|k| k.is_empty()) {
                    view! {
                        <div style="padding: 40px 0; text-align: center; border: 1px dashed var(--border); border-radius: var(--radius);">
                            <Icon name="Key" size=28.0 style="color: var(--text-muted); margin: 0 auto 12px; opacity: 0.4;" />
                            <p style="font-family: var(--font-ui); font-size: 13px; color: var(--text-muted);">"No API keys yet"</p>
                        </div>
                    }
                    .into_any()
                } else {
                    view! {
                        <div style="display: flex; flex-direction: column; gap: 8px;">
                            {keys.get().into_iter().map(|k| {
                                let (id, name) = (k.id, k.name.clone());
                                view! {
                                    <div style="display: flex; align-items: center; gap: 14px; padding: 12px 16px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius);">
                                        <Icon name="Key" size=14.0 style="color: var(--text-muted); flex-shrink: 0;" />
                                        <div style="flex: 1; min-width: 0px;">
                                            <div style="display: flex; align-items: center; gap: 8px; margin-bottom: 3px;">
                                                <span style="font-family: var(--font-ui); font-size: 13px; color: var(--text-primary); font-weight: 600;">{k.name.clone()}</span>
                                            </div>
                                            <div style="display: flex; gap: 14px; font-size: 11px; color: var(--text-muted); font-family: var(--font-mono);">
                                                <span>"prefix: "<span style="color: var(--text-secondary);">{format!("{}…", k.prefix)}</span></span>
                                                <span>{format!("created: {}", format_key_date(&k.created_at))}</span>
                                                {k.last_used_at.as_ref().map(|u| view! { <span>{format!("used: {}", format_key_date(u))}</span> })}
                                            </div>
                                        </div>
                                        <button
                                            class="btn btn-secondary"
                                            style="height: 28px; padding: 0 10px; font-size: 11px; color: var(--danger); border-color: rgba(239,68,68,0.3); flex-shrink: 0;"
                                            on:click=move |_| confirm_state.set(Some((id, name.clone())))
                                        >
                                            <Icon name="Trash2" size=11.0 />
                                            " Revoke"
                                        </button>
                                    </div>
                                }
                            }).collect_view()}
                        </div>
                    }
                    .into_any()
                }
            }}

            {move || confirm_state.get().map(|(id, name)| {
                let n2 = name.clone();
                view! {
                    <ConfirmDialog
                        title="Revoke API Key".to_string()
                        message=format!("Revoke \"{name}\"? Any integrations using this key will immediately lose access.")
                        confirm_label="Revoke".to_string()
                        variant="danger".to_string()
                        on_confirm=Callback::new(move |_| {
                            confirm_state.set(None);
                            revoke(id, n2.clone());
                        })
                        on_cancel=Callback::new(move |_| confirm_state.set(None))
                    />
                }
            })}
        </div>
    }
}

/* ── Appearance tab ── */

#[component]
fn AppearanceTab() -> impl IntoView {
    let anim_enabled = RwSignal::new(ls_get("page_animations").as_deref() != Some("false"));
    let accent = RwSignal::new(get_accent_color());
    let advanced = RwSignal::new(false);
    let advanced_loading = RwSignal::new(false);

    spawn_local(async move {
        if let Ok(r) = crate::api::get_advanced_mode().await {
            advanced.set(r.t("enabled"));
        }
    });

    let toggle_anim = move |_| {
        let next = !anim_enabled.get_untracked();
        anim_enabled.set(next);
        ls_set("page_animations", if next { "true" } else { "false" });
    };

    let color_change = move |hex: String| {
        accent.set(hex.clone());
        spawn_local(async move { set_accent_color(&hex).await });
    };

    let toggle_advanced = move |_| {
        advanced_loading.set(true);
        let next = !advanced.get_untracked();
        spawn_local(async move {
            match crate::api::set_advanced_mode(next).await {
                Ok(_) => {
                    advanced.set(next);
                    // Force sidebar reload by dispatching the nav update event
                    crate::dom::dispatch_window_event(crate::nav_storage::NAV_UPDATED_EVENT);
                }
                Err(e) => {
                    crate::dom::console_error(&format!("Failed to toggle advanced mode: {e}"))
                }
            }
            advanced_loading.set(false);
        });
    };

    let is_selected = move |c: &str| accent.with(|a| a.to_lowercase() == c.to_lowercase());

    view! {
        <div>
            <SettingRow label="Page transition animations" description="Slide-in animation when switching between pages">
                <Toggle value=anim_enabled on_change=toggle_anim />
            </SettingRow>

            // Advanced mode toggle
            <div style="padding-top: 16px; border-top: 1px solid var(--border-subtle); margin-bottom: 16px;">
                <SettingRow
                    label="Advanced mode"
                    description="Show File System and Database tools in the sidebar for debugging. Off by default."
                >
                    <Toggle value=advanced on_change=toggle_advanced disabled=advanced_loading />
                </SettingRow>
            </div>

            // Accent color picker
            <div style="padding-top: 16px; border-top: 1px solid var(--border-subtle);">
                <div style="display: flex; align-items: center; gap: 10px; margin-bottom: 14px;">
                    <Icon name="Palette" size=16.0 style="color: var(--accent);" />
                    <div>
                        <div style="font-family: var(--font-ui); font-size: 13px; font-weight: 500; color: var(--text-primary);">
                            "Accent Color"
                        </div>
                        <div style="font-family: var(--font-ui); font-size: 12px; color: var(--text-muted); margin-top: 2px;">
                            "Base color for buttons, links, highlights. Applied live and saved across devices."
                        </div>
                    </div>
                </div>

                // Preset swatches
                <div style="display: flex; flex-wrap: wrap; gap: 10px; margin-bottom: 14px;">
                    {ACCENT_PRESETS.into_iter().map(|color| view! {
                        <button
                            on:click=move |_| color_change(color.to_string())
                            style=move || {
                                let sel = is_selected(color);
                                format!(
                                    "width: 36px; height: 36px; border-radius: var(--radius); background: {color}; border: {}; cursor: pointer; transition: border 0.15s, transform 0.15s; transform: {};",
                                    if sel { "3px solid var(--text-primary)" } else { "2px solid var(--border)" },
                                    if sel { "scale(1.1)" } else { "scale(1)" },
                                )
                            }
                            title=color
                        />
                    }).collect_view()}
                </div>

                // Custom color input
                <div style="display: flex; align-items: center; gap: 10px;">
                    <input
                        type="color"
                        prop:value=move || accent.get()
                        on:input=move |ev| color_change(event_target_value(&ev))
                        style="width: 40px; height: 36px; border: 1px solid var(--border); border-radius: var(--radius); cursor: pointer; background: none; padding: 2px;"
                    />
                    <input
                        type="text"
                        prop:value=move || accent.get()
                        on:input=move |ev| {
                            let v = event_target_value(&ev);
                            if is_partial_hex(&v) {
                                accent.set(v.clone());
                                if v.len() == 7 {
                                    spawn_local(async move { set_accent_color(&v).await });
                                }
                            } else {
                                // Controlled input: reject the edit.
                                force_input_value(&ev, &accent.get_untracked());
                            }
                        }
                        style=format!("{INPUT_STYLE} width: 120px; font-family: var(--font-mono); font-size: 13px;")
                    />
                    <button
                        on:click=move |_| color_change(DEFAULT_ACCENT.to_string())
                        class="btn btn-secondary"
                        style="height: 36px; font-size: 12px; padding: 0 14px;"
                    >
                        "Reset"
                    </button>
                </div>
            </div>
        </div>
    }
}

/* ── General tab ── */

#[component]
fn GeneralTab() -> impl IntoView {
    let app = use_app();
    let pool_names = Memo::new(move |_| {
        app.pools
            .with(|p| p.iter().map(|p| p.name.clone()).collect::<Vec<_>>())
    });
    let default_pool = RwSignal::new(initial_default_pool(
        &app.selected_pool.get_untracked(),
        ls_get("zfs_default_pool").as_deref(),
        &pool_names.get_untracked(),
    ));
    Effect::new(move |_| {
        let sel = app.selected_pool.get();
        if !sel.is_empty() && sel != default_pool.get_untracked() {
            default_pool.set(sel);
        }
    });

    let handle_change = move |name: String| {
        default_pool.set(name.clone());
        ls_set("zfs_default_pool", &name);
        app.select_pool(&name);
    };

    view! {
        <div>
            <SettingRow label="Default Pool" description="Pre-selected pool on Dashboard and Performance">
                <select
                    prop:value=move || default_pool.get()
                    on:change=move |ev| handle_change(event_target_value(&ev))
                    style=format!("{INPUT_STYLE} height: 36px; width: 200px; cursor: pointer;")
                >
                    <For
                        each=move || pool_names.get()
                        key=|n| n.clone()
                        children=move |n| {
                            let n2 = n.clone();
                            view! {
                                <option value=n.clone() prop:selected=move || default_pool.get() == n2>{n.clone()}</option>
                            }
                        }
                    />
                </select>
            </SettingRow>
        </div>
    }
}

/* ── Main Settings page ── */

#[component]
pub fn Settings() -> impl IntoView {
    let app = use_app();
    let is_mobile = use_is_mobile();
    let toasts = RwSignal::new(Vec::<ToastEntry>::new());
    let toast_counter = StoredValue::new(0_u64);
    let active_tab = RwSignal::new(Tab::Security);
    let multi_pool = Memo::new(move |_| app.pools.with(|p| p.len() > 1));

    let add_toast: AddToast = Callback::new(move |(msg, kind): (String, ToastKind)| {
        toast_counter.update_value(|c| *c += 1);
        let id = toast_counter.get_value();
        toasts.update(|t| t.push(ToastEntry { id, msg, kind }));
    });

    // Changes that re-rendered the old Settings component (App state passed
    // down as props, live metrics every second, own state).
    let render_tick = RwSignal::new(0_u64);
    Effect::new(move |_| {
        app.live_metrics.track();
        app.stats.track();
        app.system_stats.track();
        app.health_data.track();
        app.pools.track();
        app.datasets.track();
        app.snapshots.track();
        app.logs.track();
        app.sys_notifications.track();
        app.loading.track();
        app.selected_pool.track();
        app.is_default_password.track();
        toasts.track();
        active_tab.track();
        is_mobile.track();
        render_tick.update(|t| *t += 1);
    });

    let password_changed = Callback::new(move |_| {
        add_toast.run(("Password updated successfully".into(), ToastKind::Success));
        app.is_default_password.set(false);
    });

    let sidebar = move || {
        let mobile = is_mobile.get();
        let tabs = visible_tabs(if multi_pool.get() { 2 } else { 0 });
        let style = if mobile {
            "width: 100%; flex-shrink: 1; background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); overflow: hidden; display: flex;"
        } else {
            "width: 220px; flex-shrink: 0; background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); overflow: hidden;"
        };
        view! {
            <div class="settings-sidebar" style=style>
                {tabs.into_iter().map(|tab| {
                    let id = tab.id;
                    let active = move || active_tab.get() == id;
                    view! {
                        <button
                            on:click=move |_| active_tab.set(id)
                            style=move || {
                                let a = active();
                                let bg = if a { "var(--accent-dim)" } else { "transparent" };
                                let accent = if a { "var(--accent)" } else { "transparent" };
                                if mobile {
                                    format!("flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 4px; padding: 12px 8px; text-align: center; background: {bg}; border: none; border-bottom: 2px solid {accent}; cursor: pointer; transition: all 0.12s;")
                                } else {
                                    format!("width: 100%; display: flex; align-items: center; gap: 12px; padding: 14px 16px; text-align: left; background: {bg}; border: none; border-left: 3px solid {accent}; border-bottom: 1px solid var(--border); cursor: pointer; transition: all 0.12s;")
                                }
                            }
                        >
                            <span style=move || format!("color: {}; flex-shrink: 0;", if active() { "var(--accent)" } else { "var(--text-muted)" })>
                                <Icon name=tab.icon size=15.0 />
                            </span>
                            {if mobile {
                                view! {
                                    <span style=move || format!(
                                        "font-family: var(--font-ui); font-size: 10px; font-weight: {}; color: {};",
                                        if active() { 600 } else { 400 },
                                        if active() { "var(--accent)" } else { "var(--text-muted)" },
                                    )>{tab.label}</span>
                                }.into_any()
                            } else {
                                view! {
                                    <div>
                                        <div style=move || format!(
                                            "font-family: var(--font-ui); font-size: 13px; font-weight: {}; color: {};",
                                            if active() { 600 } else { 400 },
                                            if active() { "var(--accent)" } else { "var(--text-primary)" },
                                        )>{tab.label}</div>
                                        <div style="font-family: var(--font-ui); font-size: 11px; color: var(--text-muted); margin-top: 1px;">{tab.desc}</div>
                                    </div>
                                }.into_any()
                            }}
                        </button>
                    }
                }).collect_view()}
            </div>
        }
    };

    let content = move || match active_tab.get() {
        Tab::Security => view! { <SecurityTab on_success=password_changed /> }.into_any(),
        Tab::Modules => view! { <ModulesTab /> }.into_any(),
        Tab::Api => view! { <ApiKeysTab add_toast=add_toast /> }.into_any(),
        Tab::CustomTabs => view! { <CustomTabsTab add_toast=add_toast /> }.into_any(),
        Tab::Appearance => view! { <AppearanceTab /> }.into_any(),
        Tab::General => {
            if multi_pool.get() {
                view! { <GeneralTab /> }.into_any()
            } else {
                ().into_any()
            }
        }
    };

    view! {
        <div style="padding-bottom: 48px;">
            <ToastContainer toasts=toasts render_tick=render_tick />

            // Page header
            <div style="margin-bottom: 28px;">
                <h1 style="font-family: var(--font-ui); font-size: 20px; font-weight: 700; color: var(--text-primary); letter-spacing: -0.02em; margin-bottom: 4px;">"Settings"</h1>
                <p style="font-family: var(--font-ui); font-size: 13px; color: var(--text-muted);">
                    "Manage security, API access, and interface preferences"
                </p>
            </div>

            // Layout: sidebar + content
            <div class="settings-layout" style="display: flex; gap: 24px; align-items: flex-start;">
                // Sidebar nav — horizontal tab bar on mobile, vertical sidebar on desktop
                {sidebar}

                // Content area
                <div style=move || format!(
                    "flex: 1; min-width: 0px; background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); padding: {}px;",
                    if is_mobile.get() { 16 } else { 28 }
                )>
                    // Section title
                    <div style="display: flex; align-items: center; gap: 10px; margin-bottom: 24px; padding-bottom: 16px; border-bottom: 1px solid var(--border);">
                        <div style="width: 36px; height: 36px; border-radius: var(--radius); background: rgba(99,179,237,0.1); border: 1px solid rgba(99,179,237,0.2); display: flex; align-items: center; justify-content: center; color: var(--accent);">
                            <Icon name=Signal::derive(move || tab_def(active_tab.get()).icon.to_string()) size=15.0 />
                        </div>
                        <div>
                            <h2 style="font-family: var(--font-ui); font-size: 15px; font-weight: 700; color: var(--text-primary); margin: 0px;">
                                {move || tab_def(active_tab.get()).label}
                            </h2>
                            <p style="font-family: var(--font-ui); font-size: 12px; color: var(--text-muted); margin: 0px; margin-top: 2px;">
                                {move || tab_def(active_tab.get()).desc}
                            </p>
                        </div>
                    </div>

                    {content}
                </div>
            </div>
        </div>
    }
}
