//! Per-pool Auto-Mount config modal (BETA).

use super::helpers::*;
use crate::icons::Icon;
use crate::js::Jv;
use crate::notifications::{use_notifications, NotifType};
use leptos::prelude::*;

/// 36×20 toggle switch (`toggleEl`).
pub fn toggle_el(value: RwSignal<bool>) -> impl IntoView {
    view! {
        <button on:click=move |_| value.update(|v| *v = !*v) style=move || {
            let on = value.get();
            format!("width: 36px; height: 20px; border-radius: 10px; background: {}; border: 1px solid {}; position: relative; cursor: pointer; transition: all 0.2s; flex-shrink: 0;",
                if on { "var(--accent)" } else { "var(--bg-elevated)" }, if on { "var(--accent)" } else { "var(--border)" })
        }>
            <div style=move || format!("position: absolute; top: 2px; left: {}px; width: 14px; height: 14px; border-radius: 7px; background: #fff; transition: left 0.2s;", if value.get() { 17 } else { 2 }) />
        </button>
    }
}

pub const SMALL_INPUT: &str = "flex: 1; font-family: var(--font-mono); font-size: 11px;";
pub const RM_BTN: &str =
    "background: none; border: none; cursor: pointer; color: var(--danger); padding: 4px;";
pub const ADD_BTN: &str =
    "padding: 3px 10px; font-size: 11px; display: flex; align-items: center; gap: 4px;";

/// Editable list of bind mounts (source → target rows).
pub fn bind_mount_rows(list: RwSignal<Vec<BindMount>>) -> impl IntoView {
    let len = Memo::new(move |_| list.with(|l| l.len()));
    move || {
        let n = len.get();
        (0..n)
            .map(|i| {
                view! {
                    <div style="display: flex; gap: 6px; align-items: center;">
                        <input style=format!("{INPUT} {SMALL_INPUT}") placeholder="source"
                            prop:value=move || list.with(|l| l.get(i).map(|b| b.source.clone()).unwrap_or_default())
                            on:input=move |e| { let v = event_target_value(&e); list.update(|l| if let Some(b) = l.get_mut(i) { b.source = v; }) } />
                        <span style="color: var(--text-muted); font-size: 12px;">"→"</span>
                        <input style=format!("{INPUT} {SMALL_INPUT}") placeholder="target"
                            prop:value=move || list.with(|l| l.get(i).map(|b| b.target.clone()).unwrap_or_default())
                            on:input=move |e| { let v = event_target_value(&e); list.update(|l| if let Some(b) = l.get_mut(i) { b.target = v; }) } />
                        <button on:click=move |_| list.update(|l| { if i < l.len() { l.remove(i); } }) style=RM_BTN>
                            <Icon name="X" size=12.0 />
                        </button>
                    </div>
                }
            })
            .collect_view()
    }
}

#[component]
pub fn AutoMountModal(
    pool_name: String,
    #[prop(into)] on_close: Callback<()>,
    #[prop(into)] on_success: Callback<()>,
) -> impl IntoView {
    let notif = use_notifications();
    let loading = RwSignal::new(true);
    let existing = RwSignal::new(false);
    let enabled = RwSignal::new(true);
    let on_startup = RwSignal::new(true);
    let encrypted = RwSignal::new(false);
    let key_file = RwSignal::new(String::new());
    let dataset_keys = RwSignal::new(Vec::<DatasetKey>::new());
    let bind_mounts = RwSignal::new(Vec::<BindMount>::new());
    let mountpoint = RwSignal::new(String::new());
    let saving = RwSignal::new(false);
    let running = RwSignal::new(false);
    let error = RwSignal::new(String::new());
    let pool = StoredValue::new(pool_name.clone());
    let dk_len = Memo::new(move |_| dataset_keys.with(|d| d.len()));
    let bm_empty = Memo::new(move |_| bind_mounts.with(|b| b.is_empty()));

    leptos::task::spawn_local(async move {
        if let Ok(res) = crate::api::get_import_configs().await {
            let name = pool.get_value();
            if let Some(found) = res.arr("configs").into_iter().find(|c| c.s("name") == name) {
                existing.set(true);
                enabled.set(found.t("enabled"));
                on_startup.set(found.t("import_on_startup"));
                encrypted.set(found.t("encrypted"));
                key_file.set(found.s("key_file"));
                dataset_keys.set(parse_dataset_keys(&found));
                bind_mounts.set(parse_bind_mounts(&found));
                mountpoint.set(found.s("mountpoint_override"));
            }
        }
        loading.set(false);
    });

    let payload = move || {
        import_config_payload(
            &pool.get_value(),
            encrypted.get_untracked(),
            &key_file.get_untracked(),
            on_startup.get_untracked(),
            enabled.get_untracked(),
            &bind_mounts.get_untracked(),
            &dataset_keys.get_untracked(),
            Some(&mountpoint.get_untracked()),
        )
    };
    let save_cfg = move |p: serde_json::Value| async move {
        let name = pool.get_value();
        if existing.get_untracked() {
            crate::api::update_import_config(&name, p).await
        } else {
            crate::api::save_import_config(p).await
        }
    };
    let handle_save = move || {
        saving.set(true);
        error.set(String::new());
        let p = payload();
        leptos::task::spawn_local(async move {
            match save_cfg(p).await {
                Ok(_) => {
                    notif.notify(
                        NotifType::Success,
                        "Mount Config Saved",
                        format!("Auto-mount config for \"{}\" saved", pool.get_value()),
                    );
                    on_success.run(());
                }
                Err(e) => error.set(if e.is_empty() {
                    "Save failed".into()
                } else {
                    e
                }),
            }
            saving.set(false);
        });
    };
    let handle_run = move || {
        running.set(true);
        error.set(String::new());
        let p = payload();
        leptos::task::spawn_local(async move {
            let r = match save_cfg(p).await {
                Ok(_) => crate::api::run_import_config(&pool.get_value()).await,
                Err(e) => Err(e),
            };
            match r {
                Ok(_) => {
                    notif.notify(
                        NotifType::Success,
                        "Mount Executed",
                        format!(
                            "Config saved and pool \"{}\" mounted successfully",
                            pool.get_value()
                        ),
                    );
                    on_success.run(());
                }
                Err(e) => error.set(if e.is_empty() {
                    "Mount failed".into()
                } else {
                    e
                }),
            }
            running.set(false);
        });
    };

    let toggles = [
        (
            "Enabled",
            "Include this pool in startup mount sequence",
            enabled,
        ),
        (
            "Import on startup",
            "Run zpool import if pool is not yet imported",
            on_startup,
        ),
        (
            "Encrypted dataset",
            "Load encryption keys before mounting",
            encrypted,
        ),
    ];
    let pn = pool_name.clone();
    let pn2 = pool_name.clone();
    let pn3 = pool_name.clone();
    let pn4 = pool_name.clone();

    let body = move || {
        let pn = pn.clone();
        let pn2 = pn2.clone();
        let pn3 = pn3.clone();
        view! {
            <div style="display: flex; flex-direction: column; gap: 16px;">
                <div style="display: flex; flex-direction: column; gap: 1px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); overflow: hidden;">
                    {toggles.into_iter().enumerate().map(|(i, (label, desc, sig))| view! {
                        <div style=format!("display: flex; align-items: center; justify-content: space-between; padding: 12px 14px; border-bottom: {};", if i < 2 { "1px solid var(--border)" } else { "none" })>
                            <div>
                                <div style="font-size: 13px; color: var(--text-primary); font-family: var(--font-ui);">{label}</div>
                                <div style="font-size: 11px; color: var(--text-muted); font-family: var(--font-ui); margin-top: 2px;">{desc}</div>
                            </div>
                            {toggle_el(sig)}
                        </div>
                    }).collect_view()}
                </div>

                {move || encrypted.get().then(|| {
                    let pn = pn.clone();
                    view! {
                        <div>
                            <label style=LABEL>"Pool key file path"</label>
                            <input style=format!("{INPUT} font-family: var(--font-mono);") type="text" placeholder="/root/pool.key"
                                prop:value=move || key_file.get() on:input=move |e| key_file.set(event_target_value(&e)) />
                            <div style="font-size: 10px; color: var(--text-muted); margin-top: 4px;">"Loaded with: zfs load-key -L file://…"</div>
                        </div>
                        <div>
                            <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 8px;">
                                <label style=format!("{LABEL} margin-bottom: 0px;")>"Dataset key files"</label>
                                <button class="btn btn-secondary" style=ADD_BTN
                                    on:click={ let pn = pn.clone(); move |_| dataset_keys.update(|d| d.push(DatasetKey { dataset: format!("{pn}/"), key_file: String::new() })) }>
                                    <Icon name="Plus" size=11.0 />" Add Dataset"
                                </button>
                            </div>
                            {move || {
                                let n = dk_len.get();
                                if n == 0 {
                                    return view! { <div style="font-size: 12px; color: var(--text-muted); padding: 8px 0;">"No per-dataset keys configured"</div> }.into_any();
                                }
                                let ph = format!("{pn}/dataset");
                                view! {
                                    <div style="display: flex; flex-direction: column; gap: 6px;">
                                        {(0..n).map(|i| view! {
                                            <div style="display: flex; gap: 6px; align-items: center;">
                                                <input style=format!("{INPUT} flex: 1.2; font-family: var(--font-mono); font-size: 11px;") placeholder=ph.clone()
                                                    prop:value=move || dataset_keys.with(|d| d.get(i).map(|x| x.dataset.clone()).unwrap_or_default())
                                                    on:input=move |e| { let v = event_target_value(&e); dataset_keys.update(|d| if let Some(x) = d.get_mut(i) { x.dataset = v; }) } />
                                                <span style="color: var(--text-muted); font-size: 12px;">"→"</span>
                                                <input style=format!("{INPUT} {SMALL_INPUT}") placeholder="/root/dataset.key"
                                                    prop:value=move || dataset_keys.with(|d| d.get(i).map(|x| x.key_file.clone()).unwrap_or_default())
                                                    on:input=move |e| { let v = event_target_value(&e); dataset_keys.update(|d| if let Some(x) = d.get_mut(i) { x.key_file = v; }) } />
                                                <button on:click=move |_| dataset_keys.update(|d| { if i < d.len() { d.remove(i); } }) style=RM_BTN>
                                                    <Icon name="X" size=12.0 />
                                                </button>
                                            </div>
                                        }).collect_view()}
                                    </div>
                                }.into_any()
                            }}
                        </div>
                    }
                })}

                <div>
                    <label style=LABEL>"Pool Mountpoint "<span style="color: var(--text-muted); font-weight: 400; text-transform: none; letter-spacing: 0px;">"(optional)"</span></label>
                    <input style=format!("{INPUT} font-family: var(--font-mono);") type="text" placeholder=format!("/mnt/{pn2}")
                        prop:value=move || mountpoint.get() on:input=move |e| mountpoint.set(event_target_value(&e)) />
                    <div style="font-size: 10px; color: var(--text-muted); margin-top: 4px; line-height: 1.5;">
                        "Sets the ZFS mountpoint directly: "<code style="font-family: var(--font-mono);">"zfs set mountpoint=… "{pn2.clone()}</code><br/>
                        "Files written here go into the pool. Leave empty to keep the current mountpoint."
                    </div>
                </div>

                <div>
                    <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 8px;">
                        <label style=format!("{LABEL} margin-bottom: 0px;")>"Bind mounts (mount --rbind)"</label>
                        <button class="btn btn-secondary" style=ADD_BTN on:click=move |_| bind_mounts.update(|b| b.push(BindMount::default()))>
                            <Icon name="Plus" size=11.0 />" Add"
                        </button>
                    </div>
                    {move || if bm_empty.get() {
                        view! { <div style="font-size: 12px; color: var(--text-muted); padding: 8px 0;">"No bind mounts configured"</div> }.into_any()
                    } else {
                        view! { <div style="display: flex; flex-direction: column; gap: 6px;">{bind_mount_rows(bind_mounts)}</div> }.into_any()
                    }}
                </div>

                <div style="background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); padding: 10px 14px;">
                    <div style="font-size: 10px; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.08em; margin-bottom: 8px;">"Script preview"</div>
                    <pre style="font-family: var(--font-mono); font-size: 10px; color: var(--text-secondary); margin: 0px; line-height: 1.7; white-space: pre-wrap;">
                        {move || automount_script(&pn3, encrypted.get(), &key_file.get(), &dataset_keys.get(), &bind_mounts.get())}
                    </pre>
                </div>

                {move || (!error.get().is_empty()).then(|| view! { <div style=ERROR_BOX>{error.get()}</div> })}

                <div style="display: flex; gap: 8px;">
                    <button class="btn btn-secondary" on:click=move |_| on_close.run(()) style="flex: 1;">"Cancel"</button>
                    {move || existing.get().then(|| view! {
                        <button class="btn btn-secondary" on:click=move |_| handle_run() disabled=move || running.get() style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 6px;">
                            <Icon name=Signal::derive(move || if running.get() { "Loader2".to_string() } else { "Download".to_string() }) size=13.0
                                style=Signal::derive(move || if running.get() { SPIN.to_string() } else { String::new() }) />
                            {move || if running.get() { "Mounting…" } else { "Run Now" }}
                        </button>
                    })}
                    <button class="btn btn-primary" on:click=move |_| handle_save() disabled=move || saving.get() style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 6px;">
                        <Icon name=Signal::derive(move || if saving.get() { "Loader2".to_string() } else { "Check".to_string() }) size=13.0
                            style=Signal::derive(move || if saving.get() { SPIN.to_string() } else { String::new() }) />
                        {move || if saving.get() { "Saving…" } else { "Save Config" }}
                    </button>
                </div>
            </div>
        }
    };

    view! {
        <div class="modal-overlay" style=OVERLAY on:click=move |_| on_close.run(())>
            <div class="modal-box" style=format!("{BOX} max-width: 540px; max-height: 90vh; overflow-y: auto;") on:click=|e| e.stop_propagation()>
                <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 20px;">
                    <div>
                        <div style="display: flex; align-items: center; gap: 8px;">
                            <h3 style=TITLE>"Auto-Mount Config"</h3>
                            <span style="font-size: 10px; font-weight: 700; color: #fff; background: #ef4444; border-radius: 4px; padding: 2px 6px; letter-spacing: 0.05em; font-family: var(--font-ui);">"BETA"</span>
                        </div>
                        <p style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono); margin-top: 3px;">{pn4}</p>
                    </div>
                    <button on:click=move |_| on_close.run(()) style=CLOSE_BTN><Icon name="X" size=16.0 /></button>
                </div>
                {move || if loading.get() {
                    view! {
                        <div style="display: flex; align-items: center; gap: 10px; padding: 32px 0; justify-content: center; color: var(--text-muted);">
                            <Icon name="Loader2" size=14.0 style=SPIN />
                            <span style="font-size: 12px;">"Loading config…"</span>
                        </div>
                    }.into_any()
                } else {
                    body().into_any()
                }}
            </div>
        </div>
    }
}
