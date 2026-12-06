//! Per-pool HDD spindown (idle standby timer) via `hdparm -S`.
//!
//! The configured value lives in the ZFS user property `zfsmanager:spindown`
//! on the pool root dataset ("off" or the number of minutes). It is applied to
//! every rotational disk of the pool (data, cache, log and spare vdevs).
//!
//! Notes:
//! - `hdparm -C` only reads the power state and does NOT wake a sleeping disk.
//! - `hdparm -S` issues an ATA IDLE command, which DOES spin up a sleeping disk,
//!   so the background loop only applies it to disks that are not in standby.
//! - The drive forgets its timer when it is power-cycled. `APPLIED` is only an
//!   in-memory record of what this process sent, so after a drive power cycle
//!   (without a container restart) the timer is not re-applied until the
//!   configured value changes or the process restarts. This is accepted.

use axum::{extract::Path, routing::get, Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use tokio::process::Command;
use tracing::{info, warn};

use crate::{error::ApiError, executor};

pub const SPINDOWN_PROP: &str = "zfsmanager:spindown";
const ALLOWED_MINUTES: &[u32] = &[0, 5, 10, 15, 20, 30, 60, 90, 120, 180, 240, 300];
const HDPARM_TIMEOUT: Duration = Duration::from_secs(10);

/// stable disk identity (see `disk_key`) -> minutes last successfully applied by this process.
static APPLIED: LazyLock<Mutex<HashMap<String, u32>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
/// "device|error" strings already logged as warnings (avoid log spam).
static WARNED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// pool -> (time, GET response). Keeps the UI from hammering the disks with `hdparm -C`.
static STATUS_CACHE: LazyLock<Mutex<HashMap<String, (Instant, Value)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
const STATUS_CACHE_TTL: Duration = Duration::from_secs(30);

pub fn router() -> Router {
    Router::new().route(
        "/api/v1/pools/:name/spindown",
        get(get_spindown).put(set_spindown),
    )
}

#[derive(Deserialize)]
pub struct SetSpindownBody {
    pub minutes: u32,
}

#[derive(Serialize, Clone, Debug)]
pub struct DiskInfo {
    pub device: String,
    pub name: String,
    pub rotational: bool,
    pub supported: bool,
    pub power_state: String,
    pub applied_minutes: Option<u32>,
    /// True when the configured minutes differ from what was applied to this disk
    /// (e.g. the disk is asleep and the background loop will apply it later).
    pub pending: bool,
    pub error: Option<String>,
}

/// A physical (whole) disk belonging to a pool.
#[derive(Clone, Debug)]
struct DiskRef {
    device: String,
    name: String,
    rotational: bool,
    /// `hdparm -S/-C` are ATA commands; SAS drives are not supported.
    sas: bool,
    /// Stable identity key for the APPLIED map.
    key: String,
}

impl DiskRef {
    fn supported(&self) -> bool {
        self.rotational && !self.sas
    }
}

// ── Pure helpers ──────────────────────────────────────────────────────────────

fn validate_minutes(m: u32) -> Result<(), ApiError> {
    if ALLOWED_MINUTES.contains(&m) {
        Ok(())
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid spindown minutes: {m} (allowed: {ALLOWED_MINUTES:?})"
        )))
    }
}

/// Converts minutes to the `hdparm -S` value.
/// 0 = disabled; 1..=240 = multiples of 5 s; 241..=251 = (n-240)*30 min.
fn minutes_to_hdparm(m: u32) -> Option<u8> {
    match m {
        0 => Some(0),
        1..=20 => Some((m * 12) as u8),
        30..=330 if m.is_multiple_of(30) => Some((240 + m / 30) as u8),
        _ => None,
    }
}

fn prop_to_minutes(value: &str) -> u32 {
    let v = value.trim();
    match v.parse::<u32>() {
        Ok(m) if ALLOWED_MINUTES.contains(&m) => m,
        _ => 0, // "off", "-", empty, garbage
    }
}

fn valid_device_path(dev: &str) -> bool {
    dev.len() > 5
        && dev.starts_with("/dev/")
        && !dev.contains("..")
        && dev[5..]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-'))
}

/// Parses `hdparm -C` output into a power state string.
fn parse_power_state(out: &str) -> String {
    for line in out.lines() {
        if let Some(rest) = line.split("drive state is:").nth(1) {
            let s = rest.trim().to_lowercase();
            return match s.as_str() {
                "active/idle" | "active" | "idle" => "active/idle".into(),
                "standby" => "standby".into(),
                "sleeping" => "sleeping".into(),
                _ => "unknown".into(),
            };
        }
    }
    "unknown".into()
}

fn is_asleep(state: &str) -> bool {
    state == "standby" || state == "sleeping"
}

/// Extracts device paths from `zpool status -P -L` output.
fn parse_status_devices(status: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in status.lines() {
        if let Some(tok) = line.split_whitespace().next() {
            if tok.starts_with("/dev/") && valid_device_path(tok) && !out.iter().any(|d| d == tok) {
                out.push(tok.to_string());
            }
        }
    }
    out
}

// ── Command helpers ───────────────────────────────────────────────────────────

async fn run_hdparm(args: &[&str]) -> Result<(bool, String, String), String> {
    let fut = Command::new("hdparm").args(args).output();
    match tokio::time::timeout(HDPARM_TIMEOUT, fut).await {
        Ok(Ok(o)) => Ok((
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).to_string(),
            String::from_utf8_lossy(&o.stderr).to_string(),
        )),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            Err("hdparm is not installed".into())
        }
        Ok(Err(e)) => Err(format!("hdparm failed to run: {e}")),
        Err(_) => Err("hdparm timed out".into()),
    }
}

async fn hdparm_available() -> bool {
    run_hdparm(&["-V"]).await.is_ok()
}

async fn power_state(dev: &str) -> String {
    if !valid_device_path(dev) {
        return "unknown".into();
    }
    match run_hdparm(&["-C", dev]).await {
        Ok((_, out, _)) => parse_power_state(&out),
        Err(_) => "unknown".into(),
    }
}

async fn apply_hdparm(dev: &str, minutes: u32) -> Result<(), String> {
    if !valid_device_path(dev) {
        return Err("invalid device path".into());
    }
    let val = minutes_to_hdparm(minutes).ok_or_else(|| "unsupported minutes value".to_string())?;
    let val_s = val.to_string();
    let (ok, out, err) = run_hdparm(&["-S", &val_s, dev]).await?;
    if ok {
        Ok(())
    } else {
        let msg = if err.trim().is_empty() { out } else { err };
        let msg = msg.trim();
        Err(if msg.is_empty() {
            "hdparm -S failed".into()
        } else {
            msg.lines().last().unwrap_or(msg).to_string()
        })
    }
}

fn record_applied(key: &str, minutes: u32) {
    if let Ok(mut m) = APPLIED.lock() {
        m.insert(key.to_string(), minutes);
    }
}

fn applied_for(key: &str) -> Option<u32> {
    APPLIED.lock().ok().and_then(|m| m.get(key).copied())
}

fn is_pending(applied: Option<u32>, configured: u32) -> bool {
    match applied {
        Some(a) => a != configured,
        None => configured != 0,
    }
}

fn read_sys(path: &str) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Stable identity of a whole disk: name plus WWID / serial / model, so a
/// replaced disk that reuses the same /dev name does not inherit "applied".
fn disk_key(name: &str) -> String {
    let id = read_sys(&format!("/sys/block/{name}/device/wwid"))
        .or_else(|| read_sys(&format!("/sys/block/{name}/device/serial")))
        .or_else(|| read_sys(&format!("/sys/block/{name}/device/model")))
        .unwrap_or_default();
    format!("{name}|{id}")
}

/// Resolves a block device name (partition, dm/LUKS, md, multipath, ...) to the
/// underlying whole physical disk name(s) by walking sysfs only. Never touches
/// the device itself (no blkid probing), so it cannot wake a sleeping disk.
fn whole_disks_of(name: &str, depth: u8, out: &mut Vec<String>) {
    if depth > 8 {
        return;
    }
    let base = format!("/sys/class/block/{name}");
    if !std::path::Path::new(&base).exists() {
        return;
    }
    // Stacked device (dm-crypt, md, multipath): follow the slaves.
    if let Ok(rd) = std::fs::read_dir(format!("{base}/slaves")) {
        let slaves: Vec<String> = rd
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        if !slaves.is_empty() {
            for sl in slaves {
                whole_disks_of(&sl, depth + 1, out);
            }
            return;
        }
    }
    // Partition: its sysfs directory lives inside the parent disk's directory.
    if std::path::Path::new(&format!("{base}/partition")).exists() {
        if let Ok(real) = std::fs::canonicalize(&base) {
            if let Some(parent) = real
                .parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
            {
                whole_disks_of(&parent, depth + 1, out);
            }
        }
        return;
    }
    if !out.iter().any(|d| d == name) {
        out.push(name.to_string());
    }
}

fn is_rotational(name: &str) -> bool {
    read_sys(&format!("/sys/block/{name}/queue/rotational"))
        .map(|s| s == "1")
        .unwrap_or(false)
}

/// Transport via lsblk (sysfs/udev only, no device I/O). Empty string if unknown.
async fn transport(dev: &str) -> String {
    executor::command("lsblk", &["-dno", "TRAN", dev])
        .await
        .map(|o| o.trim().to_lowercase())
        .unwrap_or_default()
}

/// Unique physical disks of a pool (data, cache, log and spare devices).
async fn pool_disks(pool: &str) -> Result<Vec<DiskRef>, ApiError> {
    let status = executor::zpool(&["status", "-P", "-L", pool])
        .await
        .map_err(|e| match e {
            ApiError::CommandFailed { ref stderr, .. } if stderr.contains("no such pool") => {
                ApiError::NotFound(format!("Pool '{pool}' not found"))
            }
            other => other,
        })?;
    let mut names: Vec<String> = Vec::new();
    for path in parse_status_devices(&status) {
        let own = std::fs::canonicalize(&path)
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .unwrap_or_else(|| path.trim_start_matches("/dev/").to_string());
        let mut found = Vec::new();
        whole_disks_of(&own, 0, &mut found);
        if found.is_empty() {
            found.push(own);
        }
        for n in found {
            if !names.contains(&n) {
                names.push(n);
            }
        }
    }
    let mut disks = Vec::new();
    for name in names {
        let device = format!("/dev/{name}");
        if !valid_device_path(&device) {
            continue;
        }
        let rotational = is_rotational(&name);
        let sas = rotational && transport(&device).await == "sas";
        let key = disk_key(&name);
        disks.push(DiskRef {
            device,
            name,
            rotational,
            sas,
            key,
        });
    }
    Ok(disks)
}

async fn read_pool_minutes(pool: &str) -> u32 {
    match executor::zfs(&["get", "-H", "-o", "value", SPINDOWN_PROP, pool]).await {
        Ok(v) => prop_to_minutes(&v),
        Err(_) => 0,
    }
}

async fn collect_disk_info(
    disks: Vec<DiskRef>,
    configured: u32,
    hdparm_ok: bool,
    errors: &HashMap<String, String>,
) -> Vec<DiskInfo> {
    let mut out = Vec::with_capacity(disks.len());
    for d in disks {
        let supported = d.supported();
        let power_state = if supported && hdparm_ok {
            power_state(&d.device).await
        } else {
            "unknown".into()
        };
        let applied = applied_for(&d.key);
        let error = if d.sas {
            Some("SAS drives not supported (hdparm is ATA-only)".to_string())
        } else {
            errors.get(&d.device).cloned()
        };
        out.push(DiskInfo {
            pending: supported && is_pending(applied, configured),
            applied_minutes: applied,
            error,
            device: d.device,
            name: d.name,
            rotational: d.rotational,
            supported,
            power_state,
        });
    }
    out
}

/// Pool-level hints that explain why disks may never spin down.
async fn pool_warnings(pool: &str) -> Vec<String> {
    let mut w = Vec::new();
    if let Ok(v) = executor::zpool(&["get", "-H", "-o", "value", "multihost", pool]).await {
        if v.trim() == "on" {
            w.push("multihost=on: ZFS writes MMP heartbeats to the disks, so they will never spin down".to_string());
        }
    }
    if let Ok(v) = executor::zfs(&["get", "-H", "-o", "value", "atime,relatime", pool]).await {
        let vals: Vec<&str> = v.lines().map(|l| l.trim()).collect();
        if vals.len() == 2 && vals[0] == "on" && vals[1] == "off" {
            w.push(
                "atime=on causes writes on every read; set relatime=on or atime=off".to_string(),
            );
        }
    }
    if data_dir_on_pool(pool) {
        w.push(
            "Dashboard data (Postgres/Redis) is stored on this pool and will keep disks awake"
                .to_string(),
        );
    }
    w
}

/// True if the dashboard data dir lives on a ZFS mount belonging to `pool`.
fn data_dir_on_pool(pool: &str) -> bool {
    let data = crate::startup::data_dir();
    let Ok(mi) = std::fs::read_to_string("/proc/self/mountinfo") else {
        return false;
    };
    let mut best: Option<(usize, bool)> = None;
    for line in mi.lines() {
        let Some((left, right)) = line.split_once(" - ") else {
            continue;
        };
        let mp = left.split_whitespace().nth(4).unwrap_or("");
        let mut r = right.split_whitespace();
        let fstype = r.next().unwrap_or("");
        let source = r.next().unwrap_or("");
        let under =
            data == mp || mp == "/" || data.starts_with(&format!("{}/", mp.trim_end_matches('/')));
        if !under {
            continue;
        }
        let on_pool =
            fstype == "zfs" && (source == pool || source.starts_with(&format!("{pool}/")));
        if best.is_none_or(|(len, _)| mp.len() >= len) {
            best = Some((mp.len(), on_pool));
        }
    }
    best.map(|(_, on)| on).unwrap_or(false)
}

// ── Handlers ──────────────────────────────────────────────────────────────────

fn invalidate_cache(pool: &str) {
    if let Ok(mut c) = STATUS_CACHE.lock() {
        c.remove(pool);
    }
}

async fn build_response(pool: &str, errors: &HashMap<String, String>) -> Result<Value, ApiError> {
    let disks = pool_disks(pool).await?;
    let minutes = read_pool_minutes(pool).await;
    let hdparm_ok = hdparm_available().await;
    let infos = collect_disk_info(disks, minutes, hdparm_ok, errors).await;
    let warnings = pool_warnings(pool).await;
    Ok(json!({
        "pool": pool,
        "minutes": minutes,
        "hdparm_available": hdparm_ok,
        "disks": infos,
        "warnings": warnings,
    }))
}

async fn get_spindown(Path(name): Path<String>) -> Result<Json<Value>, ApiError> {
    executor::validate_zfs_name(&name, "pool")?;
    if let Ok(c) = STATUS_CACHE.lock() {
        if let Some((t, v)) = c.get(&name) {
            if t.elapsed() < STATUS_CACHE_TTL {
                return Ok(Json(v.clone()));
            }
        }
    }
    let resp = build_response(&name, &HashMap::new()).await?;
    if let Ok(mut c) = STATUS_CACHE.lock() {
        c.insert(name, (Instant::now(), resp.clone()));
    }
    Ok(Json(resp))
}

async fn set_spindown(
    Path(name): Path<String>,
    Json(body): Json<SetSpindownBody>,
) -> Result<Json<Value>, ApiError> {
    executor::validate_zfs_name(&name, "pool")?;
    validate_minutes(body.minutes)?;
    invalidate_cache(&name);

    let disks = pool_disks(&name).await?;
    let value = if body.minutes == 0 {
        "off".to_string()
    } else {
        body.minutes.to_string()
    };
    executor::zfs(&["set", &format!("{SPINDOWN_PROP}={value}"), &name]).await?;

    let hdparm_ok = hdparm_available().await;
    let mut errors: HashMap<String, String> = HashMap::new();
    let mut deferred = 0usize;
    if hdparm_ok {
        for d in disks.iter().filter(|d| d.supported()) {
            // `hdparm -S` would spin up a sleeping disk: leave those to the
            // background loop (they show up as `pending`). "unknown" (e.g. USB
            // bridges that cannot report the state) is still attempted.
            if is_asleep(&power_state(&d.device).await) {
                deferred += 1;
                continue;
            }
            match apply_hdparm(&d.device, body.minutes).await {
                Ok(()) => {
                    record_applied(&d.key, body.minutes);
                    info!(
                        "spindown: applied {} min to {} (pool {})",
                        body.minutes, d.device, name
                    );
                }
                Err(e) => {
                    warn!(
                        "spindown: failed to apply {} min to {} (pool {}): {}",
                        body.minutes, d.device, name, e
                    );
                    errors.insert(d.device.clone(), e);
                }
            }
        }
    }

    let infos = collect_disk_info(disks, body.minutes, hdparm_ok, &errors).await;
    let warnings = pool_warnings(&name).await;
    let message = if !hdparm_ok {
        "Setting saved, but hdparm is not available \u{2014} it could not be applied to the disks"
            .to_string()
    } else if deferred > 0 {
        format!("Spindown saved; {deferred} sleeping disk(s) will be configured when they wake up")
    } else if body.minutes == 0 {
        "Spindown disabled".to_string()
    } else {
        format!("Spindown set to {} minutes", body.minutes)
    };
    Ok(Json(json!({
        "pool": name,
        "minutes": body.minutes,
        "hdparm_available": hdparm_ok,
        "disks": infos,
        "warnings": warnings,
        "message": message,
    })))
}

// ── Background re-apply loop ──────────────────────────────────────────────────

fn warn_once(dev: &str, err: &str) {
    let key = format!("{dev}|{err}");
    let first = WARNED.lock().map(|mut s| s.insert(key)).unwrap_or(false);
    if first {
        warn!("spindown: cannot apply to {}: {}", dev, err);
    }
}

/// Combines the configured minutes of all pools a physical disk belongs to:
/// the smallest non-zero value wins (0 only if all are 0), avoiding flip-flops.
fn combine_minutes(current: Option<u32>, new: u32) -> u32 {
    match (current, new) {
        (None, n) => n,
        (Some(0), n) => n,
        (Some(c), 0) => c,
        (Some(c), n) => c.min(n),
    }
}

async fn reapply_all() {
    if !hdparm_available().await {
        return;
    }
    // One entry per physical disk across all pools.
    let mut wanted: Vec<(DiskRef, u32)> = Vec::new();
    for pool in crate::worker::get_pool_names().await {
        let minutes = read_pool_minutes(&pool).await;
        let Ok(disks) = pool_disks(&pool).await else {
            continue;
        };
        for d in disks.into_iter().filter(|d| d.supported()) {
            match wanted.iter_mut().find(|(w, _)| w.key == d.key) {
                Some((_, m)) => *m = combine_minutes(Some(*m), minutes),
                None => wanted.push((d, minutes)),
            }
        }
    }
    for (d, minutes) in wanted {
        // Nothing was ever sent for this disk and the feature is off: leave the
        // drive's own firmware timer alone.
        if !is_pending(applied_for(&d.key), minutes) {
            continue;
        }
        // `hdparm -S` would spin up a sleeping disk; skip until it is awake.
        if is_asleep(&power_state(&d.device).await) {
            continue;
        }
        match apply_hdparm(&d.device, minutes).await {
            Ok(()) => {
                record_applied(&d.key, minutes);
                if let Ok(mut w) = WARNED.lock() {
                    w.retain(|k| !k.starts_with(&format!("{}|", d.device)));
                }
                invalidate_all_cache();
                info!("spindown: applied {} min to {}", minutes, d.device);
            }
            Err(e) => warn_once(&d.device, &e),
        }
    }
}

fn invalidate_all_cache() {
    if let Ok(mut c) = STATUS_CACHE.lock() {
        c.clear();
    }
}

/// Re-applies configured spindown timers on startup (after a short delay) and
/// every 10 minutes, without waking sleeping disks.
pub async fn run_spindown_loop() {
    tokio::time::sleep(Duration::from_secs(20)).await;
    let mut ticker = tokio::time::interval(Duration::from_secs(600));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticker.tick().await;
        reapply_all().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdparm_values() {
        assert_eq!(minutes_to_hdparm(0), Some(0));
        assert_eq!(minutes_to_hdparm(5), Some(60));
        assert_eq!(minutes_to_hdparm(10), Some(120));
        assert_eq!(minutes_to_hdparm(15), Some(180));
        assert_eq!(minutes_to_hdparm(20), Some(240));
        assert_eq!(minutes_to_hdparm(30), Some(241));
        assert_eq!(minutes_to_hdparm(60), Some(242));
        assert_eq!(minutes_to_hdparm(90), Some(243));
        assert_eq!(minutes_to_hdparm(120), Some(244));
        assert_eq!(minutes_to_hdparm(180), Some(246));
        assert_eq!(minutes_to_hdparm(240), Some(248));
        assert_eq!(minutes_to_hdparm(300), Some(250));
        assert_eq!(minutes_to_hdparm(25), None);
        assert_eq!(minutes_to_hdparm(360), None);
        for m in ALLOWED_MINUTES {
            assert!(minutes_to_hdparm(*m).is_some());
        }
    }

    #[test]
    fn minutes_validation() {
        assert!(validate_minutes(0).is_ok());
        assert!(validate_minutes(300).is_ok());
        assert!(validate_minutes(7).is_err());
        assert!(validate_minutes(301).is_err());
    }

    #[test]
    fn prop_parsing() {
        assert_eq!(prop_to_minutes("off"), 0);
        assert_eq!(prop_to_minutes("-"), 0);
        assert_eq!(prop_to_minutes("30\n"), 30);
        assert_eq!(prop_to_minutes("7"), 0);
    }

    #[test]
    fn power_state_parsing() {
        assert_eq!(
            parse_power_state("\n/dev/sda:\n drive state is:  standby\n"),
            "standby"
        );
        assert_eq!(
            parse_power_state(" drive state is:  active/idle\n"),
            "active/idle"
        );
        assert_eq!(
            parse_power_state(" drive state is:  sleeping\n"),
            "sleeping"
        );
        assert_eq!(parse_power_state(" drive state is:  unknown\n"), "unknown");
        assert_eq!(parse_power_state("garbage"), "unknown");
    }

    #[test]
    fn pending_and_combine() {
        assert!(!is_pending(None, 0));
        assert!(is_pending(None, 30));
        assert!(is_pending(Some(30), 0));
        assert!(!is_pending(Some(30), 30));
        assert_eq!(combine_minutes(None, 0), 0);
        assert_eq!(combine_minutes(Some(0), 30), 30);
        assert_eq!(combine_minutes(Some(60), 0), 60);
        assert_eq!(combine_minutes(Some(60), 30), 30);
    }

    #[test]
    fn device_paths() {
        assert!(valid_device_path("/dev/sda"));
        assert!(valid_device_path("/dev/disk/by-id/ata-X_1"));
        assert!(!valid_device_path("/dev/sda; rm"));
        assert!(!valid_device_path("/dev/../etc"));
        assert!(!valid_device_path("sda"));
    }

    #[test]
    fn status_device_parsing() {
        let s = "  pool: tank\n config:\n\n\tNAME          STATE\n\ttank          ONLINE\n\t  raidz1-0    ONLINE\n\t    /dev/sda1  ONLINE       0     0     0\n\t    /dev/sdb1  ONLINE       0     0     0\n\tlogs\n\t  /dev/nvme0n1p1  ONLINE\n\tspares\n\t  /dev/sdc1   AVAIL\n\t    /dev/sda1  ONLINE\n";
        assert_eq!(
            parse_status_devices(s),
            vec!["/dev/sda1", "/dev/sdb1", "/dev/nvme0n1p1", "/dev/sdc1"]
        );
    }
}
