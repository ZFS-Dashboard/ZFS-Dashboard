//! Per-module database selection (port of the old `ModuleDatabaseSection.tsx`).
//!
//! Each module can either use the internal PostgreSQL (default) or its own
//! external database connection. The section has no save button of its own:
//! the parent (`ModuleConfigForm`) triggers [`DatabaseSectionRef::save`] when
//! "Save configuration" is clicked.
//!
//! React used `forwardRef` + `useImperativeHandle`; here the parent creates a
//! [`DatabaseSectionRef`] and passes it as the `handle` prop. While mounted the
//! section registers its state in the handle; on unmount it unregisters again
//! (like a React ref becoming `null`), so `save()` is then a no-op.

use crate::api::{self, ApiResult};
use crate::icons::Icon;
use crate::js::Jv;
use leptos::prelude::*;
use serde_json::{json, Map, Value};

const INPUT_STYLE: &str = "width: 100%; height: 36px; padding: 0px 12px; background: var(--bg-base); border: 1px solid var(--border); border-radius: var(--radius); color: var(--text-primary); font-family: var(--font-ui); font-size: 13px; outline: none; box-sizing: border-box;";

const LABEL_STYLE: &str = "display: block; font-family: var(--font-ui); font-size: 11px; font-weight: 600; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.06em; margin-bottom: 6px;";

/// External connection form state (`form` in the old component).
#[derive(Clone, Debug, PartialEq)]
pub struct DbForm {
    pub host: String,
    pub port: i64,
    pub username: String,
    pub database: String,
    pub password: String,
}

impl Default for DbForm {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: 5432,
            username: String::new(),
            database: String::new(),
            password: String::new(),
        }
    }
}

impl DbForm {
    /// The `external` connection object sent to the API (trimmed values,
    /// `password` only when typed, port `|| 5432`).
    pub fn external_payload(&self) -> Value {
        let mut o = Map::new();
        o.insert("host".into(), json!(self.host.trim()));
        o.insert(
            "port".into(),
            json!(if self.port == 0 { 5432 } else { self.port }),
        );
        o.insert("username".into(), json!(self.username.trim()));
        o.insert("database".into(), json!(self.database.trim()));
        if !self.password.is_empty() {
            o.insert("password".into(), json!(self.password));
        }
        Value::Object(o)
    }

    /// `PUT /modules/:id/database` body for the given mode.
    pub fn save_payload(&self, mode: &str) -> Value {
        if mode == "internal" {
            json!({"mode": "internal"})
        } else {
            json!({"mode": "external", "external": self.external_payload()})
        }
    }

    /// "Test connection" is disabled while a required field is blank.
    pub fn can_test(&self) -> bool {
        !self.host.trim().is_empty()
            && !self.username.trim().is_empty()
            && !self.database.trim().is_empty()
    }
}

/// `parseInt(value, 10) || 5432` for the port input.
pub fn parse_port(s: &str) -> i64 {
    match crate::js::js_parse_int(&Value::String(s.to_string())) {
        n if n.is_nan() || n == 0.0 => 5432,
        n => n as i64,
    }
}

/// Signals of a mounted section (all `Copy`).
#[derive(Clone, Copy)]
struct DbState {
    module_id: StoredValue<String>,
    mode: RwSignal<String>,
    form: RwSignal<DbForm>,
    has_password: RwSignal<bool>,
}

impl DbState {
    async fn save(self) -> ApiResult<()> {
        let id = self.module_id.get_value();
        let body = self
            .form
            .with_untracked(|f| f.save_payload(&self.mode.get_untracked()));
        let res = api::update_module_database(&id, body).await?;
        let _ = self
            .has_password
            .try_set(res.path("external.has_password").as_bool() == Some(true));
        let _ = self.form.try_update(|f| f.password.clear());
        Ok(())
    }
}

/// Imperative handle for [`ModuleDatabaseSection`] (replacement for the old
/// `DatabaseSectionRef` created with `useRef`).
#[derive(Clone, Copy)]
pub struct DatabaseSectionRef {
    inner: StoredValue<Option<DbState>>,
}

impl Default for DatabaseSectionRef {
    fn default() -> Self {
        Self::new()
    }
}

impl DatabaseSectionRef {
    pub fn new() -> Self {
        Self {
            inner: StoredValue::new(None),
        }
    }

    /// `dbRef.current?.save()` — resolves immediately when nothing is mounted.
    pub async fn save(&self) -> ApiResult<()> {
        match self.inner.try_get_value().flatten() {
            Some(state) => state.save().await,
            None => Ok(()),
        }
    }
}

#[component]
pub fn ModuleDatabaseSection(
    #[prop(into)] module_id: String,
    #[prop(optional)] handle: Option<DatabaseSectionRef>,
) -> impl IntoView {
    let mode = RwSignal::new("internal".to_string());
    let form = RwSignal::new(DbForm::default());
    let has_password = RwSignal::new(false);
    let testing = RwSignal::new(false);
    // (ok, message)
    let test_result = RwSignal::new(None::<(bool, String)>);

    let state = DbState {
        module_id: StoredValue::new(module_id.clone()),
        mode,
        form,
        has_password,
    };
    if let Some(h) = handle {
        h.inner.set_value(Some(state));
        on_cleanup(move || {
            let _ = h.inner.try_update_value(|v| *v = None);
        });
    }

    let patch_form = move |f: &dyn Fn(&mut DbForm)| {
        form.update(|x| f(x));
        test_result.set(None);
    };

    // Load the current settings (non-critical; a disposed section ignores
    // the late answer like the old `cancelled` flag).
    {
        let id = module_id.clone();
        leptos::task::spawn_local(async move {
            if let Ok(res) = api::get_module_database(&id).await {
                let ext = res.g("external");
                let _ = mode.try_set(res.s("mode"));
                let port = crate::js::js_number(ext.g("port"));
                let _ = form.try_set(DbForm {
                    host: ext.s("host"),
                    port: if port == 0.0 || port.is_nan() {
                        5432
                    } else {
                        port as i64
                    },
                    username: ext.s("username"),
                    database: ext.s("database"),
                    password: String::new(),
                });
                let _ = has_password.try_set(ext.g("has_password").as_bool() == Some(true));
            }
        });
    }

    let test = move |_| {
        testing.set(true);
        test_result.set(None);
        let id = state.module_id.get_value();
        let body = form.with_untracked(|f| f.external_payload());
        leptos::task::spawn_local(async move {
            let r = match api::test_module_database(&id, body).await {
                Ok(res) => (res.t("ok"), res.s("message")),
                Err(e) => (false, e),
            };
            let _ = test_result.try_set(Some(r));
            let _ = testing.try_set(false);
        });
    };

    let mode_button = move |m: &'static str| {
        let active = move || mode.get() == m;
        view! {
            <button
                on:click=move |_| {
                    mode.set(m.to_string());
                    test_result.set(None);
                }
                style=move || {
                    let a = active();
                    format!(
                        "height: 28px; padding: 0px 12px; border: none; background: {}; color: {}; font-size: 11px; font-family: var(--font-ui); font-weight: 600; cursor: pointer; transition: 0.12s; border-bottom: 2px solid {}; display: flex; align-items: center; gap: 5px; text-transform: capitalize;",
                        if a { "var(--accent-dim)" } else { "transparent" },
                        if a { "var(--accent)" } else { "var(--text-muted)" },
                        if a { "var(--accent)" } else { "transparent" },
                    )
                }
            >
                <Icon name=if m == "internal" { "Database" } else { "Server" } size=11.0 />
                {m}
            </button>
        }
    };

    let text_input = move |label: &'static str,
                           placeholder: &'static str,
                           kind: &'static str,
                           auto_complete: Option<&'static str>,
                           get: fn(&DbForm) -> String,
                           set: fn(&mut DbForm, String)| {
        view! {
            <div>
                <label style=LABEL_STYLE>{label}</label>
                <input
                    type=kind
                    prop:value=move || form.with(get)
                    on:input=move |ev| {
                        let v = event_target_value(&ev);
                        patch_form(&|f| set(f, v.clone()));
                    }
                    placeholder=placeholder
                    autocomplete=auto_complete
                    style=INPUT_STYLE
                />
            </div>
        }
    };

    let external_view = move || {
        view! {
            <div style="display: grid; grid-template-columns: repeat(auto-fit, minmax(160px, 1fr)); gap: 10px;">
                {text_input(
                    "IP address / Host *",
                    "e.g. 192.168.1.50",
                    "text",
                    None,
                    |f| f.host.clone(),
                    |f, v| f.host = v,
                )}
                <div>
                    <label style=LABEL_STYLE>"Port"</label>
                    <input
                        type="number"
                        prop:value=move || form.with(|f| f.port.to_string())
                        on:input=move |ev| {
                            let p = parse_port(&event_target_value(&ev));
                            patch_form(&|f| f.port = p);
                        }
                        placeholder="5432"
                        style=INPUT_STYLE
                    />
                </div>
                {text_input(
                    "Username *",
                    "zfs_modules",
                    "text",
                    Some("off"),
                    |f| f.username.clone(),
                    |f, v| f.username = v,
                )}
                <div>
                    <label style=LABEL_STYLE>"Password"</label>
                    <input
                        type="password"
                        prop:value=move || form.with(|f| f.password.clone())
                        on:input=move |ev| {
                            let v = event_target_value(&ev);
                            patch_form(&|f| f.password = v.clone());
                        }
                        placeholder=move || {
                            if has_password.get() { "••••••••  (saved)" } else { "Password" }
                        }
                        autocomplete="new-password"
                        style=INPUT_STYLE
                    />
                </div>
                {text_input(
                    "Database name *",
                    "zfs_metrics",
                    "text",
                    None,
                    |f| f.database.clone(),
                    |f, v| f.database = v,
                )}
            </div>
            <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap;">
                <button
                    class="btn btn-secondary"
                    style=move || {
                        format!(
                            "height: 30px; font-size: 11px; display: flex; align-items: center; gap: 5px; opacity: {};",
                            if testing.get() { "0.6" } else { "1" },
                        )
                    }
                    disabled=move || testing.get() || !form.with(|f| f.can_test())
                    on:click=test
                >
                    {move || {
                        if testing.get() {
                            view! { <Icon name="Loader2" size=12.0 class="spin" /> }.into_any()
                        } else {
                            view! { <Icon name="Server" size=12.0 /> }.into_any()
                        }
                    }}
                    {move || if testing.get() { "Testing…" } else { "Test connection" }}
                </button>
                {move || {
                    test_result
                        .get()
                        .map(|(ok, message)| {
                            view! {
                                <span style=format!(
                                    "display: inline-flex; align-items: center; gap: 5px; font-family: var(--font-ui); font-size: 11px; font-weight: 600; color: {};",
                                    if ok { "var(--success)" } else { "var(--danger)" },
                                )>
                                    <Icon name=if ok { "CheckCircle" } else { "XCircle" } size=12.0 />
                                    {message}
                                </span>
                            }
                        })
                }}
            </div>
            <div style="font-family: var(--font-ui); font-size: 10.5px; color: var(--text-muted); line-height: 1.5;">
                "The password is stored encrypted (AES-256-GCM). Leave empty to keep the saved password."
            </div>
        }
    };

    let is_internal = Memo::new(move |_| mode.with(|m| m == "internal"));

    view! {
        <div style="background: rgba(255, 255, 255, 0.02); border: 1px solid var(--border); border-radius: var(--radius); padding: 14px; display: flex; flex-direction: column; gap: 12px;">
            // Header + mode switch
            <div style="display: flex; align-items: center; gap: 10px; flex-wrap: wrap;">
                <div style="width: 28px; height: 28px; border-radius: var(--radius); flex-shrink: 0; background: var(--accent-dim); border: 1px solid var(--accent-mid); display: flex; align-items: center; justify-content: center;">
                    <Icon name="Database" size=13.0 style="color: var(--accent);" />
                </div>
                <div style="flex: 1 1 0%; min-width: 140px;">
                    <div style="font-family: var(--font-ui); font-size: 12px; font-weight: 700; color: var(--text-primary);">
                        "Database"
                    </div>
                    <div style="font-family: var(--font-ui); font-size: 11px; color: var(--text-muted); margin-top: 1px;">
                        "Custom database connection for this module"
                    </div>
                </div>
                <div style="display: flex; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); overflow: hidden; flex-shrink: 0;">
                    {mode_button("internal")}
                    {mode_button("external")}
                </div>
            </div>
            {move || {
                if is_internal.get() {
                    view! {
                        <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap;">
                            <Icon name="CheckCircle" size=13.0 style="color: var(--success); flex-shrink: 0;" />
                            <span style="font-family: var(--font-ui); font-size: 12px; color: var(--text-secondary); flex: 1 1 0%; min-width: 200px;">
                                "Internal " <strong style="color: var(--text-primary);">"PostgreSQL"</strong>
                                " (default) — this module stores its data in the embedded database."
                            </span>
                        </div>
                    }
                        .into_any()
                } else {
                    external_view().into_any()
                }
            }}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_parsing_matches_parse_int_or_default() {
        assert_eq!(parse_port(""), 5432);
        assert_eq!(parse_port("0"), 5432);
        assert_eq!(parse_port("5433"), 5433);
        assert_eq!(parse_port("54x"), 54);
        assert_eq!(parse_port("abc"), 5432);
    }

    #[test]
    fn external_payload_trims_and_omits_empty_password() {
        let f = DbForm {
            host: " 10.0.0.5 ".into(),
            port: 0,
            username: " u ".into(),
            database: " db ".into(),
            password: String::new(),
        };
        assert_eq!(
            f.external_payload(),
            json!({"host": "10.0.0.5", "port": 5432, "username": "u", "database": "db"})
        );
        let f2 = DbForm {
            password: "pw".into(),
            ..f.clone()
        };
        assert_eq!(f2.external_payload()["password"], "pw");
        assert!(f.can_test());
        assert!(!DbForm::default().can_test());
    }

    #[test]
    fn save_payload_per_mode() {
        let f = DbForm::default();
        assert_eq!(f.save_payload("internal"), json!({"mode": "internal"}));
        let ext = f.save_payload("external");
        assert_eq!(ext["mode"], "external");
        assert_eq!(ext["external"]["port"], 5432);
    }
}
