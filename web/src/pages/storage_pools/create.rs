//! Create ZFS Pool modal.

use super::disks::DiskPicker;
use super::helpers::*;
use crate::icons::Icon;
use leptos::prelude::*;

#[component]
pub fn CreatePoolModal(
    #[prop(into)] on_close: Callback<()>,
    #[prop(into)] on_success: Callback<String>,
) -> impl IntoView {
    let pool_name = RwSignal::new(String::new());
    let vdev_type = RwSignal::new("mirror");
    let devices = RwSignal::new(vec![String::new(), String::new()]);
    let ashift = RwSignal::new("12".to_string());
    let force = RwSignal::new(false);
    let creating = RwSignal::new(false);
    let error = RwSignal::new(String::new());
    let show_picker = RwSignal::new(false);
    let picker_target = RwSignal::new(None::<usize>);

    let info = move || vdev_info(vdev_type.get());
    let valid_dev = move || {
        devices.with(|d| {
            d.iter()
                .filter(|x| !x.trim().is_empty())
                .cloned()
                .collect::<Vec<_>>()
        })
    };
    let min_met = move || valid_dev().len() >= info().min;
    let dev_len = Memo::new(move |_| devices.with(|d| d.len()));

    let handle_create = move || {
        error.set(String::new());
        let name = pool_name.get_untracked();
        if name.trim().is_empty() {
            error.set("Pool name is required".into());
            return;
        }
        let inf = vdev_info(vdev_type.get_untracked());
        let valid = devices.with_untracked(|d| {
            d.iter()
                .filter(|x| !x.trim().is_empty())
                .cloned()
                .collect::<Vec<_>>()
        });
        if valid.len() < inf.min {
            error.set(format!(
                "{} requires at least {} device(s)",
                inf.label, inf.min
            ));
            return;
        }
        creating.set(true);
        let vdevs = build_vdevs(vdev_type.get_untracked(), &valid);
        let opts = build_create_options(&ashift.get_untracked(), force.get_untracked());
        leptos::task::spawn_local(async move {
            let n = name.trim().to_string();
            match crate::api::create_pool(&n, vdevs, opts).await {
                Ok(_) => on_success.run(n),
                Err(e) => error.set(if e.is_empty() {
                    "Pool creation failed".into()
                } else {
                    e
                }),
            }
            creating.set(false);
        });
    };

    view! {
        {move || show_picker.get().then(|| {
            let pt = picker_target.get_untracked();
            let devs = devices.get_untracked();
            let selected = pt.and_then(|i| devs.get(i).cloned());
            let added: Vec<String> = devs.iter().enumerate()
                .filter(|(idx, d)| !d.trim().is_empty() && pt != Some(*idx))
                .map(|(_, d)| d.clone()).collect();
            view! {
                <DiskPicker
                    on_select=Callback::new(move |path: String| {
                        match picker_target.get_untracked() {
                            Some(i) => devices.update(|d| if let Some(x) = d.get_mut(i) { *x = path }),
                            None => devices.update(|d| d.push(path)),
                        }
                        show_picker.set(false);
                    })
                    on_close=Callback::new(move |_| show_picker.set(false))
                    selected=selected
                    added_disks=added
                    only_free=true
                />
            }
        })}
        <div class="modal-overlay" style=OVERLAY on:click=move |_| on_close.run(())>
            <div class="modal-box" style=format!("{BOX} max-width: 540px; max-height: 90vh; overflow-y: auto;") on:click=|e| e.stop_propagation()>
                <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 24px;">
                    <h3 style=TITLE>"Create ZFS Pool"</h3>
                    <button on:click=move |_| on_close.run(()) style=CLOSE_BTN><Icon name="X" size=16.0 /></button>
                </div>

                <div style="display: flex; flex-direction: column; gap: 18px;">
                    <div>
                        <label style=LABEL>"Pool Name"</label>
                        <input style=INPUT type="text" placeholder="e.g. tank, storage, data" prop:value=move || pool_name.get()
                            on:input=move |e| {
                                let v = sanitize_pool_name(&event_target_value(&e));
                                pool_name.set(v.clone());
                                // Controlled input: reflect the sanitized value immediately.
                                if let Some(t) = e.target() {
                                    use wasm_bindgen::JsCast;
                                    if let Ok(i) = t.dyn_into::<web_sys::HtmlInputElement>() { if i.value() != v { i.set_value(&v); } }
                                }
                            } />
                    </div>

                    <div>
                        <label style=LABEL>"VDEV Type"</label>
                        <div style="display: grid; grid-template-columns: repeat(5, 1fr); gap: 6px;">
                            {VDEV_INFO.iter().map(|vi| {
                                let key = vi.key;
                                view! {
                                    <button
                                        on:click=move |_| {
                                            vdev_type.set(key);
                                            let min = vdev_info(key).min;
                                            devices.update(|d| while d.len() < min { d.push(String::new()) });
                                        }
                                        style=move || {
                                            let on = vdev_type.get() == key;
                                            let c = vi.color;
                                            format!("padding: 8px 4px; border-radius: var(--radius); font-size: 10px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.05em; cursor: pointer; transition: all 0.12s; border: 1px solid {}; background: {}; color: {};",
                                                if on { format!("{c}44") } else { "var(--border)".into() },
                                                if on { format!("{c}18") } else { "var(--bg-elevated)".into() },
                                                if on { c } else { "var(--text-muted)" })
                                        }
                                    >{vi.label}</button>
                                }
                            }).collect_view()}
                        </div>
                        <p style="font-size: 11px; color: var(--text-muted); margin-top: 6px;">{move || info().desc}</p>
                    </div>

                    <div>
                        <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 8px;">
                            <label style=format!("{LABEL} margin-bottom: 0px;")>"Devices / Paths"</label>
                            <button on:click=move |_| { picker_target.set(None); show_picker.set(true); }
                                style="font-size: 11px; color: var(--info); background: none; border: none; cursor: pointer; display: flex; align-items: center; gap: 4px;">
                                <Icon name="HardDrive" size=11.0 />" Browse Disks"
                            </button>
                        </div>
                        <div style="display: flex; flex-direction: column; gap: 6px;">
                            {move || {
                                let n = dev_len.get();
                                let min = info().min;
                                (0..n).map(|i| view! {
                                    <div style="display: flex; gap: 6px;">
                                        <input style=format!("{INPUT} flex: 1;") type="text" placeholder="/dev/sdX"
                                            prop:value=move || devices.with(|d| d.get(i).cloned().unwrap_or_default())
                                            on:input=move |e| { let v = event_target_value(&e); devices.update(|d| if let Some(x) = d.get_mut(i) { *x = v }) } />
                                        <button class="btn btn-secondary" on:click=move |_| { picker_target.set(Some(i)); show_picker.set(true); } title="Browse">
                                            <Icon name="HardDrive" size=12.0 />
                                        </button>
                                        {(n > min).then(|| view! {
                                            <button class="btn btn-danger" on:click=move |_| devices.update(|d| { if i < d.len() { d.remove(i); } }) title="Remove">
                                                <Icon name="Trash2" size=12.0 />
                                            </button>
                                        })}
                                    </div>
                                }).collect_view()
                            }}
                        </div>
                        <button on:click=move |_| devices.update(|d| d.push(String::new()))
                            style="margin-top: 8px; background: none; border: none; cursor: pointer; font-size: 11px; color: var(--info); display: flex; align-items: center; gap: 4px;">
                            <Icon name="Plus" size=12.0 />" Add device"
                        </button>
                    </div>

                    <div style="display: grid; grid-template-columns: 1fr 1fr; gap: 12px;">
                        <div>
                            <label style=LABEL>"Ashift"</label>
                            <select style=SELECT prop:value=move || ashift.get() on:change=move |e| ashift.set(event_target_value(&e))>
                                <option value="9">"9 — 512B (HDD legacy)"</option>
                                <option value="12" selected=true>"12 — 4K (SSD/modern)"</option>
                                <option value="13">"13 — 8K"</option>
                                <option value="0">"Auto-detect"</option>
                            </select>
                        </div>
                        <div style="display: flex; flex-direction: column; justify-content: flex-end;">
                            <label style="display: flex; align-items: center; gap: 10px; cursor: pointer;">
                                <div on:click=move |_| force.update(|v| *v = !*v) style=move || format!("width: 36px; height: 20px; border-radius: 10px; background: {}; border: 1px solid var(--border); position: relative; transition: background 0.2s; flex-shrink: 0;", if force.get() { "var(--warning)" } else { "var(--bg-elevated)" })>
                                    <div style=move || format!("position: absolute; top: 2px; left: {}px; width: 14px; height: 14px; border-radius: 7px; background: #fff; transition: left 0.2s;", if force.get() { 17 } else { 2 }) />
                                </div>
                                <span style="font-size: 12px; color: var(--text-secondary);">"Force (-f)"</span>
                            </label>
                        </div>
                    </div>

                    <div style="background: var(--bg-elevated); border-radius: var(--radius); padding: 10px 14px; border: 1px solid var(--border);">
                        <div style="font-size: 10px; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.08em; margin-bottom: 6px;">"Command preview"</div>
                        <code style="font-family: var(--font-mono); font-size: 11px; color: var(--info); word-break: break-all;">
                            {move || create_preview(&pool_name.get(), vdev_type.get(), &valid_dev(), &ashift.get(), force.get())}
                        </code>
                    </div>

                    {move || {
                        let v = valid_dev();
                        let inf = info();
                        (!min_met() && !v.is_empty()).then(|| view! {
                            <div style="display: flex; align-items: center; gap: 8px; color: var(--warning);">
                                <Icon name="AlertTriangle" size=14.0 />
                                <span style="font-size: 12px;">{format!("{} needs at least {} devices ({} provided)", inf.label, inf.min, v.len())}</span>
                            </div>
                        })
                    }}

                    {move || (!error.get().is_empty()).then(|| view! { <div style=ERROR_BOX>{error.get()}</div> })}

                    <div style="display: flex; gap: 10px;">
                        <button class="btn btn-secondary" style="flex: 1;" on:click=move |_| on_close.run(())>"Cancel"</button>
                        <button class="btn btn-primary" style="flex: 1; display: flex; align-items: center; justify-content: center; gap: 6px;"
                            on:click=move |_| handle_create() disabled=move || creating.get() || pool_name.get().trim().is_empty() || !min_met()>
                            <Icon name=Signal::derive(move || if creating.get() { "Loader2".to_string() } else { "Database".to_string() }) size=14.0
                                style=Signal::derive(move || if creating.get() { SPIN.to_string() } else { String::new() }) />
                            {move || if creating.get() { "Creating…" } else { "Create Pool" }}
                        </button>
                    </div>
                </div>
            </div>
        </div>
    }
}
