//! Pool settings slide-in panel (scrub schedule, properties, destroy).

use super::helpers::*;
use super::spindown::DiskSpindownSettings;
use crate::icons::Icon;
use crate::js::Jv;
use crate::notifications::{use_notifications, NotifType};
use leptos::prelude::*;
use serde_json::json;
use std::time::Duration;

fn big_toggle(on: bool, border: &str) -> String {
    format!(
        "width: 44px; height: 22px; border-radius: 11px; flex-shrink: 0; background: {}; border: 1px solid {border}; position: relative; cursor: pointer; transition: all 0.2s;",
        if on { "var(--success)" } else { "var(--bg-elevated)" }
    )
}

fn big_knob(on: bool) -> String {
    format!(
        "position: absolute; top: 2px; left: {}px; width: 16px; height: 16px; border-radius: 8px; background: #fff; transition: left 0.2s;",
        if on { 22 } else { 2 }
    )
}

#[component]
fn ScrubScheduleSettings(
    #[prop(into)] value: Signal<String>,
    #[prop(into)] on_change: Callback<String>,
) -> impl IntoView {
    let parsed = Memo::new(move |_| parse_scrub_schedule(&value.get()));
    let enabled = Memo::new(move |_| parsed.with(|p| p.t("enabled")));
    let ty = Memo::new(move |_| parsed.with(|p| p.os("type").unwrap_or_else(|| "monthly".into())));
    let cron = move || parsed.with(|p| p.os("cron").unwrap_or_else(|| "0 0 0 1 * * *".into()));
    let update = move |u: &[(&str, serde_json::Value)]| {
        on_change.run(merge_scrub_schedule(&parsed.get_untracked(), u))
    };

    view! {
        <div style="padding-bottom: 16px;">
            <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 12px;">
                <div>
                    <div style=move || format!("font-size: 13px; font-weight: 600; color: {}; font-family: var(--font-ui);", if enabled.get() { "var(--accent)" } else { "var(--text-primary)" })>
                        "Automated Scrub Schedule"
                    </div>
                    <div style="font-size: 11px; color: var(--text-muted); font-family: var(--font-ui); margin-top: 2px;">
                        "Periodically verify pool data integrity"
                    </div>
                </div>
                <button
                    on:click=move |_| if enabled.get_untracked() { on_change.run("off".into()) } else { update(&[("enabled", json!(true))]) }
                    style=move || big_toggle(enabled.get(), if enabled.get() { "var(--success)" } else { "var(--border)" })
                >
                    <div style=move || big_knob(enabled.get()) />
                </button>
            </div>
            {move || enabled.get().then(|| view! {
                <div class="fx-expand" style="overflow: hidden;">
                    <div style="background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); padding: 12px 16px; margin-top: 8px;">
                        <label style=LABEL>"Frequency"</label>
                        <select style=format!("{SELECT} margin-bottom: 12px;") prop:value=move || ty.get()
                            on:change=move |e| {
                                let t = event_target_value(&e);
                                let c = cron_for_type(&t, &cron());
                                update(&[("type", json!(t)), ("cron", json!(c))]);
                            }>
                            {[("daily", "Every Day"), ("weekly", "Every Week (Monday)"), ("monthly", "Every Month (1st)"), ("custom", "Custom (Cron Expression)")]
                                .into_iter().map(|(v, l)| view! { <option value=v selected=move || ty.get() == v>{l}</option> }).collect_view()}
                        </select>
                        {move || (ty.get() == "custom").then(|| view! {
                            <div>
                                <label style=LABEL>"Cron Expression (Sec Min Hour Day Month DoW Year)"</label>
                                <input type="text" style=format!("{INPUT} font-family: var(--font-mono);") prop:value=cron
                                    on:input=move |e| update(&[("cron", json!(event_target_value(&e)))]) placeholder="0 0 0 1 * * *" />
                                <div style="font-size: 10px; color: var(--text-muted); margin-top: 6px; font-family: var(--font-mono);">
                                    "Requires 6 or 7 fields (Seconds Minutes Hours DayOfMonth Month DayOfWeek [Year])"
                                </div>
                            </div>
                        })}
                    </div>
                </div>
            })}
        </div>
    }
}

#[component]
fn PopoutPropRow(
    def: &'static PropDef,
    #[prop(into)] value: Signal<String>,
    #[prop(into)] current_value: Signal<String>,
    #[prop(into)] on_change: Callback<String>,
) -> impl IntoView {
    let changed = move || value.get() != current_value.get();
    let input_style = move || {
        format!(
            "width: 120px; height: 30px; padding: 0 8px; flex-shrink: 0; background: var(--bg-elevated); border: 1px solid {}; border-radius: var(--radius-sm); color: var(--text-primary); font-family: var(--font-mono); font-size: 11px; outline: none;",
            if changed() { "var(--accent)" } else { "var(--border)" }
        )
    };
    let control = match def.ty {
        "toggle" => view! {
            <button
                on:click=move |_| on_change.run(if value.get_untracked() == "on" { "off".into() } else { "on".into() })
                style=move || {
                    let on = value.get() == "on";
                    big_toggle(on, if on { "var(--success)" } else if changed() { "var(--accent)" } else { "var(--border)" })
                }
            >
                <div style=move || big_knob(value.get() == "on") />
            </button>
        }
        .into_any(),
        "select" => view! {
            <select prop:value=move || value.get() on:change=move |e| on_change.run(event_target_value(&e)) style=move || format!("{} cursor: pointer;", input_style())>
                {def.options.iter().map(|o| view! { <option value=*o selected=move || value.get() == *o>{*o}</option> }).collect_view()}
            </select>
        }
        .into_any(),
        _ => view! {
            <input type="text" prop:value=move || value.get() on:input=move |e| on_change.run(event_target_value(&e)) placeholder="value" style=input_style />
        }
        .into_any(),
    };
    let desc = if def.desc.is_empty() {
        def.name
    } else {
        def.desc
    };
    view! {
        <div style="display: flex; align-items: center; gap: 12px; padding: 10px 0; border-bottom: 1px solid var(--border-subtle);">
            <div style="flex: 1; min-width: 0px;">
                <div style=move || format!("font-size: 12px; font-weight: 500; color: {}; font-family: var(--font-ui);", if changed() { "var(--accent)" } else { "var(--text-primary)" })>
                    {def.label}
                </div>
                <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-ui); margin-top: 2px; line-height: 1.4;">{desc}</div>
            </div>
            {control}
        </div>
    }
}

fn section_header(title: &'static str) -> impl IntoView {
    view! {
        <div style="display: flex; align-items: center; gap: 8px; margin-top: 20px; margin-bottom: 2px; padding-bottom: 8px; border-bottom: 1px solid var(--border);">
            <span style="font-size: 10px; font-weight: 700; letter-spacing: 0.1em; text-transform: uppercase; color: var(--text-muted); font-family: var(--font-ui);">{title}</span>
        </div>
    }
}

#[component]
pub fn SettingsPopout(
    pool_name: String,
    #[prop(into)] on_close: Callback<()>,
    #[prop(into)] on_saved: Callback<()>,
) -> impl IntoView {
    let notif = use_notifications();
    let visible = RwSignal::new(false);
    let loading = RwSignal::new(true);
    let saving = RwSignal::new(false);
    let props = RwSignal::new(Vec::<(String, String)>::new());
    let edits = RwSignal::new(Vec::<(String, String)>::new());
    let error = RwSignal::new(None::<String>);
    let show_destroy = RwSignal::new(false);
    let destroy_input = RwSignal::new(String::new());
    let destroying = RwSignal::new(false);
    let pool = StoredValue::new(pool_name.clone());
    let spindown_info = RwSignal::new(None::<serde_json::Value>);
    let spindown_error = RwSignal::new(None::<String>);
    let spindown_minutes = RwSignal::new(0u32);
    let spindown_original = RwSignal::new(0u32);
    let spindown_refreshing = RwSignal::new(false);

    request_animation_frame(move || visible.set(true));

    let close = move || {
        visible.set(false);
        set_timeout(move || on_close.run(()), Duration::from_millis(310));
    };

    let load = move || {
        loading.set(true);
        error.set(None);
        leptos::task::spawn_local(async move {
            match crate::api::get_pool_settings(&pool.get_value()).await {
                Ok(res) => {
                    let m = settings_map(&res);
                    props.set(m.clone());
                    edits.set(m);
                }
                Err(e) => error.set(Some(if e.is_empty() {
                    "Failed to load settings".into()
                } else {
                    e
                })),
            }
            loading.set(false);
        });
        // Spindown is independent: a failure here must not break the rest of the panel.
        leptos::task::spawn_local(async move {
            match crate::api::get_pool_spindown(&pool.get_value()).await {
                Ok(res) => {
                    let m = res.n("minutes") as u32;
                    spindown_info.set(Some(res));
                    spindown_error.set(None);
                    spindown_minutes.set(m);
                    spindown_original.set(m);
                }
                Err(e) => {
                    spindown_info.set(None);
                    spindown_error.set(Some(if e.is_empty() {
                        "Failed to load spindown settings".into()
                    } else {
                        e
                    }));
                }
            }
        });
    };
    load();

    let refresh_spindown = Callback::new(move |_| {
        spindown_refreshing.set(true);
        leptos::task::spawn_local(async move {
            match crate::api::get_pool_spindown(&pool.get_value()).await {
                Ok(res) => {
                    spindown_info.set(Some(res));
                    spindown_error.set(None);
                }
                Err(e) => spindown_error.set(Some(if e.is_empty() {
                    "Failed to refresh spindown status".into()
                } else {
                    e
                })),
            }
            spindown_refreshing.set(false);
        });
    });
    let spindown_changed = move || {
        spindown_error.with(|e| e.is_none()) && spindown_minutes.get() != spindown_original.get()
    };

    let pending_count = Memo::new(move |_| {
        edits.with(|e| props.with(|p| changed_settings(e, p).len()))
            + usize::from(spindown_changed())
    });

    let handle_save = move || {
        let changed = edits.with_untracked(|e| props.with_untracked(|p| changed_settings(e, p)));
        let spin = spindown_changed();
        if changed.is_empty() && !spin {
            close();
            return;
        }
        saving.set(true);
        leptos::task::spawn_local(async move {
            let name = pool.get_value();
            let mut result = Ok(());
            for (k, v) in &changed {
                // The scrub schedule has no POOL_PROP_DEFS entry (rendered separately).
                let r = if k == SCRUB_SCHEDULE_KEY {
                    Some(crate::api::set_pool_setting(&name, "dataset", k, v).await)
                } else if let Some(def) = prop_def(k) {
                    Some(crate::api::set_pool_setting(&name, def.scope, k, v).await)
                } else {
                    None
                };
                if let Some(Err(e)) = r {
                    result = Err(e);
                    break;
                }
            }
            if result.is_ok() && spin {
                match crate::api::set_pool_spindown(&name, spindown_minutes.get_untracked()).await {
                    Ok(res) => {
                        let failed: Vec<String> = res
                            .arr("disks")
                            .iter()
                            .filter_map(|d| d.os("error").map(|e| format!("{}: {e}", d.s("name"))))
                            .collect();
                        if !failed.is_empty() {
                            notif.notify(
                                NotifType::Warning,
                                "Spindown Partially Applied",
                                failed.join("; "),
                            );
                        }
                    }
                    Err(e) => result = Err(e),
                }
            }
            match result {
                Ok(()) => {
                    on_saved.run(());
                    close();
                }
                Err(e) => notif.notify(
                    NotifType::Error,
                    "Save Failed",
                    if e.is_empty() {
                        "Save failed".to_string()
                    } else {
                        e
                    },
                ),
            }
            saving.set(false);
        });
    };

    // Escape closes the panel.
    let key_handle = window_event_listener(leptos::ev::keydown, move |e| {
        if e.key() == "Escape" {
            close();
        }
    });
    on_cleanup(move || key_handle.remove());

    let edit_of = move |k: &'static str| {
        Signal::derive(move || edits.with(|e| map_get(e, k).unwrap_or("").to_string()))
    };
    let prop_of = move |k: &'static str| {
        Signal::derive(move || props.with(|p| map_get(p, k).unwrap_or("").to_string()))
    };
    let set_edit =
        move |k: &'static str| Callback::new(move |v: String| edits.update(|e| map_set(e, k, v)));

    let prop_rows = move |scope: &'static str| {
        prop_groups(scope)
            .into_iter()
            .map(|group| {
                view! {
                    <div>
                        {section_header(group)}
                        {POOL_PROP_DEFS.iter().filter(|d| d.scope == scope && d.group == group).map(|def| view! {
                            <PopoutPropRow def=def value=edit_of(def.name) current_value=prop_of(def.name) on_change=set_edit(def.name) />
                        }).collect_view()}
                    </div>
                }
            })
            .collect_view()
    };

    let do_destroy = move || {
        let name = pool.get_value();
        if destroy_input.get_untracked() != name {
            return;
        }
        destroying.set(true);
        leptos::task::spawn_local(async move {
            match crate::api::destroy_pool(&name).await {
                Ok(_) => {
                    // Pre-warm the disk cache so the next picker sees in_use:false.
                    leptos::task::spawn_local(async move {
                        let _ = crate::api::get_enriched_disks().await;
                    });
                    on_saved.run(());
                    close();
                }
                Err(e) => {
                    notif.notify(
                        NotifType::Error,
                        "Destroy Failed",
                        if e.is_empty() {
                            "Destroy failed".to_string()
                        } else {
                            e
                        },
                    );
                    destroying.set(false);
                }
            }
        });
    };

    let pn_hdr = pool_name.clone();

    let body = move || {
        let pn = pool.get_value();
        let pn2 = pn.clone();
        let pn3 = pn.clone();
        view! {
            <div style="padding-top: 16px; padding-bottom: 4px;">
                {section_header("Scrub Schedule")}
                <div style="margin-top: 12px;">
                    <ScrubScheduleSettings
                        value=Signal::derive(move || edits.with(|e| map_get(e, SCRUB_SCHEDULE_KEY).map(String::from))
                            .or_else(|| props.with(|p| map_get(p, SCRUB_SCHEDULE_KEY).map(String::from)))
                            .unwrap_or_else(|| "off".into()))
                        on_change=Callback::new(move |v: String| edits.update(|e| map_set(e, SCRUB_SCHEDULE_KEY, v)))
                    />
                </div>
            </div>
            <div style="padding-bottom: 4px;">
                {section_header("Disk Spindown")}
                <div style="margin-top: 12px;">
                    <DiskSpindownSettings
                        minutes=spindown_minutes
                        on_change=Callback::new(move |m: u32| spindown_minutes.set(m))
                        info=spindown_info
                        load_error=spindown_error
                        refreshing=spindown_refreshing
                        on_refresh=refresh_spindown
                    />
                </div>
            </div>
            <div style="padding-top: 8px;">{prop_rows("pool")}</div>
            <div style="margin-top: 12px;">
                <div style="font-size: 11px; font-weight: 600; color: var(--accent); font-family: var(--font-ui); letter-spacing: 0.03em; margin-bottom: 4px; margin-top: 8px;">
                    "Default Dataset Properties"
                </div>
                {prop_rows("dataset")}
            </div>
            <div style="margin-top: 24px; margin-bottom: 24px;">
                <div style="border-top: 1px solid rgba(239,68,68,0.25); padding-top: 16px;">
                    <div style="font-size: 10px; font-weight: 700; letter-spacing: 0.1em; text-transform: uppercase; color: var(--danger); font-family: var(--font-ui); margin-bottom: 12px;">
                        "Danger Zone"
                    </div>
                    <div style="background: rgba(239,68,68,0.04); border: 1px solid rgba(239,68,68,0.15); border-radius: var(--radius); padding: 12px 14px;">
                        <div style="font-size: 12px; font-weight: 600; color: var(--text-primary); font-family: var(--font-ui); margin-bottom: 4px;">"Destroy Pool"</div>
                        <div style="font-size: 11px; color: var(--text-muted); font-family: var(--font-ui); margin-bottom: 12px; line-height: 1.5;">
                            "Permanently destroys this pool and all data within it. This cannot be undone."
                        </div>
                        {move || if !show_destroy.get() {
                            view! {
                                <button class="btn" style="height: 30px; padding: 0 14px; font-size: 11px; background: rgba(239,68,68,0.1); border: 1px solid rgba(239,68,68,0.3); color: var(--danger); cursor: pointer; border-radius: var(--radius); display: flex; align-items: center; gap: 6px;"
                                    on:click=move |_| { show_destroy.set(true); destroy_input.set(String::new()); }>
                                    <Icon name="Trash2" size=11.0 />" Destroy Pool"
                                </button>
                            }.into_any()
                        } else {
                            let pn2 = pn2.clone();
                            let pn3 = pn3.clone();
                            let pn4 = pn3.clone();
                            let input_ref = NodeRef::<leptos::html::Input>::new();
                            Effect::new(move |_| if let Some(i) = input_ref.get() { let _ = i.focus(); });
                            view! {
                                <div style="display: flex; flex-direction: column; gap: 8px;">
                                    <div style="font-size: 11px; color: var(--danger); font-family: var(--font-ui);">
                                        "Type "<strong>{pn2.clone()}</strong>" to confirm:"
                                    </div>
                                    <input node_ref=input_ref type="text" prop:value=move || destroy_input.get() on:input=move |e| destroy_input.set(event_target_value(&e))
                                        placeholder=pn2.clone() style=format!("{INPUT} font-size: 12px; padding: 6px 10px; border-color: rgba(239,68,68,0.4);") />
                                    <div style="display: flex; gap: 6px;">
                                        <button class="btn btn-secondary" style="flex: 1; font-size: 11px; padding: 5px 10px;"
                                            on:click=move |_| { show_destroy.set(false); destroy_input.set(String::new()); }>"Cancel"</button>
                                        <button class="btn"
                                            disabled=move || destroy_input.get() != pn4 || destroying.get()
                                            style=move || {
                                                let ok = destroy_input.get() == pn3;
                                                format!("flex: 1; font-size: 11px; padding: 5px 10px; background: rgba(239,68,68,0.15); border: 1px solid rgba(239,68,68,0.4); color: var(--danger); cursor: {}; border-radius: var(--radius); display: flex; align-items: center; justify-content: center; gap: 5px; opacity: {};",
                                                    if ok { "pointer" } else { "not-allowed" }, if ok { "1" } else { "0.5" })
                                            }
                                            on:click=move |_| do_destroy()>
                                            <Icon name=Signal::derive(move || if destroying.get() { "Loader2".to_string() } else { "Trash2".to_string() }) size=11.0
                                                style=Signal::derive(move || if destroying.get() { SPIN.to_string() } else { String::new() }) />
                                            {move || if destroying.get() { "Destroying…" } else { "Confirm Destroy" }}
                                        </button>
                                    </div>
                                </div>
                            }.into_any()
                        }}
                    </div>
                </div>
            </div>
        }
    };

    view! {
        <div on:click=move |_| close()
            style=move || format!("position: fixed; inset: 0px; z-index: 400; background: rgba(0,0,0,0.4); opacity: {}; transition: opacity 300ms ease;", if visible.get() { 1 } else { 0 }) />
        <div style=move || format!("position: fixed; top: 0px; right: 0px; bottom: 0px; z-index: 401; width: 400px; max-width: 100vw; background: var(--bg-surface); border-left: 1px solid var(--border); display: flex; flex-direction: column; transform: {}; transition: transform 300ms ease; box-shadow: -8px 0 40px rgba(0,0,0,0.5);",
            if visible.get() { "translateX(0)" } else { "translateX(100%)" })>
            <div style="display: flex; align-items: center; justify-content: space-between; padding: 16px 20px; border-bottom: 1px solid var(--border); flex-shrink: 0;">
                <div>
                    <div style="font-family: var(--font-mono); font-size: 16px; font-weight: 700; color: var(--text-primary);">{pn_hdr}</div>
                    <div style="font-family: var(--font-ui); font-size: 12px; color: var(--text-muted); margin-top: 2px;">"Pool Settings"</div>
                </div>
                <button on:click=move |_| close() style="background: none; border: none; cursor: pointer; color: var(--text-muted); padding: 4px; display: flex; align-items: center;">
                    <Icon name="X" size=16.0 />
                </button>
            </div>

            <div style="flex: 1; overflow-y: auto; padding: 0 20px;" class="no-scrollbar">
                {move || {
                    if loading.get() {
                        view! {
                            <div style="display: flex; flex-direction: column; gap: 10px; padding-top: 20px;">
                                {(0..7).map(|_| view! { <div class="skeleton" style="height: 48px; border-radius: var(--radius);" /> }).collect_view()}
                            </div>
                        }.into_any()
                    } else if let Some(err) = error.get() {
                        view! {
                            <div style="padding-top: 32px; text-align: center;">
                                <div style="font-size: 13px; color: var(--danger); font-family: var(--font-ui); margin-bottom: 16px;">{err}</div>
                                <button class="btn btn-secondary" on:click=move |_| load()>"Retry"</button>
                            </div>
                        }.into_any()
                    } else {
                        body().into_any()
                    }
                }}
            </div>

            <div style="border-top: 1px solid var(--border); padding: 14px 20px; flex-shrink: 0; background: var(--bg-elevated);">
                {move || {
                    let e = edits.with(|e| map_get(e, "compression").unwrap_or("").to_string());
                    let p = props.with(|p| map_get(p, "compression").unwrap_or("").to_string());
                    (!e.is_empty() && !p.is_empty() && e != p).then(|| view! {
                        <div style="background: rgba(234,179,8,0.06); border: 1px solid rgba(234,179,8,0.25); border-radius: var(--radius-sm); padding: 10px 12px; margin-bottom: 12px; display: flex; gap: 8px; align-items: flex-start;">
                            <Icon name="AlertTriangle" size=15.0 style="color: var(--warning); flex-shrink: 0; margin-top: 1px;" />
                            <span style="font-size: 11px; color: var(--warning); font-family: var(--font-ui); line-height: 1.4;">
                                <strong>"Notice:"</strong>" Changing compression only affects newly written data. To compress existing files, you should run a "<strong>"Pool Rewrite (scrub)"</strong>" after saving."
                            </span>
                        </div>
                    })
                }}
                {move || {
                    let n = pending_count.get();
                    (n > 0).then(|| view! {
                        <div style="font-size: 11px; color: var(--accent); font-family: var(--font-ui); margin-bottom: 10px;">
                            {format!("{n} pending change{}", plural_s(n))}
                        </div>
                    })
                }}
                <button class="btn btn-primary" style="width: 100%; display: flex; align-items: center; justify-content: center; gap: 6px; margin-bottom: 8px;"
                    on:click=move |_| handle_save() disabled=move || saving.get() || loading.get()>
                    {move || saving.get().then(|| view! { <Icon name="Loader2" size=13.0 style=SPIN /> })}
                    {move || {
                        let n = pending_count.get();
                        if saving.get() { "Saving…".to_string() } else if n > 0 { format!("Save {n} Change{}", plural_s(n)) } else { "Save Changes".to_string() }
                    }}
                </button>
                <button class="btn btn-secondary" style="width: 100%;" on:click=move |_| close()>"Cancel"</button>
            </div>
        </div>
    }
}
