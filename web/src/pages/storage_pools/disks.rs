//! Disk pickers (enriched `/api/v1/disks` list) used by Create / Expand /
//! Replace.

use super::helpers::*;
use crate::icons::Icon;
use leptos::prelude::*;

const BADGE: &str = "font-size: 10px; border-radius: 4px; padding: 1px 6px; white-space: nowrap;";
const OS_BADGE: &str = "font-size: 10px; color: #fb923c; background: rgba(251,146,60,0.15); border: 1px solid rgba(251,146,60,0.4); border-radius: 4px; padding: 1px 6px; white-space: nowrap; font-weight: 700;";

#[component]
pub fn DiskStatusBadge(disk: EnrichedDisk) -> impl IntoView {
    let state = if !disk.in_use {
        view! { <span style=format!("{BADGE} color: var(--success); background: rgba(34,197,94,0.12); border: 1px solid rgba(34,197,94,0.3); font-weight: 600;")>"FREE"</span> }.into_any()
    } else if let Some(p) = disk.pool_name() {
        let p = p.to_string();
        view! { <span style=format!("{BADGE} color: #f87171; background: rgba(239,68,68,0.12); border: 1px solid rgba(239,68,68,0.3); font-weight: 600;")>"POOL: "{p}</span> }.into_any()
    } else {
        view! { <span style=format!("{BADGE} color: var(--warning); background: rgba(245,158,11,0.12); border: 1px solid rgba(245,158,11,0.3); font-weight: 600;")>"IN USE"</span> }.into_any()
    };
    view! {
        <span style="display: inline-flex; align-items: center; gap: 4px; flex-shrink: 0;">
            {disk.is_system.then(|| view! { <span style=OS_BADGE>"⚠ OS DISK"</span> })}
            {state}
        </span>
    }
}

/// Load the enriched disk list once into `disks`, clearing `loading` when done.
fn load_enriched(disks: RwSignal<Vec<EnrichedDisk>>, loading: RwSignal<bool>) {
    leptos::task::spawn_local(async move {
        match crate::api::get_enriched_disks().await {
            Ok(res) => disks.set(EnrichedDisk::list(&res)),
            Err(_) => disks.set(vec![]),
        }
        loading.set(false);
    });
}

fn scanning(text: &'static str, pad: &'static str, size: f64) -> impl IntoView {
    view! {
        <div style=format!("display: flex; align-items: center; gap: 10px; padding: {pad}; justify-content: center; color: var(--text-muted);")>
            <Icon name="Loader2" size=size style=SPIN />
            <span style="font-size: 12px; font-family: var(--font-ui);">{text}</span>
        </div>
    }
}

/// Overlay disk picker ("Select Disk") used by Create Pool.
#[component]
pub fn DiskPicker(
    #[prop(into)] on_select: Callback<String>,
    #[prop(into)] on_close: Callback<()>,
    #[prop(into)] selected: Option<String>,
    added_disks: Vec<String>,
    only_free: bool,
) -> impl IntoView {
    let disks = RwSignal::new(Vec::<EnrichedDisk>::new());
    let loading = RwSignal::new(true);
    let confirm_disk = RwSignal::new(None::<EnrichedDisk>);
    let added: Vec<String> = added_disks.into_iter().filter(|d| !d.is_empty()).collect();
    let added = StoredValue::new(added);
    let selected = StoredValue::new(selected);
    load_enriched(disks, loading);

    let handle_click = move |disk: EnrichedDisk| {
        let path = format!("/dev/{}", disk.name);
        if added.with_value(|a| a.contains(&path)) {
            return;
        }
        if disk.in_use {
            confirm_disk.set(Some(disk));
            return;
        }
        on_select.run(path);
        on_close.run(());
    };

    view! {
        <div class="modal-overlay" style=format!("{OVERLAY} z-index: 300;") on:click=move |_| on_close.run(())>
            <div class="modal-box" style=format!("{BOX} max-width: 480px;") on:click=|e| e.stop_propagation()>
                <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 14px;">
                    <div>
                        <h4 style=TITLE>"Select Disk"</h4>
                        <p style="font-size: 10px; color: var(--text-muted); font-family: var(--font-mono); margin-top: 3px;">"/api/v1/disks"</p>
                    </div>
                    <button on:click=move |_| on_close.run(()) style=CLOSE_BTN><Icon name="X" size=16.0 /></button>
                </div>

                {move || confirm_disk.get().map(|cd| {
                    let msg = match cd.pool_name() {
                        Some(p) => format!("This disk belongs to pool \"{p}\". Adding it again may corrupt the pool."),
                        None => "This disk has existing partitions. Using it may destroy data.".to_string(),
                    };
                    let path = format!("/dev/{}", cd.name);
                    view! {
                        <div style="padding: 12px 14px; background: rgba(239,68,68,0.08); border: 1px solid rgba(239,68,68,0.3); border-radius: var(--radius); margin-bottom: 10px;">
                            <div style="display: flex; align-items: center; gap: 8px; margin-bottom: 6px;">
                                <Icon name="AlertTriangle" size=13.0 style="color: var(--danger); flex-shrink: 0;" />
                                <span style="font-size: 12px; color: var(--danger); font-weight: 600;">"Disk is in use!"</span>
                            </div>
                            <p style="font-size: 11px; color: var(--text-secondary); margin: 0 0 10px 0; line-height: 1.5;">{msg}</p>
                            <div style="display: flex; gap: 8px;">
                                <button class="btn btn-secondary" style="flex: 1; font-size: 11px; padding: 5px 10px;" on:click=move |_| confirm_disk.set(None)>"Cancel"</button>
                                <button class="btn btn-primary" style="flex: 1; font-size: 11px; padding: 5px 10px; background: var(--danger); border-color: var(--danger);"
                                    on:click=move |_| { on_select.run(path.clone()); on_close.run(()); }>"Use Anyway"</button>
                            </div>
                        </div>
                    }
                })}

                {move || {
                    if loading.get() {
                        return scanning("Scanning devices…", "32px 0", 16.0).into_any();
                    }
                    let list: Vec<EnrichedDisk> = disks.get().into_iter().filter(|d| !only_free || !d.in_use).collect();
                    if list.is_empty() {
                        return view! {
                            <div style="text-align: center; padding: 28px 0;">
                                <p style="color: var(--text-muted); font-size: 12px;">
                                    {if only_free { "No free disks available — all disks are in a pool" } else { "No block devices found" }}
                                </p>
                            </div>
                        }.into_any();
                    }
                    view! {
                        <div style="display: flex; flex-direction: column; gap: 6px; max-height: 320px; overflow-y: auto;">
                            {list.into_iter().map(|disk| {
                                let path = format!("/dev/{}", disk.name);
                                let is_selected = selected.with_value(|s| s.as_deref() == Some(path.as_str()));
                                let is_added = added.with_value(|a| a.contains(&path));
                                let sys_border = if is_added { "rgba(34,197,94,0.35)" } else if disk.is_system { "rgba(251,146,60,0.4)" } else if is_selected { "var(--accent-mid)" } else { "var(--border)" };
                                let sys_bg = if is_added { "rgba(34,197,94,0.06)" } else if disk.is_system { "rgba(251,146,60,0.06)" } else if is_selected { "var(--accent-dim)" } else { "var(--bg-elevated)" };
                                let style = format!(
                                    "display: flex; align-items: center; gap: 12px; padding: 10px 14px; background: {sys_bg}; border: 1px solid {sys_border}; border-radius: var(--radius); cursor: {}; text-align: left; opacity: {}; transition: all 0.12s;",
                                    if is_added { "default" } else { "pointer" },
                                    if disk.in_use && !is_selected && !is_added { "0.65" } else { "1" },
                                );
                                let hover_border = if disk.is_system { "rgba(251,146,60,0.7)" } else { "var(--accent)" };
                                let can_hover = !disk.in_use && !is_added;
                                let icon_color = if is_added { "var(--success)" } else if disk.in_use { "var(--text-muted)" } else { "var(--info)" };
                                let size_color = if is_added { "var(--success)" } else if disk.in_use { "var(--text-muted)" } else { "var(--text-secondary)" };
                                let ident = disk.identity();
                                let name = disk.name.clone();
                                let size_human = disk.size_human.clone();
                                let d2 = disk.clone();
                                view! {
                                    <button
                                        on:click=move |_| handle_click(d2.clone())
                                        disabled=is_added
                                        style=style
                                        on:mouseenter=move |e| if can_hover { crate::dom::set_target_style(&e, "border-color", hover_border) }
                                        on:mouseleave=move |e| crate::dom::set_target_style(&e, "border-color", sys_border)
                                    >
                                        <Icon name="HardDrive" size=16.0 style=format!("color: {icon_color}; flex-shrink: 0;") />
                                        <div style="flex: 1; min-width: 0;">
                                            <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap;">
                                                <span style="font-family: var(--font-mono); font-size: 13px; color: var(--text-primary); font-weight: 600;">"/dev/"{name}</span>
                                                {is_added.then(|| view! {
                                                    <span style="font-size: 10px; color: var(--success); background: rgba(34,197,94,0.12); border: 1px solid rgba(34,197,94,0.3); border-radius: 4px; padding: 1px 6px; font-weight: 700; flex-shrink: 0;">"✓ ADDED"</span>
                                                })}
                                                {(!is_added).then(|| view! { <DiskStatusBadge disk=disk.clone() /> })}
                                            </div>
                                            {(!ident.is_empty()).then(|| view! {
                                                <div style="font-size: 10px; color: var(--text-muted); margin-top: 2px; font-family: var(--font-mono); overflow: hidden; text-overflow: ellipsis; white-space: nowrap;">{ident}</div>
                                            })}
                                        </div>
                                        <span style=format!("font-family: var(--font-mono); font-size: 11px; color: {size_color}; font-weight: 600; min-width: 60px; text-align: right; font-variant-numeric: tabular-nums; flex-shrink: 0;")>
                                            {size_human}
                                        </span>
                                    </button>
                                }
                            }).collect_view()}
                        </div>
                    }.into_any()
                }}
            </div>
        </div>
    }
}

/// Inline disk picker embedded in a modal body (Expand / Replace).
#[component]
pub fn InlineDiskPicker(
    #[prop(into)] selected: Signal<String>,
    #[prop(into)] on_select: Callback<String>,
    only_free: bool,
) -> impl IntoView {
    let disks = RwSignal::new(Vec::<EnrichedDisk>::new());
    let loading = RwSignal::new(true);
    let confirm_disk = RwSignal::new(None::<EnrichedDisk>);
    load_enriched(disks, loading);

    view! {
        <div style="border: 1px solid var(--border); border-radius: var(--radius); overflow: hidden;">
            {move || confirm_disk.get().map(|cd| {
                let msg = match cd.pool_name() {
                    Some(p) => format!("This disk belongs to pool \"{p}\". Using it may corrupt data."),
                    None => "This disk has partitions. Using it may destroy data.".to_string(),
                };
                let path = format!("/dev/{}", cd.name);
                view! {
                    <div style="padding: 10px 12px; background: rgba(239,68,68,0.08); border-bottom: 1px solid rgba(239,68,68,0.3);">
                        <div style="display: flex; align-items: center; gap: 8px; margin-bottom: 6px;">
                            <Icon name="AlertTriangle" size=13.0 style="color: var(--danger); flex-shrink: 0;" />
                            <span style="font-size: 12px; color: var(--danger); font-weight: 600;">"Disk is in use!"</span>
                        </div>
                        <p style="font-size: 11px; color: var(--text-secondary); margin: 0 0 8px 0; line-height: 1.5;">{msg}</p>
                        <div style="display: flex; gap: 6px;">
                            <button class="btn btn-secondary" style="flex: 1; font-size: 11px; padding: 4px 8px;" on:click=move |_| confirm_disk.set(None)>"Cancel"</button>
                            <button class="btn btn-primary" style="flex: 1; font-size: 11px; padding: 4px 8px; background: var(--danger); border-color: var(--danger);"
                                on:click=move |_| { on_select.run(path.clone()); confirm_disk.set(None); }>"Use Anyway"</button>
                        </div>
                    </div>
                }
            })}
            {move || {
                if loading.get() {
                    return scanning("Scanning…", "24px 0", 14.0).into_any();
                }
                let list: Vec<EnrichedDisk> = disks.get().into_iter().filter(|d| !only_free || !d.in_use).collect();
                if list.is_empty() {
                    return view! {
                        <div style="text-align: center; padding: 20px 0;">
                            <p style="color: var(--text-muted); font-size: 12px; margin: 0px;">
                                {if only_free { "No free disks available — all disks are already in a pool" } else { "No block devices found" }}
                            </p>
                        </div>
                    }.into_any();
                }
                let sel = selected.get();
                view! {
                    <div style="max-height: 260px; overflow-y: auto;">
                        {list.into_iter().map(|disk| {
                            let path = format!("/dev/{}", disk.name);
                            let is_selected = sel == path;
                            let bg = if disk.is_system { "rgba(251,146,60,0.05)" } else if is_selected { "var(--accent-dim)" } else { "var(--bg-elevated)" };
                            let bl = if disk.is_system { "rgba(251,146,60,0.7)" } else if is_selected { "var(--accent)" } else { "transparent" };
                            let style = format!(
                                "display: flex; align-items: center; gap: 10px; padding: 9px 12px; background: {bg}; border: none; border-bottom: 1px solid var(--border); border-left: 3px solid {bl}; cursor: pointer; text-align: left; width: 100%; opacity: {};",
                                if disk.in_use && !is_selected { "0.65" } else { "1" }
                            );
                            let icon_color = if is_selected { "var(--accent)" } else if disk.in_use { "var(--text-muted)" } else { "var(--info)" };
                            let name_color = if is_selected { "var(--accent)" } else { "var(--text-primary)" };
                            let ident = disk.identity();
                            let size_human = disk.size_human.clone();
                            let d2 = disk.clone();
                            let p2 = path.clone();
                            view! {
                                <button
                                    on:click=move |_| {
                                        if d2.in_use { confirm_disk.set(Some(d2.clone())); return; }
                                        on_select.run(p2.clone());
                                    }
                                    style=style
                                >
                                    <Icon name="HardDrive" size=13.0 style=format!("color: {icon_color}; flex-shrink: 0;") />
                                    <div style="flex: 1; min-width: 0;">
                                        <div style="display: flex; align-items: center; gap: 6px; flex-wrap: wrap;">
                                            <span style=format!("font-family: var(--font-mono); font-size: 12px; color: {name_color}; font-weight: 600;")>{path}</span>
                                            {disk.is_system.then(|| view! { <span style=format!("{OS_BADGE} flex-shrink: 0;")>"⚠ OS DISK"</span> })}
                                            {(!only_free && !disk.is_system).then(|| view! { <DiskStatusBadge disk=disk.clone() /> })}
                                        </div>
                                        {(!ident.is_empty()).then(|| view! {
                                            <div style="font-size: 10px; color: var(--text-muted); margin-top: 1px; font-family: var(--font-mono); overflow: hidden; text-overflow: ellipsis; white-space: nowrap;">{ident}</div>
                                        })}
                                    </div>
                                    <span style="font-family: var(--font-mono); font-size: 11px; color: var(--text-muted); font-weight: 600; font-variant-numeric: tabular-nums; flex-shrink: 0;">{size_human}</span>
                                </button>
                            }
                        }).collect_view()}
                    </div>
                }.into_any()
            }}
        </div>
    }
}
