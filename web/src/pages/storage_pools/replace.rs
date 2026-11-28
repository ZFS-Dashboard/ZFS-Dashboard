//! Replace Disk modal (`zpool replace`).

use super::disks::InlineDiskPicker;
use super::helpers::*;
use crate::icons::Icon;
use crate::js::Jv;
use leptos::prelude::*;
use serde_json::Value;

fn state_color(s: &str) -> &'static str {
    match s {
        "ONLINE" => "var(--success)",
        "DEGRADED" => "var(--warning)",
        _ => "var(--danger)",
    }
}

#[component]
pub fn ReplaceDiskModal(
    pool_name: String,
    /// Data disks of the pool (`{path, state, …}`), reactive.
    #[prop(into)]
    pool_disks: Signal<Vec<Value>>,
    preselected_disk: Option<String>,
    #[prop(into)] on_close: Callback<()>,
    #[prop(into)] on_success: Callback<()>,
) -> impl IntoView {
    let has_pre = preselected_disk.as_deref().is_some_and(|p| !p.is_empty());
    let selected_old = RwSignal::new(preselected_disk.clone().unwrap_or_default());
    let new_disk = RwSignal::new(String::new());
    let force = RwSignal::new(false);
    let replacing = RwSignal::new(false);
    let error = RwSignal::new(String::new());
    let step = RwSignal::new(if has_pre { 2u8 } else { 1 });
    let enriched = RwSignal::new(Vec::<EnrichedDisk>::new());
    leptos::task::spawn_local(async move {
        if let Ok(res) = crate::api::get_enriched_disks().await {
            enriched.set(EnrichedDisk::list(&res));
        }
    });
    let info_of = move |path: &str| -> Option<EnrichedDisk> {
        let name = strip_dev(path).to_string();
        enriched.with(|e| e.iter().find(|d| d.name == name).cloned())
    };
    let pool = StoredValue::new(pool_name.clone());

    let handle_replace = move || {
        let old = selected_old.get_untracked();
        let nd = new_disk.get_untracked();
        if old.is_empty() {
            error.set("Select the disk to replace".into());
            return;
        }
        if nd.trim().is_empty() {
            error.set("Select a replacement disk".into());
            return;
        }
        replacing.set(true);
        error.set(String::new());
        let f = force.get_untracked();
        let p = pool.get_value();
        leptos::task::spawn_local(async move {
            match crate::api::replace_disk(&p, &old, nd.trim(), f).await {
                Ok(_) => on_success.run(()),
                Err(e) => error.set(if e.is_empty() {
                    "Replace failed".into()
                } else {
                    e
                }),
            }
            replacing.set(false);
        });
    };

    let step1 = move || {
        view! {
            <label style=LABEL>"Select disk to replace"</label>
            {move || {
                let disks = pool_disks.get();
                if disks.is_empty() {
                    return view! {
                        <div style="display: flex; align-items: center; gap: 8px; padding: 16px; background: var(--bg-elevated); border-radius: var(--radius); color: var(--text-muted); font-size: 12px;">
                            <Icon name="Loader2" size=13.0 style=SPIN />" Loading pool disks…"
                        </div>
                    }.into_any();
                }
                let sel = selected_old.get();
                view! {
                    <div style="display: flex; flex-direction: column; gap: 6px;">
                        {disks.into_iter().map(|d| {
                            let path = d.s("path");
                            let state = d.s("state");
                            let info = info_of(&path);
                            let is_sel = sel == path;
                            let sc = state_color(&state);
                            let p2 = path.clone();
                            view! {
                                <button on:click=move |_| selected_old.set(p2.clone()) style=format!(
                                    "display: flex; align-items: center; gap: 12px; padding: 10px 14px; background: {}; border: 1px solid {}; border-radius: var(--radius); cursor: pointer; text-align: left; transition: all 0.12s; width: 100%;",
                                    if is_sel { "var(--warning-dim)" } else { "var(--bg-elevated)" },
                                    if is_sel { "rgba(245,158,11,0.5)" } else { "var(--border)" })>
                                    <Icon name="HardDrive" size=14.0 style=format!("color: {}; flex-shrink: 0;", if is_sel { "var(--warning)" } else { sc }) />
                                    <div style="flex: 1; min-width: 0;">
                                        <div style="font-family: var(--font-mono); font-size: 13px; color: var(--text-primary); font-weight: 700;">{path}</div>
                                        <div style="display: flex; align-items: center; gap: 6px; margin-top: 2px;">
                                            <span style=format!("font-size: 9px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.06em; color: {sc};")>{state}</span>
                                            {info.as_ref().filter(|i| !i.size_human.is_empty()).map(|i| view! {
                                                <span style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono);">{i.size_human.clone()}</span>
                                            })}
                                        </div>
                                        {info.as_ref().and_then(|i| i.model_str().map(String::from)).map(|m| view! {
                                            <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono); margin-top: 1px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;">{m}</div>
                                        })}
                                    </div>
                                    {is_sel.then(|| view! { <Icon name="CheckCircle" size=14.0 style="color: var(--warning); flex-shrink: 0;" /> })}
                                </button>
                            }
                        }).collect_view()}
                    </div>
                }.into_any()
            }}
            <div style="display: flex; gap: 10px;">
                <button class="btn btn-secondary" style="flex: 1;" on:click=move |_| on_close.run(())>"Cancel"</button>
                <button class="btn btn-primary" style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 6px;"
                    on:click=move |_| if !selected_old.get_untracked().is_empty() { step.set(2) }
                    disabled=move || selected_old.get().is_empty()
                >
                    <Icon name="ChevronRight" size=14.0 />" Next"
                </button>
            </div>
        }
    };

    let step2 = move || {
        view! {
            {move || {
                let old = selected_old.get();
                let rd = pool_disks.with(|ds| ds.iter().find(|d| d.s("path") == old).cloned());
                let info = info_of(&old);
                let sc = rd.as_ref().map(|d| state_color(&d.s("state"))).unwrap_or("var(--text-muted)");
                view! {
                    <div style="background: var(--warning-dim); border: 1px solid rgba(245,158,11,0.25); border-radius: var(--radius); padding: 12px 14px;">
                        <div style="font-size: 9px; color: var(--warning); text-transform: uppercase; letter-spacing: 0.08em; margin-bottom: 6px;">"Replacing"</div>
                        <div style="display: flex; align-items: center; gap: 10px;">
                            <Icon name="HardDrive" size=14.0 style=format!("color: {sc}; flex-shrink: 0;") />
                            <div style="flex: 1;">
                                <div style="font-family: var(--font-mono); font-size: 13px; color: var(--text-primary); font-weight: 700;">{old.clone()}</div>
                                <div style="display: flex; gap: 8px; margin-top: 2px;">
                                    {rd.map(|d| view! { <span style=format!("font-size: 9px; font-weight: 700; text-transform: uppercase; color: {sc};")>{d.s("state")}</span> })}
                                    {info.as_ref().filter(|i| !i.size_human.is_empty()).map(|i| view! { <span style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono);">{i.size_human.clone()}</span> })}
                                    {info.as_ref().and_then(|i| i.model_str().map(String::from)).map(|m| view! { <span style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono);">{m}</span> })}
                                </div>
                            </div>
                        </div>
                    </div>
                }
            }}
            <label style=LABEL>"Select replacement disk"</label>
            <InlineDiskPicker selected=new_disk on_select=Callback::new(move |p| new_disk.set(p)) only_free=true />
            {move || {
                let nd = new_disk.get();
                if nd.is_empty() { return None; }
                let info = info_of(&nd)?;
                let label = strip_dev(&nd).to_string();
                Some(view! {
                    <div style="background: rgba(34,197,94,0.06); border: 1px solid rgba(34,197,94,0.2); border-radius: var(--radius); padding: 10px 14px;">
                        <div style="font-size: 9px; color: var(--success); text-transform: uppercase; letter-spacing: 0.08em; margin-bottom: 6px;">"Selected Replacement"</div>
                        <div style="font-family: var(--font-mono); font-size: 13px; font-weight: 700; color: var(--text-primary); margin-bottom: 4px;">{label}</div>
                        <div style="display: flex; flex-direction: column; gap: 2px;">
                            {info.model_str().map(|m| view! { <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono);">"Model: "{m.to_string()}</div> })}
                            <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono);">"Size: "{info.size_human.clone()}</div>
                            {info.serial_str().map(|s| view! { <div style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono);">"Serial: "{s.to_string()}</div> })}
                        </div>
                    </div>
                })
            }}
            <label style="display: flex; align-items: center; gap: 12px; cursor: pointer;">
                <div on:click=move |_| force.update(|v| *v = !*v) style=move || format!("width: 36px; height: 20px; border-radius: 10px; background: {}; border: 1px solid var(--border); position: relative; transition: background 0.2s; flex-shrink: 0;", if force.get() { "var(--warning)" } else { "var(--bg-elevated)" })>
                    <div style=move || format!("position: absolute; top: 2px; left: {}px; width: 14px; height: 14px; border-radius: 7px; background: #fff; transition: left 0.2s;", if force.get() { 17 } else { 2 }) />
                </div>
                <span style="font-size: 12px; color: var(--text-secondary); font-family: var(--font-ui);">"Force replace (-f)"</span>
            </label>
            {move || (!error.get().is_empty()).then(|| view! {
                <div style="display: flex; gap: 10px; padding: 10px 14px; background: var(--danger-dim); border: 1px solid rgba(239,68,68,0.2); border-radius: var(--radius);">
                    <Icon name="XCircle" size=14.0 style="color: var(--danger); flex-shrink: 0;" />
                    <span style="font-size: 12px; color: var(--danger);">{error.get()}</span>
                </div>
            })}
            <div style="display: flex; gap: 10px;">
                {(!has_pre).then(|| view! {
                    <button class="btn btn-secondary" on:click=move |_| step.set(1) style="display: flex; align-items: center; gap: 6px;">
                        <Icon name="ChevronDown" size=13.0 style="transform: rotate(90deg);" />" Back"
                    </button>
                })}
                <button class="btn btn-primary" style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 6px;"
                    on:click=move |_| handle_replace()
                    disabled=move || replacing.get() || new_disk.get().trim().is_empty()
                >
                    <Icon name=Signal::derive(move || if replacing.get() { "Loader2".to_string() } else { "ArrowLeftRight".to_string() }) size=14.0
                        style=Signal::derive(move || if replacing.get() { SPIN.to_string() } else { String::new() }) />
                    {move || if replacing.get() { "Replacing…" } else { "Replace" }}
                </button>
            </div>
        }
    };

    view! {
        <div class="modal-overlay" style=OVERLAY on:click=move |_| on_close.run(())>
            <div class="modal-box" style=format!("{BOX} max-width: 500px; max-height: 90vh; overflow-y: auto;") on:click=|e| e.stop_propagation()>
                <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 24px;">
                    <div>
                        <h3 style=TITLE>"Replace Disk"</h3>
                        <p style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono); margin-top: 3px;">
                            "zpool replace "{pool_name}
                            {move || {
                                let o = selected_old.get();
                                if step.get() == 2 && !o.is_empty() { format!(" · replacing {o}") } else { String::new() }
                            }}
                        </p>
                    </div>
                    <button on:click=move |_| on_close.run(()) style=CLOSE_BTN><Icon name="X" size=16.0 /></button>
                </div>
                <div style="display: flex; flex-direction: column; gap: 18px;">
                    {move || if step.get() == 1 { step1().into_any() } else { step2().into_any() }}
                </div>
            </div>
        </div>
    }
}
