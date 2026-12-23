use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use reqwest::{Client, Method};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter};
use tokio_util::sync::CancellationToken;
use url::form_urlencoded;
use zip::ZipArchive;

use crate::modrinth::ModLoaderRef;
use crate::runtime::is_zip_symlink;
use crate::utils::{AppError, normalize_archive_path, request_json, resolve_safe_sub_path};

pub const CF_API: &str = "https://api.curseforge.com/v1";
pub const GAME_ID: u32 = 432;
const MAX_MANIFEST_BYTES: u64 = 10 * 1024 * 1024;

static CF_CATEGORY_CACHE: LazyLock<Mutex<HashMap<u32, Vec<CfCategory>>>> =
	LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfCategory {
	pub id: u32,
	pub name: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub slug: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurseForgeSearchArgs {
	pub query: Option<String>,
	#[serde(rename = "type")]
	pub content_type: Option<String>,
	pub class_id: Option<u32>,
	pub game_version: Option<String>,
	pub mod_loader: Option<String>,
	pub category_ids: Option<Vec<u32>>,
	pub sort_field: Option<u32>,
	pub sort_order: Option<String>,
	pub page_size: Option<u32>,
	pub index: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurseForgeFilesArgs {
	pub mod_id: u64,
	pub index: Option<u32>,
	pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgress {
	#[serde(skip_serializing_if = "Option::is_none")]
	pub task_id: Option<String>,
	pub project_id: u64,
	pub file_id: u64,
	pub stage: String,
	pub message: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub completed: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub total: Option<u64>,
}

pub type InstallProgressEmit = Arc<dyn Fn(InstallProgress) + Send + Sync>;

pub fn make_install_emitter(app: AppHandle) -> InstallProgressEmit {
	let last_emit = Arc::new(Mutex::new(HashMap::<String, Instant>::new()));
	Arc::new(move |progress: InstallProgress| {
		let is_terminal = progress.stage == "done"
			|| progress.stage == "error"
			|| matches!((progress.completed, progress.total), (Some(c), Some(t)) if t > 0 && c >= t);
		let key = progress.task_id.clone().unwrap_or_default();
		if !is_terminal {
			if let Ok(mut map) = last_emit.lock() {
				if let Some(prev) = map.get(&key)
					&& prev.elapsed() < Duration::from_millis(100)
				{
					return;
				}
				map.insert(key, Instant::now());
			}
		} else if let Ok(mut map) = last_emit.lock() {
			map.remove(&key);
		}
		let _ = app.emit("curseforge:installProgress", &progress);
	})
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestModEntry {
	#[serde(rename = "projectID")]
	pub project_id: u64,
	#[serde(rename = "fileID")]
	pub file_id: u64,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub required: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModpackManifest {
	#[serde(rename = "manifestType")]
	pub manifest_type: String,
	#[serde(rename = "manifestVersion")]
	pub manifest_version: u32,
	pub name: String,
	pub version: String,
	pub author: String,
	pub minecraft: ManifestMinecraft,
	pub files: Vec<ManifestModEntry>,
	pub overrides: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestMinecraft {
	pub version: String,
	#[serde(rename = "modLoaders")]
	pub mod_loaders: Vec<ModLoaderRef>,
}

#[derive(Debug, Clone)]
pub struct CfProjectMeta {
	pub name: Option<String>,
	pub slug: Option<String>,
	pub website_url: Option<String>,
	pub author: Option<String>,
	pub summary: Option<String>,
	pub logo_url: Option<String>,
}

pub fn map_loader_to_cf_enum(loader: &str) -> u32 {
	match loader.to_lowercase().as_str() {
		"forge" => 1,
		"fabric" => 4,
		"neoforge" => 6,
		_ => 0,
	}
}

pub async fn get_curseforge_categories(
	http: &Client,
	cf_key: &str,
	class_id: u32,
	cancel: &CancellationToken,
) -> Result<Vec<CfCategory>, AppError> {
	if cf_key.is_empty() {
		return Err(AppError::Other("Не задан CurseForge API key.".into()));
	}
	if let Ok(cache) = CF_CATEGORY_CACHE.lock()
		&& let Some(hit) = cache.get(&class_id)
	{
		return Ok(hit.clone());
	}

	let url = format!("{CF_API}/categories?gameId={GAME_ID}&classId={class_id}");
	let res = request_json(http, &url, cf_key, Method::GET, None, cancel).await?;
	let mut list: Vec<CfCategory> = res
		.get("data")
		.and_then(|v| v.as_array())
		.map(|arr| {
			arr.iter()
				.filter_map(|c| {
					let id = c.get("id")?.as_u64()? as u32;
					if id == class_id {
						return None;
					}
					let name = c.get("name")?.as_str()?.to_string();
					Some(CfCategory {
						id,
						name,
						slug: c.get("slug").and_then(|v| v.as_str()).map(String::from),
						icon_url: c.get("iconUrl").and_then(|v| v.as_str()).map(String::from),
					})
				})
				.collect()
		})
		.unwrap_or_default();
	list.sort_by(|a, b| a.name.cmp(&b.name));

	if let Ok(mut cache) = CF_CATEGORY_CACHE.lock() {
		cache.insert(class_id, list.clone());
	}
	Ok(list)
}

pub async fn search_curseforge(
	http: &Client,
	cf_key: &str,
	args: &CurseForgeSearchArgs,
	cancel: &CancellationToken,
) -> Result<Value, AppError> {
	if cf_key.is_empty() {
		return Err(AppError::Other("Не задан CurseForge API key.".into()));
	}
	let class_id = args.class_id.unwrap_or_else(|| match args.content_type.as_deref() {
		Some("modpacks") => 4471,
		Some("resourcepacks") => 12,
		Some("shaders") => 6552,
		_ => 6,
	});
	let sort_field = args.sort_field.unwrap_or(1);
	let sort_order = args.sort_order.as_deref().unwrap_or(if sort_field == 4 || sort_field == 5 {
		"asc"
	} else {
		"desc"
	});

	let query_str = {
		let mut qs = form_urlencoded::Serializer::new(String::new());
		qs.append_pair("gameId", &GAME_ID.to_string());
		qs.append_pair("classId", &class_id.to_string());
		qs.append_pair("pageSize", &args.page_size.unwrap_or(24).min(50).to_string());
		qs.append_pair("index", &args.index.unwrap_or(0).to_string());
		qs.append_pair("sortField", &sort_field.to_string());
		qs.append_pair("sortOrder", sort_order);

		if let Some(q) = args.query.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
			qs.append_pair("searchFilter", q);
		}
		if let Some(gv) = args.game_version.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
			qs.append_pair("gameVersion", gv);
		}
		if (class_id == 6 || class_id == 4471)
			&& let Some(ld) = args.mod_loader.as_deref().map(str::trim).filter(|s| !s.is_empty())
		{
			let code = map_loader_to_cf_enum(ld);
			if code > 0 {
				qs.append_pair("modLoaderType", &code.to_string());
			}
		}
		if let Some(cat_ids) = &args.category_ids {
			if cat_ids.len() == 1 {
				qs.append_pair("categoryId", &cat_ids[0].to_string());
			} else if cat_ids.len() > 1 {
				let joined: Vec<String> = cat_ids.iter().map(ToString::to_string).collect();
				qs.append_pair("categoryIds", &format!("[{}]", joined.join(",")));
			}
		}
		qs.finish()
	};

	let url = format!("{CF_API}/mods/search?{query_str}");
	request_json(http, &url, cf_key, Method::GET, None, cancel).await
}

pub async fn get_curseforge_details(
	http: &Client,
	cf_key: &str,
	mod_id: u64,
	cancel: &CancellationToken,
) -> Result<Value, AppError> {
	if cf_key.is_empty() {
		return Err(AppError::Other("Не задан CurseForge API key.".into()));
	}
	let mod_url = format!("{CF_API}/mods/{mod_id}");
	let desc_url = format!("{CF_API}/mods/{mod_id}/description");
	let (mod_res, desc_res) = tokio::join!(
		request_json(http, &mod_url, cf_key, Method::GET, None, cancel),
		request_json(http, &desc_url, cf_key, Method::GET, None, cancel),
	);
	let mut payload = mod_res?;
	let full_desc = desc_res
		.ok()
		.and_then(|v| v.get("data").and_then(|d| d.as_str()).map(String::from));

	if let Some(data_obj) = payload.get_mut("data").and_then(|v| v.as_object_mut()) {
		if let Some(desc) = full_desc {
			data_obj.insert("description".into(), Value::String(desc));
		} else if !data_obj.contains_key("description") {
			data_obj.insert("description".into(), Value::String(String::new()));
		}
	}
	Ok(payload)
}

pub async fn get_curseforge_files(
	http: &Client,
	cf_key: &str,
	mod_id: u64,
	index: u32,
	page_size: u32,
	game_version: Option<&str>,
	cancel: &CancellationToken,
) -> Result<Value, AppError> {
	if cf_key.is_empty() {
		return Err(AppError::Other("Не задан CurseForge API key.".into()));
	}
	let query_str = {
		let mut qs = form_urlencoded::Serializer::new(String::new());
		qs.append_pair("pageSize", &page_size.min(50).to_string());
		qs.append_pair("index", &index.to_string());
		if let Some(gv) = game_version.map(str::trim).filter(|s| !s.is_empty()) {
			qs.append_pair("gameVersion", gv);
		}
		qs.finish()
	};
	let url = format!("{CF_API}/mods/{mod_id}/files?{query_str}");
	request_json(http, &url, cf_key, Method::GET, None, cancel).await
}

pub async fn resolve_cf_download_url(
	http: &Client,
	cf_key: &str,
	mod_id: Option<u64>,
	file_id: Option<u64>,
	existing_url: Option<&str>,
	cancel: &CancellationToken,
) -> Result<String, AppError> {
	if let Some(u) = existing_url.filter(|s| !s.is_empty()) {
		return Ok(u.to_string());
	}
	let (Some(mid), Some(fid)) = (mod_id, file_id) else {
		return Ok(String::new());
	};
	let file_url = format!("{CF_API}/mods/{mid}/files/{fid}");
	match request_json(http, &file_url, cf_key, Method::GET, None, cancel).await {
		Ok(res) => {
			if let Some(u) = res.get("data").and_then(|d| d.get("downloadUrl")).and_then(|v| v.as_str())
				&& !u.is_empty()
			{
				return Ok(u.to_string());
			}
			if res.get("data").and_then(|d| d.get("isAvailable")).and_then(|v| v.as_bool()) == Some(false) {
				return Ok(String::new());
			}
		}
		Err(e) if e.is_cancelled() => return Err(e),
		Err(_) => {}
	}

	let dl_url = format!("{CF_API}/mods/{mid}/files/{fid}/download-url");
	match request_json(http, &dl_url, cf_key, Method::GET, None, cancel).await {
		Ok(res) => Ok(res.get("data").and_then(|v| v.as_str()).unwrap_or("").to_string()),
		Err(e) if e.is_cancelled() => Err(e),
		Err(e) if e.is_forbidden() => Ok(String::new()),
		Err(_) => Ok(String::new()),
	}
}

pub async fn resolve_batch_mod_files(
	http: &Client,
	cf_key: &str,
	entries: &[ManifestModEntry],
	cancel: &CancellationToken,
) -> Result<HashMap<String, Value>, AppError> {
	let mut map = HashMap::new();
	let url = format!("{CF_API}/mods/files");
	for chunk in entries.chunks(50) {
		if cancel.is_cancelled() {
			return Err(AppError::Cancelled);
		}
		let mut seen = HashSet::new();
		let file_ids: Vec<u64> = chunk
			.iter()
			.map(|e| e.file_id)
			.filter(|id| seen.insert(*id))
			.collect();
		let body = json!({ "fileIds": file_ids });
		match request_json(http, &url, cf_key, Method::POST, Some(&body), cancel).await {
			Ok(res) => {
				if let Some(arr) = res.get("data").and_then(|v| v.as_array()) {
					for f in arr {
						if let (Some(mid), Some(fid)) = (
							f.get("modId").and_then(|v| v.as_u64()),
							f.get("id").and_then(|v| v.as_u64()),
						) {
							map.insert(format!("{mid}:{fid}"), f.clone());
						}
					}
				}
			}
			Err(e) if e.is_cancelled() => return Err(e),
			Err(_) => {}
		}
	}
	Ok(map)
}

pub async fn resolve_project_metadata_map(
	http: &Client,
	cf_key: &str,
	project_ids: &[u64],
	cancel: &CancellationToken,
) -> Result<HashMap<u64, CfProjectMeta>, AppError> {
	let mut map = HashMap::new();
	let mut seen = HashSet::new();
	let unique: Vec<u64> = project_ids.iter().copied().filter(|id| seen.insert(*id)).collect();
	let url = format!("{CF_API}/mods");

	for chunk in unique.chunks(50) {
		if cancel.is_cancelled() {
			return Err(AppError::Cancelled);
		}
		let body = json!({ "modIds": chunk });
		match request_json(http, &url, cf_key, Method::POST, Some(&body), cancel).await {
			Ok(res) => {
				if let Some(arr) = res.get("data").and_then(|v| v.as_array()) {
					for m in arr {
						if let Some(id) = m.get("id").and_then(|v| v.as_u64()) {
							let logo = m.get("logo");
							let logo_url = logo
								.and_then(|l| l.get("thumbnailUrl"))
								.or_else(|| logo.and_then(|l| l.get("url")))
								.and_then(|v| v.as_str())
								.map(String::from);
							map.insert(
								id,
								CfProjectMeta {
									name: m.get("name").and_then(|v| v.as_str()).map(String::from),
									slug: m.get("slug").and_then(|v| v.as_str()).map(String::from),
									website_url: m
										.get("links")
										.and_then(|l| l.get("websiteUrl"))
										.and_then(|v| v.as_str())
										.map(String::from),
									author: m
										.get("authors")
										.and_then(|a| a.as_array())
										.and_then(|a| a.first())
										.and_then(|x| x.get("name"))
										.and_then(|v| v.as_str())
										.map(String::from),
									summary: m.get("summary").and_then(|v| v.as_str()).map(String::from),
									logo_url,
								},
							);
						}
					}
				}
			}
			Err(e) if e.is_cancelled() => return Err(e),
			Err(_) => {}
		}
	}
	Ok(map)
}

pub fn validate_manifest(raw: &Value) -> Result<ModpackManifest, String> {
	let obj = raw
		.as_object()
		.ok_or_else(|| "manifest.json имеет неверную структуру.".to_string())?;
	let m_type = obj.get("manifestType").and_then(|v| v.as_str()).unwrap_or("");
	if m_type != "minecraftModpack" {
		return Err(format!("Неподдерживаемый тип манифеста: {m_type}."));
	}
	if obj.get("manifestVersion").and_then(|v| v.as_u64()) != Some(1) {
		return Err("Неподдерживаемая версия manifest.json.".into());
	}
	let name = obj
		.get("name")
		.and_then(|v| v.as_str())
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.ok_or_else(|| "В manifest.json отсутствует название сборки (name).".to_string())?
		.to_string();
	let mc_ver = obj
		.get("minecraft")
		.and_then(|m| m.get("version"))
		.and_then(|v| v.as_str())
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.ok_or_else(|| "В manifest.json отсутствует версия Minecraft (minecraft.version).".to_string())?
		.to_string();

	let mod_loaders: Vec<ModLoaderRef> = obj
		.get("minecraft")
		.and_then(|m| m.get("modLoaders"))
		.and_then(|v| v.as_array())
		.map(|arr| {
			arr.iter()
				.filter_map(|l| {
					let id = l.get("id")?.as_str()?.trim();
					if id.is_empty() {
						return None;
					}
					Some(ModLoaderRef {
						id: id.to_string(),
						primary: l.get("primary").and_then(|v| v.as_bool()),
					})
				})
				.collect()
		})
		.unwrap_or_default();

	let files_arr = obj
		.get("files")
		.and_then(|v| v.as_array())
		.ok_or_else(|| "В manifest.json отсутствует список модов (files).".to_string())?;
	let mut files = Vec::with_capacity(files_arr.len());
	for (idx, entry) in files_arr.iter().enumerate() {
		let project_id = entry
			.get("projectID")
			.and_then(|v| v.as_u64())
			.filter(|&n| n > 0)
			.ok_or_else(|| format!("Некорректная запись мода #{} в manifest.json.", idx + 1))?;
		let file_id = entry
			.get("fileID")
			.and_then(|v| v.as_u64())
			.filter(|&n| n > 0)
			.ok_or_else(|| format!("Некорректная запись мода #{} в manifest.json.", idx + 1))?;
		let required = entry.get("required").and_then(|v| v.as_bool());
		files.push(ManifestModEntry {
			project_id,
			file_id,
			required,
		});
	}

	let overrides = match obj.get("overrides").and_then(|v| v.as_str()) {
		Some(raw_ov) => {
			let cleaned = raw_ov.replace('\\', "/").trim_matches('/').to_string();
			if cleaned.is_empty()
				|| cleaned.contains('\0')
				|| cleaned.contains(':')
				|| cleaned.split('/').any(|s| s == "." || s == "..")
			{
				return Err("Небезопасный путь overrides в manifest.json.".into());
			}
			cleaned
		}
		None => "overrides".to_string(),
	};

	Ok(ModpackManifest {
		manifest_type: "minecraftModpack".into(),
		manifest_version: 1,
		name,
		version: obj
			.get("version")
			.and_then(|v| v.as_str())
			.unwrap_or("")
			.trim()
			.to_string(),
		author: obj
			.get("author")
			.and_then(|v| v.as_str())
			.unwrap_or("")
			.trim()
			.to_string(),
		minecraft: ManifestMinecraft {
			version: mc_ver,
			mod_loaders,
		},
		files,
		overrides,
	})
}

pub fn read_manifest_from_zip(zip_path: &Path) -> Result<ModpackManifest, String> {
	let file = File::open(zip_path).map_err(|e| e.to_string())?;
	let mut archive =
		ZipArchive::new(file).map_err(|e| format!("Не удалось открыть архив сборки: {e}"))?;

	for i in 0..archive.len() {
		let entry = archive.by_index(i).map_err(|e| e.to_string())?;
		if normalize_archive_path(entry.name()) != "manifest.json" {
			continue;
		}
		if is_zip_symlink(&entry) {
			return Err("Файл manifest.json не может быть символьной ссылкой.".into());
		}
		let mut buf = Vec::new();
		entry
			.take(MAX_MANIFEST_BYTES + 1)
			.read_to_end(&mut buf)
			.map_err(|e| e.to_string())?;
		if buf.len() as u64 > MAX_MANIFEST_BYTES {
			return Err("Файл manifest.json превышает допустимый размер.".into());
		}
		let val: Value = serde_json::from_slice(&buf)
			.map_err(|_| "Некорректный JSON в manifest.json.".to_string())?;
		return validate_manifest(&val);
	}

	Err("В архиве сборки отсутствует manifest.json.".into())
}

pub fn extract_overrides_from_zip(
	zip_path: &Path,
	overrides_folder: &str,
	instance_dir: &Path,
) -> Result<u64, String> {
	let file = File::open(zip_path).map_err(|e| e.to_string())?;
	let mut archive = ZipArchive::new(file)
		.map_err(|e| format!("Не удалось открыть архив для распаковки overrides: {e}"))?;
	let prefix = format!("{overrides_folder}/");
	let mut count = 0u64;

	for i in 0..archive.len() {
		let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
		let name = normalize_archive_path(entry.name());
		let Some(rel) = name.strip_prefix(&prefix) else {
			continue;
		};
		if rel.is_empty() {
			continue;
		}
		if is_zip_symlink(&entry) {
			return Err(format!("Символьные ссылки в overrides запрещены: \"{name}\""));
		}
		if rel.ends_with('/') {
			let trimmed = rel.trim_end_matches('/');
			if !trimmed.is_empty() {
				fs::create_dir_all(resolve_safe_sub_path(instance_dir, trimmed)?)
					.map_err(|e| e.to_string())?;
			}
			continue;
		}
		let target = resolve_safe_sub_path(instance_dir, rel)?;
		if let Some(parent) = target.parent() {
			fs::create_dir_all(parent).map_err(|e| e.to_string())?;
		}
		let mut out = File::create(&target).map_err(|e| e.to_string())?;
		io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
		count += 1;
	}

	Ok(count)
}