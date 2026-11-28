//! Notifications & Integrations page (port of `pages/Notifications.tsx`).
//!
//! Diagnostic rules, delivery channels (webhook, Discord, Gotify, Telegram,
//! SMTP e-mail) and the notification history log. Like the old page, every
//! endpoint is called with a direct `fetch()` carrying
//! `Authorization: Bearer <localStorage.zfs_access_token>`.

use crate::api::{fetch_raw, response_text, TOKEN_KEY};
use crate::dom::{console_error, ls_get, set_target_styles};
use crate::icons::Icon;
use crate::js::{js_parse_float, js_parse_int, js_string, js_truthy, Jv};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::Value;
use std::cell::RefCell;

const NOTIF_INITIAL: usize = 20;
const NOTIF_MORE_BY: usize = 20;

const INPUT_STYLE: &str = "width: 100%; height: 40px; padding: 0 12px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); color: var(--text-primary); font-family: var(--font-ui); font-size: 14px; outline: none; box-sizing: border-box; transition: all 0.15s ease;";
const LABEL_STYLE: &str = "display: block; font-family: var(--font-ui); font-size: 11px; font-weight: 600; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.08em; margin-bottom: 8px;";
const PANEL_STYLE: &str = "background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); padding: 28px; display: flex; flex-direction: column;";
const PANEL_HEAD_STYLE: &str =
    "display: flex; justify-content: space-between; align-items: flex-start; margin-bottom: 20px;";
const ADD_BTN_STYLE: &str =
    "padding: 0 12px; font-size: 13px; display: flex; align-items: center; gap: 6px; height: 32px;";
const LIST_ITEM_STYLE: &str = "display: flex; justify-content: space-between; align-items: center; padding: 12px 14px; border-radius: var(--radius); background: var(--bg-elevated); border: 1px solid var(--border); margin-bottom: 8px;";
const ICON_BTN_STYLE: &str = "width: 30px; height: 30px; padding: 0; display: flex; align-items: center; justify-content: center;";
const EMPTY_STYLE: &str =
    "color: var(--text-muted); font-size: 13px; text-align: center; padding: 40px 0;";
const EMPTY_ICON_STYLE: &str = "margin: 0 auto 12px; display: block; opacity: 0.4;";
const LOG_BTN_STYLE: &str =
    "height: 32px; padding: 0 12px; font-size: 12px; display: flex; align-items: center; gap: 6px;";
const ROW_BTN_STYLE: &str = "width: 26px; height: 26px; display: flex; align-items: center; justify-content: center; background: transparent; border: 1px solid var(--border); border-radius: var(--radius-sm); cursor: pointer; color: var(--text-muted);";
const OVERLAY_STYLE: &str = "position: fixed; inset: 0; background: rgba(0,0,0,0.8); display: flex; align-items: center; justify-content: center; z-index: 1000; padding: 20px; backdrop-filter: blur(8px);";
const MODAL_CARD_STYLE: &str = "background: var(--bg-surface); padding: 28px; border-radius: var(--radius-lg); border: 1px solid var(--border); max-width: 580px; width: 100%; box-shadow: 0 20px 50px rgba(0,0,0,0.6);";
const SMALL_CARD_STYLE: &str = "background: var(--bg-surface); padding: 24px; border-radius: var(--radius-lg); border: 1px solid var(--border); max-width: 400px; width: 100%; box-shadow: 0 20px 50px rgba(0,0,0,0.6);";
const FIELD_COL_STYLE: &str = "display: flex; flex-direction: column; gap: 12px;";
const H4_STYLE: &str = "margin: 0; font-size: 16px; font-weight: 700; color: var(--text-primary);";
const DIALOG_P_STYLE: &str =
    "color: var(--text-muted); font-size: 13px; line-height: 1.5; margin: 0 0 20px 0;";

/* ── Module-level caches to persist data across mounts ── */
thread_local! {
    static NOTIFICATIONS_CACHE: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
    static CHANNELS_CACHE: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
    static RULES_CACHE: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
    static DATASETS_CACHE: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}

// ── Pure helpers ─────────────────────────────────────────────────────────────

/// Rich channel form state (`initialChannelState` of the old page).
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelForm {
    pub name: String,
    pub ctype: String,
    pub webhook_url: String,
    pub webhook_method: String,
    pub webhook_headers: String,
    pub discord_url: String,
    pub discord_username: String,
    pub discord_avatar: String,
    pub gotify_url: String,
    pub gotify_token: String,
    pub gotify_priority: String,
    pub telegram_bot_token: String,
    pub telegram_chat_id: String,
    pub email_host: String,
    pub email_port: String,
    pub email_username: String,
    pub email_password: String,
    pub email_encryption: String,
    pub email_from: String,
    pub email_to: String,
}

impl Default for ChannelForm {
    fn default() -> Self {
        Self {
            name: String::new(),
            ctype: "webhook".into(),
            webhook_url: String::new(),
            webhook_method: "POST".into(),
            webhook_headers: "{\n  \"Content-Type\": \"application/json\"\n}".into(),
            discord_url: String::new(),
            discord_username: "ZFS Dashboard".into(),
            discord_avatar: String::new(),
            gotify_url: String::new(),
            gotify_token: String::new(),
            gotify_priority: "5".into(),
            telegram_bot_token: String::new(),
            telegram_chat_id: String::new(),
            email_host: String::new(),
            email_port: "587".into(),
            email_username: String::new(),
            email_password: String::new(),
            email_encryption: "TLS".into(),
            email_from: String::new(),
            email_to: String::new(),
        }
    }
}

/// Rule form state (`newRule` of the old page).
#[derive(Clone, Debug, PartialEq)]
pub struct RuleForm {
    pub name: String,
    pub trigger_type: String,
    pub threshold_value: String,
    pub channel_ids: Vec<Value>,
    pub is_active: bool,
}

impl Default for RuleForm {
    fn default() -> Self {
        Self {
            name: String::new(),
            trigger_type: "login_failed".into(),
            threshold_value: String::new(),
            channel_ids: Vec::new(),
            is_active: true,
        }
    }
}

/// JS `trigger.split(':')[1]` (empty string when there is no second segment).
fn second_segment(s: &str) -> String {
    s.split(':').nth(1).unwrap_or("").to_string()
}

/// Human readable label of a rule trigger (`displayTriggerType`).
pub fn display_trigger_type(trigger: &str) -> String {
    if trigger.starts_with("quota_reached:") {
        return format!("Dataset Quota > Threshold ({})", second_segment(trigger));
    }
    match trigger {
        "login_failed" => "Failed Login Attempt (Interface)",
        "pool_unhealthy" => "Pool Unhealthy (DEGRADED/FAULTED)",
        "hdd_temp" => "HDD Temperature",
        "capacity" => "Pool Capacity",
        "quota_reached" => "Dataset Quota",
        "scrub_failed" => "ZFS Scrub Failure",
        "scrub_started" => "ZFS Scrub Started",
        "scrub_finished" => "ZFS Scrub Finished",
        "smart_failure" => "SMART Health Failure",
        "snapshots_high" => "Snapshot Count High",
        "iops_high" => "Live Combined IOPS High",
        "read_iops_high" => "Live Read IOPS High",
        "write_iops_high" => "Live Write IOPS High",
        other => other,
    }
    .to_string()
}

/// `JSON.stringify` of an object with a fixed key order. Values are already
/// serialized JSON; `None` values are skipped (like `undefined`).
fn ordered_object(pairs: &[(&str, Option<String>)]) -> String {
    let body = pairs
        .iter()
        .filter_map(|(k, v)| {
            v.as_ref()
                .map(|v| format!("{}:{v}", Value::String((*k).into())))
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("{{{body}}}")
}

fn js_str(s: &str) -> Option<String> {
    Some(Value::String(s.into()).to_string())
}

/// Strip insignificant whitespace from valid JSON text while keeping the key
/// order (serde_json would sort object keys; `JSON.stringify(JSON.parse(x))`
/// keeps insertion order).
fn minify_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_str = false;
    let mut escaped = false;
    for ch in text.chars() {
        if in_str {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
        } else if ch == '"' {
            in_str = true;
            out.push(ch);
        } else if !ch.is_whitespace() {
            out.push(ch);
        }
    }
    out
}

/// `parseInt(x) || fallback`
fn parse_int_or(s: &str, fallback: f64) -> f64 {
    let n = js_parse_int(&Value::String(s.into()));
    if n.is_nan() || n == 0.0 {
        fallback
    } else {
        n
    }
}

fn num_json(n: f64) -> String {
    if n.is_finite() {
        crate::format::fmt_num(n)
    } else {
        "null".into()
    }
}

/// Compile the channel `config` JSON depending on `ctype` (serialized, key
/// order as in the old object literals). `None` when the webhook headers
/// field is not valid JSON.
pub fn build_channel_config(f: &ChannelForm) -> Option<String> {
    Some(match f.ctype.as_str() {
        "webhook" => {
            if serde_json::from_str::<Value>(&f.webhook_headers).is_err() {
                return None;
            }
            ordered_object(&[
                ("url", js_str(&f.webhook_url)),
                ("method", js_str(&f.webhook_method)),
                ("headers", Some(minify_json(&f.webhook_headers))),
            ])
        }
        "discord" => ordered_object(&[
            ("url", js_str(&f.discord_url)),
            ("username", js_str(&f.discord_username)),
            ("avatar_url", js_str(&f.discord_avatar)),
        ]),
        "gotify" => ordered_object(&[
            ("url", js_str(&f.gotify_url)),
            ("token", js_str(&f.gotify_token)),
            (
                "priority",
                Some(num_json(parse_int_or(&f.gotify_priority, 5.0))),
            ),
        ]),
        "telegram" => ordered_object(&[
            ("bot_token", js_str(&f.telegram_bot_token)),
            ("chat_id", js_str(&f.telegram_chat_id)),
        ]),
        "email" => ordered_object(&[
            ("host", js_str(&f.email_host)),
            ("port", Some(num_json(parse_int_or(&f.email_port, 587.0)))),
            ("username", js_str(&f.email_username)),
            ("password", js_str(&f.email_password)),
            ("encryption", js_str(&f.email_encryption)),
            ("from", js_str(&f.email_from)),
            ("to", js_str(&f.email_to)),
        ]),
        _ => "{}".into(),
    })
}

/// Request body of `POST /api/v1/notifications/channels`.
pub fn channel_body(f: &ChannelForm, editing_id: Option<&Value>) -> Option<String> {
    let config = build_channel_config(f)?;
    Some(ordered_object(&[
        (
            "id",
            editing_id.filter(|v| js_truthy(v)).map(|v| v.to_string()),
        ),
        ("name", js_str(&f.name)),
        ("ctype", js_str(&f.ctype)),
        ("config", Some(config)),
    ]))
}

/// `x || ''` for a config value.
fn or_empty(v: &Value) -> String {
    if js_truthy(v) {
        js_string(v)
    } else {
        String::new()
    }
}

/// `String(x || fallback)`
fn or_default_str(v: &Value, fallback: &str) -> String {
    if js_truthy(v) {
        js_string(v)
    } else {
        fallback.to_string()
    }
}

/// Fill the channel form from an existing channel (`startEditChannel`).
pub fn channel_form_from(channel: &Value) -> ChannelForm {
    let c = channel.g("config");
    let headers = c.g("headers");
    ChannelForm {
        name: channel.s("name"),
        ctype: channel.s("ctype"),
        webhook_url: or_empty(c.g("url")),
        webhook_method: or_default_str(c.g("method"), "POST"),
        webhook_headers: if js_truthy(headers) {
            serde_json::to_string_pretty(headers).unwrap_or_else(|_| "{}".into())
        } else {
            "{}".into()
        },
        discord_url: or_empty(c.g("url")),
        discord_username: or_empty(c.g("username")),
        discord_avatar: or_empty(c.g("avatar_url")),
        gotify_url: or_empty(c.g("url")),
        gotify_token: or_empty(c.g("token")),
        gotify_priority: or_default_str(c.g("priority"), "5"),
        telegram_bot_token: or_empty(c.g("bot_token")),
        telegram_chat_id: or_empty(c.g("chat_id")),
        email_host: or_empty(c.g("host")),
        email_port: or_default_str(c.g("port"), "587"),
        email_username: or_empty(c.g("username")),
        email_password: or_empty(c.g("password")),
        email_encryption: or_default_str(c.g("encryption"), "TLS"),
        email_from: or_empty(c.g("from")),
        email_to: or_empty(c.g("to")),
    }
}

/// Fill the rule form + selected dataset from an existing rule (`startEditRule`).
pub fn rule_form_from(rule: &Value) -> (RuleForm, String) {
    let trigger = rule.s("trigger_type");
    let (base, dataset) = if trigger.starts_with("quota_reached:") {
        ("quota_reached".to_string(), second_segment(&trigger))
    } else {
        (trigger, String::new())
    };
    let th = rule.g("threshold_value");
    let channel_ids = match rule.g("channel_ids") {
        Value::Array(a) => a.clone(),
        _ => Vec::new(),
    };
    (
        RuleForm {
            name: rule.s("name"),
            trigger_type: base,
            threshold_value: if th.is_null() {
                String::new()
            } else {
                js_string(th)
            },
            channel_ids,
            is_active: rule.t("is_active"),
        },
        dataset,
    )
}

/// Request body of `POST /api/v1/notifications/rules`.
pub fn rule_body(r: &RuleForm, selected_dataset: &str, editing_id: Option<&Value>) -> String {
    let threshold = if r.threshold_value.is_empty() {
        "null".to_string()
    } else {
        num_json(js_parse_float(&Value::String(r.threshold_value.clone())))
    };
    let trigger = if r.trigger_type == "quota_reached" && !selected_dataset.is_empty() {
        format!("quota_reached:{selected_dataset}")
    } else {
        r.trigger_type.clone()
    };
    ordered_object(&[
        (
            "id",
            editing_id.filter(|v| js_truthy(v)).map(|v| v.to_string()),
        ),
        ("name", js_str(&r.name)),
        ("trigger_type", js_str(&trigger)),
        ("threshold_value", Some(threshold)),
        (
            "channel_ids",
            Some(Value::Array(r.channel_ids.clone()).to_string()),
        ),
        ("is_active", Some(r.is_active.to_string())),
    ])
}

/// Toggle a channel id in the rule's target list.
pub fn toggle_channel_id(ids: &[Value], id: &Value) -> Vec<Value> {
    if ids.contains(id) {
        ids.iter().filter(|x| *x != id).cloned().collect()
    } else {
        let mut v = ids.to_vec();
        v.push(id.clone());
        v
    }
}

/// `badge …` class of a log entry level.
pub fn level_badge_class(level: &str) -> &'static str {
    match level {
        "error" => "badge badge-danger",
        "warning" => "badge badge-warning",
        _ => "badge ",
    }
}

/// Rule trigger suffix `(threshold)` (empty when the threshold is null).
pub fn threshold_suffix(v: &Value) -> String {
    if v.is_null() {
        String::new()
    } else {
        format!("({})", js_string(v))
    }
}

fn as_list(v: Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a,
        _ => Vec::new(),
    }
}

// ── Network ──────────────────────────────────────────────────────────────────

fn bearer() -> (&'static str, String) {
    let token = ls_get(TOKEN_KEY).unwrap_or_else(|| "null".into());
    ("Authorization", format!("Bearer {token}"))
}

/// `fetch(url, {method, headers: {Authorization}})`.
async fn auth_fetch(url: &str, method: &str) -> Result<web_sys::Response, String> {
    fetch_raw(url, method, &[bearer()], None).await
}

/// `fetch(url, {method, headers: {'Content-Type', Authorization}, body})`.
async fn auth_post_json(url: &str, body: String) -> Result<web_sys::Response, String> {
    fetch_raw(
        url,
        "POST",
        &[("Content-Type", "application/json".into()), bearer()],
        Some(body),
    )
    .await
}

/// `fetch(url, {headers}).then(r => r.json())`
async fn get_json(url: &str) -> Result<Value, String> {
    let resp = auth_fetch(url, "GET").await?;
    let text = response_text(&resp).await?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

#[derive(Clone, Copy)]
struct Data {
    notifications: RwSignal<Vec<Value>>,
    channels: RwSignal<Vec<Value>>,
    rules: RwSignal<Vec<Value>>,
    datasets: RwSignal<Vec<Value>>,
}

impl Data {
    fn fetch(self) {
        spawn_local(async move {
            let (n, c, r, d) = futures::join!(
                get_json("/api/v1/notifications"),
                get_json("/api/v1/notifications/channels"),
                get_json("/api/v1/notifications/rules"),
                get_json("/api/v1/datasets"),
            );
            let (n, c, r) = match (n, c, r) {
                (Ok(n), Ok(c), Ok(r)) => (as_list(n), as_list(c), as_list(r)),
                (n, c, r) => {
                    let e = [n.err(), c.err(), r.err()].into_iter().flatten().next();
                    console_error(&format!(
                        "Failed to fetch notifications data {}",
                        e.unwrap_or_default()
                    ));
                    return;
                }
            };
            let d = d.map(|d| d.arr("datasets")).unwrap_or_default();
            NOTIFICATIONS_CACHE.with(|x| *x.borrow_mut() = n.clone());
            CHANNELS_CACHE.with(|x| *x.borrow_mut() = c.clone());
            RULES_CACHE.with(|x| *x.borrow_mut() = r.clone());
            DATASETS_CACHE.with(|x| *x.borrow_mut() = d.clone());
            self.notifications.set(n);
            self.channels.set(c);
            self.rules.set(r);
            self.datasets.set(d);
        });
    }
}

#[derive(Clone)]
enum ConfirmAction {
    DeleteChannel(Value),
    ClearAll,
    DeleteRule(Value),
}

#[derive(Clone)]
struct ConfirmState {
    title: &'static str,
    message: &'static str,
    action: ConfirmAction,
}

#[derive(Clone)]
struct AlertState {
    title: String,
    message: String,
    success: bool,
}

fn alert(title: &str, message: impl Into<String>, success: bool) -> Option<AlertState> {
    Some(AlertState {
        title: title.into(),
        message: message.into(),
        success,
    })
}

fn id_path(id: &Value) -> String {
    js_string(id)
}

// ── Components ───────────────────────────────────────────────────────────────

#[component]
fn SectionHeader(
    #[prop(into)] title: Signal<String>,
    #[prop(into, optional)] sub: MaybeProp<String>,
) -> impl IntoView {
    view! {
        <div style="margin-bottom: 20px;">
            <h2 style="font-family: var(--font-ui); font-size: 15px; font-weight: 700; color: var(--text-primary); letter-spacing: -0.01em; margin: 0;">
                {move || title.get()}
            </h2>
            {move || {
                sub.get()
                    .filter(|s| !s.is_empty())
                    .map(|s| {
                        view! {
                            <p style="font-family: var(--font-ui); font-size: 13px; color: var(--text-muted); margin-top: 4px; margin: 0; line-height: 1.4;">
                                {s}
                            </p>
                        }
                    })
            }}
        </div>
    }
}

fn channel_icon(ctype: &str) -> impl IntoView {
    let (name, style) = match ctype {
        "webhook" => ("Globe", "color: var(--text-muted);"),
        "discord" => ("MessageSquare", "color: #5865F2;"),
        "gotify" => ("Bell", "color: #3b82f6;"),
        "telegram" => ("Send", "color: #0088cc;"),
        "email" => ("Mail", "color: #ef4444;"),
        _ => ("Globe", ""),
    };
    view! { <Icon name=name size=15.0 style=style /> }
}

/// `<option>` that is also marked `selected` so the controlled `<select>`
/// shows the right entry right after it is created.
fn opt(value: &'static str, label: &'static str, current: Signal<String>) -> impl IntoView {
    view! {
        <option value=value selected=move || current.get() == value>
            {label}
        </option>
    }
}

/// Labelled text input bound to one field of the channel form.
fn chan_input(
    form: RwSignal<ChannelForm>,
    label: &'static str,
    get: fn(&ChannelForm) -> &String,
    set: fn(&mut ChannelForm, String),
    placeholder: &'static str,
    typ: &'static str,
) -> impl IntoView {
    view! {
        <div>
            <label style=LABEL_STYLE>{label}</label>
            <input
                class="input"
                type=typ
                style=INPUT_STYLE
                prop:value=move || form.with(|f| get(f).clone())
                on:input=move |ev| {
                    let v = event_target_value(&ev);
                    form.update(|f| set(f, v));
                }
                placeholder=placeholder
            />
        </div>
    }
}

#[component]
pub fn Notifications() -> impl IntoView {
    let data = Data {
        notifications: RwSignal::new(NOTIFICATIONS_CACHE.with(|c| c.borrow().clone())),
        channels: RwSignal::new(CHANNELS_CACHE.with(|c| c.borrow().clone())),
        rules: RwSignal::new(RULES_CACHE.with(|c| c.borrow().clone())),
        // The old page initialised datasets with [] (the cache was write-only).
        datasets: RwSignal::new(Vec::new()),
    };
    let Data {
        notifications,
        channels,
        rules,
        datasets,
    } = data;

    let show_channel_modal = RwSignal::new(false);
    let show_rule_modal = RwSignal::new(false);
    let new_channel = RwSignal::new(ChannelForm::default());
    let new_rule = RwSignal::new(RuleForm::default());
    let selected_dataset = RwSignal::new(String::new());
    let confirm_state = RwSignal::new(None::<ConfirmState>);
    let alert_state = RwSignal::new(None::<AlertState>);
    let notif_visible = RwSignal::new(NOTIF_INITIAL);
    let anim_enabled = ls_get("page_animations").as_deref() != Some("false");
    let editing_channel_id = RwSignal::new(None::<Value>);
    let editing_rule_id = RwSignal::new(None::<Value>);

    data.fetch();

    let create_channel = move || {
        let form = new_channel.get_untracked();
        let Some(body) = channel_body(&form, editing_channel_id.get_untracked().as_ref()) else {
            alert_state.set(alert(
                "Configuration Error",
                "Headers field must be valid JSON.",
                false,
            ));
            return;
        };
        spawn_local(async move {
            match auth_post_json("/api/v1/notifications/channels", body).await {
                Ok(_) => {
                    show_channel_modal.set(false);
                    editing_channel_id.set(None);
                    new_channel.set(ChannelForm::default());
                    data.fetch();
                }
                Err(_) => alert_state.set(alert(
                    "Network Error",
                    "Network error saving channel.",
                    false,
                )),
            }
        });
    };

    let start_edit_channel = move |channel: &Value| {
        let id = channel.g("id").clone();
        editing_channel_id.set((!id.is_null()).then_some(id));
        new_channel.set(channel_form_from(channel));
        show_channel_modal.set(true);
    };

    let delete_channel = move |id: Value| {
        confirm_state.set(Some(ConfirmState {
            title: "Delete Notification Channel",
            message: "Are you sure you want to permanently delete this notification channel? Active rules relying on it might fail to deliver.",
            action: ConfirmAction::DeleteChannel(id),
        }));
    };

    let test_channel = move |id: Value| {
        spawn_local(async move {
            let url = format!("/api/v1/notifications/channels/{}/test", id_path(&id));
            match auth_fetch(&url, "POST").await {
                Ok(res) if res.ok() => alert_state.set(alert(
                    "Test Sent",
                    "Test notification successfully sent to the channel!",
                    true,
                )),
                Ok(res) => {
                    let txt = response_text(&res).await.unwrap_or_default();
                    alert_state.set(alert("Test Failed", format!("Test failed: {txt}"), false));
                }
                Err(_) => alert_state.set(alert(
                    "Network Error",
                    "Network error sending test notification.",
                    false,
                )),
            }
        });
    };

    let create_rule = move || {
        let body = rule_body(
            &new_rule.get_untracked(),
            &selected_dataset.get_untracked(),
            editing_rule_id.get_untracked().as_ref(),
        );
        spawn_local(async move {
            match auth_post_json("/api/v1/notifications/rules", body).await {
                Ok(_) => {
                    show_rule_modal.set(false);
                    editing_rule_id.set(None);
                    new_rule.set(RuleForm::default());
                    selected_dataset.set(String::new());
                    data.fetch();
                }
                Err(_) => alert_state.set(alert(
                    "Save Failed",
                    "Failed to save diagnostic rule.",
                    false,
                )),
            }
        });
    };

    let start_edit_rule = move |rule: &Value| {
        let id = rule.g("id").clone();
        editing_rule_id.set((!id.is_null()).then_some(id));
        let (form, ds) = rule_form_from(rule);
        new_rule.set(form);
        selected_dataset.set(ds);
        show_rule_modal.set(true);
    };

    let mark_read = move |id: Value| {
        spawn_local(async move {
            let url = format!("/api/v1/notifications/{}/read", id_path(&id));
            if auth_fetch(&url, "POST").await.is_ok() {
                notifications.update(|v| {
                    for n in v.iter_mut() {
                        if n.g("id") == &id {
                            n["is_read"] = Value::Bool(true);
                        }
                    }
                });
            }
        });
    };

    let delete_notification = move |id: Value| {
        spawn_local(async move {
            let url = format!("/api/v1/notifications/{}", id_path(&id));
            if auth_fetch(&url, "DELETE").await.is_ok() {
                notifications.update(|v| v.retain(|n| n.g("id") != &id));
            }
        });
    };

    let mark_all_read = move |_| {
        spawn_local(async move {
            if auth_fetch("/api/v1/notifications/read", "POST")
                .await
                .is_ok()
            {
                notifications.update(|v| {
                    for n in v.iter_mut() {
                        if n.is_object() {
                            n["is_read"] = Value::Bool(true);
                        }
                    }
                });
            }
        });
    };

    let clear_all = move |_| {
        confirm_state.set(Some(ConfirmState {
            title: "Clear All Notifications",
            message: "Are you sure you want to permanently delete all notification log entries? This cannot be undone.",
            action: ConfirmAction::ClearAll,
        }));
    };

    let delete_rule = move |id: Value| {
        confirm_state.set(Some(ConfirmState {
            title: "Delete Rule",
            message: "Are you sure you want to permanently delete this diagnostic rule?",
            action: ConfirmAction::DeleteRule(id),
        }));
    };

    let run_confirm = move |action: ConfirmAction| {
        spawn_local(async move {
            match action {
                ConfirmAction::DeleteChannel(id) => {
                    let url = format!("/api/v1/notifications/channels/{}", id_path(&id));
                    if auth_fetch(&url, "DELETE").await.is_ok() {
                        data.fetch();
                    }
                }
                ConfirmAction::ClearAll => {
                    if auth_fetch("/api/v1/notifications", "DELETE").await.is_ok() {
                        notifications.set(Vec::new());
                    }
                }
                ConfirmAction::DeleteRule(id) => {
                    let url = format!("/api/v1/notifications/rules/{}", id_path(&id));
                    if auth_fetch(&url, "DELETE").await.is_ok() {
                        data.fetch();
                    }
                }
            }
        });
    };

    // ── Rules panel ──
    let rules_panel = view! {
        <div style=PANEL_STYLE>
            <div style=PANEL_HEAD_STYLE>
                <SectionHeader
                    title="Active Diagnostic Rules"
                    sub="Trigger external notifications on custom system events."
                />
                <button
                    class="btn btn-primary"
                    style=ADD_BTN_STYLE
                    on:click=move |_| {
                        editing_rule_id.set(None);
                        new_rule.set(RuleForm::default());
                        selected_dataset.set(String::new());
                        show_rule_modal.set(true);
                    }
                >
                    <Icon name="Plus" size=14.0 />
                    " Add Rule"
                </button>
            </div>
            <div style="flex: 1;">
                <Show
                    when=move || !rules.with(|r| r.is_empty())
                    fallback=|| {
                        view! {
                            <div style=EMPTY_STYLE>
                                <Icon name="BellOff" size=28.0 style=EMPTY_ICON_STYLE />
                                "No rules active. Add a rule to trigger alerts."
                            </div>
                        }
                    }
                >
                    <For
                        each=move || rules.get()
                        key=|r| r.to_string()
                        children=move |r| {
                            let r2 = r.clone();
                            let id = r.g("id").clone();
                            view! {
                                <div style=LIST_ITEM_STYLE>
                                    <div>
                                        <div style="font-weight: 600; font-size: 13px; color: var(--text-primary); font-family: var(--font-ui);">
                                            {r.s("name")}
                                        </div>
                                        <div style="font-size: 11px; color: var(--text-muted); margin-top: 4px; font-family: var(--font-ui);">
                                            "Trigger: "
                                            <strong style="color: var(--accent);">
                                                {display_trigger_type(&r.s("trigger_type"))}
                                            </strong>
                                            " "
                                            {threshold_suffix(r.g("threshold_value"))}
                                        </div>
                                    </div>
                                    <div style="display: flex; gap: 6px;">
                                        <button
                                            class="btn btn-secondary"
                                            style=ICON_BTN_STYLE
                                            on:click=move |_| start_edit_rule(&r2)
                                        >
                                            <Icon name="Edit2" size=13.0 style="color: var(--accent);" />
                                        </button>
                                        <button
                                            class="btn btn-secondary"
                                            style=ICON_BTN_STYLE
                                            on:click=move |_| delete_rule(id.clone())
                                        >
                                            <Icon name="Trash2" size=13.0 style="color: var(--danger);" />
                                        </button>
                                    </div>
                                </div>
                            }
                        }
                    />
                </Show>
            </div>
        </div>
    };

    // ── Channels panel ──
    let channels_panel = view! {
        <div style=PANEL_STYLE>
            <div style=PANEL_HEAD_STYLE>
                <SectionHeader title="Notification Channels" sub="Delivery end-points for triggers." />
                <button
                    class="btn btn-primary"
                    style=ADD_BTN_STYLE
                    on:click=move |_| {
                        editing_channel_id.set(None);
                        new_channel.set(ChannelForm::default());
                        show_channel_modal.set(true);
                    }
                >
                    <Icon name="Plus" size=14.0 />
                    " Add Channel"
                </button>
            </div>
            <div style="flex: 1;">
                <Show
                    when=move || !channels.with(|c| c.is_empty())
                    fallback=|| {
                        view! {
                            <div style=EMPTY_STYLE>
                                <Icon name="Globe" size=28.0 style=EMPTY_ICON_STYLE />
                                "No notification channels. Add Webhooks, Discord, or Email."
                            </div>
                        }
                    }
                >
                    <For
                        each=move || channels.get()
                        key=|c| c.to_string()
                        children=move |c| {
                            let c2 = c.clone();
                            let id = c.g("id").clone();
                            let id2 = id.clone();
                            view! {
                                <div style=LIST_ITEM_STYLE>
                                    <div style="display: flex; align-items: center; gap: 10px;">
                                        <div style="width: 28px; height: 28px; border-radius: 50%; background: rgba(255,255,255,0.03); border: 1px solid var(--border); display: flex; align-items: center; justify-content: center; flex-shrink: 0;">
                                            {channel_icon(&c.s("ctype"))}
                                        </div>
                                        <div>
                                            <div style="font-weight: 600; font-size: 13px; color: var(--text-primary); font-family: var(--font-ui);">
                                                {c.s("name")}
                                            </div>
                                            <div style="font-size: 11px; color: var(--text-muted); text-transform: capitalize; margin-top: 2px; font-family: var(--font-ui);">
                                                "Type: "
                                                {c.s("ctype")}
                                            </div>
                                        </div>
                                    </div>
                                    <div style="display: flex; gap: 6px;">
                                        <button
                                            class="btn btn-secondary"
                                            style="height: 30px; padding: 0 10px; display: flex; align-items: center; gap: 4px; font-size: 11px;"
                                            on:click=move |_| test_channel(id.clone())
                                        >
                                            <Icon name="Send" size=11.0 style="color: var(--accent);" />
                                            " Test"
                                        </button>
                                        <button
                                            class="btn btn-secondary"
                                            style=ICON_BTN_STYLE
                                            on:click=move |_| start_edit_channel(&c2)
                                        >
                                            <Icon name="Edit2" size=13.0 style="color: var(--accent);" />
                                        </button>
                                        <button
                                            class="btn btn-secondary"
                                            style=ICON_BTN_STYLE
                                            on:click=move |_| delete_channel(id2.clone())
                                        >
                                            <Icon name="Trash2" size=13.0 style="color: var(--danger);" />
                                        </button>
                                    </div>
                                </div>
                            }
                        }
                    />
                </Show>
            </div>
        </div>
    };

    // ── History log ──
    let is_read_of = move |id: &Value| {
        notifications.with(|v| {
            v.iter()
                .find(|n| n.g("id") == id)
                .map(|n| n.t("is_read"))
                .unwrap_or(false)
        })
    };
    let history = view! {
        <div style="background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); padding: 28px;">
            <div style="display: flex; justify-content: space-between; align-items: flex-start; margin-bottom: 20px; flex-wrap: wrap; gap: 12px;">
                <SectionHeader
                    title="System Notifications Log"
                    sub="Historical archive of all triggered alerts."
                />
                <Show when=move || !notifications.with(|n| n.is_empty())>
                    <div style="display: flex; gap: 8px; flex-shrink: 0;">
                        <button class="btn btn-secondary" style=LOG_BTN_STYLE on:click=mark_all_read>
                            <Icon name="CheckCircle" size=13.0 style="color: var(--success);" />
                            " Mark All Read"
                        </button>
                        <button class="btn btn-secondary" style=LOG_BTN_STYLE on:click=clear_all>
                            <Icon name="Trash2" size=13.0 style="color: var(--danger);" />
                            " Clear All"
                        </button>
                    </div>
                </Show>
            </div>
            <div>
                <Show
                    when=move || !notifications.with(|n| n.is_empty())
                    fallback=|| {
                        view! {
                            <div style="color: var(--text-muted); font-size: 13px; text-align: center; padding: 32px 0;">
                                "No notification logs present."
                            </div>
                        }
                    }
                >
                    <For
                        each=move || {
                            notifications
                                .with(|v| {
                                    v.iter().take(notif_visible.get()).cloned().enumerate().collect::<Vec<_>>()
                                })
                        }
                        key=|(_, n)| n.g("id").to_string()
                        children=move |(idx, n)| {
                            let id = n.g("id").clone();
                            let (id_r, id_m, id_d) = (id.clone(), id.clone(), id.clone());
                            let is_read = Memo::new(move |_| is_read_of(&id_r));
                            let level = n.s("level");
                            // framer-motion: initial {opacity 0, y -8} → animate {opacity 1, y 0}
                            // (the animated opacity 1 also overrides the 0.6 of read rows).
                            let (class, delay) = if anim_enabled {
                                (
                                    "fx-notifications-row",
                                    format!(" animation-delay: {}s;", idx.min(20) as f64 * 30.0 / 1000.0),
                                )
                            } else {
                                ("", String::new())
                            };
                            let created = crate::dom::locale_string(
                                crate::dom::parse_date_ms(&js_string(n.g("created_at"))),
                                None,
                                &[],
                            );
                            view! {
                                <div
                                    class=class
                                    style=format!(
                                        "padding: 10px 14px; border-radius: var(--radius); background: var(--bg-elevated); border: 1px solid var(--border); margin-bottom: 8px; display: flex; gap: 12px; align-items: center; opacity: 1; transition: opacity 0.15s;{delay}",
                                    )
                                >
                                    <div style=move || {
                                        format!(
                                            "width: 6px; height: 6px; border-radius: 50%; background: {}; flex-shrink: 0;",
                                            if is_read.get() { "var(--text-muted)" } else { "var(--danger)" },
                                        )
                                    } />
                                    <div style="flex: 1; min-width: 0;">
                                        <div style=move || {
                                            format!(
                                                "font-size: 13px; color: var(--text-primary); font-weight: {}; font-family: var(--font-ui); white-space: nowrap; overflow: hidden; text-overflow: ellipsis;",
                                                if is_read.get() { 400 } else { 600 },
                                            )
                                        }>{n.s("message")}</div>
                                        <div style="font-size: 11px; color: var(--text-muted); margin-top: 3px; font-family: var(--font-mono);">
                                            {created}
                                        </div>
                                    </div>
                                    <span
                                        class=level_badge_class(&level)
                                        style="text-transform: uppercase; font-size: 9px; font-weight: 700; padding: 2px 7px; border-radius: 4px; flex-shrink: 0;"
                                    >
                                        {level.clone()}
                                    </span>
                                    <div style="display: flex; gap: 4px; flex-shrink: 0;">
                                        <Show when=move || !is_read.get()>
                                            {
                                                let id_m = id_m.clone();
                                                view! {
                                                    <button
                                                        title="Mark as read"
                                                        on:click=move |_| mark_read(id_m.clone())
                                                        style=ROW_BTN_STYLE
                                                        on:mouseenter=|e| {
                                                            set_target_styles(
                                                                &e,
                                                                &[("color", "var(--success)"), ("border-color", "rgba(34,197,94,0.35)")],
                                                            )
                                                        }
                                                        on:mouseleave=|e| {
                                                            set_target_styles(
                                                                &e,
                                                                &[("color", "var(--text-muted)"), ("border-color", "var(--border)")],
                                                            )
                                                        }
                                                    >
                                                        <Icon name="CheckCircle" size=12.0 />
                                                    </button>
                                                }
                                            }
                                        </Show>
                                        <button
                                            title="Delete"
                                            on:click=move |_| delete_notification(id_d.clone())
                                            style=ROW_BTN_STYLE
                                            on:mouseenter=|e| {
                                                set_target_styles(
                                                    &e,
                                                    &[("color", "var(--danger)"), ("border-color", "rgba(239,68,68,0.35)")],
                                                )
                                            }
                                            on:mouseleave=|e| {
                                                set_target_styles(
                                                    &e,
                                                    &[("color", "var(--text-muted)"), ("border-color", "var(--border)")],
                                                )
                                            }
                                        >
                                            <Icon name="Trash2" size=12.0 />
                                        </button>
                                    </div>
                                </div>
                            }
                        }
                    />
                </Show>
                <Show when=move || { notifications.with(|n| n.len()) > notif_visible.get() }>
                    <div style="text-align: center; margin-top: 8px;">
                        <button
                            class="btn btn-secondary"
                            on:click=move |_| notif_visible.update(|v| *v += NOTIF_MORE_BY)
                            style="font-size: 11px; padding: 4px 18px; height: 28px;"
                        >
                            "Load more"
                        </button>
                    </div>
                </Show>
                <Show when=move || !notifications.with(|n| n.is_empty())>
                    <div style="font-size: 11px; font-family: var(--font-mono); color: var(--text-muted); text-align: center; margin-top: 6px;">
                        {move || {
                            let len = notifications.with(|n| n.len());
                            format!("Showing {} of {}", notif_visible.get().min(len), len)
                        }}
                    </div>
                </Show>
            </div>
        </div>
    };

    // ── Channel modal ──
    let ctype = Signal::derive(move || new_channel.with(|f| f.ctype.clone()));
    let webhook_method = Signal::derive(move || new_channel.with(|f| f.webhook_method.clone()));
    let channel_modal = move || {
        show_channel_modal.get().then(|| {
            let f = new_channel;
            view! {
                <div style=OVERLAY_STYLE>
                    <div style=MODAL_CARD_STYLE>
                        <SectionHeader
                            title=Signal::derive(move || {
                                if editing_channel_id.with(|e| e.is_some()) {
                                    "Edit Delivery Channel".to_string()
                                } else {
                                    "Configure Delivery Channel".to_string()
                                }
                            })
                            sub=Signal::derive(move || {
                                Some(
                                    if editing_channel_id.with(|e| e.is_some()) {
                                        "Modify notification endpoint settings.".to_string()
                                    } else {
                                        "Create an external notification channel for system messages."
                                            .to_string()
                                    },
                                )
                            })
                        />
                        <div style="display: grid; grid-template-columns: 1fr 1fr; gap: 16px; margin-bottom: 16px;">
                            {chan_input(f, "Channel Display Name", |f| &f.name, |f, v| f.name = v, "e.g. My Telegram Bot", "text")}
                            <div>
                                <label style=LABEL_STYLE>"Channel Type"</label>
                                <select
                                    class="input"
                                    style=INPUT_STYLE
                                    prop:value=move || ctype.get()
                                    on:change=move |ev| {
                                        let v = event_target_value(&ev);
                                        f.update(|f| f.ctype = v);
                                    }
                                >
                                    {opt("webhook", "General Webhook", ctype)}
                                    {opt("discord", "Discord Integration", ctype)}
                                    {opt("gotify", "Gotify Server", ctype)}
                                    {opt("telegram", "Telegram Bot", ctype)}
                                    {opt("email", "SMTP Email Client", ctype)}
                                </select>
                            </div>
                        </div>

                        <div style="border-top: 1px solid var(--border); padding-top: 16px; margin-bottom: 16px;">
                            {move || match ctype.get().as_str() {
                                "webhook" => view! {
                                    <div style=FIELD_COL_STYLE>
                                        {chan_input(f, "Webhook Endpoint URL", |f| &f.webhook_url, |f, v| f.webhook_url = v, "https://api.myendpoint.com/v1/alert", "text")}
                                        <div style="display: grid; grid-template-columns: 130px 1fr; gap: 16px;">
                                            <div>
                                                <label style=LABEL_STYLE>"HTTP Method"</label>
                                                <select
                                                    class="input"
                                                    style=INPUT_STYLE
                                                    prop:value=move || webhook_method.get()
                                                    on:change=move |ev| {
                                                        let v = event_target_value(&ev);
                                                        f.update(|f| f.webhook_method = v);
                                                    }
                                                >
                                                    {opt("POST", "POST", webhook_method)}
                                                    {opt("PUT", "PUT", webhook_method)}
                                                    {opt("GET", "GET", webhook_method)}
                                                </select>
                                            </div>
                                            {chan_input(f, "Custom Headers (JSON)", |f| &f.webhook_headers, |f, v| f.webhook_headers = v, "{\"Authorization\": \"Bearer token\"}", "text")}
                                        </div>
                                    </div>
                                }.into_any(),
                                "discord" => view! {
                                    <div style=FIELD_COL_STYLE>
                                        {chan_input(f, "Discord Webhook URL", |f| &f.discord_url, |f, v| f.discord_url = v, "https://discord.com/api/webhooks/...", "text")}
                                        <div style="display: grid; grid-template-columns: 1fr 1fr; gap: 16px;">
                                            {chan_input(f, "Bot Username Override", |f| &f.discord_username, |f, v| f.discord_username = v, "ZFS Dashboard", "text")}
                                            {chan_input(f, "Avatar URL (Optional)", |f| &f.discord_avatar, |f, v| f.discord_avatar = v, "https://...", "text")}
                                        </div>
                                    </div>
                                }.into_any(),
                                "gotify" => view! {
                                    <div style=FIELD_COL_STYLE>
                                        {chan_input(f, "Gotify Server Base URL", |f| &f.gotify_url, |f, v| f.gotify_url = v, "https://gotify.mydomain.com", "text")}
                                        <div style="display: grid; grid-template-columns: 1fr 130px; gap: 16px;">
                                            {chan_input(f, "Gotify Application Token", |f| &f.gotify_token, |f, v| f.gotify_token = v, "A_TokenString", "password")}
                                            <div>
                                                <label style=LABEL_STYLE>"Default Priority"</label>
                                                <input
                                                    class="input"
                                                    type="number"
                                                    min="0"
                                                    max="10"
                                                    style=INPUT_STYLE
                                                    prop:value=move || f.with(|f| f.gotify_priority.clone())
                                                    on:input=move |ev| {
                                                        let v = event_target_value(&ev);
                                                        f.update(|f| f.gotify_priority = v);
                                                    }
                                                />
                                            </div>
                                        </div>
                                    </div>
                                }.into_any(),
                                "telegram" => view! {
                                    <div style=FIELD_COL_STYLE>
                                        {chan_input(f, "Telegram Bot Token", |f| &f.telegram_bot_token, |f, v| f.telegram_bot_token = v, "123456:ABC-DEF1234ghIkl-zyx", "password")}
                                        {chan_input(f, "Telegram Chat ID", |f| &f.telegram_chat_id, |f, v| f.telegram_chat_id = v, "e.g. -100123456789 or 987654321", "text")}
                                    </div>
                                }.into_any(),
                                "email" => view! {
                                    <div style=FIELD_COL_STYLE>
                                        <div style="display: grid; grid-template-columns: 1fr 120px; gap: 16px;">
                                            {chan_input(f, "SMTP Host Server", |f| &f.email_host, |f, v| f.email_host = v, "smtp.gmail.com", "text")}
                                            {chan_input(f, "SMTP Port", |f| &f.email_port, |f, v| f.email_port = v, "587", "text")}
                                        </div>
                                        <div style="display: grid; grid-template-columns: 1fr 1fr; gap: 16px;">
                                            {chan_input(f, "SMTP Username", |f| &f.email_username, |f, v| f.email_username = v, "user@gmail.com", "text")}
                                            {chan_input(f, "SMTP Password", |f| &f.email_password, |f, v| f.email_password = v, "••••••••••••", "password")}
                                        </div>
                                        <div style="display: grid; grid-template-columns: 1fr 1fr; gap: 16px;">
                                            {chan_input(f, "From Email Address", |f| &f.email_from, |f, v| f.email_from = v, "noreply@mydomain.com", "text")}
                                            {chan_input(f, "To Recipient Address", |f| &f.email_to, |f, v| f.email_to = v, "admin@mydomain.com", "text")}
                                        </div>
                                    </div>
                                }.into_any(),
                                _ => ().into_any(),
                            }}
                        </div>

                        <div style="display: flex; justify-content: flex-end; gap: 12px; margin-top: 24px; border-top: 1px solid var(--border); padding-top: 16px;">
                            <button class="btn btn-secondary" on:click=move |_| show_channel_modal.set(false)>
                                "Cancel"
                            </button>
                            <button class="btn btn-primary" on:click=move |_| create_channel()>
                                "Save Channel"
                            </button>
                        </div>
                    </div>
                </div>
            }
        })
    };

    // ── Rule modal ──
    let trigger_type = Signal::derive(move || new_rule.with(|r| r.trigger_type.clone()));
    let sel_ds = Signal::derive(move || selected_dataset.get());
    let rule_modal = move || {
        show_rule_modal.get().then(|| {
            view! {
                <div style=OVERLAY_STYLE>
                    <div style=MODAL_CARD_STYLE>
                        <SectionHeader
                            title=Signal::derive(move || {
                                if editing_rule_id.with(|e| e.is_some()) {
                                    "Edit Diagnostic Rule".to_string()
                                } else {
                                    "Create Diagnostic Rule".to_string()
                                }
                            })
                            sub=Signal::derive(move || {
                                Some(
                                    if editing_rule_id.with(|e| e.is_some()) {
                                        "Modify configuration options for this alert trigger.".to_string()
                                    } else {
                                        "Define threshold conditions that trigger automated notifications."
                                            .to_string()
                                    },
                                )
                            })
                        />
                        <div style="display: flex; flex-direction: column; gap: 14px;">
                            <div>
                                <label style=LABEL_STYLE>"Rule Name / Alias"</label>
                                <input
                                    class="input"
                                    style=INPUT_STYLE
                                    prop:value=move || new_rule.with(|r| r.name.clone())
                                    on:input=move |ev| {
                                        let v = event_target_value(&ev);
                                        new_rule.update(|r| r.name = v);
                                    }
                                    placeholder="e.g. Critical Hard Drive Temp Alert"
                                />
                            </div>

                            <div style="display: grid; grid-template-columns: 1fr 1fr; gap: 16px;">
                                <div>
                                    <label style=LABEL_STYLE>"Trigger Type"</label>
                                    <select
                                        class="input"
                                        style=INPUT_STYLE
                                        prop:value=move || trigger_type.get()
                                        on:change=move |ev| {
                                            let val = event_target_value(&ev);
                                            if val != "quota_reached" {
                                                selected_dataset.set(String::new());
                                            }
                                            new_rule.update(|r| r.trigger_type = val);
                                        }
                                    >
                                        {opt("login_failed", "Failed Login Attempt (Interface)", trigger_type)}
                                        {opt("pool_unhealthy", "Pool Unhealthy (DEGRADED/FAULTED)", trigger_type)}
                                        {opt("hdd_temp", "HDD Temperature > Threshold (°C)", trigger_type)}
                                        {opt("capacity", "Pool Capacity > Threshold (%)", trigger_type)}
                                        {opt("quota_reached", "Dataset Quota > Threshold (%)", trigger_type)}
                                        {opt("scrub_failed", "ZFS Scrub Failure (Errors Detected)", trigger_type)}
                                        {opt("scrub_started", "ZFS Scrub Started (Informative)", trigger_type)}
                                        {opt("scrub_finished", "ZFS Scrub Finished (Informative)", trigger_type)}
                                        {opt("smart_failure", "SMART Health Diagnostic Failure", trigger_type)}
                                        {opt("snapshots_high", "Snapshot Count > Threshold (Count)", trigger_type)}
                                        {opt("iops_high", "Live Combined IOPS > Threshold", trigger_type)}
                                        {opt("read_iops_high", "Live Read IOPS > Threshold", trigger_type)}
                                        {opt("write_iops_high", "Live Write IOPS > Threshold", trigger_type)}
                                    </select>
                                </div>

                                <div>
                                    <label style=LABEL_STYLE>"Threshold Value (Optional)"</label>
                                    <input
                                        class="input"
                                        type="number"
                                        style=INPUT_STYLE
                                        prop:value=move || new_rule.with(|r| r.threshold_value.clone())
                                        on:input=move |ev| {
                                            let v = event_target_value(&ev);
                                            new_rule.update(|r| r.threshold_value = v);
                                        }
                                        placeholder="e.g. 50, 85, or 1000"
                                    />
                                </div>
                            </div>

                            <Show when=move || trigger_type.get() == "quota_reached">
                                <div>
                                    <label style=LABEL_STYLE>"Target Specific Dataset"</label>
                                    <select
                                        class="input"
                                        style=INPUT_STYLE
                                        prop:value=move || sel_ds.get()
                                        on:change=move |ev| selected_dataset.set(event_target_value(&ev))
                                    >
                                        <option value="" selected=move || sel_ds.get().is_empty()>
                                            "-- Apply to All Datasets --"
                                        </option>
                                        <For
                                            each=move || datasets.get()
                                            key=|ds| ds.s("name")
                                            children=move |ds| {
                                                let name = ds.s("name");
                                                let n2 = name.clone();
                                                view! {
                                                    <option value=name.clone() selected=move || sel_ds.get() == n2>
                                                        {name.clone()}
                                                    </option>
                                                }
                                            }
                                        />
                                    </select>
                                </div>
                            </Show>

                            <div>
                                <label style=LABEL_STYLE>"Target Delivery Channels"</label>
                                <div style="display: flex; flex-direction: column; gap: 10px; max-height: 180px; overflow-y: auto; padding: 12px; border: 1px solid var(--border); border-radius: var(--radius-md); background: rgba(255,255,255,0.015);">
                                    <Show
                                        when=move || !channels.with(|c| c.is_empty())
                                        fallback=|| {
                                            view! {
                                                <div style="font-size: 12px; color: var(--text-muted); text-align: center; padding: 12px 0;">
                                                    "No channels registered. Please create a channel first."
                                                </div>
                                            }
                                        }
                                    >
                                        <For
                                            each=move || channels.get()
                                            key=|c| c.to_string()
                                            children=move |c| {
                                                let id = c.g("id").clone();
                                                let id_t = id.clone();
                                                let is_selected = Memo::new(move |_| {
                                                    new_rule.with(|r| r.channel_ids.contains(&id))
                                                });
                                                view! {
                                                    <div style="display: flex; align-items: center; justify-content: space-between; padding: 4px 0;">
                                                        <div style="display: flex; align-items: center; gap: 10px;">
                                                            <div style="width: 26px; height: 26px; border-radius: 50%; background: rgba(255,255,255,0.03); border: 1px solid var(--border); display: flex; align-items: center; justify-content: center;">
                                                                {channel_icon(&c.s("ctype"))}
                                                            </div>
                                                            <div>
                                                                <div style="font-size: 13px; font-weight: 600; color: var(--text-primary); font-family: var(--font-ui);">
                                                                    {c.s("name")}
                                                                </div>
                                                                <div style="font-size: 10px; color: var(--text-muted); text-transform: capitalize; font-family: var(--font-ui);">
                                                                    {c.s("ctype")}
                                                                </div>
                                                            </div>
                                                        </div>
                                                        <label style="position: relative; display: inline-block; width: 36px; height: 18px; cursor: pointer;">
                                                            <input
                                                                type="checkbox"
                                                                prop:checked=move || is_selected.get()
                                                                on:change=move |_| {
                                                                    new_rule
                                                                        .update(|r| {
                                                                            r.channel_ids = toggle_channel_id(&r.channel_ids, &id_t);
                                                                        })
                                                                }
                                                                style="opacity: 0; width: 0px; height: 0px;"
                                                            />
                                                            <span style=move || {
                                                                let sel = is_selected.get();
                                                                format!(
                                                                    "position: absolute; inset: 0; background-color: {}; transition: 0.2s; border-radius: 20px; border: {};",
                                                                    if sel { "var(--accent)" } else { "rgba(255,255,255,0.1)" },
                                                                    if sel { "none" } else { "1px solid var(--border)" },
                                                                )
                                                            }>
                                                                <span style=move || {
                                                                    format!(
                                                                        "position: absolute; height: 12px; width: 12px; left: {}px; bottom: 2px; background-color: #fff; transition: 0.2s; border-radius: 50%;",
                                                                        if is_selected.get() { 20 } else { 3 },
                                                                    )
                                                                } />
                                                            </span>
                                                        </label>
                                                    </div>
                                                }
                                            }
                                        />
                                    </Show>
                                </div>
                            </div>
                        </div>

                        <div style="display: flex; justify-content: flex-end; gap: 12px; margin-top: 28px; border-top: 1px solid var(--border); padding-top: 16px;">
                            <button class="btn btn-secondary" on:click=move |_| show_rule_modal.set(false)>
                                "Cancel"
                            </button>
                            <button class="btn btn-primary" on:click=move |_| create_rule()>
                                "Save Rule"
                            </button>
                        </div>
                    </div>
                </div>
            }
        })
    };

    // ── Confirmation modal ──
    let confirm_modal = move || {
        confirm_state.get().map(|cs| {
            let action = cs.action.clone();
            view! {
                <div style="position: fixed; inset: 0; background: rgba(0,0,0,0.8); display: flex; align-items: center; justify-content: center; z-index: 1100; backdrop-filter: blur(4px); animation: fadeIn 0.2s ease-out;">
                    <div style=SMALL_CARD_STYLE>
                        <div style="display: flex; align-items: center; gap: 12px; margin-bottom: 16px;">
                            <div style="width: 40px; height: 40px; border-radius: 50%; background: rgba(239, 68, 68, 0.1); border: 1px solid rgba(239, 68, 68, 0.2); display: flex; align-items: center; justify-content: center; color: var(--danger);">
                                <Icon name="AlertTriangle" size=20.0 />
                            </div>
                            <h4 style=H4_STYLE>
                                {if cs.title.is_empty() { "Confirm Action" } else { cs.title }}
                            </h4>
                        </div>
                        <p style=DIALOG_P_STYLE>{cs.message}</p>
                        <div style="display: flex; justify-content: flex-end; gap: 12px;">
                            <button
                                class="btn btn-secondary"
                                on:click=move |_| confirm_state.set(None)
                                style="padding: 8px 16px; font-size: 13px;"
                            >
                                "Cancel"
                            </button>
                            <button
                                class="btn btn-primary"
                                on:click=move |_| {
                                    run_confirm(action.clone());
                                    confirm_state.set(None);
                                }
                                style="padding: 8px 16px; font-size: 13px; background: var(--danger); border-color: var(--danger);"
                            >
                                "Confirm"
                            </button>
                        </div>
                    </div>
                </div>
            }
        })
    };

    // ── Alert modal ──
    let alert_modal = move || {
        alert_state.get().map(|a| {
            let ok = a.success;
            view! {
                <div style="position: fixed; inset: 0; background: rgba(0,0,0,0.8); display: flex; align-items: center; justify-content: center; z-index: 1200; backdrop-filter: blur(4px); animation: fadeIn 0.2s ease-out;">
                    <div style=SMALL_CARD_STYLE>
                        <div style="display: flex; align-items: center; gap: 12px; margin-bottom: 16px;">
                            <div style=format!(
                                "width: 40px; height: 40px; border-radius: 50%; background: {}; border: {}; display: flex; align-items: center; justify-content: center; color: {};",
                                if ok { "rgba(34, 197, 94, 0.1)" } else { "rgba(239, 68, 68, 0.1)" },
                                if ok { "1px solid rgba(34, 197, 94, 0.2)" } else { "1px solid rgba(239, 68, 68, 0.2)" },
                                if ok { "#22c55e" } else { "var(--danger)" },
                            )>
                                <Icon name=if ok { "Bell" } else { "AlertTriangle" } size=20.0 />
                            </div>
                            <h4 style=H4_STYLE>{a.title}</h4>
                        </div>
                        <p style=DIALOG_P_STYLE>{a.message}</p>
                        <div style="display: flex; justify-content: flex-end;">
                            <button
                                class="btn btn-primary"
                                on:click=move |_| alert_state.set(None)
                                style="padding: 8px 24px; font-size: 13px;"
                            >
                                "OK"
                            </button>
                        </div>
                    </div>
                </div>
            }
        })
    };

    view! {
        <div style="padding-bottom: 48px;">
            // Page header
            <div style="margin-bottom: 32px;">
                <h1 style="font-family: var(--font-ui); font-size: 20px; font-weight: 700; color: var(--text-primary); letter-spacing: -0.02em; margin-bottom: 4px; display: flex; align-items: center; gap: 10px;">
                    <Icon name="Bell" size=20.0 style="color: var(--accent);" />
                    "Notifications & Integrations"
                </h1>
                <p style="font-family: var(--font-ui); font-size: 13px; color: var(--text-muted);">
                    "Manage external alert channels and design automation trigger rules for ZFS diagnostics"
                </p>
            </div>

            <div style="display: grid; grid-template-columns: repeat(auto-fit, minmax(350px, 1fr)); gap: 24px; margin-bottom: 24px;">
                {rules_panel}
                {channels_panel}
            </div>

            {history}
            {channel_modal}
            {rule_modal}
            {confirm_modal}
            {alert_modal}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn trigger_labels() {
        assert_eq!(
            display_trigger_type("quota_reached:tank/media"),
            "Dataset Quota > Threshold (tank/media)"
        );
        assert_eq!(
            display_trigger_type("quota_reached:a:b"),
            "Dataset Quota > Threshold (a)"
        );
        assert_eq!(display_trigger_type("hdd_temp"), "HDD Temperature");
        assert_eq!(
            display_trigger_type("write_iops_high"),
            "Live Write IOPS High"
        );
        assert_eq!(display_trigger_type("custom"), "custom");
    }

    #[test]
    fn webhook_config_keeps_header_order_and_rejects_bad_json() {
        let mut f = ChannelForm {
            name: "Hook".into(),
            webhook_url: "https://x".into(),
            webhook_headers: "{\n  \"Z\": \"a b\",\n  \"A\": 1\n}".into(),
            ..ChannelForm::default()
        };
        assert_eq!(
            channel_body(&f, None).unwrap(),
            r#"{"name":"Hook","ctype":"webhook","config":{"url":"https://x","method":"POST","headers":{"Z":"a b","A":1}}}"#
        );
        assert_eq!(
            channel_body(&f, Some(&json!(7))).unwrap(),
            r#"{"id":7,"name":"Hook","ctype":"webhook","config":{"url":"https://x","method":"POST","headers":{"Z":"a b","A":1}}}"#
        );
        f.webhook_headers = "{bad".into();
        assert!(channel_body(&f, None).is_none());
    }

    #[test]
    fn numeric_config_fields_fall_back() {
        let f = ChannelForm {
            ctype: "gotify".into(),
            gotify_priority: "abc".into(),
            ..ChannelForm::default()
        };
        assert_eq!(
            build_channel_config(&f).unwrap(),
            r#"{"url":"","token":"","priority":5}"#
        );
        let f = ChannelForm {
            ctype: "email".into(),
            email_port: "0".into(),
            ..ChannelForm::default()
        };
        assert!(build_channel_config(&f).unwrap().contains(r#""port":587"#));
        let f = ChannelForm {
            ctype: "email".into(),
            email_port: "465x".into(),
            ..ChannelForm::default()
        };
        assert!(build_channel_config(&f).unwrap().contains(r#""port":465"#));
    }

    #[test]
    fn channel_form_roundtrip() {
        let ch = json!({"id": 3, "name": "G", "ctype": "gotify",
            "config": {"url": "https://g", "token": "t", "priority": 8}});
        let f = channel_form_from(&ch);
        assert_eq!(f.gotify_priority, "8");
        assert_eq!(f.webhook_url, "https://g");
        assert_eq!(f.webhook_method, "POST");
        assert_eq!(f.webhook_headers, "{}");
        assert_eq!(f.email_port, "587");
        assert_eq!(f.email_encryption, "TLS");
        let ch = json!({"name": "W", "ctype": "webhook",
            "config": {"headers": {"A": "b"}}});
        assert_eq!(
            channel_form_from(&ch).webhook_headers,
            "{\n  \"A\": \"b\"\n}"
        );
    }

    #[test]
    fn rule_form_and_body() {
        let rule = json!({"id": 3, "name": "Q", "trigger_type": "quota_reached:tank/media",
            "threshold_value": 90.5, "channel_ids": [5], "is_active": true});
        let (f, ds) = rule_form_from(&rule);
        assert_eq!(f.trigger_type, "quota_reached");
        assert_eq!(ds, "tank/media");
        assert_eq!(f.threshold_value, "90.5");
        assert_eq!(
            rule_body(&f, &ds, Some(&json!(3))),
            r#"{"id":3,"name":"Q","trigger_type":"quota_reached:tank/media","threshold_value":90.5,"channel_ids":[5],"is_active":true}"#
        );
        let f = RuleForm::default();
        assert_eq!(
            rule_body(&f, "ignored", None),
            r#"{"name":"","trigger_type":"login_failed","threshold_value":null,"channel_ids":[],"is_active":true}"#
        );
        let (f, _) = rule_form_from(&json!({"trigger_type": "hdd_temp", "threshold_value": null}));
        assert_eq!(f.threshold_value, "");
        assert!(!f.is_active);
    }

    #[test]
    fn toggling_and_misc() {
        let ids = vec![json!(1), json!(2)];
        assert_eq!(toggle_channel_id(&ids, &json!(1)), vec![json!(2)]);
        assert_eq!(toggle_channel_id(&ids, &json!(3)).len(), 3);
        assert_eq!(level_badge_class("error"), "badge badge-danger");
        assert_eq!(level_badge_class("info"), "badge ");
        assert_eq!(threshold_suffix(&json!(50)), "(50)");
        assert_eq!(threshold_suffix(&Value::Null), "");
        assert_eq!(minify_json("{ \"a b\" : [1, 2] }"), "{\"a b\":[1,2]}");
    }
}
