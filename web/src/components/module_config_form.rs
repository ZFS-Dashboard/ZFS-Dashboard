//! Config form generated from a module's `config_schema`
//! (port of the old `ModuleConfigForm.tsx`).
//!
//! Also embeds the database section — the single "Save configuration" button
//! saves both the module config and the database settings.

use crate::components::module_database_section::{DatabaseSectionRef, ModuleDatabaseSection};
use crate::js::js_string;
use crate::types::{ActiveModule, ModuleConfigField};
use futures::future::LocalBoxFuture;
use leptos::prelude::*;
use serde_json::{Map, Value};

const INPUT_STYLE: &str = "width: 100%; height: 38px; padding: 0px 12px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); color: var(--text-primary); font-family: var(--font-ui); font-size: 13px; outline: none; box-sizing: border-box;";

const LABEL_STYLE: &str = "display: block; font-family: var(--font-ui); font-size: 11px; font-weight: 600; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.08em; margin-bottom: 6px;";

/// Result of the parent's save handler (the old `onSave` returned a Promise
/// that rejected on failure).
pub type SaveFuture = LocalBoxFuture<'static, Result<(), String>>;

/// `onSave(config, secrets)` handler of [`ModuleConfigForm`].
pub type SaveHandler = Callback<(Map<String, Value>, Map<String, Value>), SaveFuture>;

/// `module.config[key] ?? field.default ?? (multiselect ? [] : '')` for every
/// non-secret field.
pub fn initial_config(module: &ActiveModule) -> Map<String, Value> {
    let mut out = Map::new();
    for field in &module.config_schema {
        if field.field_type == "secret" {
            continue;
        }
        let v = module
            .config
            .get(&field.key)
            .filter(|v| !v.is_null())
            .or(field.default.as_ref().filter(|v| !v.is_null()))
            .cloned()
            .unwrap_or_else(|| {
                if field.field_type == "multiselect" {
                    Value::Array(vec![])
                } else {
                    Value::String(String::new())
                }
            });
        out.insert(field.key.clone(), v);
    }
    out
}

/// Labels of required fields that are still empty. `secret_configured`
/// mirrors the old `module._secretConfigured` lookup (which the backend never
/// sent, so the page passes `|_| false`).
pub fn missing_required_fields(
    schema: &[ModuleConfigField],
    config: &Map<String, Value>,
    secret_inputs: &Map<String, Value>,
    secret_configured: impl Fn(&str) -> bool,
) -> Vec<String> {
    let mut missing = vec![];
    for field in schema {
        if field.required != Some(true) {
            continue;
        }
        if field.field_type == "secret" {
            let typed = secret_inputs
                .get(&field.key)
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if typed.is_empty() && !secret_configured(&field.key) {
                missing.push(field.label.clone());
            }
        } else {
            let s = match config.get(&field.key) {
                None | Some(Value::Null) => String::new(),
                Some(v) => js_string(v),
            };
            if s.trim().is_empty() {
                missing.push(field.label.clone());
            }
        }
    }
    missing
}

/// Only secrets that were actually typed are sent to the backend.
pub fn touched_secrets(secret_inputs: &Map<String, Value>) -> Map<String, Value> {
    secret_inputs
        .iter()
        .filter(|(_, v)| v.as_str() != Some(""))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// `Number(s)` as a JSON value (integers stay integers like `JSON.stringify`).
pub fn number_value(s: &str) -> Value {
    let n = crate::js::js_number(&Value::String(s.to_string()));
    if n.is_finite() && n.fract() == 0.0 && n.abs() < 9.0e15 {
        Value::from(n as i64)
    } else {
        serde_json::Number::from_f64(n)
            .map(Value::Number)
            .unwrap_or(Value::Null)
    }
}

/// Placeholder of a plain text input by field type.
pub fn text_placeholder(field_type: &str) -> &'static str {
    match field_type {
        "schedule" => "e.g. 15m, 300 or 0 0 * * * *",
        "url" => "https://…",
        _ => "",
    }
}

#[component]
pub fn ModuleConfigForm(
    #[prop(into)] module: Signal<ActiveModule>,
    /// Receives `(config, secrets)`; an `Err` keeps the typed secrets and
    /// skips the database save (like the rejected Promise did).
    #[prop(into)]
    on_save: SaveHandler,
) -> impl IntoView {
    let config = RwSignal::new(module.with_untracked(initial_config));
    // Secret inputs start empty; only touched keys are sent to the backend.
    let secret_inputs = RwSignal::new(Map::<String, Value>::new());
    let saving = RwSignal::new(false);
    let db_ref = DatabaseSectionRef::new();

    let set_value = move |key: &str, value: Value| {
        config.update(|c| {
            c.insert(key.to_string(), value);
        })
    };

    let save = move |_| {
        // Validate required fields before saving
        let missing = module.with_untracked(|m| {
            config.with_untracked(|c| {
                secret_inputs
                    .with_untracked(|s| missing_required_fields(&m.config_schema, c, s, |_| false))
            })
        });
        if !missing.is_empty() {
            crate::dom::alert(&format!(
                "Please fill in all required fields:\n\n{}",
                missing.join("\n")
            ));
            return;
        }

        saving.set(true);
        let cfg = config.get_untracked();
        let secrets = secret_inputs.with_untracked(touched_secrets);
        leptos::task::spawn_local(async move {
            // 1. Save module config + secrets
            if on_save.run((cfg, secrets)).await.is_ok() {
                let _ = secret_inputs.try_set(Map::new());
                // 2. Save database settings (best-effort — errors are
                //    non-critical, the config was already saved)
                let _ = db_ref.save().await;
            }
            let _ = saving.try_set(false);
        });
    };

    let render_field = move |field: ModuleConfigField| -> AnyView {
        // Copy handle for the field key so every closure below stays `Copy`.
        let key = StoredValue::new(field.key.clone());
        if field.field_type == "secret" {
            return view! {
                <input
                    style=INPUT_STYLE
                    type="password"
                    autocomplete="new-password"
                    placeholder=move || {
                        if module.with(|m| key.with_value(|k| m.secret_keys_set.contains(k))) {
                            "•••••••• (set — type to replace)"
                        } else {
                            "not set"
                        }
                    }
                    prop:value=move || {
                        secret_inputs
                            .with(|s| {
                                key.with_value(|k| {
                                    s.get(k).and_then(Value::as_str).unwrap_or("").to_string()
                                })
                            })
                    }
                    on:input=move |ev| {
                        let v = event_target_value(&ev);
                        secret_inputs.update(|s| {
                            s.insert(key.get_value(), Value::String(v));
                        });
                    }
                />
            }
            .into_any();
        }
        let current =
            move || config.with(|c| key.with_value(|k| c.get(k).cloned().unwrap_or(Value::Null)));
        let set_key = move |v: Value| key.with_value(|k| set_value(k, v));
        match field.field_type.as_str() {
            "number" => {
                // Only this input writes the value, so the DOM keeps its own
                // text after the initial value (avoids clobbering partial
                // input such as "1." the way React's number handling did).
                let initial = match current() {
                    Value::Null => String::new(),
                    Value::String(s) if s.is_empty() => String::new(),
                    v => js_string(&v),
                };
                view! {
                    <input
                        style=INPUT_STYLE
                        type="number"
                        prop:value=initial
                        on:input=move |ev| {
                            let v = event_target_value(&ev);
                            let val = if v.is_empty() {
                                Value::String(String::new())
                            } else {
                                number_value(&v)
                            };
                            set_key(val);
                        }
                    />
                }
                .into_any()
            }
            "select" => {
                let value_str = move || match current() {
                    Value::Null => String::new(),
                    v => js_string(&v),
                };
                let options = field.options.clone().unwrap_or_default();
                view! {
                    <select
                        style=INPUT_STYLE
                        prop:value=value_str
                        on:change=move |ev| set_key(Value::String(event_target_value(&ev)))
                    >
                        <option value="" disabled=true prop:selected=move || value_str().is_empty()>
                            "Select…"
                        </option>
                        {options
                            .into_iter()
                            .map(|opt| {
                                let o = opt.clone();
                                let v = opt.clone();
                                view! {
                                    <option value=v prop:selected=move || value_str() == o>
                                        {opt}
                                    </option>
                                }
                            })
                            .collect_view()}
                    </select>
                }
                .into_any()
            }
            "multiselect" => {
                let options = field.options.clone().unwrap_or_default();
                let selected = move || -> Vec<String> {
                    match current() {
                        Value::Array(a) => a.iter().map(js_string).collect(),
                        _ => vec![],
                    }
                };
                view! {
                    <div style="display: flex; flex-wrap: wrap; gap: 8px;">
                        {options
                            .into_iter()
                            .map(|opt| {
                                let o = opt.clone();
                                let active = move || selected().contains(&o);
                                let o2 = opt.clone();
                                view! {
                                    <button
                                        type="button"
                                        on:click=move |_| {
                                            let mut sel = selected();
                                            if sel.contains(&o2) {
                                                sel.retain(|s| s != &o2);
                                            } else {
                                                sel.push(o2.clone());
                                            }
                                                            set_key(
                                                Value::Array(sel.into_iter().map(Value::String).collect()),
                                            );
                                        }
                                        style=move || {
                                            let a = active();
                                            format!(
                                                "padding: 6px 12px; border-radius: var(--radius); cursor: pointer; border: 1px solid {}; background: {}; color: {}; font-family: var(--font-ui); font-size: 12px; font-weight: 600;",
                                                if a { "var(--accent-mid)" } else { "var(--border)" },
                                                if a { "var(--accent-dim)" } else { "transparent" },
                                                if a { "var(--accent)" } else { "var(--text-muted)" },
                                            )
                                        }
                                    >
                                        {opt}
                                    </button>
                                }
                            })
                            .collect_view()}
                    </div>
                }
                .into_any()
            }
            // text | textarea | url | schedule
            "textarea" => view! {
                <textarea
                    style=format!("{INPUT_STYLE} height: auto; min-height: 80px; padding: 10px 12px; resize: vertical; font-family: var(--font-mono); font-size: 12px;")
                    placeholder=field.description.clone().unwrap_or_default()
                    prop:value=move || match current() {
                        Value::Null => String::new(),
                        v => js_string(&v),
                    }
                    on:input=move |ev| set_key(Value::String(event_target_value(&ev)))
                ></textarea>
            }
            .into_any(),
            other => view! {
                <input
                    style=INPUT_STYLE
                    type="text"
                    placeholder=text_placeholder(other)
                    prop:value=move || match current() {
                        Value::Null => String::new(),
                        v => js_string(&v),
                    }
                    on:input=move |ev| set_key(Value::String(event_target_value(&ev)))
                />
            }
            .into_any(),
        }
    };

    // Re-render the field list only when the schema itself changes.
    let schema = Memo::new(move |_| module.with(|m| m.config_schema.clone()));
    let module_id = module.with_untracked(|m| m.id.clone());

    view! {
        <div style="display: flex; flex-direction: column; gap: 14px;">
            {move || {
                schema
                    .get()
                    .into_iter()
                    .map(|field| {
                        let label = format!(
                            "{}{}",
                            field.label,
                            if field.required == Some(true) { " *" } else { "" },
                        );
                        let description = field.description.clone().filter(|d| !d.is_empty());
                        view! {
                            <div>
                                <label style=LABEL_STYLE>{label}</label>
                                {render_field(field)}
                                {description
                                    .map(|d| {
                                        view! {
                                            <p style="font-family: var(--font-ui); font-size: 11.5px; color: var(--text-muted); margin: 5px 0px 0px; line-height: 1.4;">
                                                {d}
                                            </p>
                                        }
                                    })}
                            </div>
                        }
                    })
                    .collect_view()
            }}
            // Database section (no separate save button — saved by "Save configuration")
            <ModuleDatabaseSection module_id=module_id handle=db_ref />
            <button
                on:click=save
                disabled=move || saving.get()
                style=move || {
                    format!(
                        "align-self: flex-start; height: 36px; padding: 0px 18px; border: 1px solid var(--accent-mid); border-radius: var(--radius); background: var(--accent-dim); color: var(--accent); font-family: var(--font-ui); font-size: 13px; font-weight: 600; cursor: pointer; opacity: {};",
                        if saving.get() { "0.6" } else { "1" },
                    )
                }
            >
                {move || if saving.get() { "Saving…" } else { "Save configuration" }}
            </button>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn module() -> ActiveModule {
        serde_json::from_value(json!({
            "id": "m",
            "config_schema": [
                {"key": "url", "label": "URL", "type": "url", "required": true},
                {"key": "token", "label": "Token", "type": "secret", "required": true},
                {"key": "n", "label": "N", "type": "number", "default": 5},
                {"key": "tags", "label": "Tags", "type": "multiselect", "required": true},
                {"key": "mode", "label": "Mode", "type": "select", "default": "a"},
                {"key": "note", "label": "Note", "type": "textarea"}
            ],
            "config": {"url": "http://x", "mode": null}
        }))
        .unwrap()
    }

    #[test]
    fn initial_config_uses_value_default_or_empty() {
        let c = initial_config(&module());
        assert_eq!(c["url"], "http://x");
        assert!(!c.contains_key("token"));
        assert_eq!(c["n"], 5);
        assert_eq!(c["tags"], json!([]));
        assert_eq!(c["mode"], "a"); // null config falls through `??`
        assert_eq!(c["note"], "");
    }

    #[test]
    fn required_validation() {
        let m = module();
        let mut c = initial_config(&m);
        let mut s = Map::new();
        let missing = missing_required_fields(&m.config_schema, &c, &s, |_| false);
        assert_eq!(missing, vec!["Token", "Tags"]);
        s.insert("token".into(), json!("  "));
        c.insert("tags".into(), json!(["a"]));
        c.insert("url".into(), json!("   "));
        let missing = missing_required_fields(&m.config_schema, &c, &s, |_| false);
        assert_eq!(missing, vec!["URL", "Token"]);
        let missing = missing_required_fields(&m.config_schema, &c, &s, |k| k == "token");
        assert_eq!(missing, vec!["URL"]);
    }

    #[test]
    fn only_typed_secrets_are_sent() {
        let mut s = Map::new();
        s.insert("a".into(), json!(""));
        s.insert("b".into(), json!("x"));
        let t = touched_secrets(&s);
        assert_eq!(t.len(), 1);
        assert_eq!(t["b"], "x");
    }

    #[test]
    fn number_values_match_js_number() {
        assert_eq!(number_value("15"), json!(15));
        assert_eq!(number_value("1.5"), json!(1.5));
        assert_eq!(number_value("abc"), Value::Null);
        assert_eq!(text_placeholder("schedule"), "e.g. 15m, 300 or 0 0 * * * *");
        assert_eq!(text_placeholder("text"), "");
    }
}
