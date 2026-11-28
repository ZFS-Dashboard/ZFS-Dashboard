//! Expand Pool modal (add vdev / attach / cache / log / spare).

use super::disks::InlineDiskPicker;
use super::helpers::*;
use crate::icons::Icon;
use crate::js::Jv;
use leptos::prelude::*;
use serde_json::Value;

fn mode_label(m: &str) -> &'static str {
    match m {
        "cache" => "Add Cache",
        "spare" => "Add Hot Spare",
        _ => "Extend Pool",
    }
}

const CODE: &str = "font-family: var(--font-mono);";

#[component]
pub fn ExpandPoolModal(
    pool_name: String,
    pool_vdevs: Vec<Value>,
    zfs_version: Option<String>,
    #[prop(into)] on_close: Callback<()>,
    #[prop(into)] on_success: Callback<()>,
) -> impl IntoView {
    let expanding = RwSignal::new(false);
    let error = RwSignal::new(String::new());
    let mode = RwSignal::new("extend");
    let cache_type = RwSignal::new("l2arc");
    let disk = RwSignal::new(String::new());
    let raidz_enabled = RwSignal::new(None::<bool>);

    let data_vdevs: Vec<Value> = pool_vdevs
        .iter()
        .filter(|v| !is_aux_vdev(v))
        .cloned()
        .collect();
    let has_data = !data_vdevs.is_empty();
    let first_target = data_vdevs
        .first()
        .map(vdev_name_or_type)
        .unwrap_or_default();
    let expand_mode = RwSignal::new(if has_data { "attach" } else { "new" });
    let target_vdev = RwSignal::new(first_target.clone());
    let pool_disk_names: Vec<String> = pool_vdevs
        .iter()
        .flat_map(|v| v.arr("disks"))
        .map(|d| strip_dev(&d.s("path")).to_string())
        .collect();
    let pool_disk_names = StoredValue::new(pool_disk_names);
    let attach_supported = zfs_at_least_2_1(zfs_version.as_deref());
    let pool = StoredValue::new(pool_name.clone());

    leptos::task::spawn_local(async move {
        let name = pool.get_value();
        match crate::api::get_raidz_expansion_feature(&name).await {
            Ok(res) => raidz_enabled.set(res.g("enabled").as_bool()),
            Err(_) => raidz_enabled.set(Some(false)),
        }
    });

    let in_pool =
        move |d: &str| pool_disk_names.with_value(|n| n.iter().any(|x| x == strip_dev(d)));

    let handle_expand = move || {
        let d = disk.get_untracked();
        if d.trim().is_empty() {
            error.set("Select a disk to continue".into());
            return;
        }
        let m = mode.get_untracked();
        let p = pool.get_value();
        if m == "spare" && in_pool(&d) {
            error.set(format!("{d} is already a member of pool \"{p}\" and cannot be added as a hot spare. Choose a different disk."));
            return;
        }
        expanding.set(true);
        error.set(String::new());
        let ct = cache_type.get_untracked();
        let em = expand_mode.get_untracked();
        let tv = target_vdev.get_untracked();
        leptos::task::spawn_local(async move {
            let r = match m {
                "cache" => {
                    let vt = if ct == "l2arc" { "cache" } else { "log" };
                    crate::api::expand_pool(&p, vec![d], Some(vt), false, None).await
                }
                "spare" => crate::api::expand_pool(&p, vec![d], Some("spare"), false, None).await,
                _ => {
                    let target = if em == "attach" && !tv.is_empty() {
                        tv
                    } else {
                        "STRIPE_NEW".to_string()
                    };
                    crate::api::expand_pool(&p, vec![d], None, true, Some(&target)).await
                }
            };
            match r {
                Ok(_) => on_success.run(()),
                Err(e) => error.set(if e.is_empty() {
                    "Expand failed".into()
                } else {
                    e
                }),
            }
            expanding.set(false);
        });
    };

    let pn_hdr = pool_name.clone();
    let pn_strat = pool_name.clone();
    let pn_prev = pool_name.clone();
    let dv = StoredValue::new(data_vdevs);

    view! {
        <div class="modal-overlay" style=OVERLAY on:click=move |_| on_close.run(())>
            <div class="modal-box" style=format!("{BOX} max-width: 500px; max-height: 90vh; overflow-y: auto;") on:click=|e| e.stop_propagation()>
                <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 20px;">
                    <div>
                        <h3 style=TITLE>"Expand Pool"</h3>
                        <p style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono); margin-top: 3px;">
                            {move || match mode.get() {
                                "cache" => "zpool add cache",
                                "spare" => "zpool add spare",
                                _ if expand_mode.get() == "attach" => "zpool attach",
                                _ => "zpool add",
                            }}" "{pn_hdr}
                        </p>
                    </div>
                    <button on:click=move |_| on_close.run(()) style=CLOSE_BTN><Icon name="X" size=16.0 /></button>
                </div>

                <div style="display: flex; flex-direction: column; gap: 14px;">
                    <div>
                        <label style=LABEL>"Operation"</label>
                        <div style="display: flex; gap: 8px;">
                            {["extend", "cache", "spare"].into_iter().map(|m| view! {
                                <button on:click=move |_| { mode.set(m); disk.set(String::new()); error.set(String::new()); cache_type.set("l2arc"); }
                                    style=move || {
                                        let on = mode.get() == m;
                                        format!("flex: 1; padding: 8px 6px; font-size: 12px; font-family: var(--font-ui); background: {}; color: {}; border: 1px solid {}; border-radius: var(--radius); cursor: pointer; transition: all 0.12s;",
                                            if on { "var(--accent)" } else { "var(--bg-elevated)" }, if on { "#fff" } else { "var(--text-secondary)" }, if on { "var(--accent)" } else { "var(--border)" })
                                    }>
                                    {mode_label(m)}
                                </button>
                            }).collect_view()}
                        </div>
                    </div>

                    {move || (mode.get() == "cache").then(|| view! {
                        <div>
                            <label style=LABEL>"Cache Type"</label>
                            <div style="display: flex; gap: 8px;">
                                {[("l2arc", "L2ARC", "Read Cache", "zpool add … cache /dev/[disk]"), ("slog", "ZIL/SLOG", "Write Log", "zpool add … log /dev/[disk]")]
                                    .into_iter().map(|(key, label, sub, desc)| view! {
                                    <button on:click=move |_| cache_type.set(key) style=move || {
                                        let on = cache_type.get() == key;
                                        format!("flex: 1; padding: 10px 12px; border-radius: var(--radius); cursor: pointer; text-align: left; background: {}; border: 1px solid {}; transition: all 0.12s;",
                                            if on { "var(--accent-dim)" } else { "var(--bg-elevated)" }, if on { "var(--accent-mid)" } else { "var(--border)" })
                                    }>
                                        <div style=move || format!("font-size: 13px; font-weight: 700; color: {}; font-family: var(--font-ui);", if cache_type.get() == key { "var(--accent)" } else { "var(--text-primary)" })>{label}</div>
                                        <div style=move || format!("font-size: 11px; color: {}; font-family: var(--font-ui); margin-top: 2px;", if cache_type.get() == key { "var(--accent)" } else { "var(--text-muted)" })>{sub}</div>
                                        <div style="font-size: 9px; color: var(--text-muted); font-family: var(--font-mono); margin-top: 4px;">{desc}</div>
                                    </button>
                                }).collect_view()}
                            </div>
                        </div>
                    })}

                    <div style="display: flex; align-items: flex-start; gap: 10px; padding: 10px 14px; background: rgba(99,102,241,0.06); border: 1px solid rgba(99,102,241,0.2); border-radius: var(--radius);">
                        <Icon name="AlertTriangle" size=13.0 style="color: var(--info); margin-top: 1px; flex-shrink: 0;" />
                        <span style="font-size: 12px; color: var(--text-secondary); font-family: var(--font-ui); line-height: 1.5;">
                            {move || match mode.get() {
                                "cache" if cache_type.get() == "l2arc" => view! { "Adds one disk as an "<strong>"L2ARC read cache"</strong>" to accelerate read performance. Data is volatile and survives reboots." }.into_any(),
                                "cache" => view! { "Adds one disk as a "<strong>"ZIL/SLOG write log"</strong>" to accelerate synchronous writes and protect against power loss." }.into_any(),
                                "spare" => view! { "Adds a disk as a "<strong>"hot spare"</strong>" — ZFS will automatically use it to replace a failed drive ("<code style=CODE>"autoreplace"</code>" must be enabled). Only free disks (not in any pool) are shown." }.into_any(),
                                _ => view! { "Expand your pool by adding a new vdev or attaching to an existing one (e.g. RAIDZ Expansion)." }.into_any(),
                            }}
                        </span>
                    </div>

                    {move || (mode.get() == "extend" && has_data).then(|| view! {
                        <div style="display: flex; flex-direction: column; gap: 8px;">
                            <label style=LABEL>"Extend Strategy for "{pn_strat.clone()}</label>
                            <div style="display: flex; flex-direction: column; gap: 6px; padding: 10px 14px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius);">
                                <label style="display: flex; align-items: center; gap: 8px; cursor: pointer;">
                                    <input type="radio" name="expandMode" prop:checked=move || expand_mode.get() == "new" on:change=move |_| expand_mode.set("new") style="margin: 0px;" />
                                    <span style="font-size: 13px; color: var(--text-primary);">"Create new VDEV"</span>
                                </label>
                                <div style="font-size: 11px; color: var(--text-secondary); padding-left: 21px;">
                                    "Adds the disk as a new standalone Stripe VDEV using "<code style=CODE>"zpool add"</code>"."
                                </div>
                            </div>
                            {attach_supported.then(|| view! {
                                <div style="display: flex; flex-direction: column; gap: 6px; padding: 10px 14px; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius);">
                                    <label style="display: flex; align-items: center; gap: 8px; cursor: pointer;">
                                        <input type="radio" name="expandMode" prop:checked=move || expand_mode.get() == "attach" style="margin: 0px;"
                                            on:change=move |_| {
                                                expand_mode.set("attach");
                                                if target_vdev.get_untracked().is_empty() {
                                                    target_vdev.set(dv.with_value(|d| d.first().map(vdev_name_or_type).unwrap_or_default()));
                                                }
                                            } />
                                        <span style="font-size: 13px; color: var(--text-primary);">"Expand existing VDEV (Attach)"</span>
                                    </label>
                                    <div style="font-size: 11px; color: var(--text-secondary); padding-left: 21px;">
                                        "Expands capacity of an existing RAIDZ VDEV by attaching a disk using "<code style=CODE>"zpool attach"</code>"."
                                    </div>
                                    {move || (raidz_enabled.get() == Some(false)).then(|| view! {
                                        <div style="display: flex; align-items: flex-start; gap: 7px; padding-left: 21px; margin-top: 2px;">
                                            <Icon name="AlertTriangle" size=11.0 style="color: var(--warning); flex-shrink: 0; margin-top: 1px;" />
                                            <span style="font-size: 11px; color: var(--warning); line-height: 1.4;">
                                                "RAIDZ Expansion is not enabled on this pool — attaching to a RAIDZ vdev will fail. Enable it via "<strong>"Pool Features"</strong>"."
                                            </span>
                                        </div>
                                    })}
                                    {move || (expand_mode.get() == "attach").then(|| view! {
                                        <div style="padding-left: 21px;">
                                            <select style=format!("{SELECT} width: 100%;") prop:value=move || target_vdev.get() on:change=move |e| target_vdev.set(event_target_value(&e))>
                                                {dv.with_value(|d| d.iter().map(|v| {
                                                    let nt = vdev_name_or_type(v);
                                                    let ty = crate::js::js_string(v.g("type"));
                                                    let sel = target_vdev.get_untracked() == nt;
                                                    view! { <option value=nt.clone() selected=sel>{format!("{nt} ({ty})")}</option> }
                                                }).collect_view())}
                                            </select>
                                        </div>
                                    })}
                                </div>
                            })}
                        </div>
                    })}

                    <label style=LABEL>"Select disk"</label>
                    <InlineDiskPicker selected=disk on_select=Callback::new(move |p| disk.set(p)) only_free=true />

                    {move || {
                        let d = disk.get();
                        (mode.get() == "spare" && !d.is_empty() && in_pool(&d)).then(|| view! {
                            <div style="display: flex; align-items: flex-start; gap: 8px; padding: 10px 14px; background: rgba(239,68,68,0.08); border: 1px solid rgba(239,68,68,0.3); border-radius: var(--radius);">
                                <Icon name="AlertTriangle" size=13.0 style="color: var(--danger); flex-shrink: 0; margin-top: 1px;" />
                                <span style="font-size: 12px; color: var(--danger); line-height: 1.5;">
                                    <strong>{d}</strong>" is already a member of this pool. Select a different disk to use as a hot spare."
                                </span>
                            </div>
                        })
                    }}

                    <div style="background: var(--bg-elevated); border-radius: var(--radius); padding: 8px 12px; border: 1px solid var(--border);">
                        <div style="font-size: 10px; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.08em; margin-bottom: 4px;">"Command preview"</div>
                        <code style="font-family: var(--font-mono); font-size: 11px; color: var(--info); word-break: break-all;">
                            {move || expand_cmd_preview(&pn_prev, mode.get(), cache_type.get(), expand_mode.get(), &target_vdev.get(), &disk.get())}
                        </code>
                    </div>

                    {move || (!error.get().is_empty()).then(|| view! { <div style=ERROR_BOX>{error.get()}</div> })}

                    <div style="display: flex; gap: 10px;">
                        <button class="btn btn-secondary" style="flex: 1;" on:click=move |_| on_close.run(())>"Cancel"</button>
                        <button class="btn btn-primary" style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 6px;"
                            on:click=move |_| handle_expand() disabled=move || expanding.get() || disk.get().trim().is_empty()>
                            <Icon name=Signal::derive(move || if expanding.get() { "Loader2".to_string() } else { "Expand".to_string() }) size=14.0
                                style=Signal::derive(move || if expanding.get() { SPIN.to_string() } else { String::new() }) />
                            {move || if expanding.get() { "Adding…" } else { mode_label(mode.get()) }}
                        </button>
                    </div>
                </div>
            </div>
        </div>
    }
}
