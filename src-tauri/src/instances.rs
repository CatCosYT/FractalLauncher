use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::UNIX_EPOCH;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use chrono::Utc;
use image::ImageFormat;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::{Client, Method};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};
use tokio_util::sync::CancellationToken;
use url::form_urlencoded;

use crate::accounts::{ResolvedLaunchAuth, resolve_active_launch_auth};
use crate::config::{AppState, sanitize_player_name};
use crate::curseforge::{
	CF_API, CfProjectMeta, GAME_ID, InstallProgress, InstallProgressEmit, ManifestModEntry,
	ModpackManifest, extract_overrides_from_zip, make_install_emitter, read_manifest_from_zip,
	resolve_batch_mod_files, resolve_cf_download_url, resolve_project_metadata_map,
};
use crate::discord_rpc::{RpcActivity, RpcButton, now_millis, plural_ru_static};
use crate::ely::{
	ensure_authlib_injector, format_uuid_with_hyphens, lookup_ely_profile_by_username,
};
use crate::game_activity::{GameActivity, activity_to_rpc_state};
use crate::l10n;
use crate::modrinth::{
	ModLoaderRef, download_mrpack_files, extract_mrpack_loaders, extract_mrpack_overrides,
	find_and_download_from_modrinth_fallback, get_modrinth_project, get_modrinth_projects_batch,
	get_modrinth_versions, lookup_modrinth_by_sha1, pick_modrinth_primary_file,
	read_mrpack_index,
};
use crate::runtime::{
	ElyAuthConfig, ElySkinsOnlyConfig, InstalledLoaderInfo, JavaRuntimeInfo, LaunchArgs,
	LoaderType, MsaAuthConfig, find_matching_installed_loader, get_required_java_for_mc,
	install_loader, launch_minecraft_instance, list_installed_loaders, list_java_runtimes,
	make_runtime_emitter, offline_uuid, parse_mod_loader_id, resolve_java_for_major,
};
use crate::utils::{
	AppError, CurseForgeHash, HashAlgo, atomic_write_string, compute_cf_fingerprint_from_file,
	download_file, file_matches_hashes, file_matches_sha1, hash_file_sync, request_json,
	resolve_safe_sub_path, run_pool, safe_name,
};

pub const INSTANCE_META_FILE: &str = "instance.json";
const MODS_META_FILE: &str = "mods-meta.json";
const SHOW_SERVER_ADDRESS: bool = true;

#[derive(Clone)]
struct GameRpcSession {
	start_ms: i64,
	activity_base: RpcActivity,
	activity: Option<GameActivity>,
}

static GAME_RPC_SESSIONS: LazyLock<Mutex<HashMap<String, GameRpcSession>>> =
	LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModUpdateOption {
	pub provider: String,
	pub version_id: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub file_id: Option<u64>,
	pub display_name: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub version_number: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub file_name: Option<String>,
	pub release_type: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub file_date: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub download_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub changelog: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestrictedModFile {
	#[serde(rename = "projectID")]
	pub project_id: u64,
	#[serde(rename = "fileID")]
	pub file_id: u64,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub file_name: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub display_name: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub project_name: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub website_url: Option<String>,
	pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedModFile {
	#[serde(rename = "projectID")]
	pub project_id: u64,
	#[serde(rename = "fileID")]
	pub file_id: u64,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub file_name: Option<String>,
	pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthRescuedFile {
	pub curse_forge_project_id: u64,
	pub curse_forge_file_id: u64,
	pub modrinth_project_id: String,
	pub file_name: String,
	pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct InstalledInstanceMeta {
	pub id: String,
	pub name: String,
	pub version: String,
	pub author: String,
	pub minecraft_version: String,
	#[serde(default)]
	pub mod_loaders: Vec<ModLoaderRef>,
	pub source: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub modrinth_project_id: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub modrinth_version_id: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub modrinth_rescued_files: Option<Vec<ModrinthRescuedFile>>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub project_id: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub file_id: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub file_name: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub logo_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub icon_file: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub website_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub summary: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub description: Option<String>,
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub installed_at: String,
	pub status: String,
	#[serde(default)]
	pub mods_total: u64,
	#[serde(default)]
	pub mods_installed: u64,
	#[serde(default)]
	pub optional_skipped: u64,
	#[serde(default)]
	pub overrides_extracted: u64,
	#[serde(default)]
	pub restricted_files: Vec<RestrictedModFile>,
	#[serde(default)]
	pub failed_files: Vec<FailedModFile>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub ram_mb: Option<u32>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub jvm_args: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub player_name: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub last_played_at: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub play_time_seconds: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub last_session_seconds: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub launch_count: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
	pub required_java_major: u32,
	pub java_installed: bool,
	pub loader_type: LoaderType,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub loader_version: Option<String>,
	pub loader_installed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledInstance {
	pub id: String,
	pub name: String,
	pub path: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub icon_data_url: Option<String>,
	pub meta: InstalledInstanceMeta,
	pub runtime_status: RuntimeStatus,
	pub running: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModMetaRecord {
	#[serde(skip_serializing_if = "Option::is_none")]
	pub provider: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub mod_id: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub file_id: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub modrinth_project_id: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub modrinth_version_id: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub sha1: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub fingerprint: Option<u32>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub size_bytes: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub mtime_ms: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub mod_name: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub author: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub summary: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub logo_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub website_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub display_name: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub file_date: Option<String>,
}

pub type ModMetaCache = HashMap<String, ModMetaRecord>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileModItem {
	#[serde(skip_serializing_if = "Option::is_none")]
	pub provider: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub modrinth_project_id: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub modrinth_version_id: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub sha1: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub latest_provider: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub latest_version_id: Option<String>,
	pub file_name: String,
	pub base_name: String,
	pub enabled: bool,
	pub size_bytes: u64,
	pub modified_at: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub fingerprint: Option<u32>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub mod_id: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub file_id: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub mod_name: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub author: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub summary: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub logo_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub website_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub display_name: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub file_date: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub update_available: Option<bool>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub latest_file_id: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub latest_file_name: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub latest_display_name: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub latest_download_url: Option<String>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub available_updates: Vec<ModUpdateOption>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileAssetItem {
	pub name: String,
	pub file_name: String,
	pub enabled: bool,
	pub is_directory: bool,
	pub size_bytes: u64,
	pub modified_at: String,
	pub icon_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstanceContentPayload {
	pub instance: InstalledInstance,
	pub mods: Vec<ProfileModItem>,
	pub resourcepacks: Vec<ProfileAssetItem>,
	pub shaderpacks: Vec<ProfileAssetItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallModpackResult {
	pub path: String,
	pub meta: InstalledInstanceMeta,
}

fn encode_seg(s: &str) -> String {
	utf8_percent_encode(s, NON_ALPHANUMERIC).to_string()
}

fn kind_to_mr_type(kind: &str) -> &'static str {
	match kind {
		"modpacks" | "modpack" => "modpack",
		"resourcepacks" | "resourcepack" => "resourcepack",
		"shaders" | "shader" => "shader",
		_ => "mod",
	}
}

fn kind_to_download_folder(data_dir: &Path, kind: &str, project_name: &str) -> PathBuf {
	let sub = match kind {
		"modpacks" | "modpack" => "downloads/modpacks",
		"resourcepacks" | "resourcepack" => "downloads/resourcepacks",
		"shaders" | "shader" => "downloads/shaderpacks",
		_ => "downloads/mods",
	};
	data_dir.join(sub).join(safe_name(project_name))
}

fn file_mtime_ms(meta: &fs::Metadata) -> u64 {
	meta.modified()
		.ok()
		.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
		.map(|d| d.as_millis() as u64)
		.unwrap_or(0)
}

fn format_modified_iso(meta: &fs::Metadata) -> String {
	meta.modified()
		.map(|t| chrono::DateTime::<Utc>::from(t).to_rfc3339())
		.unwrap_or_else(|_| Utc::now().to_rfc3339())
}

fn resolve_instance_icon_url(instance_dir: &Path, meta: &InstalledInstanceMeta) -> Option<String> {
	if let Some(ref icon_file) = meta.icon_file
		&& let Ok(icon_path) = resolve_safe_sub_path(instance_dir, icon_file)
		&& let Ok(st) = fs::metadata(&icon_path)
	{
		let ver = file_mtime_ms(&st);
		let id_enc = encode_seg(&meta.id);
		let file_enc = encode_seg(icon_file);
		if cfg!(windows) {
			return Some(format!(
				"http://fractal-icon.localhost/{id_enc}/{file_enc}?v={ver}"
			));
		}
		return Some(format!("fractal-icon://localhost/{id_enc}/{file_enc}?v={ver}"));
	}
	meta.logo_url.clone()
}

pub fn copy_icon_into_instance(source_path: &Path, instance_dir: &Path) -> Result<String, String> {
	let stat = fs::metadata(source_path).map_err(|e| e.to_string())?;
	if stat.len() > 5 * 1024 * 1024 {
		return Err("Размер иконки не должен превышать 5 МБ.".into());
	}
	let ext = source_path
		.extension()
		.and_then(|s| s.to_str())
		.map(|s| format!(".{}", s.to_lowercase()))
		.unwrap_or_else(|| ".png".into());
	let safe_ext = if matches!(ext.as_str(), ".png" | ".jpg" | ".jpeg" | ".webp" | ".gif") {
		ext
	} else {
		".png".into()
	};
	for old in ["icon.png", "icon.jpg", "icon.jpeg", "icon.webp", "icon.gif"] {
		let p = instance_dir.join(old);
		if p.exists() {
			let _ = fs::remove_file(&p);
		}
	}
	if safe_ext != ".gif"
		&& let Ok(img) = image::open(source_path)
	{
		let thumb = img.thumbnail(256, 256);
		let dest = instance_dir.join("icon.png");
		if thumb.save_with_format(&dest, ImageFormat::Png).is_ok() {
			return Ok("icon.png".into());
		}
	}
	let file_name = format!("icon{safe_ext}");
	fs::copy(source_path, instance_dir.join(&file_name)).map_err(|e| e.to_string())?;
	Ok(file_name)
}

pub fn icon_file_to_data_url(path: &Path) -> Option<String> {
	let bytes = fs::read(path).ok()?;
	let ext = path
		.extension()
		.and_then(|s| s.to_str())
		.unwrap_or("png")
		.to_lowercase();
	let mime = match ext.as_str() {
		"png" => "image/png",
		"webp" => "image/webp",
		"gif" => "image/gif",
		_ => "image/jpeg",
	};
	Some(format!("data:{mime};base64,{}", BASE64.encode(bytes)))
}

pub fn resolve_instance_dir(
	instances_root: &Path,
	name: &str,
	project_id: Option<u64>,
	file_id: Option<u64>,
) -> Result<(String, PathBuf), String> {
	fs::create_dir_all(instances_root).map_err(|e| e.to_string())?;
	let base = safe_name(name);
	let candidates = match (project_id, file_id) {
		(Some(pid), Some(fid)) => vec![
			base.clone(),
			format!("{base}-{pid}"),
			format!("{base}-{pid}-{fid}"),
		],
		_ => vec![base.clone()],
	};
	for cand in candidates {
		let dir = instances_root.join(&cand);
		if !dir.exists() {
			return Ok((cand, dir));
		}
		if let (Some(pid), Some(fid)) = (project_id, file_id)
			&& let Ok(raw) = fs::read_to_string(dir.join(INSTANCE_META_FILE))
			&& let Ok(existing) = serde_json::from_str::<Value>(&raw)
			&& existing.get("projectId").and_then(|v| v.as_u64()) == Some(pid)
			&& existing.get("fileId").and_then(|v| v.as_u64()) == Some(fid)
		{
			return Ok((cand, dir));
		}
	}
	let mut suffix = 2u32;
	loop {
		let id = match (project_id, file_id) {
			(Some(pid), Some(fid)) => format!("{base}-{pid}-{fid}-{suffix}"),
			_ => format!("{base}-{suffix}"),
		};
		let dir = instances_root.join(&id);
		if !dir.exists() {
			return Ok((id, dir));
		}
		suffix += 1;
	}
}

pub fn write_instance_meta(
	instance_dir: &Path,
	meta: &InstalledInstanceMeta,
) -> Result<(), String> {
	let json = serde_json::to_string_pretty(meta).map_err(|e| e.to_string())?;
	atomic_write_string(&instance_dir.join(INSTANCE_META_FILE), &json, false)
}

pub fn read_mods_meta_cache(instance_dir: &Path) -> ModMetaCache {
	fs::read_to_string(instance_dir.join(MODS_META_FILE))
		.ok()
		.and_then(|s| serde_json::from_str(&s).ok())
		.unwrap_or_default()
}

pub fn write_mods_meta_cache(instance_dir: &Path, cache: &ModMetaCache) -> Result<(), String> {
	let json = serde_json::to_string_pretty(cache).map_err(|e| e.to_string())?;
	atomic_write_string(&instance_dir.join(MODS_META_FILE), &json, false)
}

fn count_mods_in_instance(instance_dir: &Path) -> (u64, u64) {
	let Ok(rd) = fs::read_dir(instance_dir.join("mods")) else {
		return (0, 0);
	};
	let mut total = 0u64;
	let mut enabled = 0u64;
	for entry in rd.flatten() {
		let name = entry.file_name().to_string_lossy().to_lowercase();
		if name.ends_with(".jar") {
			total += 1;
			enabled += 1;
		} else if name.ends_with(".jar.disabled") {
			total += 1;
		}
	}
	(total, enabled)
}

pub fn ensure_profile_meta(
	state: &AppState,
	dir_name: &str,
	dir_path: &Path,
) -> InstalledInstanceMeta {
	let meta_path = dir_path.join(INSTANCE_META_FILE);
	if let Ok(raw) = fs::read_to_string(&meta_path)
		&& let Ok(mut parsed) = serde_json::from_str::<InstalledInstanceMeta>(&raw)
	{
		if dir_path.join("mods").exists() {
			let (total, enabled) = count_mods_in_instance(dir_path);
			parsed.mods_installed = enabled;
			if parsed.source == "custom" {
				parsed.mods_total = total;
			}
		}
		return parsed;
	}
	let user_cfg = state.read_settings();
	let (total, enabled) = count_mods_in_instance(dir_path);
	let manifest: Option<Value> = fs::read_to_string(dir_path.join("manifest.json"))
		.ok()
		.and_then(|s| serde_json::from_str(&s).ok());
	let name = manifest
		.as_ref()
		.and_then(|m| m.get("name"))
		.and_then(|v| v.as_str())
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.unwrap_or(dir_name)
		.to_string();
	let version = manifest
		.as_ref()
		.and_then(|m| m.get("version"))
		.and_then(|v| v.as_str())
		.unwrap_or("1.0.0")
		.to_string();
	let author = manifest
		.as_ref()
		.and_then(|m| m.get("author"))
		.and_then(|v| v.as_str())
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.unwrap_or(&user_cfg.player_name)
		.to_string();
	let mc_ver = manifest
		.as_ref()
		.and_then(|m| m.get("minecraft"))
		.and_then(|mc| mc.get("version"))
		.and_then(|v| v.as_str())
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.unwrap_or("1.20.1")
		.to_string();
	let loaders: Vec<ModLoaderRef> = manifest
		.as_ref()
		.and_then(|m| m.get("minecraft"))
		.and_then(|mc| mc.get("modLoaders"))
		.and_then(|v| serde_json::from_value(v.clone()).ok())
		.unwrap_or_default();
	let synth = InstalledInstanceMeta {
		id: dir_name.to_string(),
		name,
		version,
		author,
		minecraft_version: mc_ver,
		mod_loaders: loaders,
		source: if manifest.is_some() {
			"curseforge"
		} else {
			"custom"
		}
		.into(),
		installed_at: Utc::now().to_rfc3339(),
		status: "ready".into(),
		mods_total: total,
		mods_installed: enabled,
		ram_mb: Some(user_cfg.default_ram_mb),
		..Default::default()
	};
	let _ = write_instance_meta(dir_path, &synth);
	synth
}

#[allow(clippy::too_many_arguments)]
pub fn build_instance_summary(
	state: &AppState,
	dir_name: &str,
	dir_path: &Path,
	running_set: &HashSet<String>,
	_javas: &[JavaRuntimeInfo],
	loaders: &[InstalledLoaderInfo],
	omit_description: bool,
) -> InstalledInstance {
	let data_dir = state.data_dir();
	let mut meta = ensure_profile_meta(state, dir_name, dir_path);
	let icon_data_url = resolve_instance_icon_url(dir_path, &meta);
	let primary = meta
		.mod_loaders
		.iter()
		.find(|l| l.primary == Some(true))
		.or_else(|| meta.mod_loaders.first());
	let (loader_type, loader_ver) = parse_mod_loader_id(primary.map(|l| l.id.as_str()));
	let req_java = get_required_java_for_mc(&meta.minecraft_version);
	let custom_javas = state.read_settings().custom_java_paths;
	let java_installed = resolve_java_for_major(&data_dir, req_java, Some(&custom_javas)).is_some();
	let matched = find_matching_installed_loader(
		&data_dir,
		&meta.minecraft_version,
		loader_type,
		loader_ver.as_deref(),
		Some(loaders),
	);
	let status = RuntimeStatus {
		required_java_major: req_java,
		java_installed,
		loader_type,
		loader_version: loader_ver.filter(|v| v != "latest"),
		loader_installed: matched.is_some(),
	};
	let display_name = meta.name.clone();
	if omit_description {
		meta.description = None;
	}
	InstalledInstance {
		id: dir_name.to_string(),
		name: display_name,
		path: dir_path.to_string_lossy().into_owned(),
		icon_data_url,
		meta,
		runtime_status: status,
		running: running_set.contains(dir_name),
	}
}

fn read_zip_entry_bytes(archive: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Option<Vec<u8>> {
	let mut entry = archive.by_name(name).ok()?;
	if entry.is_dir() {
		return None;
	}
	let size = entry.size();
	if size == 0 || size > 2 * 1024 * 1024 {
		return None;
	}
	let mut buf = Vec::with_capacity(size as usize);
	std::io::Read::read_to_end(&mut entry, &mut buf).ok()?;
	if buf.is_empty() { None } else { Some(buf) }
}

fn bytes_to_image_data_url(bytes: &[u8], path_hint: &str) -> Option<String> {
	let lower = path_hint.to_lowercase();
	let mime = if lower.ends_with(".png") {
		"image/png"
	} else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
		"image/jpeg"
	} else if lower.ends_with(".webp") {
		"image/webp"
	} else if lower.ends_with(".gif") {
		"image/gif"
	} else if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
		"image/png"
	} else if bytes.len() >= 3 && &bytes[..3] == b"\xff\xd8\xff" {
		"image/jpeg"
	} else {
		"image/png"
	};
	Some(format!("data:{mime};base64,{}", BASE64.encode(bytes)))
}

fn extract_mod_icon_from_jar(jar_path: &Path) -> Option<String> {
	let file = std::fs::File::open(jar_path).ok()?;
	let mut archive = zip::ZipArchive::new(file).ok()?;

	let mut candidates: Vec<String> = Vec::new();

	for meta_name in ["fabric.mod.json", "quilt.mod.json"] {
		if let Some(bytes) = read_zip_entry_bytes(&mut archive, meta_name)
			&& let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes)
		{
			if let Some(icon) = val.get("icon").and_then(|v| v.as_str()) {
				let icon = icon.trim().trim_start_matches('/');
				if !icon.is_empty() {
					candidates.push(icon.to_string());
				}
			} else if let Some(obj) = val.get("icon").and_then(|v| v.as_object()) {
				let mut best: Option<(u32, String)> = None;
				for (k, v) in obj {
					let size = k.parse::<u32>().unwrap_or(0);
					if let Some(path) = v.as_str() {
						let path = path.trim().trim_start_matches('/').to_string();
						if path.is_empty() {
							continue;
						}
						if best.as_ref().map(|(s, _)| *s).unwrap_or(0) <= size {
							best = Some((size, path));
						}
					}
				}
				if let Some((_, path)) = best {
					candidates.push(path);
				}
			}
		}
	}

	if let Some(bytes) = read_zip_entry_bytes(&mut archive, "META-INF/mods.toml")
		&& let Ok(text) = String::from_utf8(bytes)
	{
		for line in text.lines() {
			let line = line.trim();
			let lower = line.to_lowercase();
			if lower.starts_with("logofile")
				&& let Some(rest) = line.split_once('=').map(|(_, r)| r.trim())
			{
				let val = rest.trim_matches('"').trim_matches('\'').trim();
				if !val.is_empty() {
					candidates.push(val.trim_start_matches('/').to_string());
				}
			}
		}
	}

	for name in [
		"icon.png",
		"logo.png",
		"pack.png",
		"mod_logo.png",
		"assets/icon.png",
		"META-INF/logo.png",
		"META-INF/icon.png",
	] {
		candidates.push(name.to_string());
	}

	let mut tried = std::collections::HashSet::new();
	for cand in candidates {
		let key = cand.replace('\\', "/");
		if !tried.insert(key.to_lowercase()) {
			continue;
		}
		if let Some(bytes) = read_zip_entry_bytes(&mut archive, &key)
			&& let Some(url) = bytes_to_image_data_url(&bytes, &key)
		{
			return Some(url);
		}
		let want = key.rsplit('/').next().unwrap_or(key.as_str()).to_lowercase();
		for i in 0..archive.len() {
			let Ok(entry) = archive.by_index(i) else {
				continue;
			};
			let name = entry.name().replace('\\', "/");
			let file_name = name
				.rsplit('/')
				.next()
				.unwrap_or(name.as_str())
				.to_lowercase();
			if file_name != want {
				continue;
			}
			drop(entry);
			if let Some(bytes) = read_zip_entry_bytes(&mut archive, &name)
				&& let Some(url) = bytes_to_image_data_url(&bytes, &name)
			{
				return Some(url);
			}
		}
	}
	None
}

pub fn list_instance_mods(instance_dir: &Path) -> Vec<ProfileModItem> {
	let Ok(rd) = fs::read_dir(instance_dir.join("mods")) else {
		return Vec::new();
	};
	let cache = read_mods_meta_cache(instance_dir);
	let mut list = Vec::new();
	for entry in rd.flatten() {
		let Ok(ft) = entry.file_type() else { continue };
		if !ft.is_file() {
			continue;
		}
		let file_name = entry.file_name().to_string_lossy().into_owned();
		let lower = file_name.to_lowercase();
		let enabled = lower.ends_with(".jar");
		let disabled = lower.ends_with(".jar.disabled");
		if !enabled && !disabled {
			continue;
		}
		let Ok(st) = entry.metadata() else { continue };
		let base_name = if disabled {
			file_name[..file_name.len() - ".disabled".len()].to_string()
		} else {
			file_name.clone()
		};
		let cached = cache.get(&base_name).or_else(|| cache.get(&file_name));
		let mut logo_url = cached.and_then(|c| c.logo_url.clone());
		if logo_url.as_deref().map(|s| s.trim().is_empty()).unwrap_or(true) {
			logo_url = extract_mod_icon_from_jar(&entry.path());
		}
		list.push(ProfileModItem {
			provider: cached.and_then(|c| c.provider.clone()),
			modrinth_project_id: cached.and_then(|c| c.modrinth_project_id.clone()),
			modrinth_version_id: cached.and_then(|c| c.modrinth_version_id.clone()),
			sha1: cached.and_then(|c| c.sha1.clone()),
			latest_provider: None,
			latest_version_id: None,
			file_name,
			base_name,
			enabled,
			size_bytes: st.len(),
			modified_at: format_modified_iso(&st),
			fingerprint: cached.and_then(|c| c.fingerprint),
			mod_id: cached.and_then(|c| c.mod_id),
			file_id: cached.and_then(|c| c.file_id),
			mod_name: cached.and_then(|c| c.mod_name.clone()),
			author: cached.and_then(|c| c.author.clone()),
			summary: cached.and_then(|c| c.summary.clone()),
			logo_url,
			website_url: cached.and_then(|c| c.website_url.clone()),
			display_name: cached.and_then(|c| c.display_name.clone()),
			file_date: cached.and_then(|c| c.file_date.clone()),
			update_available: None,
			latest_file_id: None,
			latest_file_name: None,
			latest_display_name: None,
			latest_download_url: None,
			available_updates: Vec::new(),
		});
	}
	list.sort_by(|a, b| {
		a.mod_name
			.as_deref()
			.unwrap_or(&a.base_name)
			.to_lowercase()
			.cmp(&b.mod_name.as_deref().unwrap_or(&b.base_name).to_lowercase())
	});
	list
}

fn asset_pack_icon_data_url(path: &Path, is_directory: bool) -> Option<String> {
	const MAX_ICON_BYTES: u64 = 2 * 1024 * 1024;
	if is_directory {
		for name in ["pack.png", "pack.jpg", "pack.jpeg"] {
			let candidate = path.join(name);
			if candidate.is_file()
				&& let Ok(st) = fs::metadata(&candidate)
				&& st.len() > 0
				&& st.len() <= MAX_ICON_BYTES
			{
				return icon_file_to_data_url(&candidate);
			}
		}
		return None;
	}
	let file = fs::File::open(path).ok()?;
	let mut archive = zip::ZipArchive::new(file).ok()?;
	let mut best: Option<(usize, String)> = None;
	for i in 0..archive.len() {
		let Ok(mut entry) = archive.by_index(i) else {
			continue;
		};
		if entry.is_dir() {
			continue;
		}
		let name = entry.name().replace('\\', "/");
		let lower = name.to_lowercase();
		let file_name = lower.rsplit('/').next().unwrap_or(lower.as_str());
		let depth = lower.matches('/').count();
		if file_name != "pack.png" && file_name != "pack.jpg" && file_name != "pack.jpeg" {
			continue;
		}
		let score = depth;
		if best.as_ref().map(|(s, _)| *s).unwrap_or(usize::MAX) < score {
			continue;
		}
		let size = entry.size();
		if size == 0 || size > MAX_ICON_BYTES {
			continue;
		}
		let mut buf = Vec::with_capacity(size as usize);
		if std::io::Read::read_to_end(&mut entry, &mut buf).is_err() {
			continue;
		}
		if buf.is_empty() {
			continue;
		}
		let mime = if file_name.ends_with(".png") {
			"image/png"
		} else {
			"image/jpeg"
		};
		let data = format!("data:{mime};base64,{}", BASE64.encode(&buf));
		best = Some((score, data));
		if score == 0 {
			break;
		}
	}
	best.map(|(_, d)| d)
}

pub fn list_instance_assets(instance_dir: &Path, folder: &str) -> Vec<ProfileAssetItem> {
	let Ok(rd) = fs::read_dir(instance_dir.join(folder)) else {
		return Vec::new();
	};
	let mut list = Vec::new();
	for entry in rd.flatten() {
		let Ok(ft) = entry.file_type() else { continue };
		let Ok(st) = entry.metadata() else { continue };
		let file_name = entry.file_name().to_string_lossy().into_owned();
		let path = entry.path();
		if ft.is_dir() {
			let icon = asset_pack_icon_data_url(&path, true);
			list.push(ProfileAssetItem {
				name: file_name.clone(),
				file_name,
				enabled: true,
				is_directory: true,
				size_bytes: 0,
				modified_at: format_modified_iso(&st),
				icon_data_url: icon,
			});
		} else if ft.is_file() {
			let lower = file_name.to_lowercase();
			let enabled = lower.ends_with(".zip");
			let disabled = lower.ends_with(".zip.disabled");
			if !enabled && !disabled {
				continue;
			}
			let base = if enabled {
				file_name.as_str()
			} else {
				&file_name[..file_name.len() - ".disabled".len()]
			};
			let name = base
				.strip_suffix(".zip")
				.or_else(|| base.strip_suffix(".ZIP"))
				.unwrap_or(base)
				.to_string();
			let icon = asset_pack_icon_data_url(&path, false);
			list.push(ProfileAssetItem {
				name,
				file_name,
				enabled,
				is_directory: false,
				size_bytes: st.len(),
				modified_at: format_modified_iso(&st),
				icon_data_url: icon,
			});
		}
	}
	list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
	list
}

fn extract_cf_hashes(file_val: &Value) -> Option<Vec<CurseForgeHash>> {
	file_val
		.get("hashes")
		.and_then(|v| serde_json::from_value(v.clone()).ok())
}

fn sort_cf_files_best_first(files: &mut [Value]) {
	files.sort_by(|a, b| {
		let rel_a = a.get("releaseType").and_then(|v| v.as_u64()).unwrap_or(3) == 1;
		let rel_b = b.get("releaseType").and_then(|v| v.as_u64()).unwrap_or(3) == 1;
		if rel_a != rel_b {
			return if rel_a {
				std::cmp::Ordering::Less
			} else {
				std::cmp::Ordering::Greater
			};
		}
		let da = a.get("fileDate").and_then(|v| v.as_str()).unwrap_or("");
		let db = b.get("fileDate").and_then(|v| v.as_str()).unwrap_or("");
		let ord = db.cmp(da);
		if ord != std::cmp::Ordering::Equal {
			return ord;
		}
		b.get("id")
			.and_then(|v| v.as_u64())
			.unwrap_or(0)
			.cmp(&a.get("id").and_then(|v| v.as_u64()).unwrap_or(0))
	});
}

pub async fn identify_mods_by_fingerprint(
	http: &Client,
	cf_key: &str,
	instance_dir: &Path,
	cancel: &CancellationToken,
) -> Result<Vec<ProfileModItem>, AppError> {
	let mods_dir = instance_dir.join("mods");
	if !mods_dir.exists() {
		return Ok(Vec::new());
	}
	let mut mods = list_instance_mods(instance_dir);
	let mut cache = read_mods_meta_cache(instance_dir);
	let mut fp_to_indices: HashMap<u32, Vec<usize>> = HashMap::new();
	let mut fps: Vec<u32> = Vec::new();

	for (idx, m) in mods.iter_mut().enumerate() {
		let identified_cf =
			m.mod_id.is_some() && m.file_id.is_some() && m.mod_name.is_some() && m.file_date.is_some();
		let identified_mr = m.modrinth_project_id.is_some() && m.mod_name.is_some();
		if identified_cf || identified_mr {
			continue;
		}
		let full_path = mods_dir.join(&m.file_name);
		let Ok(st) = fs::metadata(&full_path) else {
			continue;
		};
		let mtime = file_mtime_ms(&st);
		let fp_opt = if let Some(c) = cache.get(&m.base_name)
			&& let Some(fp) = c.fingerprint
			&& c.size_bytes == Some(st.len())
			&& c.mtime_ms == Some(mtime)
		{
			Some(fp)
		} else {
			let p_clone = full_path.clone();
			tokio::task::spawn_blocking(move || compute_cf_fingerprint_from_file(&p_clone))
				.await
				.ok()
				.and_then(|r| r.ok())
		};
		if let Some(fp) = fp_opt {
			let rec = cache.entry(m.base_name.clone()).or_default();
			rec.fingerprint = Some(fp);
			rec.size_bytes = Some(st.len());
			rec.mtime_ms = Some(mtime);
			m.fingerprint = Some(fp);
			fp_to_indices.entry(fp).or_default().push(idx);
			fps.push(fp);
		}
	}

	let mut seen = HashSet::new();
	let unique_fps: Vec<u32> = fps.into_iter().filter(|fp| seen.insert(*fp)).collect();
	let mut matched_mod_ids: Vec<u64> = Vec::new();

	if !cf_key.is_empty() {
		let fp_url = format!("{CF_API}/fingerprints/{GAME_ID}");
		for chunk in unique_fps.chunks(100) {
			let body = json!({ "fingerprints": chunk });
			if let Ok(res) = request_json(http, &fp_url, cf_key, Method::POST, Some(&body), cancel).await
				&& let Some(exact) = res
					.get("data")
					.and_then(|d| d.get("exactMatches"))
					.and_then(|v| v.as_array())
			{
				for em in exact {
					let Some(file) = em.get("file") else { continue };
					let mod_id = em
						.get("id")
						.or_else(|| file.get("modId"))
						.and_then(|v| v.as_u64())
						.unwrap_or(0);
					let file_id = file.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
					let match_fp = file
						.get("fileFingerprint")
						.and_then(|v| v.as_u64())
						.unwrap_or(0) as u32;
					if mod_id == 0 || file_id == 0 {
						continue;
					}
					matched_mod_ids.push(mod_id);
					let disp = file
						.get("displayName")
						.or_else(|| file.get("fileName"))
						.and_then(|v| v.as_str())
						.map(String::from);
					let fdate = file
						.get("fileDate")
						.and_then(|v| v.as_str())
						.map(String::from);
					if let Some(indices) = fp_to_indices.get(&match_fp) {
						for &i in indices {
							mods[i].mod_id = Some(mod_id);
							mods[i].file_id = Some(file_id);
							mods[i].display_name = disp.clone();
							mods[i].file_date = fdate.clone();
							let rec = cache.entry(mods[i].base_name.clone()).or_default();
							rec.provider = Some("curseforge".into());
							rec.mod_id = Some(mod_id);
							rec.file_id = Some(file_id);
							rec.display_name = disp.clone();
							rec.file_date = fdate.clone();
						}
					}
				}
			}
		}
		for m in &mods {
			if let Some(mid) = m.mod_id
				&& (m.mod_name.is_none() || m.logo_url.is_none())
			{
				matched_mod_ids.push(mid);
			}
		}
		if !matched_mod_ids.is_empty() {
			let meta_map =
				resolve_project_metadata_map(http, cf_key, &matched_mod_ids, cancel).await?;
			for m in &mut mods {
				if let Some(mid) = m.mod_id
					&& let Some(info) = meta_map.get(&mid)
				{
					if info.name.is_some() {
						m.mod_name = info.name.clone();
					}
					if info.author.is_some() {
						m.author = info.author.clone();
					}
					if info.summary.is_some() {
						m.summary = info.summary.clone();
					}
					if info.logo_url.is_some() {
						m.logo_url = info.logo_url.clone();
					}
					if info.website_url.is_some() {
						m.website_url = info.website_url.clone();
					}
					let rec = cache.entry(m.base_name.clone()).or_default();
					rec.provider = Some("curseforge".into());
					rec.mod_id = Some(mid);
					rec.mod_name = m.mod_name.clone();
					rec.author = m.author.clone();
					rec.summary = m.summary.clone();
					rec.logo_url = m.logo_url.clone();
					rec.website_url = m.website_url.clone();
					rec.display_name = m.display_name.clone();
					rec.file_date = m.file_date.clone();
				}
			}
		}
	}

	let mr_missing_ids: Vec<String> = mods
		.iter()
		.filter(|m| m.provider.as_deref() == Some("modrinth") && m.mod_name.is_none())
		.filter_map(|m| m.modrinth_project_id.clone())
		.collect();
	if !mr_missing_ids.is_empty() {
		let projs = get_modrinth_projects_batch(http, &mr_missing_ids, cancel).await;
		for m in &mods {
			if let Some(pid) = &m.modrinth_project_id
				&& m.mod_name.is_none()
				&& let Some(p) = projs.get(pid)
			{
				let slug = p.get("slug").and_then(|v| v.as_str()).unwrap_or(pid);
				let rec = cache.entry(m.base_name.clone()).or_default();
				rec.mod_name = p.get("title").and_then(|v| v.as_str()).map(String::from);
				rec.summary = p
					.get("description")
					.and_then(|v| v.as_str())
					.map(String::from);
				rec.logo_url = p.get("icon_url").and_then(|v| v.as_str()).map(String::from);
				rec.website_url = Some(format!("https://modrinth.com/mod/{slug}"));
			}
		}
	}

	let still_unknown: Vec<(String, String)> = mods
		.iter()
		.filter(|m| m.mod_id.is_none() && m.modrinth_project_id.is_none())
		.map(|m| (m.base_name.clone(), m.file_name.clone()))
		.collect();
	if !still_unknown.is_empty() {
		let mut sha_by_base = HashMap::new();
		let mut sha_list = Vec::new();
		for (base_name, file_name) in &still_unknown {
			let full_path = mods_dir.join(file_name);
			let Ok(st) = fs::metadata(&full_path) else {
				continue;
			};
			let mtime = file_mtime_ms(&st);
			let sha_opt = if let Some(c) = cache.get(base_name)
				&& let Some(ref s) = c.sha1
				&& c.size_bytes == Some(st.len())
				&& c.mtime_ms == Some(mtime)
			{
				Some(s.clone())
			} else {
				let p_clone = full_path.clone();
				tokio::task::spawn_blocking(move || hash_file_sync(&p_clone, HashAlgo::Sha1))
					.await
					.ok()
					.and_then(|r| r.ok())
			};
			if let Some(sha1) = sha_opt {
				let rec = cache.entry(base_name.clone()).or_default();
				rec.sha1 = Some(sha1.clone());
				rec.size_bytes = Some(st.len());
				rec.mtime_ms = Some(mtime);
				sha_by_base.insert(base_name.clone(), sha1.clone());
				sha_list.push(sha1);
			}
		}
		if !sha_list.is_empty() {
			let mr_map = lookup_modrinth_by_sha1(http, &sha_list, cancel).await;
			let proj_ids: Vec<String> = mr_map
				.values()
				.filter_map(|v| {
					v.get("project_id")
						.and_then(|x| x.as_str())
						.map(String::from)
				})
				.collect();
			let projs = get_modrinth_projects_batch(http, &proj_ids, cancel).await;
			for (base_name, _) in &still_unknown {
				let Some(sha1) = sha_by_base.get(base_name) else {
					continue;
				};
				let Some(ver) = mr_map.get(sha1) else {
					continue;
				};
				let (Some(pid), Some(vid)) = (
					ver.get("project_id").and_then(|v| v.as_str()),
					ver.get("id").and_then(|v| v.as_str()),
				) else {
					continue;
				};
				let proj = projs.get(pid);
				let slug = proj
					.and_then(|p| p.get("slug"))
					.and_then(|v| v.as_str())
					.unwrap_or(pid);
				let rec = cache.entry(base_name.clone()).or_default();
				rec.provider = Some("modrinth".into());
				rec.modrinth_project_id = Some(pid.to_string());
				rec.modrinth_version_id = Some(vid.to_string());
				rec.sha1 = Some(sha1.clone());
				rec.mod_name = proj
					.and_then(|p| p.get("title"))
					.or_else(|| ver.get("name"))
					.and_then(|v| v.as_str())
					.map(String::from);
				rec.summary = proj
					.and_then(|p| p.get("description"))
					.and_then(|v| v.as_str())
					.map(String::from);
				rec.logo_url = proj
					.and_then(|p| p.get("icon_url"))
					.and_then(|v| v.as_str())
					.map(String::from);
				rec.website_url = Some(format!("https://modrinth.com/mod/{slug}"));
				rec.display_name = ver
					.get("name")
					.or_else(|| ver.get("version_number"))
					.and_then(|v| v.as_str())
					.map(String::from);
				rec.file_date = ver
					.get("date_published")
					.and_then(|v| v.as_str())
					.map(String::from);
			}
		}
	}

	let _ = write_mods_meta_cache(instance_dir, &cache);
	Ok(list_instance_mods(instance_dir))
}

pub struct ModpackInstallInfo {
	pub task_id: Option<String>,
	pub project_name: String,
	pub project_id: Option<u64>,
	pub file_id: Option<u64>,
	pub file_name: Option<String>,
	pub version_hint: Option<String>,
	pub logo_url: Option<String>,
	pub website_url: Option<String>,
	pub summary: Option<String>,
	pub description: Option<String>,
}

pub async fn install_modrinth_modpack_from_archive(
	state: &AppState,
	archive_path: &Path,
	task_id: Option<String>,
	emit: &InstallProgressEmit,
	cancel: &CancellationToken,
) -> Result<InstallModpackResult, AppError> {
	emit(InstallProgress {
		task_id: task_id.clone(),
		project_id: 0,
		file_id: 0,
		stage: "manifest".into(),
		message: "Читаем modrinth.index.json...".into(),
		completed: None,
		total: None,
	});
	let arch_c = archive_path.to_path_buf();
	let mr_index = tokio::task::spawn_blocking(move || read_mrpack_index(&arch_c))
		.await
		.map_err(|e| AppError::Other(e.to_string()))?
		.map_err(AppError::Other)?;
	let (instance_id, instance_dir) =
		resolve_instance_dir(&state.instances_dir(), &mr_index.name, None, None)
			.map_err(AppError::Other)?;
	let existed_before = instance_dir.exists();

	let res: Result<InstallModpackResult, AppError> = async {
		fs::create_dir_all(instance_dir.join("mods"))?;
		fs::create_dir_all(instance_dir.join("resourcepacks"))?;
		fs::create_dir_all(instance_dir.join("shaderpacks"))?;
		emit(InstallProgress {
			task_id: task_id.clone(),
			project_id: 0,
			file_id: 0,
			stage: "overrides".into(),
			message: "Распаковываем overrides...".into(),
			completed: None,
			total: None,
		});
		let arch_ov = archive_path.to_path_buf();
		let inst_ov = instance_dir.clone();
		let overrides_extracted =
			tokio::task::spawn_blocking(move || extract_mrpack_overrides(&arch_ov, &inst_ov))
				.await
				.map_err(|e| AppError::Other(e.to_string()))?
				.map_err(AppError::Other)?;
		let total_files = mr_index
			.files
			.iter()
			.filter(|f| f.env.as_ref().and_then(|e| e.client.as_deref()) != Some("unsupported"))
			.count() as u64;
		let concurrency = state.read_settings().download_concurrency as usize;
		let emit_c = emit.clone();
		let tid_c = task_id.clone();
		let dl_report = download_mrpack_files(
			&state.http,
			&mr_index,
			&instance_dir,
			concurrency,
			cancel,
			Arc::new(move |done, tot| {
				emit_c(InstallProgress {
					task_id: tid_c.clone(),
					project_id: 0,
					file_id: 0,
					stage: "mods".into(),
					message: format!("Загружаем файлы сборки ({done}/{tot})..."),
					completed: Some(done),
					total: Some(tot),
				});
			}),
		)
		.await?;

		let sha_list: Vec<String> = dl_report.sha1_to_file.keys().cloned().collect();
		if !sha_list.is_empty() {
			let ver_map = lookup_modrinth_by_sha1(&state.http, &sha_list, cancel).await;
			let pids: Vec<String> = ver_map
				.values()
				.filter_map(|v| {
					v.get("project_id")
						.and_then(|x| x.as_str())
						.map(String::from)
				})
				.collect();
			let projs = get_modrinth_projects_batch(&state.http, &pids, cancel).await;
			let mut cache = read_mods_meta_cache(&instance_dir);
			for (sha, file_name) in &dl_report.sha1_to_file {
				if let Some(v) = ver_map.get(sha)
					&& let Some(pid) = v.get("project_id").and_then(|x| x.as_str())
				{
					let proj = projs.get(pid);
					let slug = proj
						.and_then(|p| p.get("slug"))
						.and_then(|x| x.as_str())
						.unwrap_or(pid);
					cache.insert(
						file_name.clone(),
						ModMetaRecord {
							provider: Some("modrinth".into()),
							modrinth_project_id: Some(pid.to_string()),
							modrinth_version_id: v
								.get("id")
								.and_then(|x| x.as_str())
								.map(String::from),
							sha1: Some(sha.clone()),
							mod_name: proj
								.and_then(|p| p.get("title"))
								.or_else(|| v.get("name"))
								.and_then(|x| x.as_str())
								.map(String::from),
							summary: proj
								.and_then(|p| p.get("description"))
								.and_then(|x| x.as_str())
								.map(String::from),
							logo_url: proj
								.and_then(|p| p.get("icon_url"))
								.and_then(|x| x.as_str())
								.map(String::from),
							website_url: Some(format!("https://modrinth.com/mod/{slug}")),
							display_name: v
								.get("name")
								.or_else(|| v.get("version_number"))
								.and_then(|x| x.as_str())
								.map(String::from),
							file_date: v
								.get("date_published")
								.and_then(|x| x.as_str())
								.map(String::from),
							..Default::default()
						},
					);
				}
			}
			let _ = write_mods_meta_cache(&instance_dir, &cache);
		}

		let meta = InstalledInstanceMeta {
			id: instance_id,
			name: mr_index.name,
			version: mr_index.version_id.unwrap_or_else(|| "1.0.0".into()),
			author: "Modrinth".into(),
			minecraft_version: mr_index
				.dependencies
				.get("minecraft")
				.cloned()
				.unwrap_or_else(|| "1.20.1".into()),
			mod_loaders: extract_mrpack_loaders(&mr_index.dependencies),
			source: "modrinth".into(),
			file_name: Some(
				archive_path
					.file_name()
					.unwrap_or_default()
					.to_string_lossy()
					.into_owned(),
			),
			installed_at: Utc::now().to_rfc3339(),
			status: if dl_report.failed.is_empty() {
				"ready"
			} else {
				"partial"
			}
			.into(),
			mods_total: total_files,
			mods_installed: dl_report.installed,
			overrides_extracted,
			failed_files: dl_report
				.failed
				.into_iter()
				.enumerate()
				.map(|(idx, (p, reason))| FailedModFile {
					project_id: (idx + 1) as u64,
					file_id: (idx + 1) as u64,
					file_name: Some(p),
					reason,
				})
				.collect(),
			summary: mr_index.summary,
			..Default::default()
		};
		write_instance_meta(&instance_dir, &meta).map_err(AppError::Other)?;
		emit(InstallProgress {
			task_id,
			project_id: 0,
			file_id: 0,
			stage: "done".into(),
			message: "Сборка Modrinth установлена.".into(),
			completed: Some(total_files),
			total: Some(total_files),
		});
		Ok(InstallModpackResult {
			path: instance_dir.to_string_lossy().into_owned(),
			meta,
		})
	}
	.await;

	if res.is_err() && !existed_before && !instance_dir.join(INSTANCE_META_FILE).exists() {
		let _ = fs::remove_dir_all(&instance_dir);
	}
	res
}

pub async fn install_modpack_from_archive(
	state: &AppState,
	archive_path: &Path,
	manifest: ModpackManifest,
	pack_info: ModpackInstallInfo,
	emit: &InstallProgressEmit,
	cancel: &CancellationToken,
) -> Result<InstallModpackResult, AppError> {
	let cf_key = crate::config::curseforge_api_key();
	let concurrency = state.read_settings().download_concurrency as usize;
	let pid = pack_info.project_id.unwrap_or(0);
	let fid = pack_info.file_id.unwrap_or(0);
	let tid = pack_info.task_id.clone();
	let base_name = if !manifest.name.is_empty() {
		&manifest.name
	} else {
		&pack_info.project_name
	};
	let (instance_id, instance_dir) = resolve_instance_dir(
		&state.instances_dir(),
		base_name,
		pack_info.project_id,
		pack_info.file_id,
	)
	.map_err(AppError::Other)?;
	let existed_before = instance_dir.exists();

	let res: Result<InstallModpackResult, AppError> = async {
		let mods_dir = instance_dir.join("mods");
		fs::create_dir_all(&mods_dir)?;
		fs::create_dir_all(instance_dir.join("resourcepacks"))?;
		fs::create_dir_all(instance_dir.join("shaderpacks"))?;
		emit(InstallProgress {
			task_id: tid.clone(),
			project_id: pid,
			file_id: fid,
			stage: "overrides".into(),
			message: format!("Распаковываем папку {}...", manifest.overrides),
			completed: None,
			total: None,
		});
		let arch_c = archive_path.to_path_buf();
		let ov_c = manifest.overrides.clone();
		let inst_c = instance_dir.clone();
		let overrides_extracted =
			tokio::task::spawn_blocking(move || extract_overrides_from_zip(&arch_c, &ov_c, &inst_c))
				.await
				.map_err(|e| AppError::Other(e.to_string()))?
				.map_err(AppError::Other)?;
		if cancel.is_cancelled() {
			return Err(AppError::Cancelled);
		}
		fs::write(
			instance_dir.join("manifest.json"),
			serde_json::to_string_pretty(&manifest).unwrap_or_default(),
		)?;

		let required: Vec<ManifestModEntry> = manifest
			.files
			.iter()
			.filter(|f| f.required != Some(false))
			.cloned()
			.collect();
		let optional_skipped = (manifest.files.len() - required.len()) as u64;
		let total = required.len() as u64;
		emit(InstallProgress {
			task_id: tid.clone(),
			project_id: pid,
			file_id: fid,
			stage: "mods-meta".into(),
			message: format!("Получаем ссылки на моды ({total})..."),
			completed: Some(0),
			total: Some(total),
		});

		let batch_map = Arc::new(
			resolve_batch_mod_files(&state.http, &cf_key, &required, cancel).await?,
		);
		let restricted = Arc::new(Mutex::new(Vec::<RestrictedModFile>::new()));
		let failed = Arc::new(Mutex::new(Vec::<FailedModFile>::new()));
		let mods_cache = Arc::new(Mutex::new(read_mods_meta_cache(&instance_dir)));
		let mods_installed = Arc::new(AtomicU64::new(0));
		let processed = Arc::new(AtomicU64::new(0));

		let (
			http_c,
			key_c,
			mods_dir_c,
			emit_c,
			tid_c,
			cancel_c,
			batch_c,
			restricted_c,
			failed_c,
			cache_c,
			installed_c,
			processed_c,
		) = (
			state.http.clone(),
			cf_key.clone(),
			mods_dir.clone(),
			emit.clone(),
			tid.clone(),
			cancel.clone(),
			batch_map.clone(),
			restricted.clone(),
			failed.clone(),
			mods_cache.clone(),
			mods_installed.clone(),
			processed.clone(),
		);
		run_pool(required, concurrency, cancel, move |entry, _| {
			let (
				http_c,
				key_c,
				mods_dir_c,
				emit_c,
				tid_c,
				cancel_c,
				batch_c,
				restricted_c,
				failed_c,
				cache_c,
				installed_c,
				processed_c,
			) = (
				http_c.clone(),
				key_c.clone(),
				mods_dir_c.clone(),
				emit_c.clone(),
				tid_c.clone(),
				cancel_c.clone(),
				batch_c.clone(),
				restricted_c.clone(),
				failed_c.clone(),
				cache_c.clone(),
				installed_c.clone(),
				processed_c.clone(),
			);
			async move {
				let map_key = format!("{}:{}", entry.project_id, entry.file_id);
				let mut file_info = batch_c.get(&map_key).cloned();
				if file_info.is_none() {
					let url = format!("{CF_API}/mods/{}/files/{}", entry.project_id, entry.file_id);
					match request_json(&http_c, &url, &key_c, Method::GET, None, &cancel_c).await {
						Ok(r) => file_info = r.get("data").cloned(),
						Err(e) if e.is_cancelled() => return Err(e),
						Err(e) if e.is_forbidden() => {
							if let Ok(mut list) = restricted_c.lock() {
								list.push(RestrictedModFile {
									project_id: entry.project_id,
									file_id: entry.file_id,
									file_name: None,
									display_name: None,
									project_name: None,
									website_url: None,
									reason: "Загрузка через сторонние лаунчеры запрещена автором или CurseForge.".into(),
								});
							}
							let done = processed_c.fetch_add(1, Ordering::Relaxed) + 1;
							emit_c(InstallProgress {
								task_id: tid_c,
								project_id: pid,
								file_id: fid,
								stage: "mods".into(),
								message: format!("Загрузка контента: {done} из {total}"),
								completed: Some(done),
								total: Some(total),
							});
							return Ok(());
						}
						Err(e) => {
							if let Ok(mut list) = failed_c.lock() {
								list.push(FailedModFile {
									project_id: entry.project_id,
									file_id: entry.file_id,
									file_name: None,
									reason: e.to_string(),
								});
							}
							let done = processed_c.fetch_add(1, Ordering::Relaxed) + 1;
							emit_c(InstallProgress {
								task_id: tid_c,
								project_id: pid,
								file_id: fid,
								stage: "mods".into(),
								message: format!("Загрузка контента: {done} из {total}"),
								completed: Some(done),
								total: Some(total),
							});
							return Ok(());
						}
					}
				}
				let Some(fi) = file_info else {
					if let Ok(mut list) = failed_c.lock() {
						list.push(FailedModFile {
							project_id: entry.project_id,
							file_id: entry.file_id,
							file_name: None,
							reason: "Файл не найден в CurseForge API.".into(),
						});
					}
					let done = processed_c.fetch_add(1, Ordering::Relaxed) + 1;
					emit_c(InstallProgress {
						task_id: tid_c,
						project_id: pid,
						file_id: fid,
						stage: "mods".into(),
						message: format!("Загрузка контента: {done} из {total}"),
						completed: Some(done),
						total: Some(total),
					});
					return Ok(());
				};
				let raw_fname = fi
					.get("fileName")
					.and_then(|v| v.as_str())
					.map(String::from)
					.unwrap_or_else(|| format!("mod-{}-{}.jar", entry.project_id, entry.file_id));
				let disp = fi
					.get("displayName")
					.and_then(|v| v.as_str())
					.map(String::from);
				let fdate = fi.get("fileDate").and_then(|v| v.as_str()).map(String::from);
				let avail = fi.get("isAvailable").and_then(|v| v.as_bool()) != Some(false);
				let dl_url = if avail {
					resolve_cf_download_url(
						&http_c,
						&key_c,
						Some(entry.project_id),
						Some(entry.file_id),
						fi.get("downloadUrl").and_then(|v| v.as_str()),
						&cancel_c,
					)
					.await?
				} else {
					String::new()
				};
				if dl_url.is_empty() {
					if let Ok(mut list) = restricted_c.lock() {
						list.push(RestrictedModFile {
							project_id: entry.project_id,
							file_id: entry.file_id,
							file_name: Some(raw_fname),
							display_name: disp,
							project_name: None,
							website_url: None,
							reason: "Автор или CurseForge запретили автоматическую загрузку этого мода.".into(),
						});
					}
				} else {
					let safe_fname = safe_name(
						Path::new(&raw_fname)
							.file_name()
							.and_then(|s| s.to_str())
							.unwrap_or(&raw_fname),
					);
					let target =
						resolve_safe_sub_path(&mods_dir_c, &safe_fname).map_err(AppError::Other)?;
					let hashes = extract_cf_hashes(&fi);
					let ok = if file_matches_hashes(&target, hashes.as_deref()) {
						Ok(())
					} else {
						download_file(&http_c, &dl_url, &target, &key_c, &cancel_c)
							.await
							.map(|_| ())
					};
					match ok {
						Ok(()) => {
							installed_c.fetch_add(1, Ordering::Relaxed);
							if let Ok(mut c) = cache_c.lock() {
								c.insert(
									safe_fname,
									ModMetaRecord {
										provider: Some("curseforge".into()),
										mod_id: Some(entry.project_id),
										file_id: Some(entry.file_id),
										display_name: disp.or(Some(raw_fname)),
										file_date: fdate,
										..Default::default()
									},
								);
							}
						}
						Err(e) if e.is_cancelled() => return Err(e),
						Err(e) if e.is_forbidden() => {
							if let Ok(mut list) = restricted_c.lock() {
								list.push(RestrictedModFile {
									project_id: entry.project_id,
									file_id: entry.file_id,
									file_name: Some(raw_fname),
									display_name: disp,
									project_name: None,
									website_url: None,
									reason: format!("CurseForge запретил скачивание файла ({e})."),
								});
							}
						}
						Err(e) => {
							if let Ok(mut list) = failed_c.lock() {
								list.push(FailedModFile {
									project_id: entry.project_id,
									file_id: entry.file_id,
									file_name: Some(raw_fname),
									reason: e.to_string(),
								});
							}
						}
					}
				}
				let done = processed_c.fetch_add(1, Ordering::Relaxed) + 1;
				emit_c(InstallProgress {
					task_id: tid_c,
					project_id: pid,
					file_id: fid,
					stage: "mods".into(),
					message: format!("Загрузка контента: {done} из {total}"),
					completed: Some(done),
					total: Some(total),
				});
				Ok(())
			}
		})
		.await?;

		let mut restricted_vec = restricted.lock().map(|v| v.clone()).unwrap_or_default();
		let mut failed_vec = failed.lock().map(|v| v.clone()).unwrap_or_default();
		let mut cache_map = mods_cache.lock().map(|m| m.clone()).unwrap_or_default();
		let mut meta_ids: Vec<u64> = cache_map.values().filter_map(|r| r.mod_id).collect();
		meta_ids.extend(restricted_vec.iter().map(|r| r.project_id));
		meta_ids.extend(failed_vec.iter().map(|f| f.project_id));
		let proj_meta: HashMap<u64, CfProjectMeta> = if !meta_ids.is_empty() {
			resolve_project_metadata_map(&state.http, &cf_key, &meta_ids, cancel).await?
		} else {
			HashMap::new()
		};

		for rec in cache_map.values_mut() {
			if let Some(mid) = rec.mod_id
				&& let Some(info) = proj_meta.get(&mid)
			{
				rec.mod_name = info.name.clone();
				rec.author = info.author.clone();
				rec.summary = info.summary.clone();
				rec.logo_url = info.logo_url.clone();
				rec.website_url = info.website_url.clone();
			}
		}
		for rf in &mut restricted_vec {
			if let Some(info) = proj_meta.get(&rf.project_id) {
				rf.project_name = info.name.clone();
				rf.website_url = Some(match &info.website_url {
					Some(u) => format!("{}/files/{}", u.trim_end_matches('/'), rf.file_id),
					None => format!("https://www.curseforge.com/projects/{}", rf.project_id),
				});
			}
		}

		let mut still_missing: Vec<(u64, u64)> = restricted_vec
			.iter()
			.map(|r| (r.project_id, r.file_id))
			.collect();
		still_missing.extend(failed_vec.iter().map(|f| (f.project_id, f.file_id)));
		let rescued_list = Arc::new(Mutex::new(Vec::<ModrinthRescuedFile>::new()));
		if !still_missing.is_empty() {
			let primary = manifest
				.minecraft
				.mod_loaders
				.iter()
				.find(|l| l.primary == Some(true))
				.or_else(|| manifest.minecraft.mod_loaders.first());
			let (loader_type, _) = parse_mod_loader_id(primary.map(|l| l.id.as_str()));
			let mc_ver = manifest.minecraft.version.clone();
			let meta_arc = Arc::new(proj_meta);
			if let Ok(mut g) = mods_cache.lock() {
				*g = cache_map.clone();
			}
			let (
				cache_rescue,
				http_c,
				mods_dir_c,
				rescued_c,
				installed_c,
				emit_c,
				tid_c,
				cancel_c,
			) = (
				mods_cache.clone(),
				state.http.clone(),
				mods_dir.clone(),
				rescued_list.clone(),
				mods_installed.clone(),
				emit.clone(),
				tid.clone(),
				cancel.clone(),
			);
			run_pool(still_missing, concurrency.min(4), cancel, move |(m_pid, m_fid), _| {
				let (
					meta_arc,
					cache_rescue,
					http_c,
					mods_dir_c,
					rescued_c,
					installed_c,
					emit_c,
					tid_c,
					cancel_c,
					mc_ver,
				) = (
					meta_arc.clone(),
					cache_rescue.clone(),
					http_c.clone(),
					mods_dir_c.clone(),
					rescued_c.clone(),
					installed_c.clone(),
					emit_c.clone(),
					tid_c.clone(),
					cancel_c.clone(),
					mc_ver.clone(),
				);
				async move {
					let Some(info) = meta_arc.get(&m_pid) else {
						return Ok(());
					};
					let Some(ref cf_name) = info.name else {
						return Ok(());
					};
					match find_and_download_from_modrinth_fallback(
						&http_c,
						cf_name,
						info.slug.as_deref(),
						"mod",
						Some(&mc_ver),
						Some(loader_type.as_str()),
						&mods_dir_c,
						true,
						&cancel_c,
					)
					.await
					{
						Ok(Some(mr)) => {
							if let Ok(mut c) = cache_rescue.lock() {
								c.insert(
									mr.file_name.clone(),
									ModMetaRecord {
										provider: Some("modrinth".into()),
										modrinth_project_id: Some(mr.project_id.clone()),
										modrinth_version_id: Some(mr.version_id),
										sha1: mr.sha1,
										mod_name: Some(mr.project_title.clone()),
										summary: Some(mr.summary),
										logo_url: mr.icon_url,
										website_url: Some(mr.website_url),
										display_name: Some(mr.project_title.clone()),
										..Default::default()
									},
								);
							}
							installed_c.fetch_add(1, Ordering::Relaxed);
							if let Ok(mut r) = rescued_c.lock() {
								r.push(ModrinthRescuedFile {
									curse_forge_project_id: m_pid,
									curse_forge_file_id: m_fid,
									modrinth_project_id: mr.project_id,
									file_name: mr.file_name,
									title: mr.project_title,
								});
							}
							emit_c(InstallProgress {
								task_id: tid_c,
								project_id: pid,
								file_id: fid,
								stage: "mods".into(),
								message: format!("Мод «{cf_name}» восстановлен через Modrinth"),
								completed: None,
								total: None,
							});
						}
						Err(e) if e.is_cancelled() => return Err(e),
						_ => {}
					}
					Ok(())
				}
			})
			.await?;
			cache_map = mods_cache.lock().map(|c| c.clone()).unwrap_or_default();
			let rescued_final = rescued_list.lock().map(|v| v.clone()).unwrap_or_default();
			let rescued_keys: HashSet<(u64, u64)> = rescued_final
				.iter()
				.map(|r| (r.curse_forge_project_id, r.curse_forge_file_id))
				.collect();
			restricted_vec.retain(|r| !rescued_keys.contains(&(r.project_id, r.file_id)));
			failed_vec.retain(|f| !rescued_keys.contains(&(f.project_id, f.file_id)));
		}

		let _ = write_mods_meta_cache(&instance_dir, &cache_map);
		let rescued_final = rescued_list.lock().map(|v| v.clone()).unwrap_or_default();
		let meta = InstalledInstanceMeta {
			id: instance_id,
			name: if !manifest.name.is_empty() {
				manifest.name
			} else {
				pack_info.project_name
			},
			version: if !manifest.version.is_empty() {
				manifest.version
			} else {
				pack_info
					.version_hint
					.or_else(|| pack_info.file_name.clone())
					.unwrap_or_else(|| "1.0.0".into())
			},
			author: if !manifest.author.is_empty() {
				manifest.author
			} else {
				"CurseForge".into()
			},
			minecraft_version: manifest.minecraft.version,
			mod_loaders: manifest.minecraft.mod_loaders,
			source: "curseforge".into(),
			modrinth_rescued_files: if rescued_final.is_empty() {
				None
			} else {
				Some(rescued_final)
			},
			project_id: pack_info.project_id,
			file_id: pack_info.file_id,
			file_name: pack_info.file_name,
			logo_url: pack_info.logo_url,
			website_url: pack_info.website_url,
			summary: pack_info.summary,
			description: pack_info.description,
			installed_at: Utc::now().to_rfc3339(),
			status: if restricted_vec.is_empty() && failed_vec.is_empty() {
				"ready"
			} else {
				"partial"
			}
			.into(),
			mods_total: total,
			mods_installed: mods_installed.load(Ordering::Relaxed),
			optional_skipped,
			overrides_extracted,
			restricted_files: restricted_vec,
			failed_files: failed_vec,
			..Default::default()
		};
		write_instance_meta(&instance_dir, &meta).map_err(AppError::Other)?;
		emit(InstallProgress {
			task_id: tid,
			project_id: pid,
			file_id: fid,
			stage: "done".into(),
			message: "Сборка подготовлена.".into(),
			completed: Some(total),
			total: Some(total),
		});
		Ok(InstallModpackResult {
			path: instance_dir.to_string_lossy().into_owned(),
			meta,
		})
	}
	.await;

	if res.is_err() && !existed_before && !instance_dir.join(INSTANCE_META_FILE).exists() {
		let _ = fs::remove_dir_all(&instance_dir);
	}
	res
}

pub async fn install_modrinth_modpack_flow(
	state: &AppState,
	task_id: Option<String>,
	project_id: &str,
	version_id: Option<&str>,
	emit: &InstallProgressEmit,
	cancel: &CancellationToken,
) -> Result<InstallModpackResult, AppError> {
	emit(InstallProgress {
		task_id: task_id.clone(),
		project_id: 0,
		file_id: 0,
		stage: "metadata".into(),
		message: "Получаем данные сборки Modrinth...".into(),
		completed: None,
		total: None,
	});
	let (proj_res, vers_res) = tokio::join!(
		get_modrinth_project(&state.http, project_id, cancel),
		get_modrinth_versions(&state.http, project_id, None, None, cancel)
	);
	let project = proj_res?;
	let versions = vers_res?;
	let chosen = match version_id {
		Some(vid) => versions
			.iter()
			.find(|v| v.get("id").and_then(|x| x.as_str()) == Some(vid)),
		None => versions.first(),
	}
	.ok_or_else(|| AppError::Other("Не найдена версия сборки Modrinth.".into()))?;
	let primary = pick_modrinth_primary_file(chosen)
		.ok_or_else(|| AppError::Other("Не найден файл .mrpack.".into()))?;
	let proj_title = project
		.get("title")
		.or_else(|| project.get("slug"))
		.and_then(|v| v.as_str())
		.unwrap_or(project_id);
	let fname = Path::new(&primary.filename)
		.file_name()
		.and_then(|s| s.to_str())
		.unwrap_or(&primary.filename);
	let archive_path = state
		.data_dir()
		.join("downloads")
		.join("modpacks")
		.join(safe_name(proj_title))
		.join(safe_name(fname));
	if !file_matches_sha1(&archive_path, primary.sha1.as_deref()) {
		emit(InstallProgress {
			task_id: task_id.clone(),
			project_id: 0,
			file_id: 0,
			stage: "archive".into(),
			message: format!("Скачиваем {fname}..."),
			completed: None,
			total: None,
		});
		download_file(&state.http, &primary.url, &archive_path, "", cancel).await?;
	}
	let mut result =
		install_modrinth_modpack_from_archive(state, &archive_path, task_id, emit, cancel).await?;
	let slug = project
		.get("slug")
		.and_then(|v| v.as_str())
		.unwrap_or(project_id);
	result.meta.version = chosen
		.get("version_number")
		.and_then(|v| v.as_str())
		.map(String::from)
		.unwrap_or(result.meta.version);
	result.meta.modrinth_project_id = project.get("id").and_then(|v| v.as_str()).map(String::from);
	result.meta.modrinth_version_id = chosen.get("id").and_then(|v| v.as_str()).map(String::from);
	result.meta.logo_url = project
		.get("icon_url")
		.and_then(|v| v.as_str())
		.map(String::from);
	result.meta.website_url = Some(format!("https://modrinth.com/modpack/{slug}"));
	result.meta.description = project
		.get("body")
		.or_else(|| project.get("description"))
		.and_then(|v| v.as_str())
		.map(String::from);
	let _ = write_instance_meta(Path::new(&result.path), &result.meta);
	Ok(result)
}

fn refresh_game_presence(state: &AppState) {
	let snapshot: Option<(GameRpcSession, usize)> = GAME_RPC_SESSIONS.lock().ok().and_then(|map| {
		if map.is_empty() {
			return None;
		}
		let newest = map.values().max_by_key(|s| s.start_ms)?.clone();
		Some((newest, map.len() - 1))
	});
	match snapshot {
		None => state.discord_rpc.set_idle(),
		Some((session, extra)) => {
			let mut act = session.activity_base;
			let mut st = activity_to_rpc_state(session.activity.as_ref(), SHOW_SERVER_ADDRESS);
			if extra > 0 {
				let word = if l10n::is_ru() {
					plural_ru_static(extra, "сборка", "сборки", "сборок").to_string()
				} else if extra == 1 {
					l10n::t("rpc.pack.one")
				} else {
					l10n::t("rpc.pack.many")
				};
				st.push_str(&format!(
					" • {}",
					l10n::f("rpc.extraPacks", &[("n", extra.to_string()), ("word", word)])
				));
			}
			act.state = Some(st);
			act.start_timestamp_ms = Some(session.start_ms);
			state.discord_rpc.set_activity(act);
		}
	}
}

fn build_game_presence(
	meta: &InstalledInstanceMeta,
	loader_type: LoaderType,
	loader_ver: Option<&str>,
) -> RpcActivity {
	let loader_name = match loader_type {
		LoaderType::Fabric => "Fabric",
		LoaderType::Forge => "Forge",
		LoaderType::Neoforge => "NeoForge",
		LoaderType::Vanilla => "Vanilla",
	};
	let loader_label = match (
		loader_type,
		loader_ver.filter(|s| !s.is_empty() && *s != "latest"),
	) {
		(LoaderType::Vanilla, _) | (_, None) => loader_name.to_string(),
		(_, Some(v)) => format!("{loader_name} {v}"),
	};
	let large_key = meta
		.logo_url
		.as_deref()
		.filter(|u| u.to_ascii_lowercase().starts_with("https://"))
		.unwrap_or("app_logo")
		.to_string();
	let buttons = meta
		.website_url
		.as_deref()
		.filter(|u| u.starts_with("http://") || u.starts_with("https://"))
		.map(|u| {
			vec![RpcButton {
				label: l10n::t("rpc.packPage"),
				url: u.to_string(),
			}]
		});
	RpcActivity {
		name: Some("Fractal Launcher".into()),
		details: Some(l10n::f("rpc.playing", &[("name", meta.name.clone())])),
		state: Some(l10n::t("rpc.loading")),
		start_timestamp_ms: None,
		large_image_key: Some(large_key),
		large_image_text: None,
		small_image_key: Some(loader_type.as_str().to_string()),
		small_image_text: Some(loader_label),
		buttons,
		..Default::default()
	}
}

pub async fn launch_game_flow(
	app: AppHandle,
	state: &AppState,
	instance_id: String,
) -> Result<Value, String> {
	let data_dir = state.data_dir();
	let instance_dir = resolve_safe_sub_path(&state.instances_dir(), &instance_id)?;
	if !instance_dir.exists() {
		return Err("Папка профиля не найдена.".into());
	}
	let meta = ensure_profile_meta(state, &instance_id, &instance_dir);
	let primary = meta
		.mod_loaders
		.iter()
		.find(|l| l.primary == Some(true))
		.or_else(|| meta.mod_loaders.first());
	let (loader_type, loader_ver_raw) = parse_mod_loader_id(primary.map(|l| l.id.as_str()));
	let loader_ver = loader_ver_raw.filter(|v| v != "latest");
	let user_cfg = state.read_settings();
	let cancel = CancellationToken::new();

	let mut ely_auth: Option<ElyAuthConfig> = None;
	let mut use_ely_skins_only: Option<ElySkinsOnlyConfig> = None;
	let mut msa_auth: Option<MsaAuthConfig> = None;
	let mut effective_offline_name = meta
		.player_name
		.clone()
		.unwrap_or_else(|| user_cfg.player_name.clone());

	match resolve_active_launch_auth(state, meta.player_name.as_deref()).await? {
		ResolvedLaunchAuth::Msa(valid) => {
			msa_auth = Some(MsaAuthConfig {
				access_token: valid.access_token,
				uuid: valid.uuid,
				username: valid.username,
			});
		}
		ResolvedLaunchAuth::Ely(valid_acc) => {
			let injector_path = ensure_authlib_injector(&state.http, &data_dir, &cancel)
				.await
				.map_err(|e| e.to_string())?;
			ely_auth = Some(ElyAuthConfig {
				access_token: valid_acc.access_token,
				uuid: format_uuid_with_hyphens(&valid_acc.uuid),
				username: valid_acc.username,
				authlib_injector_path: injector_path,
				ely_proxy_url: None,
			});
		}
		ResolvedLaunchAuth::Offline { username } => {
			effective_offline_name = username;
			if user_cfg.use_ely_skins {
				let (inj_res, prof_opt) = tokio::join!(
					ensure_authlib_injector(&state.http, &data_dir, &cancel),
					lookup_ely_profile_by_username(&state.http, &effective_offline_name)
				);
				if let Ok(inj_path) = inj_res {
					use_ely_skins_only = Some(ElySkinsOnlyConfig {
						authlib_injector_path: inj_path,
						ely_uuid: prof_opt.as_ref().map(|(id, _)| format_uuid_with_hyphens(id)),
						ely_name: prof_opt.map(|(_, name)| name),
						ely_proxy_url: None,
					});
				}
			}
		}
	}

	let mut ely_proxy_url: Option<String> = None;
	if let Some(ref ea) = ely_auth {
		let port = state.ely_proxy.start(&state.http).await?;
		ely_proxy_url = Some(format!("http://127.0.0.1:{port}"));
		let off_u = offline_uuid(&ea.username);
		state.ely_proxy.register_hint(
			&[Some(ea.uuid.as_str()), Some(off_u.as_str())],
			&ea.username,
			Some(ea.uuid.as_str()),
		);
	} else if let Some(ref so) = use_ely_skins_only {
		let port = state.ely_proxy.start(&state.http).await?;
		ely_proxy_url = Some(format!("http://127.0.0.1:{port}"));
		let hint_name = so
			.ely_name
			.as_deref()
			.unwrap_or(effective_offline_name.as_str());
		let off_u = offline_uuid(hint_name);
		state.ely_proxy.register_hint(
			&[so.ely_uuid.as_deref(), Some(off_u.as_str())],
			hint_name,
			so.ely_uuid.as_deref(),
		);
	}

	let combined_jvm = [
		user_cfg.default_jvm_args.as_str(),
		meta.jvm_args.as_deref().unwrap_or(""),
	]
	.into_iter()
	.map(str::trim)
	.filter(|s| !s.is_empty())
	.collect::<Vec<_>>()
	.join(" ");
	let session_start_ms = Arc::new(AtomicU64::new(0));
	let app_for_activity = app.clone();
	let inst_id_act = instance_id.clone();
	let on_activity: Arc<dyn Fn(GameActivity) + Send + Sync> = Arc::new(move |act| {
		if let Ok(mut map) = GAME_RPC_SESSIONS.lock()
			&& let Some(sess) = map.get_mut(&inst_id_act)
		{
			sess.activity = Some(act);
		}
		refresh_game_presence(&app_for_activity.state::<AppState>());
	});

	let (app_for_status, inst_id_st, inst_dir_st, meta_st, loader_ver_st, start_ms_st) = (
		app.clone(),
		instance_id.clone(),
		instance_dir.clone(),
		meta.clone(),
		loader_ver.clone(),
		session_start_ms.clone(),
	);
	let on_status: Arc<dyn Fn(&str, Option<i32>, &str) + Send + Sync> =
		Arc::new(move |status, exit_code, message| {
			let st = app_for_status.state::<AppState>();
			match status {
				"preparing" => st.discord_rpc.set_activity(RpcActivity {
					name: Some("Fractal Launcher".into()),
					details: Some(l10n::f("rpc.launching", &[("name", meta_st.name.clone())])),
					state: Some(l10n::t("rpc.preparing")),
					start_timestamp_ms: Some(now_millis()),
					large_image_key: Some("app_logo".into()),
					large_image_text: Some(meta_st.name.clone()),
					small_image_key: Some(loader_type.as_str().to_string()),
					small_image_text: Some(message.to_string()),
					..Default::default()
				}),
				"running" => {
					let now = now_millis();
					start_ms_st.store(now as u64, Ordering::Relaxed);
					let mut fresh = ensure_profile_meta(&st, &inst_id_st, &inst_dir_st);
					fresh.last_played_at = Some(Utc::now().to_rfc3339());
					fresh.launch_count = Some(fresh.launch_count.unwrap_or(0) + 1);
					let _ = write_instance_meta(&inst_dir_st, &fresh);
					if let Ok(mut map) = GAME_RPC_SESSIONS.lock() {
						map.insert(
							inst_id_st.clone(),
							GameRpcSession {
								start_ms: now,
								activity_base: build_game_presence(
									&fresh,
									loader_type,
									loader_ver_st.as_deref(),
								),
								activity: None,
							},
						);
					}
					refresh_game_presence(&st);
				}
				"stopped" | "crashed" => {
					let started = start_ms_st.swap(0, Ordering::Relaxed);
					if started > 0 {
						let delta = ((now_millis() as u64).saturating_sub(started) / 1000).max(1);
						let mut current = ensure_profile_meta(&st, &inst_id_st, &inst_dir_st);
						current.play_time_seconds = Some(current.play_time_seconds.unwrap_or(0) + delta);
						current.last_session_seconds = Some(delta);
						let _ = write_instance_meta(&inst_dir_st, &current);
					}
					if let Ok(mut map) = GAME_RPC_SESSIONS.lock() {
						map.remove(&inst_id_st);
					}
					refresh_game_presence(&st);
					if st.running_instance_ids().is_empty() {
						st.ely_proxy.stop();
					}
				}
				_ => {}
			}
			let mut payload =
				json!({ "instanceId": inst_id_st, "state": status, "message": message });
			if let Some(code) = exit_code {
				payload["exitCode"] = json!(code);
			}
			let _ = app_for_status.emit("game:status", &payload);
			if matches!(status, "running" | "stopped" | "crashed") {
				crate::tray::refresh_tray(&app_for_status);
			}
		});

	let emit_rt = make_runtime_emitter(app.clone());
	let launch_args = LaunchArgs {
		data_dir,
		msa_auth,
		instance_id: instance_id.clone(),
		instance_dir,
		minecraft_version: meta.minecraft_version,
		loader_type,
		loader_version: loader_ver,
		player_name: effective_offline_name,
		ram_mb: meta.ram_mb.unwrap_or(user_cfg.default_ram_mb),
		custom_jvm_args: if combined_jvm.is_empty() {
			None
		} else {
			Some(combined_jvm)
		},
		custom_java_paths: Some(user_cfg.custom_java_paths),
		ely_auth,
		use_ely_skins_only,
		ely_proxy_url,
		game_resolution: if user_cfg.custom_resolution {
			Some((user_cfg.game_width, user_cfg.game_height))
		} else {
			None
		},
	};

	match launch_minecraft_instance(
		&state.http,
		&app,
		&state.running_games,
		launch_args,
		&cancel,
		Some(&emit_rt),
		on_activity,
		on_status,
	)
	.await
	{
		Ok((pid, version_id)) => Ok(json!({ "pid": pid, "versionId": version_id })),
		Err(e) => {
			if let Ok(mut map) = GAME_RPC_SESSIONS.lock() {
				map.remove(&instance_id);
			}
			refresh_game_presence(state);
			if state.running_instance_ids().is_empty() {
				state.ely_proxy.stop();
			}
			Err(e.to_string())
		}
	}
}

pub fn download_folder_for(data_dir: &Path, kind: &str, project_name: &str) -> PathBuf {
	kind_to_download_folder(data_dir, kind, project_name)
}
pub fn mr_type_for(kind: &str) -> &'static str {
	kind_to_mr_type(kind)
}
pub fn sort_cf_files(files: &mut [Value]) {
	sort_cf_files_best_first(files);
}
pub fn loader_tag_for(loader: LoaderType) -> &'static str {
	match loader {
		LoaderType::Fabric => "Fabric",
		LoaderType::Forge => "Forge",
		LoaderType::Neoforge => "NeoForge",
		LoaderType::Vanilla => "",
	}
}
pub fn make_cf_install_emit(app: AppHandle) -> InstallProgressEmit {
	make_install_emitter(app)
}

#[allow(clippy::too_many_arguments)]
pub async fn run_cf_modpack_from_catalog(
	state: &AppState,
	emit: &InstallProgressEmit,
	cancel: &CancellationToken,
	task_id: Option<String>,
	project_id: u64,
	file_id: u64,
	project_name: String,
	file_name: Option<String>,
	download_url: Option<String>,
	logo_url: Option<String>,
	website_url: Option<String>,
	summary: Option<String>,
	description: Option<String>,
) -> Result<InstallModpackResult, AppError> {
	let cf_key = crate::config::curseforge_api_key();
	emit(InstallProgress {
		task_id: task_id.clone(),
		project_id,
		file_id,
		stage: "metadata".into(),
		message: "Получаем информацию о файле сборки...".into(),
		completed: None,
		total: None,
	});
	let res = request_json(
		&state.http,
		&format!("{CF_API}/mods/{project_id}/files/{file_id}"),
		&cf_key,
		Method::GET,
		None,
		cancel,
	)
	.await?;
	let pack_meta = res.get("data").ok_or_else(|| {
		AppError::Other("Не удалось получить данные файла сборки от CurseForge.".into())
	})?;
	let avail = pack_meta.get("isAvailable").and_then(|v| v.as_bool()) != Some(false);
	let dl_url = if avail {
		resolve_cf_download_url(
			&state.http,
			&cf_key,
			Some(project_id),
			Some(file_id),
			pack_meta
				.get("downloadUrl")
				.and_then(|v| v.as_str())
				.or(download_url.as_deref()),
			cancel,
		)
		.await?
	} else {
		String::new()
	};
	if dl_url.is_empty() {
		return Err(AppError::Other(
			"CurseForge запретил прямую загрузку архива этой сборки.".into(),
		));
	}
	let raw_archive_name = pack_meta
		.get("fileName")
		.and_then(|v| v.as_str())
		.or(file_name.as_deref())
		.map(String::from)
		.unwrap_or_else(|| format!("modpack-{file_id}.zip"));
	let arch_name = safe_name(
		Path::new(&raw_archive_name)
			.file_name()
			.and_then(|s| s.to_str())
			.unwrap_or(&raw_archive_name),
	);
	let archive_path = state
		.data_dir()
		.join("downloads")
		.join("modpacks")
		.join(safe_name(&project_name))
		.join(&arch_name);
	if !file_matches_hashes(&archive_path, extract_cf_hashes(pack_meta).as_deref()) {
		emit(InstallProgress {
			task_id: task_id.clone(),
			project_id,
			file_id,
			stage: "archive".into(),
			message: format!("Скачиваем архив сборки ({arch_name})..."),
			completed: None,
			total: None,
		});
		download_file(&state.http, &dl_url, &archive_path, &cf_key, cancel).await?;
	}
	emit(InstallProgress {
		task_id: task_id.clone(),
		project_id,
		file_id,
		stage: "manifest".into(),
		message: "Читаем и проверяем manifest.json...".into(),
		completed: None,
		total: None,
	});
	let ap = archive_path.clone();
	let manifest = tokio::task::spawn_blocking(move || read_manifest_from_zip(&ap))
		.await
		.map_err(|e| AppError::Other(e.to_string()))?
		.map_err(AppError::Other)?;
	let disp = pack_meta
		.get("displayName")
		.and_then(|v| v.as_str())
		.map(String::from)
		.unwrap_or_else(|| arch_name.clone());
	install_modpack_from_archive(
		state,
		&archive_path,
		manifest,
		ModpackInstallInfo {
			task_id,
			project_name,
			project_id: Some(project_id),
			file_id: Some(file_id),
			file_name: Some(arch_name),
			version_hint: Some(disp),
			logo_url,
			website_url,
			summary,
			description,
		},
		emit,
		cancel,
	)
	.await
}

pub fn update_custom_mod_counts(instance_dir: &Path, meta: &mut InstalledInstanceMeta) {
	if meta.source == "custom" {
		let (total, enabled) = count_mods_in_instance(instance_dir);
		meta.mods_total = total;
		meta.mods_installed = enabled;
		let _ = write_instance_meta(instance_dir, meta);
	}
}

pub fn make_install_ctx(state: &AppState, task_id: Option<&str>) -> CancellationToken {
	state.cancels.register(task_id)
}
pub fn finish_install_ctx(state: &AppState, task_id: Option<&str>) {
	state.cancels.remove(task_id);
}

pub fn refresh_instances_list(state: &AppState) -> Vec<InstalledInstance> {
	let root = state.instances_dir();
	let _ = fs::create_dir_all(&root);
	let data_dir = state.data_dir();
	let javas = list_java_runtimes(&data_dir);
	let loaders = list_installed_loaders(&data_dir);
	let running: HashSet<String> = state.running_instance_ids().into_iter().collect();
	let mut list: Vec<InstalledInstance> = fs::read_dir(&root)
		.ok()
		.map(|rd| {
			rd.flatten()
				.filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
				.map(|e| {
					let name = e.file_name().to_string_lossy().into_owned();
					build_instance_summary(state, &name, &e.path(), &running, &javas, &loaders, true)
				})
				.collect()
		})
		.unwrap_or_default();
	list.sort_by(|a, b| b.meta.installed_at.cmp(&a.meta.installed_at));
	list
}

pub fn build_instance_content(
	state: &AppState,
	instance_id: &str,
) -> Result<InstanceContentPayload, String> {
	let dir = resolve_safe_sub_path(&state.instances_dir(), instance_id)?;
	if !dir.exists() {
		return Err("Сборка не найдена.".into());
	}
	let data_dir = state.data_dir();
	let javas = list_java_runtimes(&data_dir);
	let loaders = list_installed_loaders(&data_dir);
	let running: HashSet<String> = state.running_instance_ids().into_iter().collect();
	Ok(InstanceContentPayload {
		instance: build_instance_summary(state, instance_id, &dir, &running, &javas, &loaders, false),
		mods: list_instance_mods(&dir),
		resourcepacks: list_instance_assets(&dir, "resourcepacks"),
		shaderpacks: list_instance_assets(&dir, "shaderpacks"),
	})
}

#[allow(clippy::too_many_arguments)]
pub fn build_new_custom_meta(
	id: String,
	name: String,
	mc_version: String,
	loader: LoaderType,
	loader_ver: String,
	author: String,
	ram_mb: u32,
	player_name: Option<String>,
	jvm_args: Option<String>,
	summary: Option<String>,
	description: Option<String>,
	logo_url: Option<String>,
	icon_file: Option<String>,
) -> InstalledInstanceMeta {
	let mod_loaders = if loader == LoaderType::Vanilla {
		Vec::new()
	} else {
		let lv = if loader_ver.trim().is_empty() {
			"latest".to_string()
		} else {
			loader_ver.trim().to_string()
		};
		vec![ModLoaderRef {
			id: format!("{}-{lv}", loader.as_str()),
			primary: Some(true),
		}]
	};
	InstalledInstanceMeta {
		id,
		name,
		version: "1.0.0".into(),
		author,
		minecraft_version: mc_version,
		mod_loaders,
		source: "custom".into(),
		logo_url,
		icon_file,
		summary,
		description,
		installed_at: Utc::now().to_rfc3339(),
		status: "ready".into(),
		ram_mb: Some(ram_mb),
		jvm_args,
		player_name,
		..Default::default()
	}
}

pub fn create_instance_icon_url(
	instance_dir: &Path,
	meta: &InstalledInstanceMeta,
) -> Option<String> {
	resolve_instance_icon_url(instance_dir, meta)
}

pub fn cf_query_url(base: &str, pairs: &[(&str, String)]) -> String {
	let mut qs = form_urlencoded::Serializer::new(String::new());
	for (k, v) in pairs {
		qs.append_pair(k, v);
	}
	format!("{base}?{}", qs.finish())
}

pub fn sanitize_nick(raw: &str) -> String {
	sanitize_player_name(raw)
}

#[allow(clippy::too_many_arguments)]
pub async fn create_instance_flow(
	app: AppHandle,
	state: &AppState,
	name: String,
	mc_version: String,
	loader: LoaderType,
	loader_version: Option<String>,
	ram_mb: Option<u32>,
	player_name: Option<String>,
	jvm_args: Option<String>,
	summary: Option<String>,
	description: Option<String>,
	logo_url: Option<String>,
	icon_source_path: Option<String>,
	install_environment: bool,
) -> Result<Value, String> {
	let clean_name = name.trim().to_string();
	if clean_name.is_empty() {
		return Err("Укажите название сборки.".into());
	}
	let clean_mc = mc_version.trim().to_string();
	if clean_mc.is_empty() {
		return Err("Выберите версию Minecraft.".into());
	}
	let (id, dir) = resolve_instance_dir(&state.instances_dir(), &clean_name, None, None)?;
	fs::create_dir_all(dir.join("mods")).map_err(|e| e.to_string())?;
	fs::create_dir_all(dir.join("resourcepacks")).map_err(|e| e.to_string())?;
	fs::create_dir_all(dir.join("shaderpacks")).map_err(|e| e.to_string())?;
	fs::create_dir_all(dir.join("config")).map_err(|e| e.to_string())?;
	let icon_file = match icon_source_path.as_deref().filter(|s| !s.is_empty()) {
		Some(src) if Path::new(src).exists() => Some(copy_icon_into_instance(Path::new(src), &dir)?),
		_ => None,
	};
	let mut loader_ver = loader_version.unwrap_or_default().trim().to_string();
	let cfg = state.read_settings();
	if install_environment {
		let cancel = CancellationToken::new();
		let emit = make_runtime_emitter(app);
		let lv_opt = if loader_ver.is_empty() {
			None
		} else {
			Some(loader_ver.as_str())
		};
		loader_ver = install_loader(
			&state.http,
			&state.data_dir(),
			loader,
			&clean_mc,
			lv_opt,
			Some(&cfg.custom_java_paths),
			&cancel,
			Some(&emit),
		)
		.await
		.map_err(|e| e.to_string())?
		.loader_version;
	}
	let cfg = state.read_settings();
	let author = player_name
		.as_deref()
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.unwrap_or(&cfg.player_name)
		.to_string();
	let meta = build_new_custom_meta(
		id.clone(),
		clean_name,
		clean_mc,
		loader,
		loader_ver,
		author,
		ram_mb.unwrap_or(cfg.default_ram_mb),
		player_name.filter(|s| !s.trim().is_empty()),
		jvm_args.filter(|s| !s.trim().is_empty()),
		summary.filter(|s| !s.trim().is_empty()),
		description.filter(|s| !s.trim().is_empty()),
		logo_url.filter(|s| !s.trim().is_empty()),
		icon_file,
	);
	write_instance_meta(&dir, &meta)?;
	Ok(json!({ "id": id, "path": dir.to_string_lossy().into_owned(), "meta": meta }))
}