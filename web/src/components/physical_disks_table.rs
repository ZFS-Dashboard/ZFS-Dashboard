//! Per-disk I/O table (port of the old `PhysicalDisksTable.tsx`).
//!
//! Used by the Dashboard and the Performance page. Rows are keyed by
//! `pool-disk`, so the entry animation only plays when a disk appears while
//! the 1-second metric refreshes update the cells in place.

use crate::format::{format_bytes, format_speed, to_fixed};
use crate::icons::Icon;
use crate::js::Jv;
use leptos::prelude::*;
use serde_json::Value;
use std::collections::HashMap;

const C_READ: &str = "#38bdf8";
const C_WRITE: &str = "#818cf8";

/// One table row: `{ ...disk, pool }`.
#[derive(Clone, Debug, PartialEq)]
pub struct DiskRow {
    pub key: String,
    pub pool: String,
    pub disk: Value,
}

/// `diskPools.flatMap(pool => (diskMetrics[pool] || []).map(d => ({ ...d, pool })))`
pub fn flatten_disks(pools: &[String], metrics: &HashMap<String, Vec<Value>>) -> Vec<DiskRow> {
    pools
        .iter()
        .flat_map(|pool| {
            metrics
                .get(pool)
                .map(|v| v.as_slice())
                .unwrap_or(&[])
                .iter()
                .map(move |d| DiskRow {
                    key: format!("{}-{}", pool, crate::js::js_string(d.g("name"))),
                    pool: pool.clone(),
                    disk: d.clone(),
                })
        })
        .collect()
}

/// `(d.x ?? 0)`
fn num(d: &Value, k: &str) -> f64 {
    d.on(k).unwrap_or(0.0)
}

/// Text of the eight cells: pool, disk, read, write, read IOPS, write IOPS,
/// total read, total written.
pub fn row_cells(r: &DiskRow) -> [String; 8] {
    let d = &r.disk;
    [
        r.pool.clone(),
        crate::js::js_string(d.g("name")),
        format_speed(num(d, "read_bw_mb") * 1048576.0),
        format_speed(num(d, "write_bw_mb") * 1048576.0),
        to_fixed(num(d, "read_iops"), 0),
        to_fixed(num(d, "write_iops"), 0),
        format_bytes(num(d, "total_read_gb") * 1073741824.0),
        format_bytes(num(d, "total_write_gb") * 1073741824.0),
    ]
}

const TH: &str = "padding: 6px 12px; font-size: 10px; font-weight: 600; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.06em;";

/// Per-disk I/O table for the selected pools (`diskPools`, `diskMetrics`).
#[component]
pub fn PhysicalDisksTable(
    #[prop(into)] disk_pools: Signal<Vec<String>>,
    #[prop(into)] disk_metrics: Signal<HashMap<String, Vec<Value>>>,
) -> impl IntoView {
    let anim_enabled = crate::dom::ls_get("page_animations").as_deref() != Some("false");
    let all_disks =
        Memo::new(move |_| disk_metrics.with(|m| disk_pools.with(|p| flatten_disks(p, m))));
    let is_empty = Memo::new(move |_| all_disks.with(|d| d.is_empty()));

    move || {
        if is_empty.get() {
            return view! {
                <div style="text-align: center; padding: 32px 0px;">
                    <Icon name="HardDrive" size=24.0 style="color: var(--text-muted); margin: 0px auto 8px;" />
                    <p style="font-size: 13px; color: var(--text-muted); font-family: var(--font-ui);">
                        "No disk metrics available"
                    </p>
                </div>
            }
            .into_any();
        }
        view! {
            <div style="overflow-x: auto;">
                <table style="width: 100%; border-collapse: collapse; font-family: var(--font-mono); font-size: 12px;">
                    <colgroup>
                        <col /><col />
                        <col style="min-width: 90px;" /><col style="min-width: 90px;" />
                        <col style="min-width: 80px;" /><col style="min-width: 80px;" />
                        <col style="min-width: 90px;" /><col style="min-width: 90px;" />
                    </colgroup>
                    <thead>
                        <tr style="border-bottom: 1px solid var(--border);">
                            <th style=format!("{TH} text-align: left;")>"Pool"</th>
                            <th style=format!("{TH} text-align: left;")>"Disk"</th>
                            <th style=format!("{TH} text-align: right; min-width: 90px;")>"Read"</th>
                            <th style=format!("{TH} text-align: right; min-width: 90px;")>"Write"</th>
                            <th style=format!("{TH} text-align: right; min-width: 80px;")>"Read IOPS"</th>
                            <th style=format!("{TH} text-align: right; min-width: 80px;")>"Write IOPS"</th>
                            <th style=format!("{TH} text-align: right; min-width: 90px;")>"Total Read"</th>
                            <th style=format!("{TH} text-align: right; min-width: 90px;")>"Total Written"</th>
                        </tr>
                    </thead>
                    <tbody>
                        <For
                            each=move || all_disks.with(|d| d.iter().map(|r| r.key.clone()).collect::<Vec<_>>())
                            key=|k| k.clone()
                            children=move |key: String| {
                                let k2 = key.clone();
                                // Current index + cells of this row (updated every refresh).
                                let row = Memo::new(move |_| {
                                    all_disks.with(|d| {
                                        d.iter()
                                            .position(|r| r.key == k2)
                                            .map(|i| (i, row_cells(&d[i])))
                                    })
                                });
                                let initial_i = row.get_untracked().map(|r| r.0).unwrap_or(0);
                                let cell = move |c: usize| move || row.with(|r| r.as_ref().map(|r| r.1[c].clone()).unwrap_or_default());
                                let td = |extra: &str, min_w: u32| {
                                    format!("padding: 8px 12px; {extra} text-align: right; font-variant-numeric: tabular-nums; min-width: {min_w}px;")
                                };
                                view! {
                                    <tr
                                        class=anim_enabled.then_some("fx-slide-down")
                                        style=move || {
                                            let i = row.with(|r| r.as_ref().map(|r| r.0).unwrap_or(0));
                                            format!(
                                                "border-bottom: 1px solid var(--border-subtle); background: {};{}",
                                                if i % 2 == 0 { "transparent" } else { "rgba(255,255,255,0.015)" },
                                                if anim_enabled {
                                                    format!(" animation-duration: 0.18s; animation-delay: {}s;", crate::format::fmt_num(initial_i.min(20) as f64 * 30.0 / 1000.0))
                                                } else {
                                                    String::new()
                                                }
                                            )
                                        }
                                    >
                                        <td style="padding: 8px 12px; color: var(--text-muted);">{cell(0)}</td>
                                        <td style="padding: 8px 12px; color: var(--text-primary); font-weight: 600;">{cell(1)}</td>
                                        <td style=td(&format!("color: {C_READ};"), 90)>{cell(2)}</td>
                                        <td style=td(&format!("color: {C_WRITE};"), 90)>{cell(3)}</td>
                                        <td style=td(&format!("color: {C_READ};"), 80)>{cell(4)}</td>
                                        <td style=td(&format!("color: {C_WRITE};"), 80)>{cell(5)}</td>
                                        <td style=td("color: var(--text-secondary);", 90)>{cell(6)}</td>
                                        <td style=td("color: var(--text-secondary);", 90)>{cell(7)}</td>
                                    </tr>
                                }
                            }
                        />
                    </tbody>
                </table>
            </div>
        }
        .into_any()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn flattens_in_pool_order_and_skips_missing() {
        let mut m = HashMap::new();
        m.insert("b".to_string(), vec![json!({"name": "sdb"})]);
        m.insert(
            "a".to_string(),
            vec![json!({"name": "sda"}), json!({"name": "sdc"})],
        );
        let rows = flatten_disks(&["a".into(), "x".into(), "b".into()], &m);
        let keys: Vec<_> = rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, ["a-sda", "a-sdc", "b-sdb"]);
        assert_eq!(rows[2].pool, "b");
    }

    #[test]
    fn cells_match_old_formatting() {
        let r = DiskRow {
            key: "tank-sda".into(),
            pool: "tank".into(),
            disk: json!({"name": "sda", "read_bw_mb": 12.5, "write_iops": 61.6, "total_read_gb": 1.5}),
        };
        let c = row_cells(&r);
        assert_eq!(c[0], "tank");
        assert_eq!(c[1], "sda");
        assert_eq!(c[2], "12.5 MiB/s");
        assert_eq!(c[3], "0 B/s");
        assert_eq!(c[4], "0");
        assert_eq!(c[5], "62");
        assert_eq!(c[6], "1.5 GiB");
        assert_eq!(c[7], "0 B");
    }
}
