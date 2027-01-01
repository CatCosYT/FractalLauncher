use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use chrono::Utc;
use regex::Regex;
use reqwest::{Client, Method};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use zip::ZipArchive;
use crate::game_activity::{GameActivity, GameActivityTracker};
use crate::l10n;
use crate::utils::{
    AppError, download_file, file_matches_sha1, normalize_archive_path, request_json,
    request_text, resolve_safe_sub_path, run_pool,
};

const MOJANG_VERSION_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const MOJANG_JAVA_MANIFEST: &str = "https://piston-meta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";
const MOJANG_RESOURCES: &str = "https://resources.download.minecraft.net";
const FABRIC_META: &str = "https://meta.fabricmc.net/v2";
const FORGE_PROMOTIONS: &str = "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json";
const FORGE_MAVEN: &str = "https://maven.minecraftforge.net";
const NEOFORGE_MAVEN: &str = "https://maven.neoforged.net/releases";
const LOG_FLUSH_INTERVAL: Duration = Duration::from_millis(50);
const MAX_PENDING_LOG_LINES: usize = 2000;
static MAVEN_VERSION_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<version>([^<]+)</version>").unwrap());

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoaderType { Vanilla, Fabric, Forge, Neoforge }
impl LoaderType {
    pub fn as_str(&self) -> &'static str {
        match self { LoaderType::Vanilla => "vanilla", LoaderType::Fabric => "fabric", LoaderType::Forge => "forge", LoaderType::Neoforge => "neoforge" }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeProgress {
    pub target: String,
    pub key: String,
    pub stage: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaRuntimeInfo {
    pub major_version: u32,
    pub component: String,
    pub label: String,
    pub installed: bool,
    pub version_name: String,
    pub java_path: String,
    pub runtime_dir: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledLoaderInfo {
    pub id: String,
    #[serde(rename = "type")]
    pub loader_type: LoaderType,
    pub minecraft_version: String,
    pub loader_version: String,
    pub java_major_version: u32,
    pub path: String,
    pub complete: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderVersionOption {
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommended: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stable: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatestMcVersions { pub release: String, pub snapshot: String }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftVersionItem {
    pub id: String,
    #[serde(rename = "type")]
    pub version_type: String,
    pub release_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftVersionsResponse { pub latest: LatestMcVersions, pub versions: Vec<MinecraftVersionItem> }

pub type ProgressEmit = Arc<dyn Fn(RuntimeProgress) + Send + Sync>;

pub fn make_runtime_emitter(app: AppHandle) -> ProgressEmit {
    let last_emit = Arc::new(Mutex::new(HashMap::<String, Instant>::new()));
    Arc::new(move |progress: RuntimeProgress| {
        let is_terminal = progress.stage == "done" || progress.stage == "error" || matches!((progress.completed, progress.total), (Some(c), Some(t)) if t > 0 && c >= t);
        let key = format!("{}:{}", progress.target, progress.key);
        if !is_terminal {
            if let Ok(mut map) = last_emit.lock() {
                if let Some(prev) = map.get(&key) && prev.elapsed() < Duration::from_millis(100) { return; }
                map.insert(key, Instant::now());
            }
        } else if let Ok(mut map) = last_emit.lock() { map.remove(&key); }
        let _ = app.emit("runtime:progress", &progress);
    })
}

#[derive(Clone, Copy)]
struct JavaSlot { major_version: u32, component: &'static str, label_key: &'static str }
const JAVA_SLOTS: &[JavaSlot] = &[
    JavaSlot { major_version: 8, component: "jre-legacy", label_key: "rt.java.slot8" },
    JavaSlot { major_version: 17, component: "java-runtime-gamma", label_key: "rt.java.slot17" },
    JavaSlot { major_version: 21, component: "java-runtime-delta", label_key: "rt.java.slot21" },
    JavaSlot { major_version: 25, component: "java-runtime-epsilon", label_key: "rt.java.slot25" },
];

fn component_to_major(component: &str) -> u32 {
    match component { "jre-legacy" => 8, "java-runtime-alpha" => 16, "java-runtime-beta" | "java-runtime-gamma" | "java-runtime-gamma-snapshot" => 17, "java-runtime-delta" => 21, "java-runtime-epsilon" => 25, _ => 17 }
}

pub fn get_minecraft_dir(data_dir: &Path) -> PathBuf { data_dir.join("minecraft") }
pub fn get_runtime_root_dir(data_dir: &Path) -> PathBuf { data_dir.join("runtime") }
fn java_exe_name() -> &'static str { if cfg!(windows) { "java.exe" } else { "java" } }

fn mojang_os_key() -> &'static str {
    if cfg!(windows) { if cfg!(target_arch = "aarch64") { "windows-arm64" } else if cfg!(target_arch = "x86") { "windows-x86" } else { "windows-x64" } }
    else if cfg!(target_os = "macos") { if cfg!(target_arch = "aarch64") { "mac-os-arm64" } else { "mac-os" } }
    else if cfg!(target_arch = "x86") { "linux-i386" } else { "linux" }
}

fn adoptium_os_arch() -> (&'static str, &'static str) {
    let os = if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "mac" } else { "linux" };
    let arch = if cfg!(target_arch = "aarch64") { "aarch64" } else if cfg!(target_arch = "x86") { "x86" } else { "x64" };
    (os, arch)
}

fn find_java_binary(dir: &Path) -> String {
    let exe = java_exe_name();
    let direct = dir.join("bin").join(exe);
    if direct.exists() { return direct.to_string_lossy().into_owned(); }
    let mac = dir.join("Contents").join("Home").join("bin").join(exe);
    if mac.exists() { return mac.to_string_lossy().into_owned(); }
    String::new()
}

pub fn list_java_runtimes(data_dir: &Path) -> Vec<JavaRuntimeInfo> {
    let root = get_runtime_root_dir(data_dir);
    JAVA_SLOTS.iter().map(|slot| {
        let runtime_dir = root.join(slot.component);
        let meta: Option<Value> = fs::read_to_string(runtime_dir.join("runtime-meta.json")).ok().and_then(|s| serde_json::from_str(&s).ok());
        let java_path = find_java_binary(&runtime_dir);
        JavaRuntimeInfo {
            major_version: slot.major_version, component: slot.component.to_string(), label: l10n::t(slot.label_key),
            installed: !java_path.is_empty(),
            version_name: meta.as_ref().and_then(|m| m.get("versionName")).and_then(|v| v.as_str()).unwrap_or("").to_string(),
            java_path, runtime_dir: runtime_dir.to_string_lossy().into_owned(),
            source: meta.as_ref().and_then(|m| m.get("source")).and_then(|v| v.as_str()).map(String::from),
            installed_at: meta.as_ref().and_then(|m| m.get("installedAt")).and_then(|v| v.as_str()).map(String::from),
        }
    }).collect()
}

pub fn is_zip_symlink<R: io::Read>(entry: &zip::read::ZipFile<'_, R>) -> bool {
    entry.unix_mode().map(|m| (m & 0o170000) == 0o120000).unwrap_or(false)
}

fn extract_zip_stripping_root_sync(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let file = File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| l10n::f("rt.zip.java", &[("e", e.to_string())]))?;
    let mut common_prefix: Option<String> = None;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if is_zip_symlink(&entry) { continue; }
        let raw_name = normalize_archive_path(entry.name());
        if common_prefix.is_none() && let Some(slash) = raw_name.find('/') && slash > 0 { common_prefix = Some(raw_name[..=slash].to_string()); }
        let rel = match common_prefix.as_deref() { Some(prefix) => raw_name.strip_prefix(prefix).unwrap_or(&raw_name), None => &raw_name };
        if rel.is_empty() { continue; }
        if rel.ends_with('/') {
            let trimmed = rel.trim_end_matches('/');
            if !trimmed.is_empty() { fs::create_dir_all(resolve_safe_sub_path(dest_dir, trimmed)?).map_err(|e| e.to_string())?; }
            continue;
        }
        let target = resolve_safe_sub_path(dest_dir, rel)?;
        if let Some(parent) = target.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
        let mut out = File::create(&target).map_err(|e| e.to_string())?;
        io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if rel.starts_with("bin/") {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&target, fs::Permissions::from_mode(0o755));
        }
    }
    Ok(())
}

async fn install_java_from_adoptium(http: &Client, data_dir: &Path, slot: JavaSlot, cancel: &CancellationToken, emit: Option<&ProgressEmit>) -> Result<JavaRuntimeInfo, AppError> {
    if !cfg!(windows) { return Err(AppError::Other(l10n::t("rt.java.adoptiumWin"))); }
    let (os, arch) = adoptium_os_arch();
    let runtime_dir = get_runtime_root_dir(data_dir).join(slot.component);
    let key = slot.major_version.to_string();
    if let Some(cb) = emit { cb(RuntimeProgress { target: "java".into(), key: key.clone(), stage: "download".into(), message: l10n::f("rt.java.adoptium.download", &[("n", slot.major_version.to_string())]), completed: None, total: None }); }
    let zip_url = format!("https://api.adoptium.net/v3/binary/latest/{}/ga/{os}/{arch}/jre/hotspot/normal/eclipse", slot.major_version);
    let temp_zip = data_dir.join("downloads").join("java").join(format!("temurin-{}-{os}-{arch}.zip", slot.major_version));
    download_file(http, &zip_url, &temp_zip, "", cancel).await?;
    if let Some(cb) = emit { cb(RuntimeProgress { target: "java".into(), key: key.clone(), stage: "extract".into(), message: l10n::f("rt.java.extract", &[("n", slot.major_version.to_string())]), completed: None, total: None }); }
    let rt_clone = runtime_dir.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        if rt_clone.exists() { fs::remove_dir_all(&rt_clone).map_err(|e| e.to_string())?; }
        fs::create_dir_all(&rt_clone).map_err(|e| e.to_string())?;
        extract_zip_stripping_root_sync(&temp_zip, &rt_clone)
    }).await.map_err(|e| AppError::Other(e.to_string()))?.map_err(AppError::Other)?;
    let java_path = find_java_binary(&runtime_dir);
    if java_path.is_empty() { return Err(AppError::Other(l10n::f("rt.java.noBinary", &[("n", slot.major_version.to_string())]))); }
    let version_name = format!("Temurin {}", slot.major_version);
    let installed_at = Utc::now().to_rfc3339();
    fs::write(runtime_dir.join("runtime-meta.json"), serde_json::to_string_pretty(&json!({ "majorVersion": slot.major_version, "component": slot.component, "versionName": version_name, "source": "adoptium", "installedAt": installed_at })).unwrap_or_default())?;
    if let Some(cb) = emit { cb(RuntimeProgress { target: "java".into(), key, stage: "done".into(), message: l10n::f("rt.java.done", &[("n", slot.major_version.to_string())]), completed: None, total: None }); }
    Ok(JavaRuntimeInfo { major_version: slot.major_version, component: slot.component.to_string(), label: l10n::t(slot.label_key), installed: true, version_name, java_path, runtime_dir: runtime_dir.to_string_lossy().into_owned(), source: Some("adoptium".into()), installed_at: Some(installed_at) })
}

pub async fn install_java_runtime(http: &Client, data_dir: &Path, major_or_component: &Value, cancel: &CancellationToken, emit: Option<&ProgressEmit>) -> Result<JavaRuntimeInfo, AppError> {
    let major = if let Some(n) = major_or_component.as_u64() { n as u32 } else if let Some(s) = major_or_component.as_str() { component_to_major(s) } else { 17 };
    let slot = JAVA_SLOTS.iter().copied().find(|s| s.major_version == major).or_else(|| major_or_component.as_str().and_then(|comp| JAVA_SLOTS.iter().copied().find(|s| s.component == comp))).unwrap_or(JavaSlot {
        major_version: major, component: if major == 8 { "jre-legacy" } else if major == 21 { "java-runtime-delta" } else if major == 25 { "java-runtime-epsilon" } else { "java-runtime-gamma" }, label_key: "rt.java.runtimeLabel",
    });
    if slot.major_version == 8 && cfg!(windows) { return install_java_from_adoptium(http, data_dir, slot, cancel, emit).await; }
    let key = slot.major_version.to_string();
    if let Some(cb) = emit { cb(RuntimeProgress { target: "java".into(), key: key.clone(), stage: "manifest".into(), message: l10n::f("rt.java.manifest", &[("n", slot.major_version.to_string())]), completed: None, total: None }); }
    let all_runtimes = request_json(http, MOJANG_JAVA_MANIFEST, "", Method::GET, None, cancel).await?;
    let os_key = mojang_os_key();
    let mut os_entries = all_runtimes.get(os_key);
    if !os_entries.and_then(|o| o.get(slot.component)).and_then(|v| v.as_array()).map(|a| !a.is_empty()).unwrap_or(false) && os_key == "windows-arm64" { os_entries = all_runtimes.get("windows-x64"); }
    let mut candidates = vec![slot.component];
    if slot.major_version == 17 { candidates.push("java-runtime-beta"); }
    let selected = candidates.into_iter().find_map(|comp| { let first = os_entries?.get(comp)?.as_array()?.first()?; first.get("manifest")?.get("url")?.as_str()?; Some(first) });
    let Some(entry) = selected else {
        if cfg!(windows) { return install_java_from_adoptium(http, data_dir, slot, cancel, emit).await; }
        return Err(AppError::Other(l10n::f("rt.java.noBuild", &[("os", os_key.to_string()), ("n", slot.major_version.to_string())])));
    };
    let manifest_json = request_json(http, entry["manifest"]["url"].as_str().unwrap_or(""), "", Method::GET, None, cancel).await?;
    let Some(files_map) = manifest_json.get("files").and_then(|v| v.as_object()) else { return Err(AppError::Other(l10n::t("rt.java.badManifest"))) };
    let runtime_dir = get_runtime_root_dir(data_dir).join(slot.component);
    fs::create_dir_all(&runtime_dir)?;
    let mut downloads: Vec<(String, String, Option<String>, bool)> = Vec::new();
    for (rel_path, info) in files_map {
        match info.get("type").and_then(|v| v.as_str()) {
            Some("directory") => { fs::create_dir_all(resolve_safe_sub_path(&runtime_dir, rel_path).map_err(AppError::Other)?)?; }
            Some("file") => {
                if let Some(url) = info.get("downloads").and_then(|d| d.get("raw")).and_then(|r| r.get("url")).and_then(|u| u.as_str()) {
                    let sha1 = info.get("downloads").and_then(|d| d.get("raw")).and_then(|r| r.get("sha1")).and_then(|s| s.as_str()).map(String::from);
                    let executable = info.get("executable").and_then(|v| v.as_bool()).unwrap_or(false);
                    downloads.push((rel_path.to_string(), url.to_string(), sha1, executable));
                }
            }
            _ => {}
        }
    }
    let total = downloads.len() as u64;
    if let Some(cb) = emit { cb(RuntimeProgress { target: "java".into(), key: key.clone(), stage: "download".into(), message: l10n::f("rt.java.filesStart", &[("n", slot.major_version.to_string()), ("total", total.to_string())]), completed: Some(0), total: Some(total) }); }
    let completed = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let (http_c, rt_dir_c, emit_c, key_c, major_v, cancel_c) = (http.clone(), runtime_dir.clone(), emit.cloned(), key.clone(), slot.major_version, cancel.clone());
    run_pool(downloads, 8, cancel, move |(rel, url, sha1, executable), _| {
        let (http_c, rt_dir_c, emit_c, key_c, completed, cancel_c) = (http_c.clone(), rt_dir_c.clone(), emit_c.clone(), key_c.clone(), completed.clone(), cancel_c.clone());
        async move {
            let target = resolve_safe_sub_path(&rt_dir_c, &rel).map_err(AppError::Other)?;
            if !file_matches_sha1(&target, sha1.as_deref()) {
                download_file(&http_c, &url, &target, "", &cancel_c).await?;
                if sha1.is_some() && !file_matches_sha1(&target, sha1.as_deref()) { return Err(AppError::Other(l10n::f("rt.java.corrupt", &[("rel", rel.clone())]))); }
            }
            #[cfg(unix)]
            if executable { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&target, fs::Permissions::from_mode(0o755)); }
            let _ = executable;
            let done = completed.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if let Some(cb) = emit_c && (done % 10 == 0 || done == total) { cb(RuntimeProgress { target: "java".into(), key: key_c, stage: "download".into(), message: l10n::f("rt.java.filesProgress", &[("n", major_v.to_string()), ("done", done.to_string()), ("total", total.to_string())]), completed: Some(done), total: Some(total) }); }
            Ok(())
        }
    }).await?;
    let java_path = find_java_binary(&runtime_dir);
    if java_path.is_empty() { return Err(AppError::Other(l10n::f("rt.java.noBinaryDir", &[("dir", runtime_dir.display().to_string())]))); }
    let version_name = entry.get("version").and_then(|v| v.get("name")).and_then(|v| v.as_str()).map(String::from).unwrap_or_else(|| format!("Java {}", slot.major_version));
    let installed_at = Utc::now().to_rfc3339();
    fs::write(runtime_dir.join("runtime-meta.json"), serde_json::to_string_pretty(&json!({ "majorVersion": slot.major_version, "component": slot.component, "versionName": version_name, "source": "mojang", "installedAt": installed_at })).unwrap_or_default())?;
    if let Some(cb) = emit { cb(RuntimeProgress { target: "java".into(), key, stage: "done".into(), message: l10n::f("rt.java.installed", &[("n", slot.major_version.to_string()), ("version", version_name.clone())]), completed: Some(total), total: Some(total) }); }
    Ok(JavaRuntimeInfo { major_version: slot.major_version, component: slot.component.to_string(), label: l10n::t(slot.label_key), installed: true, version_name, java_path, runtime_dir: runtime_dir.to_string_lossy().into_owned(), source: Some("mojang".into()), installed_at: Some(installed_at) })
}

pub async fn ensure_java_for_major(
    http: &Client,
    data_dir: &Path,
    major_version: u32,
    custom_paths: Option<&HashMap<String, String>>,
    cancel: &CancellationToken,
    emit: Option<&ProgressEmit>,
) -> Result<JavaRuntimeInfo, AppError> {
    if let Some(existing) = resolve_java_for_major(data_dir, major_version, custom_paths) {
        return Ok(existing);
    }
    install_java_runtime(http, data_dir, &Value::from(major_version), cancel, emit).await
}

fn infer_java_major_from_mc_version(mc_version: &str) -> u32 {
    let parts: Vec<u32> = mc_version.split('.').filter_map(|p| p.parse::<u32>().ok()).collect();
    if let Some(&first) = parts.first() {
        if first == 1 {
            let minor = parts.get(1).copied().unwrap_or(0);
            let patch = parts.get(2).copied().unwrap_or(0);
            if minor <= 16 { return 8; }
            if minor <= 19 || (minor == 20 && patch <= 4) { return 17; }
            return 21;
        }
        if first >= 26 { return 25; }
    }
    21
}
pub fn get_required_java_for_mc(mc_version: &str) -> u32 { infer_java_major_from_mc_version(mc_version) }

fn is_rule_group_allowed(rules: Option<&Vec<Value>>) -> bool {
    let Some(rules) = rules else { return true; };
    if rules.is_empty() { return true; }
    let current_os = if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "osx" } else { "linux" };
    let current_arch = if cfg!(target_arch = "aarch64") { "arm64" } else if cfg!(target_arch = "x86") { "x86" } else { "x64" };
    let mut allowed = false;
    for rule in rules {
        let mut matches = true;
        if let Some(os) = rule.get("os").and_then(|v| v.as_object()) {
            if let Some(name) = os.get("name").and_then(|v| v.as_str()) && name != current_os { matches = false; }
            if let Some(arch) = os.get("arch").and_then(|v| v.as_str()) && arch != current_arch { matches = false; }
        }
        if let Some(features) = rule.get("features").and_then(|v| v.as_object()) {
            for val in features.values() { if val.as_bool() == Some(true) { matches = false; } }
        }
        if matches { allowed = rule.get("action").and_then(|v| v.as_str()) == Some("allow"); }
    }
    allowed
}

fn maven_coords_to_path(coords: &str) -> String {
    let (main, ext) = match coords.split_once('@') { Some((m, e)) => (m, e), None => (coords, "jar") };
    let parts: Vec<&str> = main.split(':').collect();
    if parts.len() < 3 { return String::new(); }
    let file = if let Some(classifier) = parts.get(3) { format!("{}-{}-{classifier}.{ext}", parts[1], parts[2]) } else { format!("{}-{}.{ext}", parts[1], parts[2]) };
    format!("{}/{}/{}/{file}", parts[0].replace('.', "/"), parts[1], parts[2])
}

fn library_dedupe_key(coords: &str) -> String {
    let main = coords.split('@').next().unwrap_or(coords);
    let parts: Vec<&str> = main.split(':').collect();
    if parts.len() >= 4 { format!("{}:{}:{}", parts[0], parts[1], parts[3]) } else if parts.len() >= 2 { format!("{}:{}", parts[0], parts[1]) } else { coords.to_string() }
}

fn parse_log4j_ver_key(coords: &str) -> Option<(Vec<u32>, bool)> {
	let main = coords.split('@').next().unwrap_or(coords);
	let parts: Vec<&str> = main.split(':').collect();
	if parts.len() < 3 || parts[0] != "org.apache.logging.log4j" {
		return None;
	}
	let ver = parts[2];
	let nums: Vec<u32> = ver
		.split(|c: char| !c.is_ascii_digit())
		.filter(|s| !s.is_empty())
		.filter_map(|s| s.parse::<u32>().ok())
		.collect();
	let is_fixed = ver.contains("fixed") || (!ver.contains("beta") && !ver.contains("alpha"));
	Some((nums, is_fixed))
}

async fn ensure_log4j_config_arg(
	http: &Client,
	mc_dir: &Path,
	child_json: &Value,
	parent_json: Option<&Value>,
	cancel: &CancellationToken,
) -> Option<String> {
	let logging = child_json
		.get("logging")
		.and_then(|l| l.get("client"))
		.or_else(|| parent_json.and_then(|p| p.get("logging")).and_then(|l| l.get("client")))?;
	let arg_tpl = logging
		.get("argument")
		.and_then(|v| v.as_str())
		.unwrap_or("-Dlog4j.configurationFile=${path}");
	let file_obj = logging.get("file")?;
	let file_id = file_obj.get("id").and_then(|v| v.as_str())?;
	let file_url = file_obj.get("url").and_then(|v| v.as_str())?;
	let file_sha1 = file_obj.get("sha1").and_then(|v| v.as_str());

	let log_dir = mc_dir.join("assets").join("log_configs");
	let dest = resolve_safe_sub_path(&log_dir, file_id).ok()?;
	if !file_matches_sha1(&dest, file_sha1) {
		fs::create_dir_all(&log_dir).ok()?;
		download_file(http, file_url, &dest, "", cancel).await.ok()?;
		if file_sha1.is_some() && !file_matches_sha1(&dest, file_sha1) {
			let _ = fs::remove_file(&dest);
			return None;
		}
	}
	Some(arg_tpl.replace("${path}", &dest.to_string_lossy()))
}

fn extract_natives_jar_sync(jar_path: &Path, natives_dir: &Path) -> Result<(), String> {
    let file = File::open(jar_path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| l10n::f("rt.zip.natives", &[("path", jar_path.display().to_string()), ("e", e.to_string())]))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = normalize_archive_path(entry.name());
        if name.ends_with('/') || name.starts_with("META-INF/") || is_zip_symlink(&entry) { continue; }
        let target = resolve_safe_sub_path(natives_dir, &name)?;
        if let Some(parent) = target.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
        let mut out = File::create(&target).map_err(|e| e.to_string())?;
        io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn ensure_launcher_profiles_json(mc_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(mc_dir).map_err(|e| e.to_string())?;
    let p = mc_dir.join("launcher_profiles.json");
    if !p.exists() { fs::write(p, r#"{"profiles":{},"settings":{},"version":3}"#).map_err(|e| e.to_string())?; }
    Ok(())
}

pub async fn get_minecraft_versions(http: &Client, cancel: &CancellationToken) -> Result<MinecraftVersionsResponse, AppError> {
    let manifest = request_json(http, MOJANG_VERSION_MANIFEST, "", Method::GET, None, cancel).await?;
    let versions: Vec<MinecraftVersionItem> = manifest.get("versions").and_then(|v| v.as_array()).map(|arr| {
        arr.iter().filter(|v| v.get("type").and_then(|t| t.as_str()) == Some("release")).filter_map(|v| {
            Some(MinecraftVersionItem { id: v.get("id")?.as_str()?.to_string(), version_type: "release".to_string(), release_time: v.get("releaseTime").and_then(|s| s.as_str()).unwrap_or("").to_string() })
        }).collect()
    }).unwrap_or_default();
    let default_rel = versions.first().map(|v| v.id.clone()).unwrap_or_else(|| "1.20.1".into());
    Ok(MinecraftVersionsResponse {
        latest: LatestMcVersions {
            release: manifest.get("latest").and_then(|l| l.get("release")).and_then(|v| v.as_str()).map(String::from).unwrap_or(default_rel),
            snapshot: manifest.get("latest").and_then(|l| l.get("snapshot")).and_then(|v| v.as_str()).unwrap_or("").to_string(),
        },
        versions,
    })
}

fn parse_maven_metadata_versions(xml: &str) -> Vec<String> {
    MAVEN_VERSION_RE.captures_iter(xml).filter_map(|c| c.get(1).map(|m| m.as_str().trim().to_string())).filter(|s| !s.is_empty()).collect()
}

fn neoforge_prefix_for_mc(mc_version: &str) -> String {
    if let Some(rest) = mc_version.strip_prefix("1.") { return if !rest.contains('.') { format!("{rest}.0.") } else { format!("{rest}.") }; }
    format!("{mc_version}.")
}

fn urlencoding_seg(s: &str) -> String { percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string() }

fn normalize_legacy_maven_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.contains("files.minecraftforge.net/maven") {
        "https://maven.minecraftforge.net".to_string()
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("https://{rest}")
    } else {
        trimmed.to_string()
    }
}

fn legacy_library_candidate_urls(lib: &Value, rel_path: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let mut push_unique = |u: String| {
        if !u.is_empty() && !urls.contains(&u) {
            urls.push(u);
        }
    };

    if let Some(u) = lib
        .get("downloads")
        .and_then(|d| d.get("artifact"))
        .and_then(|a| a.get("url"))
        .and_then(|v| v.as_str())
    {
        push_unique(u.to_string());
    }
    if let Some(base) = lib.get("url").and_then(|v| v.as_str()) {
        let norm = normalize_legacy_maven_url(base);
        push_unique(format!("{norm}/{rel_path}"));
    }
    push_unique(format!("{FORGE_MAVEN}/{rel_path}"));
    push_unique(format!("https://libraries.minecraft.net/{rel_path}"));
    push_unique(format!("https://repo1.maven.org/maven2/{rel_path}"));
    urls
}

fn forge_base_version(v: &str) -> &str {
    v.split_once('-').map(|(base, _)| base).unwrap_or(v)
}

fn matches_forge_promo(short: &str, promo: Option<&str>) -> bool {
    let Some(p) = promo else { return false };
    short == p || forge_base_version(short) == p
}

fn is_legacy_lib_client_required(lib: &Value) -> bool {
    lib.get("clientreq").and_then(|v| v.as_bool()) != Some(false)
}

struct LegacyForgeLibrary {
    coords: String,
    rel_path: String,
    urls: Vec<String>,
    sha1: Option<String>,
}

struct LegacyForgePlan {
    target_id: String,
    version_json: Value,
    libraries: Vec<LegacyForgeLibrary>,
}

fn normalize_legacy_forge_id(raw: &str, mc_version: &str) -> String {
    let prefix = format!("{mc_version}-forge");
    if raw.to_ascii_lowercase().starts_with(&prefix) {
        let after = &raw[prefix.len()..];
        let after = after.strip_prefix('-').unwrap_or(after);
        // убираем ведущий "{mc_version}-" (встречается у 1.12.2: `1.12.2-forge1.12.2-14.23.5.2847`)
        let after = after.strip_prefix(&format!("{mc_version}-")).unwrap_or(after);
        // убираем хвостовой "-{mc_version}" (встречается у 1.7.10/1.8.9: `10.13.4.1614-1.7.10`)
        let after = after.strip_suffix(&format!("-{mc_version}")).unwrap_or(after);
        if !after.is_empty() {
            return format!("{mc_version}-forge-{after}");
        }
    }
    raw.to_string()
}

fn extract_legacy_forge_from_installer(
    installer_path: &Path,
    mc_dir: &Path,
    mc_version: &str,
) -> Result<Option<LegacyForgePlan>, String> {
    let file = File::open(installer_path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| format!("Не удалось открыть установщик Forge: {e}"))?;

    let mut raw_profile = String::new();
    {
        let Ok(mut entry) = archive.by_name("install_profile.json") else {
            return Ok(None);
        };
        if is_zip_symlink(&entry) {
            return Err("install_profile.json не может быть символьной ссылкой.".into());
        }
        std::io::Read::read_to_string(&mut entry, &mut raw_profile).map_err(|e| e.to_string())?;
    }

    let profile: Value = serde_json::from_str(&raw_profile)
        .map_err(|e| format!("Некорректный install_profile.json: {e}"))?;

    let (Some(install), Some(version_info)) = (
        profile.get("install").and_then(|v| v.as_object()),
        profile.get("versionInfo").cloned(),
    ) else {
        // Современный формат установщика (1.12.2-2851+, 1.13+)
        return Ok(None);
    };

    let raw_target_id = install
    .get("target")
    .and_then(|v| v.as_str())
    .or_else(|| version_info.get("id").and_then(|v| v.as_str()))
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .ok_or_else(|| "В install_profile.json отсутствует target/id.".to_string())?
    .to_string();

    let target_id = normalize_legacy_forge_id(&raw_target_id, mc_version);

    let libs_dir = mc_dir.join("libraries");
    let mut extracted_keys = HashSet::new();

    if let (Some(forge_coords), Some(jar_entry_raw)) = (
        install.get("path").and_then(|v| v.as_str()),
        install.get("filePath").and_then(|v| v.as_str()),
    ) {
        let rel = maven_coords_to_path(forge_coords);
        if !rel.is_empty() {
            let entry_name = normalize_archive_path(jar_entry_raw);
            let entry_name = entry_name.trim_start_matches('/');
            let mut entry = archive
                .by_name(entry_name)
                .map_err(|_| format!("В установщике Forge не найден файл {entry_name}"))?;
            if is_zip_symlink(&entry) {
                return Err(format!("Символьная ссылка в установщике запрещена: {entry_name}"));
            }
            let dest = resolve_safe_sub_path(&libs_dir, &rel)?;
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut out = File::create(&dest).map_err(|e| e.to_string())?;
            io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            extracted_keys.insert(library_dedupe_key(forge_coords));
        }
    }

    // Если в архиве есть папка maven/ — распаковываем и её
    for i in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(i) else { continue };
        let name = normalize_archive_path(entry.name());
        let Some(rel) = name.strip_prefix("maven/") else { continue };
        if rel.is_empty() || rel.ends_with('/') || is_zip_symlink(&entry) {
            continue;
        }
        let dest = resolve_safe_sub_path(&libs_dir, rel)?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = File::create(&dest).map_err(|e| e.to_string())?;
        io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
    }

    let mut version_json = version_info;
    if let Some(obj) = version_json.as_object_mut() {
        obj.insert("id".into(), Value::String(target_id.clone()));
        if obj.get("inheritsFrom").and_then(|v| v.as_str()).unwrap_or("").is_empty() {
            obj.insert("inheritsFrom".into(), Value::String(mc_version.to_string()));
        }
    }

    let mut libraries = Vec::new();
    if let Some(libs) = version_json.get("libraries").and_then(|v| v.as_array()) {
        for lib in libs {
            if !is_legacy_lib_client_required(lib)
                || !is_rule_group_allowed(lib.get("rules").and_then(|r| r.as_array()))
            {
                continue;
            }
            let coords = lib.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if coords.is_empty() || extracted_keys.contains(&library_dedupe_key(coords)) {
                continue;
            }
            let art = lib.get("downloads").and_then(|d| d.get("artifact"));
            let rel_path = art
                .and_then(|a| a.get("path"))
                .and_then(|v| v.as_str())
                .map(String::from)
                .unwrap_or_else(|| maven_coords_to_path(coords));
            if rel_path.is_empty() {
                continue;
            }
            libraries.push(LegacyForgeLibrary {
                coords: coords.to_string(),
                urls: legacy_library_candidate_urls(lib, &rel_path),
                sha1: art.and_then(|a| a.get("sha1")).and_then(|v| v.as_str()).map(String::from),
                rel_path,
            });
        }
    }

    Ok(Some(LegacyForgePlan {
        target_id,
        version_json,
        libraries,
    }))
}

async fn download_from_candidates(
    http: &Client,
    urls: &[String],
    dest: &Path,
    sha1: Option<&str>,
    cancel: &CancellationToken,
) -> Result<(), AppError> {
    if dest.exists() && file_matches_sha1(dest, sha1) {
        return Ok(());
    }
    let mut last_err = None;
    for url in urls {
        match download_file(http, url, dest, "", cancel).await {
            Ok(_) => {
                if sha1.is_some() && !file_matches_sha1(dest, sha1) {
                    let _ = fs::remove_file(dest);
                    last_err = Some(AppError::Other(format!("Не совпал SHA1 для {url}")));
                    continue;
                }
                return Ok(());
            }
            Err(e) if e.is_cancelled() => return Err(e),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| AppError::Other(format!("Не удалось скачать {}", dest.display()))))
}

async fn download_forge_installer_resolved(
    http: &Client,
    data_dir: &Path,
    maven_base: &str,
    group: &str,
    artifact: &str,
    mc_version: &str,
    chosen_short: &str,
    is_neo: bool,
    legacy_201: bool,
    cancel: &CancellationToken,
) -> Result<(String, String, PathBuf), AppError> {
    let prefix = format!("{mc_version}-");
    let base_short = chosen_short.strip_prefix(&prefix).unwrap_or(chosen_short);

    let mut candidates = Vec::new();
    let mut push_ver = |v: String| {
        if !v.is_empty() && !candidates.contains(&v) {
            candidates.push(v);
        }
    };

    if is_neo && !legacy_201 {
        push_ver(chosen_short.to_string());
    } else {
        push_ver(format!("{prefix}{base_short}"));
        if !is_neo && !base_short.ends_with(&format!("-{mc_version}")) {
            push_ver(format!("{prefix}{base_short}-{mc_version}"));
        }
    }

    let try_download = |full_ver: String| {
        let http = http.clone();
        let installers_dir = data_dir.join("downloads").join("installers");
        let cancel = cancel.clone();
        let prefix_c = prefix.clone(); // клон на каждый вызов — замыкание остаётся Fn
        async move {
            let installer_name = format!("{artifact}-{full_ver}-installer.jar");
            let installer_path = installers_dir.join(&installer_name);
            let url = format!(
                "{maven_base}/{group}/{artifact}/{}/{}",
                urlencoding_seg(&full_ver),
                urlencoding_seg(&installer_name)
            );
            download_file(&http, &url, &installer_path, "", &cancel).await?;
            let short = if is_neo && !legacy_201 {
                full_ver.clone()
            } else {
                full_ver.strip_prefix(&prefix_c).unwrap_or(&full_ver).to_string()
            };
            Ok::<_, AppError>((full_ver, short, installer_path))
        }
    };

    let mut last_err = None;
    for cand in &candidates {
        match try_download(cand.clone()).await {
            Ok(ok) => return Ok(ok),
            Err(e) if e.is_cancelled() => return Err(e),
            Err(e @ AppError::Http { status: 404, .. }) => last_err = Some(e),
            Err(e) => return Err(e),
        }
    }

    // Фолбэк: для версий с нестандартным хвостом вроде 1.9-12.16.1.1938-1.9.0 / 1.7.2-...-mc172
    if !is_neo {
        let meta_url = format!("{maven_base}/{group}/{artifact}/maven-metadata.xml");
        if let Ok(xml) = request_text(http, &meta_url, Method::GET, None, None, Duration::from_secs(35), cancel).await {
            let want = format!("{prefix}{base_short}");
            if let Some(matched) = parse_maven_metadata_versions(&xml).into_iter().rev().find(|v| {
                v == &want || v.strip_prefix(&want).map(|r| r.starts_with('-')).unwrap_or(false)
            }) {
                return try_download(matched).await;
            }
        }
    }

    Err(last_err.unwrap_or_else(|| AppError::Other(format!("Установщик {artifact} для {mc_version} не найден."))))
}

pub async fn get_loader_versions(http: &Client, loader: LoaderType, mc_version: &str, cancel: &CancellationToken) -> Result<Vec<LoaderVersionOption>, AppError> {
    if mc_version.is_empty() { return Ok(Vec::new()); }
    match loader {
        LoaderType::Vanilla => Ok(vec![LoaderVersionOption { version: mc_version.to_string(), recommended: Some(true), latest: None, stable: Some(true) }]),
        LoaderType::Fabric => {
            let res = request_json(http, &format!("{FABRIC_META}/versions/loader/{}", urlencoding_seg(mc_version)), "", Method::GET, None, cancel).await?;
            let Some(arr) = res.as_array() else { return Ok(Vec::new()); };
            let mut first_stable = false;
            let mut out = Vec::new();
            for entry in arr {
                let ver = entry.get("loader").and_then(|l| l.get("version")).and_then(|v| v.as_str()).unwrap_or("").to_string();
                if ver.is_empty() { continue; }
                let stable = entry.get("loader").and_then(|l| l.get("stable")).and_then(|v| v.as_bool()).unwrap_or(false);
                let recommended = stable && !first_stable;
                if recommended { first_stable = true; }
                out.push(LoaderVersionOption { version: ver, recommended: Some(recommended), latest: None, stable: Some(stable) });
            }
            Ok(out)
        }
        LoaderType::Forge => {
            let forge_xml_url = format!("{FORGE_MAVEN}/net/minecraftforge/forge/maven-metadata.xml");
            let (promo_res, xml_res) = tokio::join!(
                request_json(http, FORGE_PROMOTIONS, "", Method::GET, None, cancel),
                request_text(http, &forge_xml_url, Method::GET, None, None, Duration::from_secs(35), cancel)
            );
            let promos = promo_res.ok().and_then(|v| v.get("promos").and_then(|p| p.as_object()).cloned()).unwrap_or_default();
            let rec_ver = promos.get(&format!("{mc_version}-recommended")).and_then(|v| v.as_str()).map(String::from);
            let lat_ver = promos.get(&format!("{mc_version}-latest")).and_then(|v| v.as_str()).map(String::from);
            let mut list = Vec::new();
            let mut seen = HashSet::new();
            if let Ok(xml) = xml_res {
                let prefix = format!("{mc_version}-");
                for full in parse_maven_metadata_versions(&xml).into_iter().rev() {
                    if let Some(short) = full.strip_prefix(&prefix)
                        && !short.is_empty()
                        && seen.insert(short.to_string())
                    {
                        list.push(LoaderVersionOption {
                            version: short.to_string(),
                            recommended: Some(matches_forge_promo(short, rec_ver.as_deref())),
                            latest: Some(matches_forge_promo(short, lat_ver.as_deref())),
                            stable: None,
                        });
                    }
                }
            }
            for cand in [rec_ver.as_deref(), lat_ver.as_deref()].into_iter().flatten() {
                let already_present = list
                    .iter()
                    .any(|item| matches_forge_promo(&item.version, Some(cand)));
                if !already_present && seen.insert(cand.to_string()) {
                    list.insert(
                        0,
                        LoaderVersionOption {
                            version: cand.to_string(),
                            recommended: Some(rec_ver.as_deref() == Some(cand)),
                            latest: Some(lat_ver.as_deref() == Some(cand)),
                            stable: None,
                        },
                    );
                }
            }
            Ok(list)
        }
        LoaderType::Neoforge => {
            if mc_version == "1.20.1" {
                let xml = request_text(http, &format!("{NEOFORGE_MAVEN}/net/neoforged/forge/maven-metadata.xml"), Method::GET, None, None, Duration::from_secs(35), cancel).await?;
                let versions: Vec<String> = parse_maven_metadata_versions(&xml).into_iter().filter_map(|v| v.strip_prefix("1.20.1-").map(String::from)).rev().collect();
                return Ok(versions.into_iter().enumerate().map(|(i, v)| LoaderVersionOption { version: v, recommended: Some(i == 0), latest: Some(i == 0), stable: None }).collect());
            }
            let xml = request_text(http, &format!("{NEOFORGE_MAVEN}/net/neoforged/neoforge/maven-metadata.xml"), Method::GET, None, None, Duration::from_secs(35), cancel).await?;
            let prefix = neoforge_prefix_for_mc(mc_version);
            let versions: Vec<String> = parse_maven_metadata_versions(&xml).into_iter().filter(|v| v.starts_with(&prefix)).rev().collect();
            let first_stable = versions.iter().find(|v| !v.contains("beta") && !v.contains("alpha")).or_else(|| versions.first()).cloned();
            Ok(versions.into_iter().enumerate().map(|(i, v)| {
                let is_stable = !v.contains("beta") && !v.contains("alpha");
                let is_rec = first_stable.as_deref() == Some(v.as_str());
                LoaderVersionOption { version: v, recommended: Some(is_rec), latest: Some(i == 0), stable: Some(is_stable) }
            }).collect())
        }
    }
}

pub fn resolve_java_for_major(
    data_dir: &Path,
    major_version: u32,
    custom_paths: Option<&HashMap<String, String>>,
) -> Option<JavaRuntimeInfo> {
    if let Some(paths) = custom_paths
        && let Some(raw) = paths.get(&major_version.to_string())
    {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && Path::new(trimmed).is_file() {
            let slot = JAVA_SLOTS.iter().find(|s| s.major_version == major_version);
            return Some(JavaRuntimeInfo {
                major_version,
                component: slot.map(|s| s.component).unwrap_or("custom").to_string(),
                label: slot.map(|s| l10n::t(s.label_key)).unwrap_or_else(|| l10n::t("rt.java.custom")),
                installed: true,
                version_name: format!("Custom Java {major_version}"),
                java_path: trimmed.to_string(),
                runtime_dir: Path::new(trimmed)
                    .parent()
                    .and_then(|p| p.parent())
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                source: Some("custom".into()),
                installed_at: None,
            });
        }
    }
    list_java_runtimes(data_dir)
        .into_iter()
        .find(|j| j.major_version == major_version && j.installed)
}

async fn install_vanilla_core(http: &Client, data_dir: &Path, mc_version: &str, cancel: &CancellationToken, emit: Option<&ProgressEmit>, custom_java_paths: Option<&HashMap<String, String>>) -> Result<(JavaRuntimeInfo, Value), AppError> {
    let mc_dir = get_minecraft_dir(data_dir);
    let key = format!("vanilla:{mc_version}");
    ensure_launcher_profiles_json(&mc_dir)?;
    if let Some(cb) = emit { cb(RuntimeProgress { target: "loader".into(), key: key.clone(), stage: "manifest".into(), message: l10n::f("rt.mc.manifest", &[("ver", mc_version.to_string())]), completed: None, total: None }); }
    let manifest = request_json(http, MOJANG_VERSION_MANIFEST, "", Method::GET, None, cancel).await?;
    let entry = manifest.get("versions").and_then(|v| v.as_array()).and_then(|arr| arr.iter().find(|v| v.get("id").and_then(|id| id.as_str()) == Some(mc_version))).ok_or_else(|| AppError::Other(l10n::f("rt.mc.notFound", &[("ver", mc_version.to_string())])))?;
    let entry_url = entry.get("url").and_then(|v| v.as_str()).ok_or_else(|| AppError::Other(l10n::t("rt.mc.noManifestUrl")))?;
    let entry_sha1 = entry.get("sha1").and_then(|v| v.as_str());
    let version_dir = mc_dir.join("versions").join(mc_version);
    let version_json_path = version_dir.join(format!("{mc_version}.json"));
    fs::create_dir_all(&version_dir)?;
    let version_json: Value = if file_matches_sha1(&version_json_path, entry_sha1) {
        serde_json::from_str(&fs::read_to_string(&version_json_path)?).map_err(|e| AppError::Other(e.to_string()))?
    } else {
        let v = request_json(http, entry_url, "", Method::GET, None, cancel).await?;
        fs::write(&version_json_path, serde_json::to_string_pretty(&v).unwrap_or_default())?;
        v
    };
    let java_major = version_json.get("javaVersion").and_then(|j| j.get("majorVersion")).and_then(|v| v.as_u64()).map(|n| n as u32).unwrap_or_else(|| infer_java_major_from_mc_version(mc_version));
    let java_info = ensure_java_for_major(http, data_dir, java_major, custom_java_paths, cancel, emit).await?;
    let client_dl = version_json.get("downloads").and_then(|d| d.get("client")).ok_or_else(|| AppError::Other(l10n::f("rt.mc.noClient", &[("ver", mc_version.to_string())])))?;
    let client_jar_path = version_dir.join(format!("{mc_version}.jar"));
    if !file_matches_sha1(&client_jar_path, client_dl.get("sha1").and_then(|v| v.as_str())) {
        if let Some(cb) = emit { cb(RuntimeProgress { target: "loader".into(), key: key.clone(), stage: "client".into(), message: l10n::f("rt.mc.client", &[("ver", mc_version.to_string())]), completed: None, total: None }); }
        download_file(http, client_dl["url"].as_str().unwrap_or(""), &client_jar_path, "", cancel).await?;
    }
    let os_key = if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "osx" } else { "linux" };
    let libs_dir = mc_dir.join("libraries");
    let natives_dir = version_dir.join("natives");
    let mut lib_tasks: Vec<(String, PathBuf, Option<String>, bool)> = Vec::new();
    if let Some(libs) = version_json.get("libraries").and_then(|v| v.as_array()) {
        for lib in libs {
            if !is_rule_group_allowed(lib.get("rules").and_then(|r| r.as_array())) { continue; }
            if let Some(art) = lib.get("downloads").and_then(|d| d.get("artifact")) && let (Some(url), Some(rel)) = (art.get("url").and_then(|v| v.as_str()), art.get("path").and_then(|v| v.as_str())) {
                lib_tasks.push((url.to_string(), resolve_safe_sub_path(&libs_dir, rel).map_err(AppError::Other)?, art.get("sha1").and_then(|v| v.as_str()).map(String::from), false));
            }
            if let Some(native_key_raw) = lib.get("natives").and_then(|n| n.get(os_key)).and_then(|v| v.as_str()) {
                let rk = native_key_raw.replace("${arch}", if cfg!(target_arch = "x86") { "32" } else { "64" });
                if let Some(nat) = lib.get("downloads").and_then(|d| d.get("classifiers")).and_then(|c| c.get(&rk)) && let (Some(url), Some(rel)) = (nat.get("url").and_then(|v| v.as_str()), nat.get("path").and_then(|v| v.as_str())) {
                    lib_tasks.push((url.to_string(), resolve_safe_sub_path(&libs_dir, rel).map_err(AppError::Other)?, nat.get("sha1").and_then(|v| v.as_str()).map(String::from), true));
                }
            }
        }
    }
    let lib_total = lib_tasks.len() as u64;
    if let Some(cb) = emit { cb(RuntimeProgress { target: "loader".into(), key: key.clone(), stage: "libraries".into(), message: l10n::f("rt.lib.check", &[("total", lib_total.to_string())]), completed: Some(0), total: Some(lib_total) }); }
    let lib_done = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let (http_c, nat_dir_c, emit_c, key_c, cancel_c) = (http.clone(), natives_dir.clone(), emit.cloned(), key.clone(), cancel.clone());
    run_pool(lib_tasks, 8, cancel, move |(url, dest, sha1, is_native), _| {
        let (http_c, nat_dir_c, emit_c, key_c, lib_done, cancel_c) = (http_c.clone(), nat_dir_c.clone(), emit_c.clone(), key_c.clone(), lib_done.clone(), cancel_c.clone());
        async move {
            if !file_matches_sha1(&dest, sha1.as_deref()) { download_file(&http_c, &url, &dest, "", &cancel_c).await?; }
            if is_native { tokio::task::spawn_blocking(move || extract_natives_jar_sync(&dest, &nat_dir_c)).await.map_err(|e| AppError::Other(e.to_string()))?.map_err(AppError::Other)?; }
            let done = lib_done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if let Some(cb) = emit_c && (done % 5 == 0 || done == lib_total) { cb(RuntimeProgress { target: "loader".into(), key: key_c, stage: "libraries".into(), message: l10n::f("rt.lib.progress", &[("done", done.to_string()), ("total", lib_total.to_string())]), completed: Some(done), total: Some(lib_total) }); }
            Ok(())
        }
    }).await?;
    if let Some(ai) = version_json.get("assetIndex") && let (Some(ai_url), Some(ai_id)) = (ai.get("url").and_then(|v| v.as_str()), ai.get("id").and_then(|v| v.as_str())) {
        let indexes_dir = mc_dir.join("assets").join("indexes");
        fs::create_dir_all(&indexes_dir)?;
        let index_path = resolve_safe_sub_path(&indexes_dir, &format!("{ai_id}.json")).map_err(AppError::Other)?;
        let ai_json: Value = if file_matches_sha1(&index_path, ai.get("sha1").and_then(|v| v.as_str())) {
            serde_json::from_str(&fs::read_to_string(&index_path)?).map_err(|e| AppError::Other(e.to_string()))?
        } else {
            let v = request_json(http, ai_url, "", Method::GET, None, cancel).await?;
            fs::write(&index_path, serde_json::to_string_pretty(&v).unwrap_or_default())?;
            v
        };
        let mut unique_hashes = HashSet::new();
        if let Some(objs) = ai_json.get("objects").and_then(|v| v.as_object()) {
            for val in objs.values() { if let Some(h) = val.get("hash").and_then(|v| v.as_str()) { unique_hashes.insert(h.to_string()); } }
        }
        let asset_list: Vec<String> = unique_hashes.into_iter().collect();
        let asset_total = asset_list.len() as u64;
        let objects_dir = mc_dir.join("assets").join("objects");
        if let Some(cb) = emit { cb(RuntimeProgress { target: "loader".into(), key: key.clone(), stage: "assets".into(), message: l10n::f("rt.assets.check", &[("total", asset_total.to_string())]), completed: Some(0), total: Some(asset_total) }); }
        let assets_done = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let (http_c, obj_dir_c, emit_c, key_c, cancel_c) = (http.clone(), objects_dir.clone(), emit.cloned(), key.clone(), cancel.clone());
        run_pool(asset_list, 12, cancel, move |hash, _| {
            let (http_c, obj_dir_c, emit_c, key_c, assets_done, cancel_c) = (http_c.clone(), obj_dir_c.clone(), emit_c.clone(), key_c.clone(), assets_done.clone(), cancel_c.clone());
            async move {
                let sub = &hash[..2.min(hash.len())];
                let dest = resolve_safe_sub_path(&obj_dir_c, &format!("{sub}/{hash}")).map_err(AppError::Other)?;
                if !file_matches_sha1(&dest, Some(&hash)) { download_file(&http_c, &format!("{MOJANG_RESOURCES}/{sub}/{hash}"), &dest, "", &cancel_c).await?; }
                let done = assets_done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                if let Some(cb) = emit_c && (done % 40 == 0 || done == asset_total) { cb(RuntimeProgress { target: "loader".into(), key: key_c, stage: "assets".into(), message: l10n::f("rt.assets.progress", &[("done", done.to_string()), ("total", asset_total.to_string())]), completed: Some(done), total: Some(asset_total) }); }
                Ok(())
            }
        }).await?;
    }
    Ok((java_info, version_json))
}

fn spawn_installer_reader<R: tokio::io::AsyncRead + Unpin + Send + 'static>(stream: R, tail: Arc<Mutex<String>>, cb: Option<Arc<dyn Fn(String) + Send + Sync>>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut lines = BufReader::new(stream).lines();
        let mut last_emit = Instant::now() - Duration::from_secs(1);
        while let Ok(Some(line)) = lines.next_line().await {
            let trimmed = line.trim();
            if trimmed.is_empty() { continue; }
            if let Ok(mut t) = tail.lock() {
                t.push_str(trimmed); t.push('\n');
                if t.len() > 2000 {
                    let start = t.len() - 1500;
                    let safe_start = t.char_indices().find(|(i, _)| *i >= start).map(|(i, _)| i).unwrap_or(0);
                    t.drain(..safe_start);
                }
            }
            if let Some(ref f) = cb && last_emit.elapsed() >= Duration::from_millis(120) { last_emit = Instant::now(); f(trimmed.chars().take(95).collect()); }
        }
    })
}

async fn run_installer_jar(java_exe: &str, installer_jar: &Path, args: &[&str], cwd: &Path, on_log: Option<Arc<dyn Fn(String) + Send + Sync>>) -> Result<(), AppError> {
    let mut cmd = Command::new(java_exe);
    cmd.arg("-Djava.awt.headless=true").arg("-jar").arg(installer_jar).args(args).current_dir(cwd).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let mut child = cmd.spawn().map_err(|e| AppError::Other(e.to_string()))?;
    let tail = Arc::new(Mutex::new(String::new()));
    let mut tasks = Vec::new();
    if let Some(s) = child.stdout.take() { tasks.push(spawn_installer_reader(s, tail.clone(), on_log.clone())); }
    if let Some(s) = child.stderr.take() { tasks.push(spawn_installer_reader(s, tail.clone(), on_log)); }
    let status = tokio::time::timeout(Duration::from_secs(15 * 60), child.wait()).await.map_err(|_| { let _ = child.start_kill(); AppError::Other(l10n::t("rt.installer.timeout")) })?.map_err(|e| AppError::Other(e.to_string()))?;
    for t in tasks { let _ = t.await; }
    if status.success() { Ok(()) } else {
        let msg = tail.lock().map(|t| t.trim().to_string()).unwrap_or_default();
        let preview: String = msg.chars().rev().take(400).collect::<Vec<_>>().into_iter().rev().collect();
        Err(AppError::Other(l10n::f("rt.installer.failed", &[("code", format!("{:?}", status.code())), ("tail", preview)])))
    }
}

fn snapshot_version_mtimes(mc_dir: &Path) -> HashMap<String, std::time::SystemTime> {
    let mut snap = HashMap::new();
    let Ok(entries) = fs::read_dir(mc_dir.join("versions")) else { return snap; };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Ok(meta) = fs::metadata(entry.path().join(format!("{name}.json"))) && let Ok(m) = meta.modified() { snap.insert(name, m); }
    }
    snap
}

fn find_newly_written_version(mc_dir: &Path, before: &HashMap<String, std::time::SystemTime>, mc_version: &str) -> Option<String> {
    for entry in fs::read_dir(mc_dir.join("versions")).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let jp = entry.path().join(format!("{name}.json"));
        let Ok(cur) = fs::metadata(&jp).and_then(|m| m.modified()) else { continue };
        let changed = before.get(&name).map(|prev| cur > *prev).unwrap_or(true);
        if changed && let Some(parsed) = fs::read_to_string(&jp)
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            && (parsed.get("inheritsFrom").and_then(|v| v.as_str()) == Some(mc_version)
                || name.contains(mc_version))
        {
            return Some(name);
        }
    }
    None
}

pub async fn install_loader(
    http: &Client,
    data_dir: &Path,
    loader: LoaderType,
    mc_version: &str,
    loader_version: Option<&str>,
    custom_java_paths: Option<&HashMap<String, String>>,
    cancel: &CancellationToken,
    emit: Option<&ProgressEmit>,
) -> Result<InstalledLoaderInfo, AppError> {
    let mc_dir = get_minecraft_dir(data_dir);
    let key = format!("{}:{mc_version}", loader.as_str());
    let (java_info, version_json) = install_vanilla_core(http, data_dir, mc_version, cancel, emit, custom_java_paths).await?;
    let java_major = version_json.get("javaVersion").and_then(|j| j.get("majorVersion")).and_then(|v| v.as_u64()).map(|n| n as u32).unwrap_or(java_info.major_version);
    if loader == LoaderType::Vanilla {
        if let Some(cb) = emit { cb(RuntimeProgress { target: "loader".into(), key, stage: "done".into(), message: l10n::f("rt.vanilla.done", &[("ver", mc_version.to_string())]), completed: None, total: None }); }
        return Ok(InstalledLoaderInfo { id: mc_version.to_string(), loader_type: LoaderType::Vanilla, minecraft_version: mc_version.to_string(), loader_version: mc_version.to_string(), java_major_version: java_major, path: mc_dir.join("versions").join(mc_version).to_string_lossy().into_owned(), complete: true });
    }
    let mut chosen = loader_version.unwrap_or("").trim().to_string();
    if chosen.is_empty() {
        let opts = get_loader_versions(http, loader, mc_version, cancel).await?;
        chosen = opts.iter().find(|o| o.recommended == Some(true)).or_else(|| opts.first()).ok_or_else(|| AppError::Other(l10n::f("rt.loader.noCompat", &[("loader", loader.as_str().to_string()), ("ver", mc_version.to_string())])))?.version.clone();
    }
    match loader {
        LoaderType::Fabric => {
            if let Some(cb) = emit { cb(RuntimeProgress { target: "loader".into(), key: key.clone(), stage: "fabric".into(), message: l10n::f("rt.fabric.install", &[("ver", chosen.clone()), ("mc", mc_version.to_string())]), completed: None, total: None }); }
            let profile = request_json(http, &format!("{FABRIC_META}/versions/loader/{}/{}/profile/json", urlencoding_seg(mc_version), urlencoding_seg(&chosen)), "", Method::GET, None, cancel).await?;
            let id = profile.get("id").and_then(|v| v.as_str()).map(str::to_owned).ok_or_else(|| AppError::Other(l10n::t("rt.fabric.badProfile")))?;
            let version_dir = resolve_safe_sub_path(&mc_dir.join("versions"), &id).map_err(AppError::Other)?;
            fs::create_dir_all(&version_dir)?;
            fs::write(version_dir.join(format!("{id}.json")), serde_json::to_string_pretty(&profile).unwrap_or_default())?;
            let libs: Vec<(String, String)> = profile.get("libraries").and_then(|v| v.as_array()).map(|arr| {
                arr.iter().filter_map(|l| Some((l.get("name")?.as_str()?.to_string(), l.get("url").and_then(|v| v.as_str()).unwrap_or("https://maven.fabricmc.net/").trim_end_matches('/').to_string()))).collect()
            }).unwrap_or_default();
            let total = libs.len() as u64;
            let done_cnt = Arc::new(std::sync::atomic::AtomicU64::new(0));
            let (libs_dir, http_c, emit_c, key_c, cancel_c) = (mc_dir.join("libraries"), http.clone(), emit.cloned(), key.clone(), cancel.clone());
            run_pool(libs, 6, cancel, move |(coords, base), _| {
                let (http_c, libs_dir, emit_c, key_c, done_cnt, cancel_c) = (http_c.clone(), libs_dir.clone(), emit_c.clone(), key_c.clone(), done_cnt.clone(), cancel_c.clone());
                async move {
                    let rel = maven_coords_to_path(&coords);
                    if !rel.is_empty() {
                        let dest = resolve_safe_sub_path(&libs_dir, &rel).map_err(AppError::Other)?;
                        if !dest.exists() || fs::metadata(&dest).map(|m| m.len()).unwrap_or(0) == 0 {
                            if download_file(&http_c, &format!("{base}/{rel}"), &dest, "", &cancel_c).await.is_err() {
                                download_file(&http_c, &format!("https://libraries.minecraft.net/{rel}"), &dest, "", &cancel_c).await?;
                            }
                        }
                    }
                    let done = done_cnt.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    if let Some(cb) = emit_c { cb(RuntimeProgress { target: "loader".into(), key: key_c, stage: "fabric".into(), message: l10n::f("rt.fabric.libs", &[("done", done.to_string()), ("total", total.to_string())]), completed: Some(done), total: Some(total) }); }
                    Ok(())
                }
            }).await?;
            if let Some(cb) = emit { cb(RuntimeProgress { target: "loader".into(), key, stage: "done".into(), message: l10n::f("rt.fabric.done", &[("ver", chosen.clone()), ("mc", mc_version.to_string())]), completed: Some(total), total: Some(total) }); }
            Ok(InstalledLoaderInfo { id, loader_type: LoaderType::Fabric, minecraft_version: mc_version.to_string(), loader_version: chosen, java_major_version: java_major, path: version_dir.to_string_lossy().into_owned(), complete: true })
        }
        LoaderType::Forge | LoaderType::Neoforge => {
            let is_neo = loader == LoaderType::Neoforge;
            let legacy_201 = is_neo && mc_version == "1.20.1";
            let (maven_base, group, artifact, label) = if is_neo {
                (NEOFORGE_MAVEN, "net/neoforged", if legacy_201 { "forge" } else { "neoforge" }, "NeoForge")
            } else {
                (FORGE_MAVEN, "net/minecraftforge", "forge", "Forge")
            };

            if let Some(cb) = emit {
                cb(RuntimeProgress {
                    target: "loader".into(),
                    key: key.clone(),
                    stage: "installer-download".into(),
                    message: l10n::f("rt.installer.download", &[("label", label.to_string()), ("ver", chosen.clone())]),
                    completed: None,
                    total: None,
                });
            }

            let (full_ver, short_ver, installer_path) = download_forge_installer_resolved(
                http,
                data_dir,
                maven_base,
                group,
                artifact,
                mc_version,
                &chosen,
                is_neo,
                legacy_201,
                cancel,
            )
            .await?;

            // Для Forge < 1.12.2 (и 1.12.2 < 2851) ставим напрямую из install_profile.json без запуска GUI-инсталлера
            if !is_neo {
                let inst_c = installer_path.clone();
                let mc_c = mc_dir.clone();
                let mc_ver_c = mc_version.to_string();
                let legacy_plan = tokio::task::spawn_blocking(move || {
                    extract_legacy_forge_from_installer(&inst_c, &mc_c, &mc_ver_c)
                })
                .await
                .map_err(|e| AppError::Other(e.to_string()))?
                .map_err(AppError::Other)?;

                if let Some(plan) = legacy_plan {
                    let lib_total = plan.libraries.len() as u64;
                    if let Some(cb) = emit {
                        cb(RuntimeProgress {
                            target: "loader".into(),
                            key: key.clone(),
                            stage: "libraries".into(),
                            message: l10n::f("rt.lib.check", &[("total", lib_total.to_string())]),
                            completed: Some(0),
                            total: Some(lib_total),
                        });
                    }
                    let done_cnt = Arc::new(std::sync::atomic::AtomicU64::new(0));
                    let (http_c, libs_dir, emit_c, key_c, cancel_c) = (
                        http.clone(),
                        mc_dir.join("libraries"),
                        emit.cloned(),
                        key.clone(),
                        cancel.clone(),
                    );
                    run_pool(plan.libraries, 6, cancel, move |lib, _| {
                        let (http_c, libs_dir, emit_c, key_c, done_cnt, cancel_c) = (
                            http_c.clone(),
                            libs_dir.clone(),
                            emit_c.clone(),
                            key_c.clone(),
                            done_cnt.clone(),
                            cancel_c.clone(),
                        );
                        async move {
                            let dest = resolve_safe_sub_path(&libs_dir, &lib.rel_path).map_err(AppError::Other)?;
                            download_from_candidates(&http_c, &lib.urls, &dest, lib.sha1.as_deref(), &cancel_c)
                                .await
                                .map_err(|e| {
                                    if e.is_cancelled() {
                                        e
                                    } else {
                                        AppError::Other(format!("Библиотека Forge {}: {e}", lib.coords))
                                    }
                                })?;
                            let done = done_cnt.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                            if let Some(cb) = emit_c {
                                cb(RuntimeProgress {
                                    target: "loader".into(),
                                    key: key_c,
                                    stage: "libraries".into(),
                                    message: l10n::f(
                                        "rt.lib.progress",
                                        &[("done", done.to_string()), ("total", lib_total.to_string())],
                                    ),
                                    completed: Some(done),
                                    total: Some(lib_total),
                                });
                            }
                            Ok(())
                        }
                    })
                    .await?;

                    let version_dir = resolve_safe_sub_path(&mc_dir.join("versions"), &plan.target_id)
                        .map_err(AppError::Other)?;
                    fs::create_dir_all(&version_dir)?;
                    fs::write(
                        version_dir.join(format!("{}.json", plan.target_id)),
                        serde_json::to_string_pretty(&plan.version_json).unwrap_or_default(),
                    )?;

                    if let Some(cb) = emit {
                        cb(RuntimeProgress {
                            target: "loader".into(),
                            key,
                            stage: "done".into(),
                            message: l10n::f(
                                "rt.loader.done",
                                &[
                                    ("label", label.to_string()),
                                    ("ver", short_ver.clone()),
                                    ("mc", mc_version.to_string()),
                                ],
                            ),
                            completed: Some(lib_total),
                            total: Some(lib_total),
                        });
                    }
                    let clean_loader_ver = {
                        let v = short_ver
                            .strip_prefix(&format!("{mc_version}-"))
                            .unwrap_or(&short_ver);
                        v.strip_suffix(&format!("-{mc_version}"))
                            .unwrap_or(v)
                            .to_string()
                    };
                
                    return Ok(InstalledLoaderInfo {
                        id: plan.target_id,
                        loader_type: LoaderType::Forge,
                        minecraft_version: mc_version.to_string(),
                        loader_version: clean_loader_ver,
                        java_major_version: java_major,
                        path: version_dir.to_string_lossy().into_owned(),
                        complete: true,
                    });
                }
            }

            // Современный установщик Forge (1.12.2-2851+, 1.13+) и NeoForge
            let installer_java = if !is_neo && java_info.major_version < 17 {
                resolve_java_for_major(data_dir, 17, custom_java_paths)
                    .or_else(|| resolve_java_for_major(data_dir, 21, custom_java_paths))
                    .map(|j| j.java_path)
                    .unwrap_or_else(|| java_info.java_path.clone())
            } else {
                java_info.java_path.clone()
            };
            if let Some(cb) = emit {
                cb(RuntimeProgress {
                    target: "loader".into(),
                    key: key.clone(),
                    stage: "installer-run".into(),
                    message: l10n::f("rt.installer.run", &[("label", label.to_string()), ("ver", full_ver.clone())]),
                    completed: None,
                    total: None,
                });
            }
            ensure_launcher_profiles_json(&mc_dir)?;
            let before = snapshot_version_mtimes(&mc_dir);
            let mc_dir_str = mc_dir.to_string_lossy().into_owned();
            let log_cb = emit.cloned().map(|cb| {
                let k = key.clone();
                Arc::new(move |line: String| {
                    cb(RuntimeProgress {
                        target: "loader".into(),
                        key: k.clone(),
                        stage: "installer-run".into(),
                        message: format!("{label}: {line}"),
                        completed: None,
                        total: None,
                    })
                }) as Arc<dyn Fn(String) + Send + Sync>
            });
            run_installer_jar(&installer_java, &installer_path, &["--installClient", &mc_dir_str], &mc_dir, log_cb).await?;
            let mut installed = find_matching_installed_loader(data_dir, mc_version, loader, Some(&short_ver), None);
            if installed.is_none()
                && let Some(new_id) = find_newly_written_version(&mc_dir, &before, mc_version)
            {
                installed = list_installed_loaders(data_dir).into_iter().find(|x| x.id == new_id);
            }
            let info = installed.ok_or_else(|| {
                AppError::Other(l10n::f(
                    "rt.installer.noProfile",
                    &[("label", label.to_string()), ("ver", full_ver.clone())],
                ))
            })?;
            if let Some(cb) = emit {
                cb(RuntimeProgress {
                    target: "loader".into(),
                    key,
                    stage: "done".into(),
                    message: l10n::f(
                        "rt.loader.done",
                        &[
                            ("label", label.to_string()),
                            ("ver", short_ver.clone()),
                            ("mc", mc_version.to_string()),
                        ],
                    ),
                    completed: None,
                    total: None,
                });
            }
            Ok(info)
        }
        LoaderType::Vanilla => unreachable!(),
    }
}

fn has_library_containing(libraries: Option<&Value>, token: &str) -> bool {
    libraries.and_then(|v| v.as_array()).map(|arr| arr.iter().any(|l| l.get("name").and_then(|v| v.as_str()).map(|n| n.contains(token)).unwrap_or(false))).unwrap_or(false)
}

pub fn list_installed_loaders(data_dir: &Path) -> Vec<InstalledLoaderInfo> {
    let mc_dir = get_minecraft_dir(data_dir);
    let Ok(rd) = fs::read_dir(mc_dir.join("versions")) else { return Vec::new(); };
    let dirs: Vec<(String, PathBuf)> = rd.flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    let mut installed_ids: HashSet<String> = dirs.iter().map(|(n, _)| n.clone()).collect();
    let mut result = Vec::new();

    for (mut dir_name, mut dir_path) in dirs {
        let Ok(raw) = fs::read_to_string(dir_path.join(format!("{dir_name}.json"))) else { continue };
        let Ok(mut json) = serde_json::from_str::<Value>(&raw) else { continue };

        let mut id = json.get("id").and_then(|v| v.as_str()).map(str::to_owned).unwrap_or_else(|| dir_name.clone());
        let inherits_from = json.get("inheritsFrom").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let main_class   = json.get("mainClass").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let mc_args      = json.get("minecraftArguments").and_then(|v| v.as_str()).unwrap_or("").to_string();

        // Пре-читаем флаги ДО мутации json, чтобы не держать заимствование
        let has_fabric_lib   = has_library_containing(json.get("libraries"), "fabric-loader");
        let has_neoforge_lib = has_library_containing(json.get("libraries"), "net.neoforged");
        let has_forge_lib    = has_library_containing(json.get("libraries"), "net.minecraftforge:forge")
                            || has_library_containing(json.get("libraries"), "net.minecraftforge:fml");

        let mut mc_ver     = if !inherits_from.is_empty() { inherits_from.clone() } else { id.clone() };
        let mut loader_type = LoaderType::Vanilla;
        let mut loader_ver  = id.clone();
        let id_lower = id.to_ascii_lowercase();

        if id.starts_with("fabric-loader-") || main_class.contains("fabricmc") || has_fabric_lib {
            loader_type = LoaderType::Fabric;
            if let Some(rest) = id.strip_prefix("fabric-loader-")
                && let Some((lv, mv)) = rest.rsplit_once('-')
            {
                loader_ver = lv.to_string();
                if inherits_from.is_empty() { mc_ver = mv.to_string(); }
            }
        } else if id_lower.contains("neoforge") || has_neoforge_lib {
            loader_type = LoaderType::Neoforge;
            if let Some(lv) = id.strip_prefix("neoforge-") {
                loader_ver = lv.to_string();
            } else if let Some((mv, lv)) = id.split_once("-forge-").or_else(|| id.split_once("-neoforge-")) {
                if inherits_from.is_empty() { mc_ver = mv.to_string(); }
                loader_ver = lv.to_string();
            }
        } else if id_lower.contains("-forge")
            || main_class.contains("minecraftforge")
            || main_class.contains("cpw.mods")
            || has_forge_lib
            || mc_args.contains("FMLTweaker")
        {
            loader_type = LoaderType::Forge;
            if let Some(pos) = id_lower.find("-forge") {
                let mv = &id[..pos];
                let rest = &id[pos + "-forge".len()..];
                let rest = rest.strip_prefix('-').unwrap_or(rest);
                if inherits_from.is_empty() && !mv.is_empty() { mc_ver = mv.to_string(); }
                // Срезаем и ведущий, и хвостовой -{mc_ver}
                let lv = rest.strip_prefix(&format!("{mc_ver}-")).unwrap_or(rest);
                let lv = lv.strip_suffix(&format!("-{mc_ver}")).unwrap_or(lv);
                if !lv.is_empty() { loader_ver = lv.to_string(); }
            }
        }

        // === Авто-миграция legacy Forge: 1.7.10-Forge10.13.4.1614-1.7.10
        //     → папка/файл/`id` = 1.7.10-forge-10.13.4.1614 ===
        if loader_type == LoaderType::Forge && !mc_ver.is_empty() {
            let normalized = normalize_legacy_forge_id(&id, &mc_ver);
            if normalized != id {
                let new_dir = mc_dir.join("versions").join(&normalized);
                if !new_dir.exists() {
                    if let Some(obj) = json.as_object_mut() {
                        obj.insert("id".into(), Value::String(normalized.clone()));
                    }
                    let old_json = dir_path.join(format!("{dir_name}.json"));
                    let new_json_in_old_dir = dir_path.join(format!("{normalized}.json"));
                    let migrated = old_json.exists()
                        && fs::rename(&old_json, &new_json_in_old_dir).is_ok()
                        && serde_json::to_string_pretty(&json)
                            .ok()
                            .and_then(|pretty| fs::write(&new_json_in_old_dir, pretty).ok())
                            .is_some()
                        && fs::rename(&dir_path, &new_dir).is_ok();
                    if migrated {
                        installed_ids.remove(&dir_name);
                        installed_ids.insert(normalized.clone());
                        id = normalized.clone();
                        dir_name = normalized;
                        dir_path = new_dir;
                    }
                }
            }
        }

        let complete = if loader_type == LoaderType::Vanilla {
            dir_path.join(format!("{dir_name}.jar")).exists()
        } else {
            installed_ids.contains(&mc_ver)
        };
        let java_major = json.get("javaVersion").and_then(|j| j.get("majorVersion")).and_then(|v| v.as_u64()).map(|n| n as u32).unwrap_or_else(|| infer_java_major_from_mc_version(&mc_ver));
        result.push(InstalledLoaderInfo { id, loader_type, minecraft_version: mc_ver, loader_version: loader_ver, java_major_version: java_major, path: dir_path.to_string_lossy().into_owned(), complete });
    }
    result.sort_by(|a, b| a.id.cmp(&b.id));
    result
}

pub fn parse_mod_loader_id(id: Option<&str>) -> (LoaderType, Option<String>) {
    let Some(trimmed) = id.map(str::trim).filter(|s| !s.is_empty()) else { return (LoaderType::Vanilla, None); };
    if let Some(v) = trimmed.strip_prefix("fabric-") { (LoaderType::Fabric, Some(v.to_string())) }
    else if let Some(v) = trimmed.strip_prefix("neoforge-") { (LoaderType::Neoforge, Some(v.to_string())) }
    else if let Some(v) = trimmed.strip_prefix("forge-") { (LoaderType::Forge, Some(v.to_string())) }
    else { (LoaderType::Vanilla, None) }
}

pub fn find_matching_installed_loader(data_dir: &Path, mc_version: &str, loader_type: LoaderType, loader_version: Option<&str>, preloaded: Option<&[InstalledLoaderInfo]>) -> Option<InstalledLoaderInfo> {
    let prefix = format!("{mc_version}-");
    let short_target = loader_version.map(|v| v.strip_prefix(&prefix).unwrap_or(v));
    let owned;
    let slice: &[InstalledLoaderInfo] = match preloaded { Some(s) => s, None => { owned = list_installed_loaders(data_dir); &owned } };
    slice.iter().filter(|x| x.complete).find(|item| {
        let type_ok = item.loader_type == loader_type || (mc_version == "1.20.1" && loader_type == LoaderType::Neoforge && item.loader_type == LoaderType::Forge);
        if !type_ok || item.minecraft_version != mc_version { return false; }
        if loader_type == LoaderType::Vanilla { return true; }
        let Some(st) = short_target.filter(|s| !s.is_empty()) else { return true; };
        let full_target = loader_version.unwrap_or(st);
        item.loader_version == st
            || item.loader_version == full_target
            || forge_base_version(&item.loader_version) == forge_base_version(st)
            || item.loader_version.ends_with(&format!("-{st}"))
    }).cloned()
}

pub fn offline_uuid(player_name: &str) -> String {
    use md5::{Digest, Md5};
    let mut hash = Md5::digest(format!("OfflinePlayer:{player_name}").as_bytes());
    hash[6] = (hash[6] & 0x0f) | 0x30;
    hash[8] = (hash[8] & 0x3f) | 0x80;
    let h = hex::encode(hash);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

fn flatten_arguments(raw: Option<&Vec<Value>>) -> Vec<String> {
    let mut out = Vec::new();
    let Some(arr) = raw else { return out };
    for item in arr {
        if let Some(s) = item.as_str() { out.push(s.to_string()); }
        else if let Some(obj) = item.as_object() && is_rule_group_allowed(obj.get("rules").and_then(|v| v.as_array())) && let Some(val) = obj.get("value") {
            if let Some(s) = val.as_str() { out.push(s.to_string()); }
            else if let Some(list) = val.as_array() { for v in list { if let Some(s) = v.as_str() { out.push(s.to_string()); } } }
        }
    }
    out
}

fn apply_placeholders(input: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = input.to_string();
    for (k, v) in vars { let token = format!("${{{k}}}"); if out.contains(&token) { out = out.replace(&token, v); } }
    out
}

fn split_jvm_args(raw: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in raw.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => cur.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => { if !cur.is_empty() { args.push(std::mem::take(&mut cur)); } }
            None => cur.push(ch),
        }
    }
    if !cur.is_empty() { args.push(cur); }
    args
}

pub struct MsaAuthConfig { pub access_token: String, pub uuid: String, pub username: String }
pub struct ElyAuthConfig { pub access_token: String, pub uuid: String, pub username: String, pub authlib_injector_path: PathBuf, pub ely_proxy_url: Option<String> }
pub struct ElySkinsOnlyConfig { pub authlib_injector_path: PathBuf, pub ely_uuid: Option<String>, pub ely_name: Option<String>, pub ely_proxy_url: Option<String> }
pub struct LaunchArgs {
    pub data_dir: PathBuf, pub instance_id: String, pub instance_dir: PathBuf, pub minecraft_version: String,
    pub loader_type: LoaderType, pub msa_auth: Option<MsaAuthConfig>, pub loader_version: Option<String>,
    pub player_name: String, pub ram_mb: u32, pub custom_jvm_args: Option<String>,
    pub ely_auth: Option<ElyAuthConfig>, pub use_ely_skins_only: Option<ElySkinsOnlyConfig>,
    pub ely_proxy_url: Option<String>, pub game_resolution: Option<(u32, u32)>,
    pub custom_java_paths: Option<HashMap<String, String>>,
}

fn spawn_line_forwarder<R: tokio::io::AsyncRead + Unpin + Send + 'static>(
    stream: R,
    tx: tokio::sync::mpsc::Sender<String>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut lines = BufReader::new(stream).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if !line.trim().is_empty() && tx.send(line).await.is_err() {
                break;
            }
        }
    })
}

pub async fn launch_minecraft_instance(
    http: &Client, app: &AppHandle, running_games: &Arc<Mutex<HashMap<String, oneshot::Sender<()>>>>,
    args: LaunchArgs, cancel: &CancellationToken, emit_runtime: Option<&ProgressEmit>,
    on_activity: Arc<dyn Fn(GameActivity) + Send + Sync>, on_status: Arc<dyn Fn(&str, Option<i32>, &str) + Send + Sync>,
) -> Result<(Option<u32>, String), AppError> {
    if running_games.lock().map(|m| m.contains_key(&args.instance_id)).unwrap_or(false) { return Err(AppError::Other(l10n::t("rt.game.already"))); }
    let ram_mb = args.ram_mb.clamp(1024, 65536);
    on_status("preparing", None, &l10n::t("rt.launch.preparing"));
    let matched = match find_matching_installed_loader(&args.data_dir, &args.minecraft_version, args.loader_type, args.loader_version.as_deref(), None) {
        Some(m) => m,
        None => install_loader(http, &args.data_dir, args.loader_type, &args.minecraft_version, args.loader_version.as_deref(), args.custom_java_paths.as_ref(), cancel, emit_runtime).await?,
    };
    let mc_dir = get_minecraft_dir(&args.data_dir);
    let versions_dir = mc_dir.join("versions");
    let child_json: Value = serde_json::from_str(&fs::read_to_string(versions_dir.join(&matched.id).join(format!("{}.json", matched.id)))?).map_err(|e| AppError::Other(e.to_string()))?;
    let parent_id = child_json.get("inheritsFrom").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let parent_json: Option<Value> = if !parent_id.is_empty() {
        Some(serde_json::from_str(&fs::read_to_string(versions_dir.join(&parent_id).join(format!("{parent_id}.json")))?).map_err(|e| AppError::Other(e.to_string()))?)
    } else { None };
    let base_vanilla_id = if !parent_id.is_empty() { parent_id.clone() } else { matched.id.clone() };
    let java_major = child_json.get("javaVersion").or_else(|| parent_json.as_ref().and_then(|p| p.get("javaVersion"))).and_then(|j| j.get("majorVersion")).and_then(|v| v.as_u64()).map(|n| n as u32).unwrap_or_else(|| infer_java_major_from_mc_version(&base_vanilla_id));
    let java_info = ensure_java_for_major(http, &args.data_dir, java_major, args.custom_java_paths.as_ref(), cancel, emit_runtime).await?;
    let libs_dir = mc_dir.join("libraries");
    let os_key = if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "osx" } else { "linux" };
    let natives_dir = versions_dir.join(&base_vanilla_id).join("natives");
    let natives_empty = !natives_dir.exists() || fs::read_dir(&natives_dir).map(|mut r| r.next().is_none()).unwrap_or(true);
    fs::create_dir_all(&natives_dir)?;
    let (mut seen_libs, mut resolved_jars, mut missing_libs, mut pending_natives) = (
    HashMap::<String, (usize, Option<(Vec<u32>, bool)>)>::new(),
        Vec::<PathBuf>::new(),
        Vec::<(Vec<String>, PathBuf, bool)>::new(),
        Vec::new(),
    );
    for src in [Some(&child_json), parent_json.as_ref()].into_iter().flatten() {
        if let Some(libs) = src.get("libraries").and_then(|v| v.as_array()) {
            for lib in libs {
                if !is_rule_group_allowed(lib.get("rules").and_then(|r| r.as_array()))
                    || !is_legacy_lib_client_required(lib)
                {
                    continue;
                }
                let coords = lib.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let dedupe_key = if !coords.is_empty() { library_dedupe_key(coords) } else { lib.to_string() };
                let art = lib.get("downloads").and_then(|d| d.get("artifact"));
                let rel_path = art
                    .and_then(|a| a.get("path"))
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or_else(|| if coords.is_empty() { String::new() } else { maven_coords_to_path(coords) });

                if !rel_path.is_empty() && lib.get("natives").is_none() {
                    let jar_dest = resolve_safe_sub_path(&libs_dir, &rel_path).map_err(AppError::Other)?;
                    let ver_key = parse_log4j_ver_key(coords);

                    if let Some((idx, prev_ver)) = seen_libs.get(&dedupe_key).cloned() {
                        // Если это log4j и в parent версия новее — заменяем уязвимую версию из child
                        if let (Some(new_v), Some(old_v)) = (&ver_key, &prev_ver)
                            && new_v > old_v
                        {
                            if !jar_dest.exists() {
                                missing_libs.push((
                                    legacy_library_candidate_urls(lib, &rel_path),
                                    jar_dest.clone(),
                                    false,
                                ));
                            }
                            resolved_jars[idx] = jar_dest;
                            seen_libs.insert(dedupe_key, (idx, ver_key));
                        }
                    } else {
                        if !jar_dest.exists() {
                            missing_libs.push((
                                legacy_library_candidate_urls(lib, &rel_path),
                                jar_dest.clone(),
                                false,
                            ));
                        }
                        let idx = resolved_jars.len();
                        resolved_jars.push(jar_dest);
                        seen_libs.insert(dedupe_key, (idx, ver_key));
                    }
                }

                if let Some(nat_key_raw) = lib.get("natives").and_then(|n| n.get(os_key)).and_then(|v| v.as_str()) {
                    let rk = nat_key_raw.replace("${arch}", if cfg!(target_arch = "x86") { "32" } else { "64" });
                    if let Some(nat) = lib
                        .get("downloads")
                        .and_then(|d| d.get("classifiers"))
                        .and_then(|c| c.get(&rk))
                        && let Some(rel) = nat.get("path").and_then(|v| v.as_str())
                    {
                        let dest = resolve_safe_sub_path(&libs_dir, rel).map_err(AppError::Other)?;
                        if !dest.exists() {
                            if let Some(url) = nat.get("url").and_then(|v| v.as_str()) {
                                missing_libs.push((vec![url.to_string()], dest, true));
                            }
                        } else if natives_empty {
                            pending_natives.push(dest);
                        }
                    }
                }
            }
        }
    }
    if !missing_libs.is_empty() {
        let _ = app.emit(
            "game:log",
            json!({
                "instanceId": args.instance_id,
                "line": l10n::f("rt.libs.backfill", &[("n", missing_libs.len().to_string())])
            }),
        );
        let (http_c, nat_c, cancel_c) = (http.clone(), natives_dir.clone(), cancel.clone());
        run_pool(missing_libs, 6, cancel, move |(urls, dest, is_nat), _| {
            let (http_c, nat_c, cancel_c) = (http_c.clone(), nat_c.clone(), cancel_c.clone());
            async move {
                download_from_candidates(&http_c, &urls, &dest, None, &cancel_c).await?;
                if is_nat {
                    tokio::task::spawn_blocking(move || extract_natives_jar_sync(&dest, &nat_c))
                        .await
                        .map_err(|e| AppError::Other(e.to_string()))?
                        .map_err(AppError::Other)?;
                }
                Ok(())
            }
        })
        .await?;
    }
    for nj in pending_natives {
        let n_clone = natives_dir.clone();
        tokio::task::spawn_blocking(move || extract_natives_jar_sync(&nj, &n_clone)).await.map_err(|e| AppError::Other(e.to_string()))?.map_err(AppError::Other)?;
    }
    let main_class = child_json.get("mainClass").or_else(|| parent_json.as_ref().and_then(|p| p.get("mainClass"))).and_then(|v| v.as_str()).ok_or_else(|| AppError::Other(l10n::f("rt.mainClass.missing", &[("id", matched.id.clone())])))?.to_string();
    let asset_index_id = child_json.get("assetIndex").or_else(|| parent_json.as_ref().and_then(|p| p.get("assetIndex"))).and_then(|a| a.get("id")).or_else(|| child_json.get("assets")).or_else(|| parent_json.as_ref().and_then(|p| p.get("assets"))).and_then(|v| v.as_str()).unwrap_or(&base_vanilla_id).to_string();
    let (effective_player, effective_uuid, effective_token, effective_user_type) = if let Some(ref msa) = args.msa_auth {
        (msa.username.clone(), msa.uuid.clone(), msa.access_token.clone(), "msa")
    } else if let Some(ref ea) = args.ely_auth {
        (ea.username.clone(), ea.uuid.clone(), ea.access_token.clone(), "mojang")
    } else if let Some(ref so) = args.use_ely_skins_only {
        let name = so.ely_name.clone().unwrap_or_else(|| crate::config::sanitize_player_name(&args.player_name));
        let uuid = so.ely_uuid.clone().unwrap_or_else(|| offline_uuid(&name));
        (name, uuid, "0".to_string(), "msa")
    } else {
        let name = crate::config::sanitize_player_name(&args.player_name);
        (name.clone(), offline_uuid(&name), "0".to_string(), "legacy")
    };
    let cp_sep = if cfg!(windows) { ";" } else { ":" };
    let mut vars: HashMap<&str, String> = HashMap::new();
    vars.insert("natives_directory", natives_dir.to_string_lossy().into_owned());
    vars.insert("launcher_name", "FractalLauncher".into());
    vars.insert("launcher_version", env!("CARGO_PKG_VERSION").into());
    vars.insert("library_directory", libs_dir.to_string_lossy().into_owned());
    vars.insert("classpath_separator", cp_sep.into());
    vars.insert("version_name", matched.id.clone());
    vars.insert("auth_player_name", effective_player.clone());
    vars.insert("version_type", child_json.get("type").or_else(|| parent_json.as_ref().and_then(|p| p.get("type"))).and_then(|v| v.as_str()).unwrap_or("release").into());
    vars.insert("game_directory", args.instance_dir.to_string_lossy().into_owned());
    vars.insert("assets_root", mc_dir.join("assets").to_string_lossy().into_owned());
    vars.insert("assets_index_name", asset_index_id);
    vars.insert("auth_uuid", effective_uuid.clone());
    vars.insert("auth_access_token", effective_token);
    vars.insert("clientid", "0".into());
    vars.insert("auth_xuid", "0".into());
    vars.insert("user_type", effective_user_type.into());
    vars.insert("user_properties", "{}".into());
    let (mut raw_jvm, raw_game) = if child_json.get("arguments").is_some() || parent_json.as_ref().and_then(|p| p.get("arguments")).is_some() {
        let mut jvm = flatten_arguments(parent_json.as_ref().and_then(|p| p.get("arguments")).and_then(|a| a.get("jvm")).and_then(|v| v.as_array()));
        jvm.extend(flatten_arguments(child_json.get("arguments").and_then(|a| a.get("jvm")).and_then(|v| v.as_array())));
        let mut game = flatten_arguments(parent_json.as_ref().and_then(|p| p.get("arguments")).and_then(|a| a.get("game")).and_then(|v| v.as_array()));
        game.extend(flatten_arguments(child_json.get("arguments").and_then(|a| a.get("game")).and_then(|v| v.as_array())));
        (jvm, game)
    } else {
        let legacy = child_json.get("minecraftArguments").or_else(|| parent_json.as_ref().and_then(|p| p.get("minecraftArguments"))).and_then(|v| v.as_str()).unwrap_or("");
        (vec!["-Djava.library.path=${natives_directory}".into(), "-cp".into(), "${classpath}".into()], legacy.split_whitespace().map(String::from).collect())
    };
    if !raw_jvm.iter().any(|a| a == "-cp" || a == "-classpath") { raw_jvm.push("-cp".into()); raw_jvm.push("${classpath}".into()); }
    let jvm_with_libs: Vec<String> = raw_jvm.iter().map(|a| apply_placeholders(a, &vars)).collect();
    let mut module_path_jars = HashSet::new();
    for pair in jvm_with_libs.windows(2) {
        if pair[0] == "-p" || pair[0] == "--module-path" {
            for entry in pair[1].split(cp_sep) { let t = entry.trim(); if !t.is_empty() { module_path_jars.insert(PathBuf::from(t).to_string_lossy().to_lowercase()); } }
        }
    }
    let bootstrap_manages_jar = main_class == "cpw.mods.bootstraplauncher.BootstrapLauncher" || main_class == "net.minecraftforge.bootstrap.ForgeBootstrap";
    let mut seen_cp = HashSet::new();
    let mut cp_jars = Vec::new();
    for jar in resolved_jars {
        let key_lc = jar.to_string_lossy().to_lowercase();
        if jar.exists() && !module_path_jars.contains(&key_lc) && seen_cp.insert(key_lc) { cp_jars.push(jar.to_string_lossy().into_owned()); }
    }
    if !bootstrap_manages_jar {
        let child_jar = versions_dir.join(&matched.id).join(format!("{}.jar", matched.id));
        let vanilla_jar = versions_dir.join(&base_vanilla_id).join(format!("{base_vanilla_id}.jar"));
        if child_jar.exists() { cp_jars.push(child_jar.to_string_lossy().into_owned()); }
        else if vanilla_jar.exists() { cp_jars.push(vanilla_jar.to_string_lossy().into_owned()); }
    }
    vars.insert("classpath", cp_jars.join(cp_sep));
    let extra_user_jvm = split_jvm_args(args.custom_jvm_args.as_deref().unwrap_or(""));
    let filtered_jvm: Vec<String> = jvm_with_libs.into_iter().filter(|a| !a.starts_with("-Xmx") && !a.starts_with("-Xms")).map(|a| apply_placeholders(&a, &vars)).collect();
    let mut final_game_args: Vec<String> = raw_game.iter().map(|a| apply_placeholders(a, &vars)).collect();
    if let Some((w, h)) = args.game_resolution { final_game_args.push("--width".into()); final_game_args.push(w.to_string()); final_game_args.push("--height".into()); final_game_args.push(h.to_string()); }
    let mut final_args = Vec::new();
    let injector_path = args.ely_auth.as_ref().map(|a| &a.authlib_injector_path).or_else(|| args.use_ely_skins_only.as_ref().map(|s| &s.authlib_injector_path));
    let auth_url = args.ely_auth.as_ref().and_then(|a| a.ely_proxy_url.as_deref()).or_else(|| args.use_ely_skins_only.as_ref().and_then(|s| s.ely_proxy_url.as_deref())).or(args.ely_proxy_url.as_deref()).unwrap_or("https://account.ely.by/api/authlib-injector");
    if let Some(ip) = injector_path && ip.exists() {
        final_args.push(format!("-javaagent:{}={auth_url}", ip.to_string_lossy()));
        final_args.push("-Dauthlibinjector.side=client".into());
    }
    // Авто-патч Log4Shell / JNDI для старых версий Minecraft и Java 8
    let has_flag = |prefix: &str| {
        extra_user_jvm.iter().any(|a| a.starts_with(prefix))
            || filtered_jvm.iter().any(|a| a.starts_with(prefix))
    };
    if !has_flag("-Dlog4j2.formatMsgNoLookups=") {
        final_args.push("-Dlog4j2.formatMsgNoLookups=true".into());
    }
    for jndi_flag in [
        "-Dcom.sun.jndi.ldap.object.trustURLCodebase=false",
        "-Dcom.sun.jndi.rmi.object.trustURLCodebase=false",
        "-Dcom.sun.jndi.cosnaming.object.trustURLCodebase=false",
    ] {
        let prefix = jndi_flag.split('=').next().unwrap_or(jndi_flag);
        if !has_flag(prefix) {
            final_args.push(jndi_flag.into());
        }
    }
    if !has_flag("-Dlog4j.configurationFile=")
        && let Some(log_arg) = ensure_log4j_config_arg(http, &mc_dir, &child_json, parent_json.as_ref(), cancel).await
    {
        final_args.push(log_arg);
    }
    final_args.push("-Xms512M".into());
    final_args.push(format!("-Xmx{ram_mb}M"));
    final_args.extend(extra_user_jvm);
    final_args.extend(filtered_jvm);
    final_args.push(main_class);
    final_args.extend(final_game_args);
    fs::create_dir_all(&args.instance_dir)?;
    let _ = app.emit("game:log", json!({
        "instanceId": args.instance_id,
        "line": l10n::f("rt.launch.log", &[
            ("id", matched.id.clone()),
            ("java", java_info.major_version.to_string()),
            ("ram", ram_mb.to_string()),
            ("player", effective_player.clone()),
            ("uuid", effective_uuid.clone()),
        ])
    }));
    let mut cmd = Command::new(&java_info.java_path);
    cmd.args(&final_args).current_dir(&args.instance_dir).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let mut child = cmd.spawn().map_err(|e| AppError::Other(e.to_string()))?;
    let pid = child.id();
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let (stop_tx, mut stop_rx) = oneshot::channel::<()>();
    if let Ok(mut map) = running_games.lock() { map.insert(args.instance_id.clone(), stop_tx); }
    on_status("running", None, &l10n::f("rt.launch.running", &[("id", matched.id.clone())]));
    let (app_c, running_c, inst_id, inst_dir, version_id) = (app.clone(), running_games.clone(), args.instance_id.clone(), args.instance_dir.clone(), matched.id.clone());
    tokio::spawn(async move {
        let (line_tx, mut line_rx) = tokio::sync::mpsc::channel::<String>(4096);
        let mut reader_tasks = Vec::new();
        if let Some(s) = stdout {
            reader_tasks.push(spawn_line_forwarder(s, line_tx.clone()));
        }
        if let Some(s) = stderr {
            reader_tasks.push(spawn_line_forwarder(s, line_tx.clone()));
        }
        drop(line_tx);

        let mut tracker = GameActivityTracker::new(inst_dir, effective_player);
        let mut pending: Vec<String> = Vec::new();
        let mut flush_tick = tokio::time::interval(LOG_FLUSH_INTERVAL);
        flush_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut exit_poll = tokio::time::interval(Duration::from_millis(200));
        exit_poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut exit_code: Option<i32> = None;
        let mut stopped_by_user = false;
        let mut lines_closed = false;
        let mut process_exited = false;

        loop {
            tokio::select! {
                res = &mut stop_rx => {
                    stopped_by_user = res.is_ok();
                    let _ = child.start_kill();
                    if let Ok(Ok(st)) = tokio::time::timeout(Duration::from_secs(5), child.wait()).await {
                        exit_code = st.code();
                    }
                    break;
                }
                _ = exit_poll.tick() => {
                    match child.try_wait() {
                        Ok(Some(st)) => {
                            exit_code = st.code();
                            process_exited = true;
                            break;
                        }
                        Ok(None) => {}
                        Err(_) => {
                            process_exited = true;
                            break;
                        }
                    }
                }
                maybe_line = line_rx.recv(), if !lines_closed => match maybe_line {
                    Some(line) => {
                        if let Some(act) = tracker.handle_line(&line) {
                            on_activity(act);
                        }
                        pending.push(line);
                        if pending.len() >= MAX_PENDING_LOG_LINES {
                            let batch = pending.join("\n");
                            pending.clear();
                            let _ = app_c.emit("game:log", json!({ "instanceId": inst_id, "line": batch }));
                        }
                    }
                    None => {
                        // Не выходим до фактического завершения процесса, чтобы работал Stop
                        lines_closed = true;
                    }
                },
                _ = flush_tick.tick() => {
                    if !pending.is_empty() {
                        let batch = pending.join("\n");
                        pending.clear();
                        let _ = app_c.emit("game:log", json!({ "instanceId": inst_id, "line": batch }));
                    }
                }
            }
        }

        // Даём до 300мс дочитать хвост логов (краш-репорт), даже если внучатый процесс держит pipe
        if process_exited && !lines_closed {
            let drain_deadline = tokio::time::Instant::now() + Duration::from_millis(300);
            loop {
                let remaining = drain_deadline.saturating_duration_since(tokio::time::Instant::now());
                if remaining.is_zero() {
                    break;
                }
                match tokio::time::timeout(remaining, line_rx.recv()).await {
                    Ok(Some(line)) => {
                        if let Some(act) = tracker.handle_line(&line) {
                            on_activity(act);
                        }
                        pending.push(line);
                        if pending.len() >= MAX_PENDING_LOG_LINES {
                            let batch = pending.join("\n");
                            pending.clear();
                            let _ = app_c.emit("game:log", json!({ "instanceId": inst_id, "line": batch }));
                        }
                    }
                    Ok(None) | Err(_) => break,
                }
            }
        } else {
            while let Ok(line) = line_rx.try_recv() {
                if let Some(act) = tracker.handle_line(&line) {
                    on_activity(act);
                }
                pending.push(line);
            }
        }

        for t in reader_tasks {
            t.abort();
        }

        if !pending.is_empty() {
            let _ = app_c.emit("game:log", json!({ "instanceId": inst_id, "line": pending.join("\n") }));
        }

        // Удаляем из running_games только если этот же запуск не был уже снят через game_stop
        if process_exited {
            if let Ok(mut map) = running_c.lock() {
                match stop_rx.try_recv() {
                    Ok(()) => stopped_by_user = true,
                    Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {}
                    Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {
                        map.remove(&inst_id);
                    }
                }
            }
        }

        let code = exit_code.unwrap_or(0);
        if stopped_by_user || code == 0 {
            let _ = app_c.emit(
                "game:log",
                json!({
                    "instanceId": inst_id,
                    "line": l10n::f("rt.game.stopped", &[("code", code.to_string())])
                }),
            );
            on_status("stopped", Some(code), &l10n::t("rt.game.stoppedLabel"));
        } else {
            let _ = app_c.emit(
                "game:log",
                json!({
                    "instanceId": inst_id,
                    "line": l10n::f("rt.game.crashed", &[("code", code.to_string())])
                }),
            );
            on_status(
                "crashed",
                Some(code),
                &l10n::f("rt.game.crashedLabel", &[("code", code.to_string())]),
            );
        }
    });
    Ok((pid, version_id))
}