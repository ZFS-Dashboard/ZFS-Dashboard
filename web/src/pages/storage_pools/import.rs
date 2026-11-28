//! Import Pool modal (one-time import + import configs).

use super::automount::{bind_mount_rows, ADD_BTN};
use super::helpers::*;
use crate::icons::Icon;
use crate::js::Jv;
use leptos::prelude::*;
use serde_json::Value;

fn tab_btn(active: bool) -> String {
    format!(
        "padding: 6px 14px; font-size: 12px; font-family: var(--font-ui); background: {}; border: {}; border-radius: var(--radius); cursor: pointer; color: {}; font-weight: {};",
        if active { "var(--accent-dim)" } else { "transparent" },
        if active { "1px solid var(--accent-mid)" } else { "1px solid transparent" },
        if active { "var(--accent)" } else { "var(--text-muted)" },
        if active { 600 } else { 400 },
    )
}

const CHECK_LBL: &str = "display: flex; align-items: center; gap: 8px; font-size: 13px; color: var(--text-primary); cursor: pointer;";

#[component]
pub fn ImportPoolModal(
    #[prop(into)] on_close: Callback<()>,
    #[prop(into)] on_success: Callback<()>,
) -> impl IntoView {
    let tab = RwSignal::new("import");
    let importable = RwSignal::new(Vec::<Value>::new());
    let scanning = RwSignal::new(true);
    let pool_name = RwSignal::new(String::new());
    let dir = RwSignal::new(String::new());
    let importing = RwSignal::new(false);
    let import_error = RwSignal::new(String::new());

    let configs = RwSignal::new(Vec::<Value>::new());
    let configs_loading = RwSignal::new(true);
    let editing = RwSignal::new(None::<String>);
    let cfg_name = RwSignal::new(String::new());
    let cfg_encrypted = RwSignal::new(false);
    let cfg_key_file = RwSignal::new(String::new());
    let cfg_on_startup = RwSignal::new(true);
    let cfg_enabled = RwSignal::new(true);
    let cfg_binds = RwSignal::new(Vec::<BindMount>::new());
    let cfg_saving = RwSignal::new(false);
    let cfg_error = RwSignal::new(String::new());
    let show_form = RwSignal::new(false);
    let running_config = RwSignal::new(None::<String>);
    let binds_empty = Memo::new(move |_| cfg_binds.with(|b| b.is_empty()));

    let load_configs = move || {
        configs_loading.set(true);
        leptos::task::spawn_local(async move {
            configs.set(
                crate::api::get_import_configs()
                    .await
                    .map(|r| r.arr("configs"))
                    .unwrap_or_default(),
            );
            configs_loading.set(false);
        });
    };
    leptos::task::spawn_local(async move {
        importable.set(
            crate::api::get_importable_pools()
                .await
                .map(|r| r.arr("pools"))
                .unwrap_or_default(),
        );
        scanning.set(false);
    });
    load_configs();

    let handle_import = move || {
        let name = pool_name.get_untracked();
        if name.trim().is_empty() {
            import_error.set("Pool name is required".into());
            return;
        }
        importing.set(true);
        import_error.set(String::new());
        let d = dir.get_untracked();
        leptos::task::spawn_local(async move {
            let d = d.trim().to_string();
            let r =
                crate::api::import_pool(name.trim(), (!d.is_empty()).then_some(d.as_str())).await;
            match r {
                Ok(_) => on_success.run(()),
                Err(e) => import_error.set(if e.is_empty() {
                    "Import failed".into()
                } else {
                    e
                }),
            }
            importing.set(false);
        });
    };

    let open_new = move || {
        editing.set(None);
        cfg_name.set(String::new());
        cfg_encrypted.set(false);
        cfg_key_file.set(String::new());
        cfg_on_startup.set(true);
        cfg_enabled.set(true);
        cfg_binds.set(vec![]);
        cfg_error.set(String::new());
        show_form.set(true);
    };
    let open_edit = move |c: Value| {
        editing.set(Some(c.s("name")));
        cfg_name.set(c.s("name"));
        cfg_encrypted.set(c.t("encrypted"));
        cfg_key_file.set(c.s("key_file"));
        cfg_on_startup.set(c.t("import_on_startup"));
        cfg_enabled.set(c.t("enabled"));
        cfg_binds.set(parse_bind_mounts(&c));
        cfg_error.set(String::new());
        show_form.set(true);
    };
    let save_config = move || {
        let name = cfg_name.get_untracked();
        if name.trim().is_empty() {
            cfg_error.set("Pool name is required".into());
            return;
        }
        cfg_saving.set(true);
        cfg_error.set(String::new());
        let payload = import_config_payload(
            name.trim(),
            cfg_encrypted.get_untracked(),
            &cfg_key_file.get_untracked(),
            cfg_on_startup.get_untracked(),
            cfg_enabled.get_untracked(),
            &cfg_binds.get_untracked(),
            &[],
            None,
        );
        let ed = editing.get_untracked();
        leptos::task::spawn_local(async move {
            let r = match ed {
                Some(n) => crate::api::update_import_config(&n, payload).await,
                None => crate::api::save_import_config(payload).await,
            };
            match r {
                Ok(_) => {
                    show_form.set(false);
                    load_configs();
                }
                Err(e) => cfg_error.set(if e.is_empty() {
                    "Save failed".into()
                } else {
                    e
                }),
            }
            cfg_saving.set(false);
        });
    };
    let delete_config = move |name: String| {
        leptos::task::spawn_local(async move {
            if crate::api::delete_import_config(&name).await.is_ok() {
                load_configs();
            }
        });
    };
    let run_config = move |name: String| {
        running_config.set(Some(name.clone()));
        leptos::task::spawn_local(async move {
            if crate::api::run_import_config(&name).await.is_ok() {
                on_success.run(());
            }
            running_config.set(None);
        });
    };

    let import_tab = move || {
        view! {
            <div style="display: flex; flex-direction: column; gap: 16px;">
                {move || if scanning.get() {
                    Some(view! {
                        <div style="display: flex; align-items: center; gap: 10px; padding: 12px 0; justify-content: center; color: var(--text-muted);">
                            <Icon name="Loader2" size=14.0 style=SPIN />
                            <span style="font-size: 12px;">"Scanning for importable pools…"</span>
                        </div>
                    }.into_any())
                } else {
                    let list = importable.get();
                    (!list.is_empty()).then(|| view! {
                        <div>
                            <label style=LABEL>"Detected Pools"</label>
                            <div style="display: flex; flex-direction: column; gap: 6px;">
                                {list.into_iter().map(|p| {
                                    let name = p.s("name");
                                    let n2 = name.clone();
                                    let n3 = name.clone();
                                    let state = p.os("state");
                                    let badge = if state.as_deref() == Some("ONLINE") { "badge badge-success" } else { "badge badge-warning" };
                                    view! {
                                        <button on:click=move |_| pool_name.set(n2.clone()) style=move || {
                                            let sel = pool_name.get() == n3;
                                            format!("display: flex; align-items: center; justify-content: space-between; padding: 10px 14px; background: {}; border: 1px solid {}; border-radius: var(--radius); cursor: pointer; transition: all 0.12s;",
                                                if sel { "var(--accent-dim)" } else { "var(--bg-elevated)" }, if sel { "var(--accent-mid)" } else { "var(--border)" })
                                        }>
                                            <span style="font-size: 13px; color: var(--text-primary); font-weight: 600;">{name}</span>
                                            <span class=badge>{state.unwrap_or_else(|| "UNKNOWN".into())}</span>
                                        </button>
                                    }
                                }).collect_view()}
                            </div>
                        </div>
                    }.into_any())
                }}
                <div>
                    <label style=LABEL>"Pool Name"</label>
                    <input style=INPUT type="text" placeholder="e.g. tank" prop:value=move || pool_name.get() on:input=move |e| pool_name.set(event_target_value(&e)) />
                </div>
                <div>
                    <label style=LABEL>"Search Directory (optional)"</label>
                    <input style=format!("{INPUT} font-family: var(--font-mono);") type="text" placeholder="/mnt/disk1" prop:value=move || dir.get() on:input=move |e| dir.set(event_target_value(&e)) />
                </div>
                {move || (!import_error.get().is_empty()).then(|| view! { <div style=ERROR_BOX>{import_error.get()}</div> })}
                <div style="display: flex; gap: 10px; margin-top: 4px;">
                    <button class="btn btn-secondary" style="flex: 1;" on:click=move |_| on_close.run(())>"Cancel"</button>
                    <button class="btn btn-primary" style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 6px;"
                        on:click=move |_| handle_import() disabled=move || importing.get() || pool_name.get().trim().is_empty()>
                        <Icon name=Signal::derive(move || if importing.get() { "Loader2".to_string() } else { "Download".to_string() }) size=14.0
                            style=Signal::derive(move || if importing.get() { SPIN.to_string() } else { String::new() }) />
                        {move || if importing.get() { "Importing…" } else { "Import Pool" }}
                    </button>
                </div>
            </div>
        }
    };

    let configs_list = move || {
        view! {
            <div style="display: flex; flex-direction: column; gap: 16px;">
                {move || {
                    if configs_loading.get() {
                        return view! {
                            <div style="display: flex; justify-content: center; padding: 16px 0; color: var(--text-muted);">
                                <Icon name="Loader2" size=14.0 style=SPIN />
                            </div>
                        }.into_any();
                    }
                    let cs = configs.get();
                    if cs.is_empty() {
                        return view! { <div style="text-align: center; padding: 24px 0; color: var(--text-muted); font-size: 13px;">"No import configs yet"</div> }.into_any();
                    }
                    view! {
                        <div style="display: flex; flex-direction: column; gap: 8px;">
                            {cs.into_iter().map(|c| {
                                let name = c.s("name");
                                let (n1, n2, n3) = (name.clone(), name.clone(), name.clone());
                                let n4 = name.clone();
                                let c2 = c.clone();
                                let nb = c.arr("bind_mounts").len();
                                view! {
                                    <div style="padding: 12px 14px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius);">
                                        <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 8px;">
                                            <span style="font-size: 13px; font-weight: 600; color: var(--text-primary);">{name}</span>
                                            <div style="display: flex; gap: 6px;">
                                                <button class="btn btn-secondary" style="padding: 3px 10px; font-size: 11px;" on:click=move |_| run_config(n1.clone())
                                                    disabled=move || running_config.get().as_deref() == Some(n4.as_str())>
                                                    {move || if running_config.get().as_deref() == Some(n2.as_str()) {
                                                        view! { <Icon name="Loader2" size=11.0 style=SPIN /> }.into_any()
                                                    } else { "Run".into_any() }}
                                                </button>
                                                <button class="btn btn-secondary" style="padding: 3px 10px; font-size: 11px;" on:click=move |_| open_edit(c2.clone())>"Edit"</button>
                                                <button class="btn btn-secondary" style="padding: 3px 10px; font-size: 11px; color: var(--danger);" on:click=move |_| delete_config(n3.clone())>
                                                    <Icon name="Trash2" size=11.0 />
                                                </button>
                                            </div>
                                        </div>
                                        <div style="display: flex; gap: 6px; flex-wrap: wrap;">
                                            <span class=if c.t("enabled") { "badge badge-success" } else { "badge" }>{if c.t("enabled") { "Enabled" } else { "Disabled" }}</span>
                                            {c.t("import_on_startup").then(|| view! { <span class="badge badge-info">"Auto-import"</span> })}
                                            {c.t("encrypted").then(|| view! { <span class="badge badge-warning">"Encrypted"</span> })}
                                            {(nb > 0).then(|| view! { <span class="badge">{nb}" bind mount"{plural_s(nb)}</span> })}
                                        </div>
                                    </div>
                                }
                            }).collect_view()}
                        </div>
                    }.into_any()
                }}
                <div style="display: flex; gap: 10px;">
                    <button class="btn btn-secondary" style="flex: 1;" on:click=move |_| on_close.run(())>"Close"</button>
                    <button class="btn btn-primary" style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 6px;" on:click=move |_| open_new()>
                        <Icon name="Plus" size=13.0 />" New Config"
                    </button>
                </div>
            </div>
        }
    };

    let config_form = move || {
        view! {
            <div style="display: flex; flex-direction: column; gap: 14px;">
                <div style="font-size: 13px; font-weight: 600; color: var(--text-primary); margin-bottom: 2px;">
                    {move || match editing.get() { Some(n) => format!("Edit: {n}"), None => "New Import Config".into() }}
                </div>
                <div>
                    <label style=LABEL>"Pool Name"</label>
                    <input style=INPUT type="text" placeholder="e.g. tank" prop:value=move || cfg_name.get()
                        on:input=move |e| cfg_name.set(event_target_value(&e)) disabled=move || editing.get().is_some() />
                </div>
                <div style="display: flex; gap: 20px;">
                    <label style=CHECK_LBL>
                        <input type="checkbox" prop:checked=move || cfg_enabled.get() on:change=move |e| cfg_enabled.set(event_target_checked(&e)) />" Enabled"
                    </label>
                    <label style=CHECK_LBL>
                        <input type="checkbox" prop:checked=move || cfg_on_startup.get() on:change=move |e| cfg_on_startup.set(event_target_checked(&e)) />" Auto-import on startup"
                    </label>
                    <label style=CHECK_LBL>
                        <input type="checkbox" prop:checked=move || cfg_encrypted.get() on:change=move |e| cfg_encrypted.set(event_target_checked(&e)) />" Encrypted"
                    </label>
                </div>
                {move || cfg_encrypted.get().then(|| view! {
                    <div>
                        <label style=LABEL>"Key File Path (optional)"</label>
                        <input style=format!("{INPUT} font-family: var(--font-mono);") type="text" placeholder="/etc/zfs/keys/tank.key"
                            prop:value=move || cfg_key_file.get() on:input=move |e| cfg_key_file.set(event_target_value(&e)) />
                    </div>
                })}
                <div>
                    <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 6px;">
                        <label style=LABEL>"Bind Mounts"</label>
                        <button class="btn btn-secondary" style=ADD_BTN on:click=move |_| cfg_binds.update(|b| b.push(BindMount::default()))>
                            <Icon name="Plus" size=11.0 />" Add"
                        </button>
                    </div>
                    {move || if binds_empty.get() {
                        view! { <div style="font-size: 12px; color: var(--text-muted); padding: 6px 0;">"None configured"</div> }.into_any()
                    } else {
                        view! { <div style="display: flex; flex-direction: column; gap: 6px;">{bind_mount_rows(cfg_binds)}</div> }.into_any()
                    }}
                </div>
                {move || (!cfg_error.get().is_empty()).then(|| view! { <div style=ERROR_BOX>{cfg_error.get()}</div> })}
                <div style="display: flex; gap: 10px; margin-top: 4px;">
                    <button class="btn btn-secondary" style="flex: 1;" on:click=move |_| show_form.set(false)>"Back"</button>
                    <button class="btn btn-primary" style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 6px;"
                        on:click=move |_| save_config() disabled=move || cfg_saving.get() || cfg_name.get().trim().is_empty()>
                        <Icon name=Signal::derive(move || if cfg_saving.get() { "Loader2".to_string() } else { "Check".to_string() }) size=13.0
                            style=Signal::derive(move || if cfg_saving.get() { SPIN.to_string() } else { String::new() }) />
                        {move || if cfg_saving.get() { "Saving…" } else { "Save Config" }}
                    </button>
                </div>
            </div>
        }
    };

    view! {
        <div class="modal-overlay" style=OVERLAY on:click=move |_| on_close.run(())>
            <div class="modal-box" style=format!("{BOX} max-width: 560px; width: 100%; max-height: 85vh; overflow-y: auto;") on:click=|e| e.stop_propagation()>
                <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 20px;">
                    <h3 style=TITLE>"Import Pool"</h3>
                    <button on:click=move |_| on_close.run(()) style=CLOSE_BTN><Icon name="X" size=16.0 /></button>
                </div>
                <div style="display: flex; gap: 6px; margin-bottom: 20px;">
                    <button style=move || tab_btn(tab.get() == "import") on:click=move |_| tab.set("import")>"One-time Import"</button>
                    <button style=move || tab_btn(tab.get() == "configs") on:click=move |_| tab.set("configs")>"Import Configs"</button>
                </div>
                {move || match (tab.get(), show_form.get()) {
                    ("import", _) => import_tab().into_any(),
                    (_, false) => configs_list().into_any(),
                    (_, true) => config_form().into_any(),
                }}
            </div>
        </div>
    }
}
