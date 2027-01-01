use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use futures_util::future::join_all;
use percent_encoding::{AsciiSet, CONTROLS, NON_ALPHANUMERIC, utf8_percent_encode};
use regex::Regex;
use reqwest::{Client, Method};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use url::form_urlencoded;
use zip::ZipArchive;

use crate::runtime::is_zip_symlink;
use crate::utils::{
	AppError, download_file, file_matches_sha1, file_matches_sha512, normalize_archive_path,
	request_json, resolve_safe_sub_path, run_pool, safe_file_name,
};

const MODRINTH_API: &str = "https://api.modrinth.com/v2";
const MAX_MRPACK_INDEX_BYTES: u64 = 10 * 1024 * 1024;

/// Path-segment encoding: keep unreserved `-`, `_`, `.`, `~` unencoded
/// (as required by RFC 3986 for path segments). Everything else that could
/// be dangerous in a URL path segment is percent-encoded.
const PATH_SEG_ENCODE_SET: &AsciiSet = &CONTROLS
	.add(b' ')
	.add(b'"')
	.add(b'#')
	.add(b'%')
	.add(b'/')
	.add(b'<')
	.add(b'>')
	.add(b'?')
	.add(b'[')
	.add(b'\\')
	.add(b']')
	.add(b'^')
	.add(b'`')
	.add(b'{')
	.add(b'|')
	.add(b'}');

static CATEGORY_CACHE: LazyLock<Mutex<HashMap<String, Vec<ModrinthCategory>>>> =
	LazyLock::new(|| Mutex::new(HashMap::new()));

static MR_ICON_THUMB_RE: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(
		r"(?i)^(https://cdn\.modrinth\.com/data/[^/]+/[0-9a-f]+)_\d+\.(webp|png|jpe?g)(\?.*)?$",
	)
	.expect("mr icon regex")
});

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModrinthCategory {
	pub id: String,
	pub name: String,
	pub project_type: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub header: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthSearchArgs {
	pub query: Option<String>,
	pub project_type: String,
	pub game_version: Option<String>,
	pub mod_loader: Option<String>,
	pub categories: Option<Vec<String>>,
	pub sort: Option<String>,
	pub limit: Option<u32>,
	pub offset: Option<u32>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ModrinthFile {
	pub url: String,
	pub filename: String,
	pub sha1: Option<String>,
	pub sha512: Option<String>,
	pub size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MrpackHashes {
	pub sha1: Option<String>,
	pub sha512: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
pub struct MrpackEnv {
	pub client: Option<String>,
	pub server: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
pub struct MrpackFile {
	pub path: String,
	pub hashes: Option<MrpackHashes>,
	pub env: Option<MrpackEnv>,
	pub downloads: Vec<String>,
	#[serde(rename = "fileSize")]
	pub file_size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MrpackIndex {
	#[serde(rename = "formatVersion")]
	pub format_version: u32,
	pub game: String,
	#[serde(rename = "versionId")]
	pub version_id: Option<String>,
	pub name: String,
	pub summary: Option<String>,
	pub files: Vec<MrpackFile>,
	pub dependencies: HashMap<String, String>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ModrinthFallbackResult {
	pub file_path: PathBuf,
	pub file_name: String,
	pub project_id: String,
	pub version_id: String,
	pub project_title: String,
	pub author: String,
	pub summary: String,
	pub icon_url: Option<String>,
	pub website_url: String,
	pub version_name: String,
	pub date_published: Option<String>,
	pub sha1: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModLoaderRef {
	pub id: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub primary: Option<bool>,
}

/// Encode a string for use as a *query parameter value*.
/// Uses NON_ALPHANUMERIC — suitable for `?ids=...` where we want
/// full encoding of special characters.
fn encode_seg(s: &str) -> String {
	utf8_percent_encode(s, NON_ALPHANUMERIC).to_string()
}

/// Encode a string for use as a *path segment* (e.g. `/project/<id>`).
/// Preserves unreserved characters `-`, `_`, `.`, `~`.
fn encode_path_seg(s: &str) -> String {
	utf8_percent_encode(s, PATH_SEG_ENCODE_SET).to_string()
}

fn normalize_compare(value: &str) -> String {
	value
		.to_lowercase()
		.chars()
		.filter(|c| c.is_alphanumeric())
		.collect()
}

pub async fn get_modrinth_categories(
	http: &Client,
	project_type: &str,
	cancel: &CancellationToken,
) -> Result<Vec<ModrinthCategory>, AppError> {
	if let Ok(cache) = CATEGORY_CACHE.lock()
		&& let Some(hit) = cache.get(project_type)
	{
		return Ok(hit.clone());
	}

	let url = format!("{MODRINTH_API}/tag/category");
	let raw = request_json(http, &url, "", Method::GET, None, cancel).await?;
	let mut list: Vec<ModrinthCategory> = raw
		.as_array()
		.map(|arr| {
			arr.iter()
				.filter(|c| c.get("project_type").and_then(|v| v.as_str()) == Some(project_type))
				.filter_map(|c| {
					let name = c.get("name")?.as_str()?.to_string();
					Some(ModrinthCategory {
						id: name.clone(),
						name,
						project_type: project_type.to_string(),
						header: c.get("header").and_then(|v| v.as_str()).map(String::from),
					})
				})
				.collect()
		})
		.unwrap_or_default();
	list.sort_by(|a, b| a.name.cmp(&b.name));

	if let Ok(mut cache) = CATEGORY_CACHE.lock() {
		cache.insert(project_type.to_string(), list.clone());
	}
	Ok(list)
}

pub fn candidate_full_modrinth_icon(url: &str) -> Option<String> {
	let url = url.trim();
	if url.is_empty() {
		return None;
	}
	MR_ICON_THUMB_RE
		.captures(url)
		.map(|c| format!("{}.png", &c[1]))
}

async fn head_ok(http: &Client, url: &str) -> bool {
	match http
		.head(url)
		.header("User-Agent", "FractalLauncher/0.6.5 (https://github.com/CatCosYT/FractalLauncher; catcosyt@gmail.com)")
		.send()
		.await
	{
		Ok(resp) => resp.status().is_success(),
		Err(_) => false,
	}
}

pub async fn upgrade_modrinth_icon_fields(http: &Client, hit: &mut Value) {
	let Some(obj) = hit.as_object_mut() else {
		return;
	};
	let Some(original) = obj
		.get("icon_url")
		.and_then(|v| v.as_str())
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.map(str::to_owned)
	else {
		return;
	};

	obj.entry("raw_icon_url".to_string())
		.or_insert_with(|| Value::String(original.clone()));

	let Some(png_candidate) = candidate_full_modrinth_icon(&original) else {
		return;
	};
	if png_candidate == original {
		return;
	}

	if head_ok(http, &png_candidate).await {
		obj.insert("icon_url".into(), Value::String(png_candidate));
		return;
	}
	let webp_candidate = png_candidate.replacen(".png", ".webp", 1);
	if webp_candidate != original && head_ok(http, &webp_candidate).await {
		obj.insert("icon_url".into(), Value::String(webp_candidate));
	}
}

pub async fn upgrade_modrinth_search_icons(http: &Client, mut res: Value) -> Value {
	let Some(hits) = res.get_mut("hits").and_then(|h| h.as_array_mut()) else {
		return res;
	};

	let originals: Vec<String> = hits
		.iter()
		.map(|h| h.get("icon_url").and_then(|v| v.as_str()).unwrap_or("").to_string())
		.collect();

	let mut resolved: Vec<(String, String)> = Vec::with_capacity(originals.len());
	for chunk in originals.chunks(12) {
		let handles = chunk.iter().map(|original| {
			let client = http.clone();
			let original = original.clone();
			async move {
				if original.is_empty() {
					return (String::new(), String::new());
				}
				let mut probe = json!({ "icon_url": original });
				upgrade_modrinth_icon_fields(&client, &mut probe).await;
				(
					probe.get("icon_url").and_then(|v| v.as_str()).unwrap_or("").to_string(),
					probe.get("raw_icon_url").and_then(|v| v.as_str()).unwrap_or("").to_string(),
				)
			}
		});
		resolved.extend(join_all(handles).await);
	}

	for (hit, (icon, raw)) in hits.iter_mut().zip(resolved.into_iter()) {
		if let Some(obj) = hit.as_object_mut() {
			if !raw.is_empty() {
				obj.insert("raw_icon_url".into(), Value::String(raw));
			}
			if !icon.is_empty() {
				obj.insert("icon_url".into(), Value::String(icon));
			}
		}
	}
	res
}

/// Raw search: no icon upgrades. Use this in fallback paths to avoid
/// hitting the CDN with extra HEAD requests.
pub async fn search_modrinth_raw(
	http: &Client,
	args: &ModrinthSearchArgs,
	cancel: &CancellationToken,
) -> Result<Value, AppError> {
	let mut facets: Vec<Vec<String>> = vec![vec![format!("project_type:{}", args.project_type)]];

	if let Some(gv) = args.game_version.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
		facets.push(vec![format!("versions:{gv}")]);
	}
	if let Some(ld_raw) = args.mod_loader.as_deref().map(str::trim).filter(|s| !s.is_empty())
		&& (args.project_type == "mod" || args.project_type == "modpack")
	{
		let ld = ld_raw.to_lowercase();
		if ld == "neoforge" && args.game_version.as_deref().map(str::trim) == Some("1.20.1") {
			facets.push(vec!["categories:neoforge".into(), "categories:forge".into()]);
		} else if ld != "vanilla" {
			facets.push(vec![format!("categories:{ld}")]);
		}
	}
	if let Some(cats) = &args.categories {
		for c in cats {
			let trimmed = c.trim();
			if !trimmed.is_empty() {
				facets.push(vec![format!("categories:{trimmed}")]);
			}
		}
	}

	let facets_json = serde_json::to_string(&facets).unwrap_or_else(|_| "[]".into());
	let limit = args.limit.unwrap_or(24).min(50).to_string();
	let offset = args.offset.unwrap_or(0).to_string();
	let index = args.sort.as_deref().unwrap_or("relevance");

	let query_str = {
		let mut qs = form_urlencoded::Serializer::new(String::new());
		qs.append_pair("facets", &facets_json);
		qs.append_pair("index", index);
		qs.append_pair("limit", &limit);
		qs.append_pair("offset", &offset);
		if let Some(q) = args.query.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
			qs.append_pair("query", q);
		}
		qs.finish()
	};

	let url = format!("{MODRINTH_API}/search?{query_str}");
	request_json(http, &url, "", Method::GET, None, cancel).await
}

/// Search with icon upgrades applied.
pub async fn search_modrinth(
	http: &Client,
	args: &ModrinthSearchArgs,
	cancel: &CancellationToken,
) -> Result<Value, AppError> {
	let res = search_modrinth_raw(http, args, cancel).await?;
	Ok(upgrade_modrinth_search_icons(http, res).await)
}

pub async fn get_modrinth_project(
	http: &Client,
	id_or_slug: &str,
	cancel: &CancellationToken,
) -> Result<Value, AppError> {
	let url = format!("{MODRINTH_API}/project/{}", encode_path_seg(id_or_slug));
	request_json(http, &url, "", Method::GET, None, cancel).await
}

/// Fetch a single specific version by its ID (no need to download the whole list).
pub async fn get_modrinth_version(
	http: &Client,
	version_id: &str,
	cancel: &CancellationToken,
) -> Result<Value, AppError> {
	let url = format!("{MODRINTH_API}/version/{}", encode_path_seg(version_id));
	request_json(http, &url, "", Method::GET, None, cancel).await
}

pub async fn get_modrinth_versions(
	http: &Client,
	id_or_slug: &str,
	loaders: Option<&[String]>,
	game_versions: Option<&[String]>,
	cancel: &CancellationToken,
) -> Result<Vec<Value>, AppError> {
	let query = {
		let mut qs = form_urlencoded::Serializer::new(String::new());
		let mut has_q = false;
		if let Some(l) = loaders
			&& !l.is_empty()
		{
			qs.append_pair("loaders", &serde_json::to_string(l).unwrap_or_default());
			has_q = true;
		}
		if let Some(gv) = game_versions
			&& !gv.is_empty()
		{
			qs.append_pair("game_versions", &serde_json::to_string(gv).unwrap_or_default());
			has_q = true;
		}
		if has_q {
			format!("?{}", qs.finish())
		} else {
			String::new()
		}
	};
	let url = format!("{MODRINTH_API}/project/{}/version{query}", encode_path_seg(id_or_slug));
	let val = request_json(http, &url, "", Method::GET, None, cancel).await?;
	Ok(val.as_array().cloned().unwrap_or_default())
}

pub fn slim_modrinth_versions(versions: Vec<Value>) -> Vec<Value> {
	versions
		.into_iter()
		.map(|mut v| {
			let files: Vec<Value> = v
				.get("files")
				.and_then(|f| f.as_array())
				.map(|arr| {
					arr.iter()
						.map(|f| {
							json!({
								"url": f.get("url"),
								"filename": f.get("filename"),
								"size": f.get("size"),
								"primary": f.get("primary"),
							})
						})
						.collect()
				})
				.unwrap_or_default();

			json!({
				"id": v.get_mut("id").map(Value::take),
				"name": v.get_mut("name").map(Value::take),
				"version_number": v.get_mut("version_number").map(Value::take),
				"version_type": v.get_mut("version_type").map(Value::take),
				"date_published": v.get_mut("date_published").map(Value::take),
				"game_versions": v.get_mut("game_versions").map(Value::take),
				"loaders": v.get_mut("loaders").map(Value::take),
				"files": files,
			})
		})
		.collect()
}

pub async fn get_modrinth_projects_batch(
	http: &Client,
	project_ids: &[String],
	cancel: &CancellationToken,
) -> HashMap<String, Value> {
	let mut map = HashMap::new();
	let mut unique: Vec<String> = Vec::new();
	for id in project_ids {
		if !id.is_empty() && !unique.contains(id) {
			unique.push(id.clone());
		}
	}
	for chunk in unique.chunks(100) {
		let ids_json = serde_json::to_string(chunk).unwrap_or_else(|_| "[]".into());
		let url = format!("{MODRINTH_API}/projects?ids={}", encode_seg(&ids_json));
		if let Ok(val) = request_json(http, &url, "", Method::GET, None, cancel).await
			&& let Some(arr) = val.as_array()
		{
			for p in arr {
				if let Some(id) = p.get("id").and_then(|v| v.as_str()) {
					map.insert(id.to_string(), p.clone());
				}
			}
		}
	}
	map
}

pub async fn lookup_modrinth_by_sha1(
	http: &Client,
	hashes: &[String],
	cancel: &CancellationToken,
) -> HashMap<String, Value> {
	let mut result = HashMap::new();
	for chunk in hashes.chunks(100) {
		let body = json!({ "hashes": chunk, "algorithm": "sha1" });
		let url = format!("{MODRINTH_API}/version_files");
		if let Ok(val) = request_json(http, &url, "", Method::POST, Some(&body), cancel).await
			&& let Some(obj) = val.as_object()
		{
			for (k, v) in obj {
				result.insert(k.to_lowercase(), v.clone());
			}
		}
	}
	result
}

pub async fn check_modrinth_updates_by_sha1(
	http: &Client,
	hashes: &[String],
	loaders: &[String],
	game_versions: &[String],
	cancel: &CancellationToken,
) -> HashMap<String, Value> {
	let mut result = HashMap::new();
	for chunk in hashes.chunks(100) {
		let body = json!({
			"hashes": chunk,
			"algorithm": "sha1",
			"loaders": loaders,
			"game_versions": game_versions,
		});
		let url = format!("{MODRINTH_API}/version_files/update");
		if let Ok(val) = request_json(http, &url, "", Method::POST, Some(&body), cancel).await
			&& let Some(obj) = val.as_object()
		{
			for (k, v) in obj {
				result.insert(k.to_lowercase(), v.clone());
			}
		}
	}
	result
}

pub fn pick_modrinth_primary_file(version: &Value) -> Option<ModrinthFile> {
	let files = version.get("files")?.as_array()?;
	let chosen = files
		.iter()
		.find(|f| {
			f.get("primary").and_then(|v| v.as_bool()) == Some(true)
				&& f.get("url").and_then(|u| u.as_str()).is_some()
		})
		.or_else(|| files.iter().find(|f| f.get("url").and_then(|u| u.as_str()).is_some()))?;
	Some(ModrinthFile {
		url: chosen.get("url")?.as_str()?.to_string(),
		filename: chosen
			.get("filename")
			.and_then(|v| v.as_str())
			.unwrap_or("download.jar")
			.to_string(),
		sha1: chosen
			.get("hashes")
			.and_then(|h| h.get("sha1"))
			.and_then(|v| v.as_str())
			.map(String::from),
		sha512: chosen
			.get("hashes")
			.and_then(|h| h.get("sha512"))
			.and_then(|v| v.as_str())
			.map(String::from),
		size: chosen.get("size").and_then(|v| v.as_u64()),
	})
}

/// Strict version picker: only picks compatible versions by default.
/// When `allow_incompatible_fallback` is `false` and no compatible
/// version exists, returns `None` (instead of silently substituting
/// an unrelated version).
pub fn pick_best_modrinth_version_strict(
	versions: &[Value],
	mc_version: Option<&str>,
	loader_type: Option<&str>,
	allow_incompatible_fallback: bool,
) -> Option<Value> {
	if versions.is_empty() {
		return None;
	}
	let loader_norm = loader_type.unwrap_or("").trim().to_lowercase();
	let mc = mc_version.map(str::trim).filter(|s| !s.is_empty());

	let mut compatible: Vec<&Value> = versions
		.iter()
		.filter(|v| {
			let gvs: Vec<&str> = v
				.get("game_versions")
				.and_then(|a| a.as_array())
				.map(|arr| arr.iter().filter_map(|x| x.as_str()).collect())
				.unwrap_or_default();
			let lds: Vec<String> = v
				.get("loaders")
				.and_then(|a| a.as_array())
				.map(|arr| {
					arr.iter()
						.filter_map(|x| x.as_str().map(str::to_lowercase))
						.collect()
				})
				.unwrap_or_default();

			if let Some(m) = mc
				&& !gvs.is_empty()
				&& !gvs.contains(&m)
			{
				return false;
			}
			if !loader_norm.is_empty() && loader_norm != "vanilla" && !lds.is_empty() {
				if loader_norm == "neoforge" && mc == Some("1.20.1") {
					if !lds.iter().any(|l| l == "neoforge" || l == "forge") {
						return false;
					}
				} else if !lds.iter().any(|l| l == &loader_norm || l == "minecraft") {
					return false;
				}
			}
			pick_modrinth_primary_file(v).is_some()
		})
		.collect();

	if compatible.is_empty() {
		if !allow_incompatible_fallback {
			return None;
		}
		compatible = versions
			.iter()
			.filter(|v| pick_modrinth_primary_file(v).is_some())
			.collect();
	}
	if compatible.is_empty() {
		return None;
	}

	compatible.sort_by(|a, b| {
		let rank = |v: &Value| match v.get("version_type").and_then(|x| x.as_str()) {
			Some("release") => 0u8,
			Some("beta") => 1u8,
			_ => 2u8,
		};
		let r = rank(a).cmp(&rank(b));
		if r != std::cmp::Ordering::Equal {
			return r;
		}
		let da = a.get("date_published").and_then(|x| x.as_str()).unwrap_or("");
		let db = b.get("date_published").and_then(|x| x.as_str()).unwrap_or("");
		db.cmp(da)
	});

	compatible.first().map(|v| (*v).clone())
}

/// Non-strict variant — allowed to fall back to any version with a file.
pub fn pick_best_modrinth_version(
	versions: &[Value],
	mc_version: Option<&str>,
	loader_type: Option<&str>,
) -> Option<Value> {
	pick_best_modrinth_version_strict(versions, mc_version, loader_type, true)
}

pub async fn find_and_download_from_modrinth_fallback(
	http: &Client,
	query_name: &str,
	slug_hint: Option<&str>,
	project_type: &str,
	mc_version: Option<&str>,
	loader_type: Option<&str>,
	dest_dir: &Path,
	strict_match: bool,
	cancel: &CancellationToken,
) -> Result<Option<ModrinthFallbackResult>, AppError> {
	let clean_name = query_name.trim();
	if clean_name.is_empty() && slug_hint.unwrap_or("").is_empty() {
		return Ok(None);
	}

	let query = if !clean_name.is_empty() {
		clean_name
	} else {
		slug_hint.unwrap_or("")
	};

	let search_args = ModrinthSearchArgs {
		query: Some(query.to_string()),
		project_type: project_type.to_string(),
		game_version: mc_version.map(String::from),
		mod_loader: if project_type == "mod" {
			loader_type.map(String::from)
		} else {
			None
		},
		categories: None,
		sort: Some("relevance".into()),
		limit: Some(10),
		offset: Some(0),
	};

	// Use raw search — avoid CDN HEAD requests during fallback matching.
	let mut res = search_modrinth_raw(http, &search_args, cancel).await?;
	let mut hits = res.get("hits").and_then(|v| v.as_array()).cloned().unwrap_or_default();

	if hits.is_empty() && !strict_match && mc_version.is_some() {
		let broader = ModrinthSearchArgs {
			game_version: None,
			mod_loader: None,
			..search_args
		};
		res = search_modrinth_raw(http, &broader, cancel).await?;
		hits = res.get("hits").and_then(|v| v.as_array()).cloned().unwrap_or_default();
	}
	if hits.is_empty() {
		return Ok(None);
	}

	let target_norm = normalize_compare(clean_name);
	let slug_norm = slug_hint.map(normalize_compare).unwrap_or_default();

	let mut best_hit: Option<&Value> = None;
	let mut best_score: i32 = -1;
	for hit in &hits {
		let title_norm = normalize_compare(hit.get("title").and_then(|v| v.as_str()).unwrap_or(""));
		let hit_slug_norm =
			normalize_compare(hit.get("slug").and_then(|v| v.as_str()).unwrap_or(""));
		let mut score = 0;
		if !slug_norm.is_empty() && hit_slug_norm == slug_norm {
			score += 100;
		}
		if !target_norm.is_empty() {
			if title_norm == target_norm {
				score += 90;
			} else if title_norm.contains(&target_norm) {
				score += 45;
			} else if target_norm.contains(&title_norm) && title_norm.len() >= 4 {
				score += 35;
			}
		}
		if score > best_score {
			best_score = score;
			best_hit = Some(hit);
		}
	}

	if strict_match && best_score < 40 {
		return Ok(None);
	}
	let Some(chosen) = best_hit.or_else(|| hits.first()) else {
		return Ok(None);
	};

	let project_id = chosen
		.get("project_id")
		.and_then(|v| v.as_str())
		.unwrap_or("")
		.to_string();
	if project_id.is_empty() {
		return Ok(None);
	}

	// Server-side version filtering: apply loader/game-version filters directly
	// in the Modrinth API call to cut down payload and avoid client-side misses.
	let loader_filter = if project_type == "mod" {
		loader_type
			.map(|l| l.trim().to_lowercase())
			.filter(|l| !l.is_empty() && l != "vanilla")
			.map(|l| {
				if l == "neoforge" && mc_version == Some("1.20.1") {
					vec!["neoforge".to_string(), "forge".to_string()]
				} else {
					vec![l]
				}
			})
	} else {
		None
	};
	let gv_filter = mc_version
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.map(|s| vec![s.to_string()]);
	let mut versions = get_modrinth_versions(
		http,
		&project_id,
		loader_filter.as_deref(),
		gv_filter.as_deref(),
		cancel,
	)
	.await?;
	if versions.is_empty() && !strict_match {
		versions = get_modrinth_versions(http, &project_id, None, None, cancel).await?;
	}

	// In strict mode, don't silently substitute an incompatible version.
	let best_ver = pick_best_modrinth_version_strict(
		&versions,
		mc_version,
		loader_type,
		!strict_match,
	);
	let Some(best_ver) = best_ver else {
		return Ok(None);
	};

	let Some(file) = pick_modrinth_primary_file(&best_ver) else {
		return Ok(None);
	};

	fs::create_dir_all(dest_dir)?;
	let safe_file = safe_file_name(&file.filename);
	let dest_path = resolve_safe_sub_path(dest_dir, &safe_file).map_err(AppError::Other)?;

	if !file_matches_sha1(&dest_path, file.sha1.as_deref()) {
		download_file(http, &file.url, &dest_path, "", cancel).await?;
		if file.sha1.is_some() && !file_matches_sha1(&dest_path, file.sha1.as_deref()) {
			return Err(AppError::Other(format!(
				"Хэш SHA1 файла {safe_file} с Modrinth не совпал."
			)));
		}
	}

	let slug = chosen
		.get("slug")
		.and_then(|v| v.as_str())
		.unwrap_or(&project_id);

	Ok(Some(ModrinthFallbackResult {
		file_path: dest_path,
		file_name: safe_file.clone(),
		project_id: project_id.clone(),
		version_id: best_ver
			.get("id")
			.and_then(|v| v.as_str())
			.unwrap_or("")
			.to_string(),
		project_title: chosen
			.get("title")
			.and_then(|v| v.as_str())
			.unwrap_or(clean_name)
			.to_string(),
		author: chosen
			.get("author")
			.and_then(|v| v.as_str())
			.unwrap_or("Modrinth")
			.to_string(),
		summary: chosen
			.get("description")
			.and_then(|v| v.as_str())
			.unwrap_or("")
			.to_string(),
		icon_url: chosen.get("icon_url").and_then(|v| v.as_str()).map(String::from),
		website_url: format!("https://modrinth.com/{project_type}/{slug}"),
		version_name: best_ver
			.get("name")
			.or_else(|| best_ver.get("version_number"))
			.and_then(|v| v.as_str())
			.unwrap_or(&safe_file)
			.to_string(),
		date_published: best_ver
			.get("date_published")
			.and_then(|v| v.as_str())
			.map(String::from),
		sha1: file.sha1,
	}))
}

pub fn read_mrpack_index(mrpack_path: &Path) -> Result<MrpackIndex, String> {
	let file = File::open(mrpack_path).map_err(|e| e.to_string())?;
	let mut archive =
		ZipArchive::new(file).map_err(|e| format!("Не удалось открыть архив .mrpack: {e}"))?;

	for i in 0..archive.len() {
		let entry = archive.by_index(i).map_err(|e| e.to_string())?;
		if normalize_archive_path(entry.name()) != "modrinth.index.json" {
			continue;
		}
		if is_zip_symlink(&entry) {
			return Err("Файл modrinth.index.json не может быть символьной ссылкой.".into());
		}
		let mut buf = Vec::new();
		entry
			.take(MAX_MRPACK_INDEX_BYTES + 1)
			.read_to_end(&mut buf)
			.map_err(|e| e.to_string())?;
		if buf.len() as u64 > MAX_MRPACK_INDEX_BYTES {
			return Err("Файл modrinth.index.json превышает допустимый размер.".into());
		}
		let parsed: MrpackIndex = serde_json::from_slice(&buf)
			.map_err(|_| "Некорректный JSON в modrinth.index.json.".to_string())?;
		if parsed.format_version != 1 || parsed.game != "minecraft" || parsed.name.is_empty() {
			return Err("Некорректная структура modrinth.index.json.".into());
		}
		if !parsed.dependencies.contains_key("minecraft") {
			return Err("В modrinth.index.json отсутствует версия Minecraft.".into());
		}
		return Ok(parsed);
	}

	Err("В архиве .mrpack отсутствует modrinth.index.json.".into())
}

pub fn extract_mrpack_overrides(mrpack_path: &Path, instance_dir: &Path) -> Result<u64, String> {
	let file = File::open(mrpack_path).map_err(|e| e.to_string())?;
	let mut archive = ZipArchive::new(file)
		.map_err(|e| format!("Не удалось открыть .mrpack для распаковки overrides: {e}"))?;
	let mut count = 0u64;

	for i in 0..archive.len() {
		let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
		let name = normalize_archive_path(entry.name());
		let rel = if let Some(r) = name.strip_prefix("overrides/") {
			r
		} else if let Some(r) = name.strip_prefix("client-overrides/") {
			r
		} else {
			continue;
		};
		if rel.is_empty() {
			continue;
		}
		if is_zip_symlink(&entry) {
			return Err(format!("Символьные ссылки в .mrpack запрещены: \"{name}\""));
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

pub fn extract_mrpack_loaders(dependencies: &HashMap<String, String>) -> Vec<ModLoaderRef> {
	if let Some(v) = dependencies.get("fabric-loader") {
		vec![ModLoaderRef {
			id: format!("fabric-{v}"),
			primary: Some(true),
		}]
	} else if let Some(v) = dependencies.get("neoforge") {
		vec![ModLoaderRef {
			id: format!("neoforge-{v}"),
			primary: Some(true),
		}]
	} else if let Some(v) = dependencies.get("forge") {
		vec![ModLoaderRef {
			id: format!("forge-{v}"),
			primary: Some(true),
		}]
	} else {
		Vec::new()
	}
}

pub struct MrpackDownloadReport {
	pub installed: u64,
	pub failed: Vec<(String, String)>,
	pub sha1_to_file: HashMap<String, String>,
}

pub async fn download_mrpack_files(
	http: &Client,
	index: &MrpackIndex,
	instance_dir: &Path,
	concurrency: usize,
	cancel: &CancellationToken,
	on_progress: Arc<dyn Fn(u64, u64) + Send + Sync>,
) -> Result<MrpackDownloadReport, AppError> {
	let client_files: Vec<MrpackFile> = index
		.files
		.iter()
		.filter(|f| {
			f.env.as_ref().and_then(|e| e.client.as_deref()) != Some("unsupported")
				&& !f.downloads.is_empty()
		})
		.cloned()
		.collect();

	let total = client_files.len() as u64;
	let installed = Arc::new(AtomicUsize::new(0));
	let processed = Arc::new(AtomicUsize::new(0));
	let failed = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
	let sha1_map = Arc::new(Mutex::new(HashMap::<String, String>::new()));

	let http_c = http.clone();
	let inst_dir = instance_dir.to_path_buf();
	let cancel_c = cancel.clone();
	let installed_c = installed.clone();
	let processed_c = processed.clone();
	let failed_c = failed.clone();
	let sha1_map_c = sha1_map.clone();

	run_pool(client_files, concurrency.clamp(1, 12), cancel, move |entry, _| {
		let http_c = http_c.clone();
		let inst_dir = inst_dir.clone();
		let cancel_c = cancel_c.clone();
		let installed_c = installed_c.clone();
		let processed_c = processed_c.clone();
		let failed_c = failed_c.clone();
		let sha1_map_c = sha1_map_c.clone();
		let on_progress = on_progress.clone();
		async move {
			let res: Result<(), AppError> = async {
				let target = resolve_safe_sub_path(&inst_dir, &entry.path).map_err(AppError::Other)?;
				let sha1 = entry.hashes.as_ref().and_then(|h| h.sha1.as_deref());
				let sha512 = entry.hashes.as_ref().and_then(|h| h.sha512.as_deref());

				let already_ok = target.exists()
					&& (sha1.is_none() || file_matches_sha1(&target, sha1))
					&& (sha512.is_none() || file_matches_sha512(&target, sha512));

				if !already_ok {
					let mut ok = false;
					let mut last_err: Option<AppError> = None;
					for url in &entry.downloads {
						match download_file(&http_c, url, &target, "", &cancel_c).await {
							Ok(_) => {
								if sha1.is_some() && !file_matches_sha1(&target, sha1) {
									last_err = Some(AppError::Other("Не совпал SHA1".into()));
									continue;
								}
								if sha512.is_some() && !file_matches_sha512(&target, sha512) {
									last_err = Some(AppError::Other("Не совпал SHA512".into()));
									continue;
								}
								ok = true;
								break;
							}
							Err(e) if e.is_cancelled() => return Err(e),
							Err(e) => last_err = Some(e),
						}
					}
					if !ok {
						return Err(last_err.unwrap_or_else(|| {
							AppError::Other("Не удалось скачать файл.".into())
						}));
					}
				}

				installed_c.fetch_add(1, Ordering::Relaxed);
				if let Some(h) = sha1
					&& entry.path.starts_with("mods/")
					&& let Some(fname) = target.file_name().map(|s| s.to_string_lossy().into_owned())
					&& let Ok(mut map) = sha1_map_c.lock()
				{
					map.insert(h.to_lowercase(), fname);
				}
				Ok(())
			}
			.await;

			match res {
				Ok(()) => {}
				Err(e) if e.is_cancelled() => return Err(e),
				Err(e) => {
					if let Ok(mut f) = failed_c.lock() {
						f.push((entry.path, e.to_string()));
					}
				}
			}

			let done = (processed_c.fetch_add(1, Ordering::Relaxed) + 1) as u64;
			on_progress(done, total);
			Ok(())
		}
	})
	.await?;

	Ok(MrpackDownloadReport {
		installed: installed.load(Ordering::Relaxed) as u64,
		failed: failed.lock().map(|v| v.clone()).unwrap_or_default(),
		sha1_to_file: sha1_map.lock().map(|m| m.clone()).unwrap_or_default(),
	})
}