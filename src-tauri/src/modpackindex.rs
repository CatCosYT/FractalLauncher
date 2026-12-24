use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use reqwest::{Client, Method};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;
use url::form_urlencoded;

use crate::utils::{AppError, request_json};

pub const MPI_API: &str = "https://www.modpackindex.com/api/v1";
pub const MPI_WEB: &str = "https://www.modpackindex.com";

const LIST_CACHE_TTL: Duration = Duration::from_secs(600);
const META_CACHE_TTL: Duration = Duration::from_secs(1800);
const MAX_CACHE_ENTRIES: usize = 160;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MpiModItem {
	pub id: u64,
	pub name: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub slug: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub curse_id: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub modrinth_id: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub thumbnail_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MpiAuthorItem {
	pub id: u64,
	pub name: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub slug: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MpiTagItem {
	pub id: String,
	pub name: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub slug: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MpiModpackItem {
	pub id: u64,
	pub name: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub slug: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub summary: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub thumbnail_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub url: Option<String>,
	#[serde(default)]
	pub authors: Vec<String>,
	#[serde(default)]
	pub mc_versions: Vec<String>,
	#[serde(default)]
	pub tags: Vec<String>,
	#[serde(default)]
	pub platforms: Vec<String>,
	#[serde(default)]
	pub downloads: u64,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub mod_count: Option<u32>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub updated_at: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub curse_id: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub modrinth_id: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub modrinth_slug: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MpiModpackModEntry {
	pub id: u64,
	pub name: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub slug: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub curse_id: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub modrinth_id: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub thumbnail_url: Option<String>,
	#[serde(default)]
	pub authors: Vec<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub url: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MpiSearchArgs {
	pub query: Option<String>,
	pub included_mods: Option<Vec<u64>>,
	pub excluded_mods: Option<Vec<u64>>,
	pub author_ids: Option<Vec<u64>>,
	pub author_query: Option<String>,
	pub mc_version: Option<String>,
	pub tags: Option<Vec<String>>,
	pub platform: Option<String>,
	pub min_mods: Option<u32>,
	pub max_mods: Option<u32>,
	pub sort: Option<String>,
	pub sort_order: Option<String>,
	pub limit: Option<u32>,
	pub page: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MpiSearchResult {
	pub total: u64,
	pub page: u32,
	pub limit: u32,
	pub has_more: bool,
	pub finder_url: String,
	pub items: Vec<MpiModpackItem>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MpiPackModsResult {
	pub modpack_id: u64,
	pub total: u64,
	pub page: u32,
	pub items: Vec<MpiModpackModEntry>,
}

struct Cached<T> {
	data: T,
	at: Instant,
}

static MODS_CACHE: LazyLock<Mutex<HashMap<String, Cached<Vec<MpiModItem>>>>> =
	LazyLock::new(|| Mutex::new(HashMap::new()));
static AUTHORS_CACHE: LazyLock<Mutex<HashMap<String, Cached<Vec<MpiAuthorItem>>>>> =
	LazyLock::new(|| Mutex::new(HashMap::new()));
static TAGS_CACHE: LazyLock<Mutex<Option<Cached<Vec<MpiTagItem>>>>> =
	LazyLock::new(|| Mutex::new(None));
static PACK_MODS_CACHE: LazyLock<Mutex<HashMap<String, Cached<MpiPackModsResult>>>> =
	LazyLock::new(|| Mutex::new(HashMap::new()));

fn cache_get<T: Clone>(map: &Mutex<HashMap<String, Cached<T>>>, key: &str, ttl: Duration) -> Option<T> {
	let guard = map.lock().ok()?;
	let hit = guard.get(key)?;
	if hit.at.elapsed() < ttl {
		Some(hit.data.clone())
	} else {
		None
	}
}

fn cache_put<T>(map: &Mutex<HashMap<String, Cached<T>>>, key: String, data: T, ttl: Duration) {
	if let Ok(mut guard) = map.lock() {
		if guard.len() >= MAX_CACHE_ENTRIES {
			guard.retain(|_, v| v.at.elapsed() < ttl);
			if guard.len() >= MAX_CACHE_ENTRIES
				&& let Some(oldest) = guard.iter().min_by_key(|(_, v)| v.at).map(|(k, _)| k.clone())
			{
				guard.remove(&oldest);
			}
		}
		guard.insert(key, Cached { data, at: Instant::now() });
	}
}

fn as_u64(v: Option<&Value>) -> Option<u64> {
	v.and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.trim().parse().ok())))
}

fn as_str_opt(v: Option<&Value>) -> Option<String> {
	v.and_then(|x| x.as_str())
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.map(String::from)
}

fn is_not_found(err: &AppError) -> bool {
	matches!(err, AppError::Http { status: 404 | 405, .. })
}

fn extract_curse_id(obj: &Value) -> Option<u64> {
	as_u64(obj.pointer("/curse_info/curse_id"))
		.or_else(|| as_u64(obj.pointer("/curse_info/id")))
		.or_else(|| as_u64(obj.get("curse_id")))
		.or_else(|| as_u64(obj.get("curseforge_id")))
}

fn extract_modrinth_slug_from_url(raw: &str) -> Option<String> {
	let lower = raw.to_ascii_lowercase();
	let pos = lower.find("modrinth.com/")?;
	let rest = &raw[pos + "modrinth.com/".len()..];
	let mut parts = rest.split('/').filter(|s| !s.is_empty());
	let kind = parts.next()?.to_ascii_lowercase();
	if matches!(kind.as_str(), "modpack" | "mod" | "resourcepack" | "shader" | "project") {
		let slug = parts.next()?.split(['?', '#']).next()?.trim();
		if !slug.is_empty() {
			return Some(slug.to_string());
		}
	}
	None
}

fn extract_modrinth_info(obj: &Value) -> (Option<String>, Option<String>) {
	let id = as_str_opt(obj.pointer("/modrinth_info/id"))
		.or_else(|| as_str_opt(obj.pointer("/modrinth_info/project_id")))
		.or_else(|| as_str_opt(obj.get("modrinth_id")));
	let slug = as_str_opt(obj.pointer("/modrinth_info/slug"))
		.or_else(|| as_str_opt(obj.get("modrinth_slug")))
		.or_else(|| {
			as_str_opt(obj.pointer("/links/modrinth"))
				.or_else(|| as_str_opt(obj.get("modrinth_url")))
				.and_then(|u| extract_modrinth_slug_from_url(&u))
		});
	(id, slug)
}

fn extract_names_list(v: Option<&Value>) -> Vec<String> {
	let Some(val) = v else { return Vec::new() };
	if let Some(s) = as_str_opt(Some(val)) {
		return vec![s];
	}
	let Some(arr) = val.as_array() else { return Vec::new() };
	let mut out = Vec::new();
	for item in arr {
		if let Some(s) = as_str_opt(Some(item)) {
			out.push(s);
		} else if let Some(s) = as_str_opt(item.get("name"))
			.or_else(|| as_str_opt(item.get("title")))
			.or_else(|| as_str_opt(item.get("slug")))
			.or_else(|| as_str_opt(item.get("version")))
		{
			out.push(s);
		}
	}
	out
}

fn extract_platforms(obj: &Value, curse_id: Option<u64>, mr_id: &Option<String>, mr_slug: &Option<String>) -> Vec<String> {
	let mut seen = HashSet::new();
	let mut out = Vec::new();
	let mut push = |p: &str| {
		let k = p.to_ascii_lowercase();
		if !k.is_empty() && seen.insert(k.clone()) {
			out.push(k);
		}
	};

	if curse_id.is_some() || as_str_opt(obj.pointer("/links/curseforge")).is_some() {
		push("curseforge");
	}
	if mr_id.is_some() || mr_slug.is_some() || as_str_opt(obj.pointer("/links/modrinth")).is_some() {
		push("modrinth");
	}
	if let Some(arr) = obj.get("platforms").and_then(|v| v.as_array()) {
		for p in arr {
			if let Some(s) = as_str_opt(Some(p)).or_else(|| as_str_opt(p.get("name"))) {
				push(&s);
			}
		}
	}
	if out.is_empty() {
		out.push("modpackindex".to_string());
	}
	out
}

fn parse_modpack_item(p: &Value) -> Option<MpiModpackItem> {
	let id = as_u64(p.get("id"))?;
	let name = as_str_opt(p.get("name"))?;
	let slug = as_str_opt(p.get("slug"));
	let curse_id = extract_curse_id(p);
	let (modrinth_id, modrinth_slug) = extract_modrinth_info(p);
	let platforms = extract_platforms(p, curse_id, &modrinth_id, &modrinth_slug);

	let url = as_str_opt(p.get("url"))
		.or_else(|| as_str_opt(p.pointer("/links/modpackindex")))
		.or_else(|| {
			Some(match &slug {
				Some(s) => format!("{MPI_WEB}/modpack/{id}/{s}"),
				None => format!("{MPI_WEB}/modpack/{id}"),
			})
		});

	let authors = {
		let mut a = extract_names_list(p.get("authors"));
		if a.is_empty() {
			a = extract_names_list(p.get("author"));
		}
		a
	};

	let mc_versions = {
		let mut v = extract_names_list(p.get("mc_versions"));
		if v.is_empty() {
			v = extract_names_list(p.get("versions"));
		}
		v
	};

	let tags = {
		let mut t = extract_names_list(p.get("categories"));
		if t.is_empty() {
			t = extract_names_list(p.get("tags"));
		}
		t
	};

	let mod_count = as_u64(p.get("mod_count"))
		.or_else(|| as_u64(p.get("mods_count")))
		.or_else(|| as_u64(p.get("num_mods")))
		.map(|n| n as u32);

	let downloads = as_u64(p.get("downloads"))
		.or_else(|| as_u64(p.pointer("/curse_info/downloads")))
		.or_else(|| as_u64(p.get("download_count")))
		.unwrap_or(0);

	Some(MpiModpackItem {
		id,
		name,
		slug,
		summary: as_str_opt(p.get("summary")).or_else(|| as_str_opt(p.get("description"))),
		thumbnail_url: as_str_opt(p.get("thumbnail_url"))
			.or_else(|| as_str_opt(p.get("icon_url")))
			.or_else(|| as_str_opt(p.pointer("/curse_info/thumbnail_url"))),
		url,
		authors,
		mc_versions,
		tags,
		platforms,
		downloads,
		mod_count,
		updated_at: as_str_opt(p.get("updated_at")).or_else(|| as_str_opt(p.get("last_updated"))),
		curse_id,
		modrinth_id,
		modrinth_slug,
	})
}

pub fn build_finder_url(args: &MpiSearchArgs) -> String {
	let mut qs = form_urlencoded::Serializer::new(String::new());
	if let Some(q) = args.query.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
		qs.append_pair("name", q);
	}
	if let Some(gv) = args.mc_version.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
		// ModpackIndex Finder использует дефисы вместо точек: 1.20.1 -> 1-20-1
		qs.append_pair("version", &gv.replace('.', "-"));
	}
	if let Some(inc) = args.included_mods.as_ref().filter(|v| !v.is_empty()) {
		let joined: Vec<String> = inc.iter().map(ToString::to_string).collect();
		qs.append_pair("included_mods", &joined.join(","));
	}
	if let Some(exc) = args.excluded_mods.as_ref().filter(|v| !v.is_empty()) {
		let joined: Vec<String> = exc.iter().map(ToString::to_string).collect();
		qs.append_pair("excluded_mods", &joined.join(","));
	}
	if let Some(tags) = args.tags.as_ref().filter(|v| !v.is_empty()) {
		qs.append_pair("tags", &tags.join(","));
	}
	if let Some(a) = args.author_query.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
		qs.append_pair("author", a);
	}
	let finished = qs.finish();
	if finished.is_empty() {
		format!("{MPI_WEB}/modpack/finder")
	} else {
		format!("{MPI_WEB}/modpack/finder?{finished}")
	}
}

pub fn fallback_tags() -> Vec<MpiTagItem> {
	const DEFAULTS: &[(&str, &str)] = &[
		("kitchen-sink", "Kitchen Sink"),
		("quests", "Quests"),
		("tech", "Tech"),
		("magic", "Magic"),
		("rpg", "RPG"),
		("adventure", "Adventure"),
		("exploration", "Exploration"),
		("skyblock", "Skyblock"),
		("expert", "Expert"),
		("hardcore", "Hardcore"),
		("lightweight", "Lightweight"),
		("optimization", "Optimization"),
		("combat", "Combat"),
		("horror", "Horror"),
		("multiplayer", "Multiplayer"),
		("vanilla-plus", "Vanilla+"),
		("building", "Building"),
		("farming", "Farming"),
	];
	DEFAULTS
		.iter()
		.map(|(slug, name)| MpiTagItem {
			id: (*slug).to_string(),
			name: (*name).to_string(),
			slug: Some((*slug).to_string()),
		})
		.collect()
}

/// Подтверждённый эндпоинт: GET /api/v1/mods?limit=...&name=...&page=1
pub async fn search_mods(
	http: &Client,
	query: &str,
	limit: u32,
	cancel: &CancellationToken,
) -> Result<Vec<MpiModItem>, AppError> {
	let clean = query.trim();
	if clean.is_empty() {
		return Ok(Vec::new());
	}
	let lim = limit.clamp(1, 25);
	let key = format!("{}:{lim}", clean.to_lowercase());
	if let Some(hit) = cache_get(&MODS_CACHE, &key, LIST_CACHE_TTL) {
		return Ok(hit);
	}

	let qs = form_urlencoded::Serializer::new(String::new())
		.append_pair("limit", &lim.to_string())
		.append_pair("name", clean)
		.append_pair("page", "1")
		.finish();
	let url = format!("{MPI_API}/mods?{qs}");
	let val = request_json(http, &url, "", Method::GET, None, cancel).await?;

	let items: Vec<MpiModItem> = val
		.get("data")
		.and_then(|v| v.as_array())
		.map(|arr| {
			arr.iter()
				.filter_map(|m| {
					let id = as_u64(m.get("id"))?;
					let name = as_str_opt(m.get("name"))?;
					let (mr_id, mr_slug) = extract_modrinth_info(m);
					Some(MpiModItem {
						id,
						name,
						slug: as_str_opt(m.get("slug")),
						curse_id: extract_curse_id(m),
						modrinth_id: mr_id.or(mr_slug),
						thumbnail_url: as_str_opt(m.get("thumbnail_url"))
							.or_else(|| as_str_opt(m.get("icon_url"))),
					})
				})
				.collect()
		})
		.unwrap_or_default();

	cache_put(&MODS_CACHE, key, items.clone(), LIST_CACHE_TTL);
	Ok(items)
}

/// Поиск авторов (пробуем /authors, при 404/405 возвращаем пустой список — UI всё равно принимает свободный ник).
pub async fn search_authors(
	http: &Client,
	query: &str,
	limit: u32,
	cancel: &CancellationToken,
) -> Result<Vec<MpiAuthorItem>, AppError> {
	let clean = query.trim();
	if clean.is_empty() {
		return Ok(Vec::new());
	}
	let lim = limit.clamp(1, 20);
	let key = format!("{}:{lim}", clean.to_lowercase());
	if let Some(hit) = cache_get(&AUTHORS_CACHE, &key, LIST_CACHE_TTL) {
		return Ok(hit);
	}

	let qs = form_urlencoded::Serializer::new(String::new())
		.append_pair("limit", &lim.to_string())
		.append_pair("name", clean)
		.append_pair("page", "1")
		.finish();

	let mut parsed: Option<Value> = None;
	for path in ["authors", "modpack/authors"] {
		let url = format!("{MPI_API}/{path}?{qs}");
		match request_json(http, &url, "", Method::GET, None, cancel).await {
			Ok(v) => {
				parsed = Some(v);
				break;
			}
			Err(e) if e.is_cancelled() => return Err(e),
			Err(e) if is_not_found(&e) => continue,
			Err(_) => return Ok(Vec::new()),
		}
	}

	let items: Vec<MpiAuthorItem> = parsed
		.as_ref()
		.and_then(|v| v.get("data"))
		.and_then(|v| v.as_array())
		.map(|arr| {
			arr.iter()
				.filter_map(|a| {
					let id = as_u64(a.get("id"))?;
					let name = as_str_opt(a.get("name"))?;
					Some(MpiAuthorItem {
						id,
						name,
						slug: as_str_opt(a.get("slug")),
						url: as_str_opt(a.get("url")),
					})
				})
				.collect()
		})
		.unwrap_or_default();

	cache_put(&AUTHORS_CACHE, key, items.clone(), LIST_CACHE_TTL);
	Ok(items)
}

/// Список категорий / тегов ModpackIndex (с фолбэком на популярные теги).
pub async fn get_tags(http: &Client, cancel: &CancellationToken) -> Result<Vec<MpiTagItem>, AppError> {
	if let Ok(guard) = TAGS_CACHE.lock()
		&& let Some(hit) = guard.as_ref()
		&& hit.at.elapsed() < META_CACHE_TTL
	{
		return Ok(hit.data.clone());
	}

	let mut parsed: Option<Value> = None;
	for endpoint in ["categories", "tags", "modpack/categories"] {
		let url = format!("{MPI_API}/{endpoint}?limit=100");
		match request_json(http, &url, "", Method::GET, None, cancel).await {
			Ok(v) => {
				parsed = Some(v);
				break;
			}
			Err(e) if e.is_cancelled() => return Err(e),
			Err(_) => continue,
		}
	}

	let mut items: Vec<MpiTagItem> = parsed
		.as_ref()
		.and_then(|v| v.get("data").or(Some(v)))
		.and_then(|v| v.as_array())
		.map(|arr| {
			arr.iter()
				.filter_map(|c| {
					let name = as_str_opt(c.get("name"))?;
					let slug = as_str_opt(c.get("slug"));
					let id = as_str_opt(c.get("id"))
						.or_else(|| as_u64(c.get("id")).map(|n| n.to_string()))
						.or_else(|| slug.clone())
						.unwrap_or_else(|| name.to_lowercase().replace(' ', "-"));
					Some(MpiTagItem { id, name, slug })
				})
				.collect()
		})
		.unwrap_or_default();

	if items.is_empty() {
		items = fallback_tags();
	} else {
		items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
	}

	if let Ok(mut guard) = TAGS_CACHE.lock() {
		*guard = Some(Cached {
			data: items.clone(),
			at: Instant::now(),
		});
	}
	Ok(items)
}

fn build_search_query(args: &MpiSearchArgs, array_style: bool, limit: u32, page: u32) -> String {
	let mut qs = form_urlencoded::Serializer::new(String::new());
	qs.append_pair("limit", &limit.to_string());
	qs.append_pair("page", &page.to_string());

	if let Some(q) = args.query.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
		qs.append_pair("name", q);
	}
	if let Some(gv) = args.mc_version.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
		if array_style {
			qs.append_pair("versions[]", gv);
		} else {
			qs.append_pair("mc_versions", gv);
		}
	}
	if let Some(inc) = args.included_mods.as_ref().filter(|v| !v.is_empty()) {
		if array_style {
			for id in inc {
				qs.append_pair("mods[]", &id.to_string());
			}
		} else {
			let csv: Vec<String> = inc.iter().map(ToString::to_string).collect();
			qs.append_pair("included_mods", &csv.join(","));
		}
	}
	if let Some(exc) = args.excluded_mods.as_ref().filter(|v| !v.is_empty()) {
		if array_style {
			for id in exc {
				qs.append_pair("exclude_mods[]", &id.to_string());
			}
		} else {
			let csv: Vec<String> = exc.iter().map(ToString::to_string).collect();
			qs.append_pair("excluded_mods", &csv.join(","));
		}
	}
	if let Some(aids) = args.author_ids.as_ref().filter(|v| !v.is_empty()) {
		let csv: Vec<String> = aids.iter().map(ToString::to_string).collect();
		qs.append_pair("authors", &csv.join(","));
	} else if let Some(aq) = args.author_query.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
		qs.append_pair("author", aq);
	}
	if let Some(tags) = args.tags.as_ref().filter(|v| !v.is_empty()) {
		if array_style {
			for t in tags {
				qs.append_pair("tags[]", t);
			}
		} else {
			qs.append_pair("tags", &tags.join(","));
		}
	}
	if let Some(plat) = args
		.platform
		.as_deref()
		.map(str::trim)
		.filter(|s| !s.is_empty() && *s != "all")
	{
		qs.append_pair("platform", plat);
	}
	if let Some(min_m) = args.min_mods {
		qs.append_pair("min_mods", &min_m.to_string());
	}
	if let Some(max_m) = args.max_mods {
		qs.append_pair("max_mods", &max_m.to_string());
	}
	if let Some(sort) = args.sort.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
		qs.append_pair("sort", sort);
		let order = args.sort_order.as_deref().unwrap_or("desc");
		qs.append_pair("sort_order", order);
	}
	qs.finish()
}

/// Поиск сборок по модам, исключениям, авторам, тегам, версиям и кол-ву модов.
pub async fn search_modpacks(
	http: &Client,
	args: &MpiSearchArgs,
	cancel: &CancellationToken,
) -> Result<MpiSearchResult, AppError> {
	let limit = args.limit.unwrap_or(24).clamp(1, 50);
	let page = args.page.unwrap_or(1).max(1);
	let finder_url = build_finder_url(args);

	let candidates = [
		format!("{MPI_API}/modpack/search?{}", build_search_query(args, false, limit, page)),
		format!("{MPI_API}/modpacks?{}", build_search_query(args, true, limit, page)),
		format!("{MPI_API}/modpacks?{}", build_search_query(args, false, limit, page)),
	];

	let mut payload: Option<Value> = None;
	let mut last_err: Option<AppError> = None;
	for url in candidates {
		match request_json(http, &url, "", Method::GET, None, cancel).await {
			Ok(val) => {
				payload = Some(val);
				break;
			}
			Err(e) if e.is_cancelled() => return Err(e),
			Err(e) if is_not_found(&e) => {
				last_err = Some(e);
				continue;
			}
			Err(e) => return Err(e),
		}
	}

	let val = payload.ok_or_else(|| {
		last_err.unwrap_or_else(|| AppError::Other("Не удалось получить ответ от ModpackIndex API.".into()))
	})?;

	let mut items: Vec<MpiModpackItem> = val
		.get("data")
		.or_else(|| val.get("items"))
		.and_then(|v| v.as_array())
		.map(|arr| arr.iter().filter_map(parse_modpack_item).collect())
		.unwrap_or_default();

	// Дополнительная локальная страховка фильтров, если провайдер не применил их строго
	if let Some(min_m) = args.min_mods {
		items.retain(|p| p.mod_count.map(|c| c >= min_m).unwrap_or(true));
	}
	if let Some(max_m) = args.max_mods {
		items.retain(|p| p.mod_count.map(|c| c <= max_m).unwrap_or(true));
	}
	if let Some(plat) = args
		.platform
		.as_deref()
		.map(|s| s.trim().to_ascii_lowercase())
		.filter(|s| !s.is_empty() && s != "all")
	{
		items.retain(|p| p.platforms.iter().any(|x| x == &plat));
	}

	let total = as_u64(val.pointer("/meta/total"))
		.or_else(|| as_u64(val.get("total")))
		.unwrap_or(items.len() as u64);

	let last_page = as_u64(val.pointer("/meta/last_page")).map(|n| n as u32);
	let has_more = match last_page {
		Some(lp) => page < lp,
		None => (page as u64 * limit as u64) < total || items.len() as u32 >= limit,
	};

	Ok(MpiSearchResult {
		total,
		page,
		limit,
		has_more,
		finder_url,
		items,
	})
}

/// Список модов внутри конкретной сборки ModpackIndex.
pub async fn get_modpack_mods(
	http: &Client,
	modpack_id: u64,
	limit: u32,
	page: u32,
	cancel: &CancellationToken,
) -> Result<MpiPackModsResult, AppError> {
	let lim = limit.clamp(1, 100);
	let pg = page.max(1);
	let key = format!("{modpack_id}:{lim}:{pg}");
	if let Some(hit) = cache_get(&PACK_MODS_CACHE, &key, META_CACHE_TTL) {
		return Ok(hit);
	}

	let url = format!("{MPI_API}/modpack/{modpack_id}/mods?limit={lim}&page={pg}");
	let val = request_json(http, &url, "", Method::GET, None, cancel).await?;

	let items: Vec<MpiModpackModEntry> = val
		.get("data")
		.and_then(|v| v.as_array())
		.map(|arr| {
			arr.iter()
				.filter_map(|m| {
					let id = as_u64(m.get("id"))?;
					let name = as_str_opt(m.get("name"))?;
					let (mr_id, mr_slug) = extract_modrinth_info(m);
					Some(MpiModpackModEntry {
						id,
						name,
						slug: as_str_opt(m.get("slug")),
						curse_id: extract_curse_id(m),
						modrinth_id: mr_id.or(mr_slug),
						thumbnail_url: as_str_opt(m.get("thumbnail_url"))
							.or_else(|| as_str_opt(m.get("icon_url"))),
						authors: extract_names_list(m.get("authors")),
						url: as_str_opt(m.get("url")),
					})
				})
				.collect()
		})
		.unwrap_or_default();

	let total = as_u64(val.pointer("/meta/total"))
		.or_else(|| as_u64(val.get("total")))
		.unwrap_or(items.len() as u64);

	let result = MpiPackModsResult {
		modpack_id,
		total,
		page: pg,
		items,
	};
	cache_put(&PACK_MODS_CACHE, key, result.clone(), META_CACHE_TTL);
	Ok(result)
}
