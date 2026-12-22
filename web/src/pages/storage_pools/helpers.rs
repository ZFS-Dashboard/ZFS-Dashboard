//! Pure helpers, shared styles and static tables of the Storage Pools page.
//!
//! Everything here is free of browser calls so it can be unit-tested natively.

use crate::format::{format_bytes, format_speed, to_fixed};
use crate::js::Jv;
use serde::Deserialize;
use serde_json::{json, Value};

// ── Shared inline styles (the old `S.modal` object) ─────────────────────────

pub const OVERLAY: &str = "position: fixed; inset: 0px; z-index: 200; display: flex; align-items: center; justify-content: center; padding: 16px; background: rgba(0,0,0,0.75); backdrop-filter: blur(6px);";
pub const BOX: &str = "background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); padding: 28px; width: 100%; max-width: 480px; box-shadow: 0 24px 64px rgba(0,0,0,0.6);";
pub const TITLE: &str = "font-size: 16px; font-weight: 700; color: var(--text-primary); font-family: var(--font-ui); margin: 0px;";
pub const LABEL: &str = "font-size: 10px; font-weight: 600; letter-spacing: 0.1em; text-transform: uppercase; color: var(--text-muted); font-family: var(--font-ui); display: block; margin-bottom: 8px;";
pub const INPUT: &str = "width: 100%; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); padding: 10px 14px; font-size: 13px; color: var(--text-primary); font-family: var(--font-mono); outline: none; box-sizing: border-box;";
pub const SELECT: &str = "width: 100%; background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius); padding: 10px 14px; font-size: 13px; color: var(--text-primary); font-family: var(--font-ui); outline: none; cursor: pointer;";
/// Plain "X" close button in modal headers.
pub const CLOSE_BTN: &str =
    "background: none; border: none; cursor: pointer; color: var(--text-muted);";
pub const SPIN: &str = "animation: spin 1s linear infinite;";
pub const ERROR_BOX: &str = "padding: 10px 14px; background: var(--danger-dim); border: 1px solid rgba(239,68,68,0.2); border-radius: var(--radius); font-size: 12px; color: var(--danger);";
/// Small 22×22 icon buttons in disk rows.
pub const MINI_BTN: &str = "width: 22px; height: 22px; display: flex; align-items: center; justify-content: center; background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-sm); cursor: pointer; color: var(--text-muted);";

/// `/dev/sda` → `sda` (`path.replace(/^\/dev\//, '')`).
pub fn strip_dev(path: &str) -> &str {
    path.strip_prefix("/dev/").unwrap_or(path)
}

// ── Rewrite progress ────────────────────────────────────────────────────────

pub fn fmt_seconds(s: f64) -> String {
    let h = (s / 3600.0).floor();
    let m = ((s % 3600.0) / 60.0).floor();
    let sec = (s % 60.0).floor();
    format!("{h:02}:{m:02}:{sec:02}")
}

/// `computeRewrite(r)` → `(pct, label)`.
pub fn compute_rewrite(r: &Value) -> (f64, String) {
    let total = r.n("total_bytes");
    let done = r.n("processed_bytes");
    let elapsed = r.n("elapsed_secs");
    let pct = if total > 0.0 {
        (done / total * 100.0).min(100.0)
    } else {
        0.0
    };
    // `r.speed_bps ?? …` — only null/undefined fall through.
    let speed_bps = match r.g("speed_bps") {
        Value::Null => {
            if elapsed > 0.0 {
                done / elapsed
            } else {
                100.0 * 1024.0 * 1024.0
            }
        }
        v => crate::js::js_number(v),
    };
    let rem_s = if speed_bps > 0.0 {
        (total - done).max(0.0) / speed_bps
    } else {
        0.0
    };
    let label = format!(
        "Rewriting: {} / {} at {}, {}% done, {} to go",
        format_bytes(done),
        format_bytes(total),
        format_speed(speed_bps),
        to_fixed(pct, 2),
        fmt_seconds(rem_s)
    );
    (pct, label)
}

// ── VDEV types ──────────────────────────────────────────────────────────────

pub struct VdevInfo {
    pub key: &'static str,
    pub min: usize,
    pub label: &'static str,
    pub desc: &'static str,
    pub color: &'static str,
}

pub const VDEV_INFO: [VdevInfo; 5] = [
    VdevInfo {
        key: "stripe",
        min: 1,
        label: "Stripe",
        desc: "Max performance, no redundancy",
        color: "var(--danger)",
    },
    VdevInfo {
        key: "mirror",
        min: 2,
        label: "Mirror",
        desc: "Full redundancy, survives 1 disk loss",
        color: "var(--success)",
    },
    VdevInfo {
        key: "raidz1",
        min: 3,
        label: "RAIDZ-1",
        desc: "Single parity, min 3 devices",
        color: "var(--info)",
    },
    VdevInfo {
        key: "raidz2",
        min: 4,
        label: "RAIDZ-2",
        desc: "Double parity, min 4 devices",
        color: "var(--accent)",
    },
    VdevInfo {
        key: "raidz3",
        min: 5,
        label: "RAIDZ-3",
        desc: "Triple parity, min 5 devices",
        color: "var(--warning)",
    },
];

pub fn vdev_info(key: &str) -> &'static VdevInfo {
    VDEV_INFO
        .iter()
        .find(|v| v.key == key)
        .unwrap_or(&VDEV_INFO[1])
}

/// `zpool create` vdev list: `[type, ...devices]` (stripe has no keyword).
pub fn build_vdevs(vdev_type: &str, valid: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    if vdev_type != "stripe" {
        out.push(vdev_type.to_string());
    }
    out.extend(valid.iter().cloned());
    out
}

pub fn build_create_options(ashift: &str, force: bool) -> Vec<String> {
    let mut opts = Vec::new();
    if !ashift.is_empty() && ashift != "0" {
        opts.push("-o".to_string());
        opts.push(format!("ashift={ashift}"));
    }
    if force {
        opts.push("-f".to_string());
    }
    opts
}

pub fn create_preview(
    pool_name: &str,
    vdev_type: &str,
    valid: &[String],
    ashift: &str,
    force: bool,
) -> String {
    let mut parts = vec!["zpool create".to_string()];
    parts.extend(build_create_options(ashift, force));
    parts.push(if pool_name.is_empty() {
        "<pool-name>".into()
    } else {
        pool_name.to_string()
    });
    parts.extend(build_vdevs(vdev_type, valid).into_iter().map(|d| {
        if d.is_empty() {
            "<device>".into()
        } else {
            d
        }
    }));
    parts.join(" ")
}

/// `value.replace(/[^a-zA-Z0-9_\-:.]/g, '')`
pub fn sanitize_pool_name(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | '.'))
        .collect()
}

/// OpenZFS ≥ 2.1 check used for `zpool attach` / `zpool resilver`
/// (unknown or unparsable versions count as supported).
pub fn zfs_at_least_2_1(version: Option<&str>) -> bool {
    let Some(v) = version.filter(|v| !v.is_empty()) else {
        return true;
    };
    // First `(\d+)\.(\d+)` match.
    let b = v.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let s = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < b.len() && b[i] == b'.' && b[i + 1].is_ascii_digit() {
                let major: u64 = v[s..i].parse().unwrap_or(0);
                let mut j = i + 1;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                let minor: u64 = v[i + 1..j].parse().unwrap_or(0);
                return major * 100 + minor >= 201;
            }
        } else {
            i += 1;
        }
    }
    true
}

// ── Pools / vdevs ───────────────────────────────────────────────────────────

pub fn is_aux_vdev(v: &Value) -> bool {
    matches!(v.s("type").as_str(), "log" | "cache" | "spare")
}

/// Disks of all data vdevs (spare/log/cache excluded).
pub fn data_disks(vdevs: &[Value]) -> Vec<Value> {
    vdevs
        .iter()
        .filter(|v| !is_aux_vdev(v))
        .flat_map(|v| v.arr("disks"))
        .collect()
}

pub fn disks_of_type(vdevs: &[Value], ty: &str) -> Vec<Value> {
    vdevs
        .iter()
        .filter(|v| v.s("type") == ty)
        .flat_map(|v| v.arr("disks"))
        .collect()
}

pub fn pool_raid_type(vdevs: &[Value]) -> String {
    if vdevs.is_empty() {
        return "—".into();
    }
    let mut types: Vec<String> = Vec::new();
    for v in vdevs {
        let t = crate::js::js_string(v.g("type"));
        if !types.contains(&t) {
            types.push(t);
        }
    }
    if types.len() == 1 {
        match types[0].as_str() {
            "mirror" => return "Mirror".into(),
            "raidz1" => return "RAIDZ-1".into(),
            "raidz2" => return "RAIDZ-2".into(),
            "raidz3" => return "RAIDZ-3".into(),
            "stripe" => return "Stripe".into(),
            _ => {}
        }
    }
    types
        .iter()
        .map(|t| t.to_uppercase())
        .collect::<Vec<_>>()
        .join("+")
}

pub fn raid_color(raid_type: &str) -> &'static str {
    if raid_type.starts_with("Mirror") {
        "var(--success)"
    } else if raid_type.starts_with("RAIDZ-1") {
        "var(--info)"
    } else if raid_type.starts_with("RAIDZ-2") {
        "var(--accent)"
    } else if raid_type.starts_with("RAIDZ-3") {
        "var(--warning)"
    } else if raid_type == "Stripe" {
        "var(--danger)"
    } else {
        "var(--text-muted)"
    }
}

pub fn is_failed_state(s: &str) -> bool {
    matches!(s, "REMOVED" | "FAULTED" | "UNAVAIL" | "OFFLINE")
}

/// Colour + label of a data-disk row (`DiskRow`).
pub fn disk_row_state(disk: &Value) -> (&'static str, String) {
    let state = disk.s("state");
    let replacing = disk.t("replacing_with");
    let color = if state == "ONLINE" {
        if replacing {
            "var(--info)"
        } else {
            "var(--success)"
        }
    } else if is_failed_state(&state) {
        "var(--danger)"
    } else if state == "DEGRADED" {
        "var(--warning)"
    } else {
        "var(--danger)"
    };
    let rw = disk.s("replacing_with");
    let rw = strip_dev(&rw);
    let rbr = disk.s("being_replaced_by");
    let rbr = strip_dev(&rbr);
    let label = if replacing {
        if disk.t("via_spare") {
            if !rbr.is_empty() {
                format!("{} → spare: {rw} → {rbr}", state.to_lowercase())
            } else {
                format!("{} → spare: {rw}", state.to_lowercase())
            }
        } else {
            format!("replacing → {rw}")
        }
    } else {
        state.to_lowercase()
    };
    (color, label)
}

/// Label + colour of a hot spare row.
pub fn spare_state(sd: &Value, vdevs: &[Value]) -> (String, &'static str) {
    let state = sd.s("state");
    let short = sd.s("path");
    let short = strip_dev(&short).to_string();
    let label = match state.as_str() {
        "AVAIL" => "available".to_string(),
        "INUSE" => {
            let covered = data_disks(vdevs)
                .into_iter()
                .find(|d| strip_dev(&d.s("replacing_with")) == short);
            match covered {
                Some(c) => {
                    let p = c.s("path");
                    format!("replacing {}", strip_dev(&p))
                }
                None => "in use".to_string(),
            }
        }
        _ => state.to_lowercase(),
    };
    let color = match state.as_str() {
        "AVAIL" => "var(--success)",
        "INUSE" => "var(--warning)",
        _ => "var(--danger)",
    };
    (label, color)
}

/// Label + colour of a cache (`l2arc`) or log (`slog`) row.
pub fn aux_state(
    d: &Value,
    online_label: &str,
    online_color: &'static str,
) -> (String, &'static str) {
    let state = d.s("state");
    let replacing = d.t("replacing_with");
    let label = if replacing {
        format!(
            "{} → {}",
            state.to_lowercase(),
            crate::js::js_string(d.g("replacing_with"))
        )
    } else if state == "ONLINE" {
        online_label.to_string()
    } else {
        state.to_lowercase()
    };
    let color = if replacing || state != "ONLINE" {
        "var(--warning)"
    } else {
        online_color
    };
    (label, color)
}

/// Colour of one `zpool status` output line.
pub fn status_line_color(line: &str) -> Option<&'static str> {
    let has = |w: &str| {
        line.match_indices(w).any(|(i, _)| {
            let before = line[..i].chars().last();
            let after = line[i + w.len()..].chars().next();
            let wordc = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
            !wordc(before) && !wordc(after)
        })
    };
    if has("ONLINE") {
        Some("var(--success)")
    } else if has("DEGRADED") {
        Some("#f59e0b")
    } else if has("FAULTED") || has("UNAVAIL") || has("REMOVED") || has("OFFLINE") {
        Some("var(--danger)")
    } else {
        None
    }
}

// ── Scrub / expansion progress ──────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ScrubProgress {
    pub in_progress: bool,
    pub done: bool,
    pub progress: f64,
    pub time_remaining: String,
    pub scan: String,
    pub scan_detail: String,
    pub is_resilver: bool,
    pub scan_speed: String,
}

impl ScrubProgress {
    pub fn from_status(res: &Value) -> Self {
        Self {
            in_progress: res.t("in_progress"),
            done: res.t("done"),
            progress: res.n("progress"),
            time_remaining: res.s("time_remaining"),
            scan: res.s("scan"),
            scan_detail: res.s("scan_detail"),
            is_resilver: res.t("is_resilver"),
            scan_speed: res.s("scan_speed"),
        }
    }
    pub fn starting(is_resilver: bool) -> Self {
        Self {
            in_progress: true,
            is_resilver,
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ExpansionProgress {
    pub in_progress: bool,
    pub vdev: String,
    pub progress: f64,
    pub eta: String,
    pub speed: String,
    pub copied: String,
    pub detail: String,
}

impl ExpansionProgress {
    pub fn from_value(e: &Value) -> Self {
        Self {
            in_progress: e.t("in_progress"),
            vdev: e.s("vdev"),
            progress: e.n("progress"),
            eta: e.s("eta"),
            speed: e.s("speed"),
            copied: e.s("copied"),
            detail: e.s("detail"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ScrubState {
    #[default]
    Idle,
    Running,
    Success,
    Error,
}

// ── Enriched disks (/api/v1/disks) ──────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct EnrichedDisk {
    pub name: String,
    pub size_bytes: f64,
    pub size_human: String,
    pub in_use: bool,
    pub pool: Option<String>,
    pub partitions: bool,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub is_system: bool,
}

impl EnrichedDisk {
    pub fn list(res: &Value) -> Vec<EnrichedDisk> {
        res.arr("disks")
            .into_iter()
            .map(|d| {
                let mut disk: EnrichedDisk = serde_json::from_value(d).unwrap_or_default();
                // Format here, so that the size follows the selected units.
                if disk.size_bytes > 0.0 {
                    disk.size_human = format_bytes(disk.size_bytes);
                }
                disk
            })
            .collect()
    }
    pub fn pool_name(&self) -> Option<&str> {
        self.pool.as_deref().filter(|p| !p.is_empty())
    }
    /// `[disk.model, disk.serial].filter(Boolean).join(' · ')`
    pub fn identity(&self) -> String {
        [self.model.as_deref(), self.serial.as_deref()]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }
    pub fn model_str(&self) -> Option<&str> {
        self.model.as_deref().filter(|s| !s.is_empty())
    }
    pub fn serial_str(&self) -> Option<&str> {
        self.serial.as_deref().filter(|s| !s.is_empty())
    }
}

// ── Expand pool ─────────────────────────────────────────────────────────────

pub fn vdev_name_or_type(v: &Value) -> String {
    v.os("name").or_else(|| v.os("type")).unwrap_or_default()
}

pub fn expand_cmd_preview(
    pool: &str,
    mode: &str,
    cache_type: &str,
    expand_mode: &str,
    target_vdev: &str,
    disk: &str,
) -> String {
    let d = if disk.is_empty() { "<disk>" } else { disk };
    match mode {
        "cache" => format!(
            "zpool add {pool} {} {d}",
            if cache_type == "l2arc" {
                "cache"
            } else {
                "log"
            }
        ),
        "spare" => format!("zpool add {pool} spare {d}"),
        _ if expand_mode == "attach" => {
            let t = if target_vdev.is_empty() {
                "<target_vdev>"
            } else {
                target_vdev
            };
            format!("zpool attach -f {pool} {t} {d}")
        }
        _ => format!("zpool add -f {pool} {d}"),
    }
}

// ── Import configs / auto-mount ─────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Default)]
pub struct BindMount {
    pub source: String,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct DatasetKey {
    pub dataset: String,
    pub key_file: String,
}

pub fn parse_bind_mounts(c: &Value) -> Vec<BindMount> {
    c.arr("bind_mounts")
        .iter()
        .map(|b| BindMount {
            source: b.s("source"),
            target: b.s("target"),
        })
        .collect()
}

pub fn parse_dataset_keys(c: &Value) -> Vec<DatasetKey> {
    c.arr("dataset_keys")
        .iter()
        .map(|b| DatasetKey {
            dataset: b.s("dataset"),
            key_file: b.s("key_file"),
        })
        .collect()
}

/// JSON body of an import config; `key_file` / `mountpoint_override` are
/// omitted when `None` (they were `undefined` in the old payload).
#[allow(clippy::too_many_arguments)]
pub fn import_config_payload(
    name: &str,
    encrypted: bool,
    key_file: &str,
    import_on_startup: bool,
    enabled: bool,
    bind_mounts: &[BindMount],
    dataset_keys: &[DatasetKey],
    mountpoint_override: Option<&str>,
) -> Value {
    let mut o = serde_json::Map::new();
    o.insert("name".into(), json!(name));
    o.insert("encrypted".into(), json!(encrypted));
    if encrypted && !key_file.trim().is_empty() {
        o.insert("key_file".into(), json!(key_file.trim()));
    }
    o.insert("import_on_startup".into(), json!(import_on_startup));
    o.insert("enabled".into(), json!(enabled));
    o.insert(
        "bind_mounts".into(),
        Value::Array(
            bind_mounts
                .iter()
                .filter(|b| !b.source.trim().is_empty() && !b.target.trim().is_empty())
                .map(|b| json!({"source": b.source, "target": b.target}))
                .collect(),
        ),
    );
    o.insert(
        "dataset_keys".into(),
        Value::Array(
            dataset_keys
                .iter()
                .filter(|d| !d.dataset.trim().is_empty() && !d.key_file.trim().is_empty())
                .map(|d| json!({"dataset": d.dataset, "key_file": d.key_file}))
                .collect(),
        ),
    );
    if let Some(m) = mountpoint_override.map(str::trim).filter(|m| !m.is_empty()) {
        o.insert("mountpoint_override".into(), json!(m));
    }
    Value::Object(o)
}

/// The bash script preview of the auto-mount modal.
pub fn automount_script(
    pool: &str,
    encrypted: bool,
    key_file: &str,
    dataset_keys: &[DatasetKey],
    bind_mounts: &[BindMount],
) -> String {
    let mut s = format!(
        "#!/bin/bash\n# zpool import if not already imported\nif ! zpool list \"{pool}\" >/dev/null 2>&1; then\n  zpool import \"{pool}\"\nfi\n"
    );
    if encrypted && !key_file.is_empty() {
        s.push_str(&format!(
            "\n# Load pool encryption key\nzfs load-key -L file://{key_file} \"{pool}\""
        ));
    }
    for d in dataset_keys
        .iter()
        .filter(|d| !d.dataset.is_empty() && !d.key_file.is_empty())
    {
        s.push_str(&format!(
            "\nzfs load-key -L file://{} \"{}\"",
            d.key_file, d.dataset
        ));
    }
    if encrypted || !dataset_keys.is_empty() {
        s.push('\n');
    }
    s.push_str("\n# Mount all datasets\nzfs mount -a\n");
    for b in bind_mounts
        .iter()
        .filter(|b| !b.source.is_empty() && !b.target.is_empty())
    {
        s.push_str(&format!(
            "\n# Bind mount\nmkdir -p \"{}\"\nmount --rbind \"{}\" \"{}\"",
            b.target, b.source, b.target
        ));
    }
    s
}

// ── Pool features ───────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Default)]
pub struct FeatureEntry {
    pub name: String,
    pub property: String,
    pub value: String,
    pub enabled: bool,
}

impl FeatureEntry {
    pub fn list(res: &Value) -> Vec<FeatureEntry> {
        res.arr("features")
            .iter()
            .map(|f| FeatureEntry {
                name: f.s("name"),
                property: f.s("property"),
                value: f.s("value"),
                enabled: f.t("enabled"),
            })
            .collect()
    }
    pub fn current_on(&self) -> bool {
        self.value == "active" || self.value == "enabled"
    }
}

/// Approximation of `String.prototype.localeCompare` for ASCII identifiers:
/// case-insensitive, punctuation before digits before letters.
pub fn locale_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    fn key(c: char) -> (u8, char) {
        if c.is_alphabetic() {
            (2, c.to_ascii_lowercase())
        } else if c.is_ascii_digit() {
            (1, c)
        } else {
            (0, c)
        }
    }
    let ka: Vec<_> = a.chars().map(key).collect();
    let kb: Vec<_> = b.chars().map(key).collect();
    ka.cmp(&kb).then_with(|| {
        // Lowercase before uppercase on ties (ICU tertiary order).
        b.cmp(a)
    })
}

/// Search filter + split into (active, enabled, disabled), each sorted.
pub fn group_features(
    features: &[FeatureEntry],
    query: &str,
) -> (Vec<FeatureEntry>, Vec<FeatureEntry>, Vec<FeatureEntry>) {
    let q = query.trim().to_lowercase();
    let filtered: Vec<&FeatureEntry> = features
        .iter()
        .filter(|f| q.is_empty() || f.name.to_lowercase().contains(&q))
        .collect();
    let pick = |v: &str| {
        let mut out: Vec<FeatureEntry> = filtered
            .iter()
            .filter(|f| f.value == v)
            .map(|f| (*f).clone())
            .collect();
        out.sort_by(|a, b| locale_cmp(&a.name, &b.name));
        out
    };
    (pick("active"), pick("enabled"), pick("disabled"))
}

/// Stage a toggle: flips the displayed state; returns `None` when the result
/// equals the server state (entry removed), else `Some(want_on)`.
/// Active features are locked (`Err(())`).
pub fn toggle_staged(f: &FeatureEntry, staged: Option<bool>) -> Result<Option<bool>, ()> {
    if f.value == "active" {
        return Err(());
    }
    let current = f.current_on();
    let effective = staged.unwrap_or(current);
    let want = !effective;
    Ok(if want == current { None } else { Some(want) })
}

pub fn feature_description(name: &str) -> Option<&'static str> {
    Some(match name {
        "async_destroy" => "Destroy filesystems asynchronously in the background, reducing impact on I/O.",
        "empty_bpobj" => "Optimized representation of empty block pointer lists, reducing space overhead.",
        "lz4_compress" => "Enables the LZ4 compression algorithm — fast and efficient for most workloads.",
        "multi_vdev_crash_dump" => "Support crash dumps on pools with multiple top-level vdevs.",
        "spacemap_histogram" => "Stores a histogram of free space in each spacemap for faster allocation decisions.",
        "enabled_txg" => "Tracks the transaction group in which each feature was first enabled.",
        "hole_birth" => "Records the transaction group in which a hole was created, enabling efficient incremental send.",
        "extensible_dataset" => "Enables per-dataset feature flags and extensible metadata on datasets.",
        "embedded_data" => "Stores small block data directly inside block pointers, saving space for tiny files.",
        "bookmarks" => "Allows creating lightweight bookmarks of snapshot points without using snapshot space.",
        "filesystem_limits" => "Enforces limits on the number of filesystems and snapshots per dataset.",
        "large_blocks" => "Supports record sizes larger than 128 KB (up to 1 MB) for sequential workloads.",
        "large_dnode" => "Allows variable-length dnodes, enabling more bonus space for metadata.",
        "sha512" => "Enables SHA-512/256 and Skein checksum algorithms as alternatives to SHA-256.",
        "skein" => "Enables the Skein checksum algorithm for data integrity verification.",
        "edonr" => "Enables the Edon-R checksum algorithm — faster than SHA-256 for checksum-only use.",
        "userobj_accounting" => "Tracks per-user and per-group object counts alongside space accounting.",
        "encryption" => "Enables native ZFS dataset encryption with per-dataset keys.",
        "project_quota" => "Allows setting space and object quotas on project IDs within a dataset.",
        "device_removal" => "Allows removing top-level vdevs (mirrors, stripes) from a pool.",
        "obsolete_counts" => "Tracks counts of obsolete space mappings after device removal.",
        "zpool_checkpoint" => "Allows saving and rewinding to a pool checkpoint — a full pool snapshot.",
        "spacemap_v2" => "New spacemap format that scales better for large, fragmented pools.",
        "allocation_classes" => "Enables separate allocation classes (e.g. special vdevs for metadata).",
        "resilver_defer" => "Defers a new resilver if one is already running, reducing redundant work.",
        "bookmark_v2" => "Extended bookmarks that store more information, including redaction lists.",
        "redaction_bookmarks" => "Bookmarks used to track redacted send streams for privacy-preserving replication.",
        "redacted_datasets" => "Datasets produced by redacted send — contain holes where data was redacted.",
        "bookmark_written" => "Adds written space tracking to bookmarks for delta calculations.",
        "log_spacemap" => "Uses a dedicated log for spacemap updates, greatly improving import time on large pools.",
        "livelist" => "Tracks live block references during deletion, accelerating dataset destroy.",
        "device_rebuild" => "Enables sequential device rebuild for mirror and dRAID vdevs — faster than traditional resilver.",
        "zstd_compress" => "Enables the Zstandard compression algorithm — higher ratios than LZ4 with tunable levels.",
        "draid" => "Distributed spare RAID — distributes spare capacity across all drives for faster rebuild.",
        "zilsaxattr" => "Stores extended attributes (xattrs) in the ZIL for atomic xattr+data writes.",
        "head_errlog" => "Maintains a per-head-dataset error log rather than a single pool-wide log.",
        "blake3" => "Enables the BLAKE3 checksum algorithm — very fast hardware-accelerated integrity checks.",
        "block_cloning" => "Allows copy-on-write block cloning (reflink) — instant zero-space file copies.",
        "vdev_zaps_v2" => "Extended ZAP (ZFS Attribute Processor) objects on vdevs for more per-vdev metadata.",
        "raidz_expansion" => "Allows adding disks to an existing RAIDZ vdev to expand capacity online.",
        "fast_dedup" => "New deduplication engine with in-memory hash table — significantly faster than classic dedup.",
        "longname" => "Supports filenames longer than 255 bytes (up to 1023 bytes) in UTF-8.",
        _ => return None,
    })
}

// ── Pool settings ───────────────────────────────────────────────────────────

pub struct PropDef {
    pub name: &'static str,
    pub label: &'static str,
    pub desc: &'static str,
    pub group: &'static str,
    /// "pool" | "dataset"
    pub scope: &'static str,
    /// "toggle" | "select" | "text"
    pub ty: &'static str,
    pub options: &'static [&'static str],
}

const fn pd(
    name: &'static str,
    label: &'static str,
    desc: &'static str,
    group: &'static str,
    scope: &'static str,
    ty: &'static str,
    options: &'static [&'static str],
) -> PropDef {
    PropDef {
        name,
        label,
        desc,
        group,
        scope,
        ty,
        options,
    }
}

pub const POOL_PROP_DEFS: [PropDef; 15] = [
    pd(
        "autoreplace",
        "Auto Replace",
        "Automatically substitute a hot spare when a drive fails",
        "Maintenance",
        "pool",
        "toggle",
        &[],
    ),
    pd(
        "autotrim",
        "Auto Trim",
        "Periodically send TRIM to SSD vdevs to reclaim free space",
        "Maintenance",
        "pool",
        "toggle",
        &[],
    ),
    pd(
        "autoexpand",
        "Auto Expand",
        "Grow the pool automatically after a larger replacement disk is added",
        "Maintenance",
        "pool",
        "toggle",
        &[],
    ),
    pd(
        "failmode",
        "Fail Mode",
        "Action taken when pool cannot service an I/O request due to missing vdev",
        "Behavior",
        "pool",
        "select",
        &["wait", "continue", "panic"],
    ),
    pd(
        "comment",
        "Comment",
        "Descriptive label stored in the pool configuration",
        "Behavior",
        "pool",
        "text",
        &[],
    ),
    pd(
        "compression",
        "Compression",
        "Compression algorithm for new data blocks — lz4 is fastest with minimal overhead",
        "Compression & I/O",
        "dataset",
        "select",
        &["off", "lz4", "zstd", "gzip", "zle"],
    ),
    pd(
        "recordsize",
        "Record Size",
        "Suggested block size; 128K suits large files, 4K–16K suits databases",
        "Compression & I/O",
        "dataset",
        "select",
        &[
            "512", "1K", "2K", "4K", "8K", "16K", "32K", "64K", "128K", "1M",
        ],
    ),
    pd(
        "xattr",
        "Extended Attrs",
        "Storage method for extended attributes — sa avoids extra znodes",
        "Compression & I/O",
        "dataset",
        "select",
        &["on", "off", "sa"],
    ),
    pd(
        "sync",
        "Sync Mode",
        "Controls fsync() semantics — disabled improves throughput at risk of data loss on crash",
        "Compression & I/O",
        "dataset",
        "select",
        &["standard", "always", "disabled"],
    ),
    pd(
        "atime",
        "Access Time",
        "Update last-access timestamp on every read — disable for better read performance",
        "Access",
        "dataset",
        "toggle",
        &[],
    ),
    pd(
        "relatime",
        "Relative Atime",
        "Only update atime if older than mtime — a compromise between on and off",
        "Access",
        "dataset",
        "toggle",
        &[],
    ),
    pd(
        "dedup",
        "Deduplication",
        "Eliminate duplicate blocks — requires ~5 GB RAM per 1 TB of data",
        "Access",
        "dataset",
        "toggle",
        &[],
    ),
    pd(
        "quota",
        "Quota",
        "Hard limit on total size including descendants and snapshots (e.g. 100G)",
        "Quotas",
        "dataset",
        "text",
        &[],
    ),
    pd(
        "reservation",
        "Reservation",
        "Minimum space guaranteed for this dataset from pool free (e.g. 10G)",
        "Quotas",
        "dataset",
        "text",
        &[],
    ),
    pd(
        "snapdir",
        "Snapshot Dir",
        "Controls whether .zfs/snapshot is browsable by regular users",
        "Visibility",
        "dataset",
        "select",
        &["hidden", "visible"],
    ),
];

pub const SCRUB_SCHEDULE_KEY: &str = "zfsmanager:scrub_schedule";

/// Distinct groups (in definition order) of a scope.
pub fn prop_groups(scope: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for d in POOL_PROP_DEFS.iter().filter(|d| d.scope == scope) {
        if !out.contains(&d.group) {
            out.push(d.group);
        }
    }
    out
}

pub fn prop_def(name: &str) -> Option<&'static PropDef> {
    POOL_PROP_DEFS.iter().find(|d| d.name == name)
}

/// `{name: value}` of `pool_props` + `dataset_props` (insertion order kept).
pub fn settings_map(res: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for p in res
        .arr("pool_props")
        .iter()
        .chain(res.arr("dataset_props").iter())
    {
        let name = crate::js::js_string(p.g("name"));
        let value = crate::js::js_string(p.g("value"));
        if let Some(e) = out.iter_mut().find(|(k, _)| *k == name) {
            e.1 = value;
        } else {
            out.push((name, value));
        }
    }
    out
}

pub fn map_get<'a>(m: &'a [(String, String)], k: &str) -> Option<&'a str> {
    m.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
}

pub fn map_set(m: &mut Vec<(String, String)>, k: &str, v: String) {
    if let Some(e) = m.iter_mut().find(|(n, _)| n == k) {
        e.1 = v;
    } else {
        m.push((k.to_string(), v));
    }
}

/// Edited entries that differ from the loaded value.
pub fn changed_settings(
    edits: &[(String, String)],
    props: &[(String, String)],
) -> Vec<(String, String)> {
    edits
        .iter()
        .filter(|(k, v)| v.as_str() != map_get(props, k).unwrap_or(""))
        .cloned()
        .collect()
}

/// Parsed scrub schedule (`{enabled, type, cron}` + any extra JSON keys).
pub fn parse_scrub_schedule(value: &str) -> Value {
    if value == "off" {
        return json!({"enabled": false, "type": "monthly", "cron": "0 0 0 1 * * *"});
    }
    if value.is_empty() || value == "-" {
        return json!({"enabled": true, "type": "monthly", "cron": "0 0 0 1 * * *"});
    }
    match serde_json::from_str::<Value>(value) {
        Ok(v) => v,
        Err(_) => json!({"enabled": true, "type": "custom", "cron": value}),
    }
}

/// `JSON.stringify({ ...parsed, ...updates })`
pub fn merge_scrub_schedule(parsed: &Value, updates: &[(&str, Value)]) -> String {
    let mut o = match parsed {
        Value::Object(m) => m.clone(),
        _ => serde_json::Map::new(),
    };
    for (k, v) in updates {
        o.insert((*k).to_string(), v.clone());
    }
    serde_json::to_string(&Value::Object(o)).unwrap_or_default()
}

pub fn cron_for_type(ty: &str, current: &str) -> String {
    match ty {
        "daily" => "0 0 0 * * * *".into(),
        "weekly" => "0 0 0 * * 1 *".into(),
        "monthly" => "0 0 0 1 * * *".into(),
        _ => current.to_string(),
    }
}

pub fn plural_s(n: usize) -> &'static str {
    if n != 1 {
        "s"
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_format() {
        assert_eq!(fmt_seconds(0.0), "00:00:00");
        assert_eq!(fmt_seconds(3725.7), "01:02:05");
        assert_eq!(fmt_seconds(360000.0), "100:00:00");
    }

    #[test]
    fn rewrite_label() {
        let (pct, label) = compute_rewrite(&json!({
            "name": "tank/a", "pool": "tank", "total_bytes": 2048, "processed_bytes": 1024,
            "elapsed_secs": 1, "speed_bps": 1024
        }));
        assert_eq!(pct, 50.0);
        assert_eq!(
            label,
            "Rewriting: 1 KiB / 2 KiB at 1 KiB/s, 50.00% done, 00:00:01 to go"
        );
        // No speed and no elapsed time → 100 MiB/s assumption.
        let (pct, _) =
            compute_rewrite(&json!({"total_bytes": 0, "processed_bytes": 0, "elapsed_secs": 0}));
        assert_eq!(pct, 0.0);
    }

    #[test]
    fn create_pool_helpers() {
        let devs = vec!["/dev/sda".to_string(), "/dev/sdb".to_string()];
        assert_eq!(build_vdevs("stripe", &devs), devs);
        assert_eq!(build_vdevs("mirror", &devs)[0], "mirror");
        assert_eq!(
            build_create_options("12", true),
            vec!["-o", "ashift=12", "-f"]
        );
        assert!(build_create_options("0", false).is_empty());
        assert_eq!(
            create_preview("", "mirror", &[], "12", false),
            "zpool create -o ashift=12 <pool-name> mirror"
        );
        assert_eq!(
            create_preview("tank", "raidz1", &devs, "0", true),
            "zpool create -f tank raidz1 /dev/sda /dev/sdb"
        );
        assert_eq!(sanitize_pool_name("my pool/ä:1.x-_"), "mypool:1.x-_");
        assert_eq!(vdev_info("raidz2").min, 4);
    }

    #[test]
    fn version_check() {
        assert!(zfs_at_least_2_1(None));
        assert!(zfs_at_least_2_1(Some("zfs-2.2.4-1")));
        assert!(zfs_at_least_2_1(Some("2.1.0")));
        assert!(!zfs_at_least_2_1(Some("zfs-0.8.6")));
        assert!(!zfs_at_least_2_1(Some("zfs-2.0.7")));
        assert!(zfs_at_least_2_1(Some("unknown")));
    }

    #[test]
    fn raid_types() {
        assert_eq!(pool_raid_type(&[]), "—");
        assert_eq!(
            pool_raid_type(&[json!({"type": "mirror"}), json!({"type": "mirror"})]),
            "Mirror"
        );
        assert_eq!(
            pool_raid_type(&[json!({"type": "raidz1"}), json!({"type": "spare"})]),
            "RAIDZ1+SPARE"
        );
        assert_eq!(raid_color("RAIDZ-2"), "var(--accent)");
        assert_eq!(raid_color("—"), "var(--text-muted)");
    }

    #[test]
    fn disk_labels() {
        let (c, l) = disk_row_state(&json!({"path": "/dev/sda", "state": "ONLINE"}));
        assert_eq!((c, l.as_str()), ("var(--success)", "online"));
        let (c, l) = disk_row_state(
            &json!({"state": "REMOVED", "replacing_with": "/dev/sdh", "via_spare": true}),
        );
        assert_eq!((c, l.as_str()), ("var(--danger)", "removed → spare: sdh"));
        let (_, l) = disk_row_state(
            &json!({"state": "DEGRADED", "replacing_with": "sdh", "via_spare": true, "being_replaced_by": "/dev/sda"}),
        );
        assert_eq!(l, "degraded → spare: sdh → sda");
        let (c, l) = disk_row_state(&json!({"state": "ONLINE", "replacing_with": "/dev/sdc"}));
        assert_eq!((c, l.as_str()), ("var(--info)", "replacing → sdc"));

        let vdevs = vec![
            json!({"type": "mirror", "disks": [{"path": "/dev/sda", "state": "FAULTED", "replacing_with": "/dev/sdh"}]}),
            json!({"type": "spare", "disks": [{"path": "/dev/sdh", "state": "INUSE"}]}),
        ];
        let (l, c) = spare_state(&json!({"path": "/dev/sdh", "state": "INUSE"}), &vdevs);
        assert_eq!((l.as_str(), c), ("replacing sda", "var(--warning)"));
        let (l, _) = spare_state(&json!({"path": "/dev/sdi", "state": "AVAIL"}), &vdevs);
        assert_eq!(l, "available");
        assert_eq!(data_disks(&vdevs).len(), 1);
        assert_eq!(disks_of_type(&vdevs, "spare").len(), 1);

        let (l, c) = aux_state(&json!({"state": "ONLINE"}), "l2arc", "var(--info)");
        assert_eq!((l.as_str(), c), ("l2arc", "var(--info)"));
        let (l, c) = aux_state(
            &json!({"state": "ONLINE", "replacing_with": "sdz"}),
            "slog",
            "var(--accent)",
        );
        assert_eq!((l.as_str(), c), ("online → sdz", "var(--warning)"));
    }

    #[test]
    fn status_colors() {
        assert_eq!(
            status_line_color("  tank  ONLINE  0 0 0"),
            Some("var(--success)")
        );
        assert_eq!(status_line_color("state: DEGRADED"), Some("#f59e0b"));
        assert_eq!(status_line_color(" sdb FAULTED"), Some("var(--danger)"));
        assert_eq!(status_line_color("ONLINEX"), None);
        assert_eq!(status_line_color("errors: none"), None);
    }

    #[test]
    fn expand_preview() {
        assert_eq!(
            expand_cmd_preview("tank", "cache", "l2arc", "attach", "", ""),
            "zpool add tank cache <disk>"
        );
        assert_eq!(
            expand_cmd_preview("tank", "cache", "slog", "new", "", "/dev/sdx"),
            "zpool add tank log /dev/sdx"
        );
        assert_eq!(
            expand_cmd_preview("tank", "spare", "l2arc", "new", "", "/dev/sdx"),
            "zpool add tank spare /dev/sdx"
        );
        assert_eq!(
            expand_cmd_preview("tank", "extend", "l2arc", "attach", "", ""),
            "zpool attach -f tank <target_vdev> <disk>"
        );
        assert_eq!(
            expand_cmd_preview("tank", "extend", "l2arc", "new", "raidz1-0", "/dev/sdx"),
            "zpool add -f tank /dev/sdx"
        );
    }

    #[test]
    fn import_payload_omits_undefined() {
        let p = import_config_payload(
            "tank",
            false,
            "/k",
            true,
            true,
            &[
                BindMount {
                    source: "a".into(),
                    target: " ".into(),
                },
                BindMount {
                    source: "/x".into(),
                    target: "/y".into(),
                },
            ],
            &[],
            Some("  "),
        );
        assert!(p.get("key_file").is_none());
        assert!(p.get("mountpoint_override").is_none());
        assert_eq!(p["bind_mounts"], json!([{"source": "/x", "target": "/y"}]));
        let p = import_config_payload("tank", true, " /k ", true, false, &[], &[], Some("/mnt/t"));
        assert_eq!(p["key_file"], "/k");
        assert_eq!(p["mountpoint_override"], "/mnt/t");
    }

    #[test]
    fn script_preview() {
        let s = automount_script("tank", false, "", &[], &[]);
        assert_eq!(
            s,
            "#!/bin/bash\n# zpool import if not already imported\nif ! zpool list \"tank\" >/dev/null 2>&1; then\n  zpool import \"tank\"\nfi\n\n# Mount all datasets\nzfs mount -a\n"
        );
        let s = automount_script(
            "tank",
            true,
            "/k",
            &[DatasetKey {
                dataset: "tank/a".into(),
                key_file: "/a".into(),
            }],
            &[BindMount {
                source: "/s".into(),
                target: "/t".into(),
            }],
        );
        assert!(s.contains("fi\n\n# Load pool encryption key\nzfs load-key -L file:///k \"tank\"\nzfs load-key -L file:///a \"tank/a\"\n\n# Mount all"));
        assert!(s.ends_with(
            "zfs mount -a\n\n# Bind mount\nmkdir -p \"/t\"\nmount --rbind \"/s\" \"/t\""
        ));
    }

    #[test]
    fn features() {
        let fs = vec![
            FeatureEntry {
                name: "zstd_compress".into(),
                value: "enabled".into(),
                ..Default::default()
            },
            FeatureEntry {
                name: "async_destroy".into(),
                value: "active".into(),
                ..Default::default()
            },
            FeatureEntry {
                name: "bookmarks".into(),
                value: "enabled".into(),
                ..Default::default()
            },
            FeatureEntry {
                name: "bookmark_v2".into(),
                value: "enabled".into(),
                ..Default::default()
            },
            FeatureEntry {
                name: "draid".into(),
                value: "disabled".into(),
                ..Default::default()
            },
        ];
        let (a, e, d) = group_features(&fs, "");
        assert_eq!(a.len(), 1);
        assert_eq!(
            e.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            vec!["bookmark_v2", "bookmarks", "zstd_compress"]
        );
        assert_eq!(d.len(), 1);
        let (_, e, _) = group_features(&fs, " BOOK ");
        assert_eq!(e.len(), 2);

        assert_eq!(toggle_staged(&fs[1], None), Err(()));
        assert_eq!(toggle_staged(&fs[0], None), Ok(Some(false)));
        assert_eq!(toggle_staged(&fs[0], Some(false)), Ok(None));
        assert_eq!(toggle_staged(&fs[4], None), Ok(Some(true)));
        assert!(feature_description("raidz_expansion").is_some());
        assert!(feature_description("nope").is_none());
    }

    #[test]
    fn settings_helpers() {
        assert_eq!(prop_groups("pool"), vec!["Maintenance", "Behavior"]);
        assert_eq!(
            prop_groups("dataset"),
            vec!["Compression & I/O", "Access", "Quotas", "Visibility"]
        );
        let m = settings_map(&json!({
            "pool_props": [{"name": "autotrim", "value": "off"}],
            "dataset_props": [{"name": "compression", "value": "lz4"}]
        }));
        assert_eq!(map_get(&m, "compression"), Some("lz4"));
        let mut e = m.clone();
        map_set(&mut e, "autotrim", "on".into());
        map_set(&mut e, SCRUB_SCHEDULE_KEY, "off".into());
        let changed = changed_settings(&e, &m);
        assert_eq!(changed.len(), 2);
        assert_eq!(prop_def("sync").unwrap().scope, "dataset");
    }

    #[test]
    fn scrub_schedule() {
        assert_eq!(parse_scrub_schedule("off")["enabled"], false);
        assert_eq!(parse_scrub_schedule("-")["enabled"], true);
        assert_eq!(parse_scrub_schedule("0 0 * * *")["type"], "custom");
        let p = parse_scrub_schedule(r#"{"enabled":true,"type":"daily","cron":"x","extra":1}"#);
        assert_eq!(p["extra"], 1);
        let s = merge_scrub_schedule(
            &p,
            &[
                ("type", json!("weekly")),
                ("cron", json!(cron_for_type("weekly", "x"))),
            ],
        );
        let back: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(back["cron"], "0 0 0 * * 1 *");
        assert_eq!(back["extra"], 1);
        assert_eq!(cron_for_type("custom", "1 2 3"), "1 2 3");
    }

    #[test]
    fn enriched_disk_parsing() {
        let d = EnrichedDisk::list(&json!({"disks": [
            {"name": "sda", "size_human": "1 TB", "in_use": true, "pool": "tank", "model": "WD", "serial": null, "is_system": false}
        ]}));
        assert_eq!(d[0].pool_name(), Some("tank"));
        assert_eq!(d[0].identity(), "WD");
        assert_eq!(strip_dev("/dev/sda"), "sda");
        assert_eq!(strip_dev("sda"), "sda");
    }
}
