use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use regex::Regex;
use reqwest::{Client, Method};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::config::AppState;
use crate::curseforge::{
	CF_API, ManifestMinecraft, ManifestModEntry, ModpackManifest, get_curseforge_files,
	resolve_cf_download_url, resolve_project_metadata_map,
};
use crate::instances::{
	ModMetaRecord, ensure_profile_meta, list_instance_mods, read_mods_meta_cache,
	update_custom_mod_counts, write_mods_meta_cache,
};
use crate::l10n;
use crate::modrinth::{
	ModLoaderRef, find_and_download_from_modrinth_fallback, get_modrinth_project,
	get_modrinth_version, get_modrinth_versions, pick_best_modrinth_version_strict,
	pick_modrinth_primary_file,
};
use crate::runtime::{LoaderType, parse_mod_loader_id};
use crate::utils::{
	AppError, HashAlgo, download_file, file_matches_sha1, file_matches_sha512, hash_file_sync,
	request_json, resolve_safe_sub_path, run_pool, safe_file_name, safe_name,
};

const MODRINTH_API: &str = "https://api.modrinth.com/v2";
const MAX_DEP_DEPTH: usize = 4;
const MAX_DEP_ITEMS: usize = 40;
const EXPORT_OVERRIDE_CANDIDATES: &[&str] = &[
	"config",
	"defaultconfigs",
	"kubejs",
	"scripts",
	"datapacks",
	"resourcepacks",
	"shaderpacks",
	"options.txt",
	"icon.png",
];

const PATH_SEG_ENCODE: &AsciiSet = &CONTROLS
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

fn enc_seg(s: &str) -> String {
	utf8_percent_encode(s, PATH_SEG_ENCODE).to_string()
}

fn tr(ru: &'static str, en: &'static str) -> String {
	if l10n::is_ru() {
		ru.to_string()
	} else {
		en.to_string()
	}
}

fn loader_tag_cf(loader: LoaderType) -> &'static str {
	match loader {
		LoaderType::Fabric => "Fabric",
		LoaderType::Forge => "Forge",
		LoaderType::Neoforge => "NeoForge",
		LoaderType::Vanilla => "",
	}
}

// ============================================================================
// 1. АВТОРАЗРЕШЕНИЕ ЗАВИСИМОСТЕЙ МОДОВ (Modrinth + CurseForge)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedDependency {
	pub provider: String,
	pub project_id: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub mod_id: Option<u64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub version_id: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub file_id: Option<u64>,
	pub title: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub file_name: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub version_name: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub logo_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub summary: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub website_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub download_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub sha1: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub sha512: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub required_by: Option<String>,
	#[serde(default = "default_true")]
	pub required: bool,
	#[serde(default = "default_dep_type")]
	pub dependency_type: String, // "required" | "optional"
	pub downloadable: bool,
	pub restricted: bool,
	pub depth: usize,
}

fn default_dep_type() -> String {
	"required".into()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyPlan {
	pub items: Vec<ResolvedDependency>,
	pub required_count: usize,
	pub optional_count: usize,
	pub already_installed: usize,
	pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveDepsArgs {
	pub instance_id: String,
	pub provider: Option<String>,
	pub project_id: Option<String>,
	pub version_id: Option<String>,
	pub mod_id: Option<u64>,
	pub file_id: Option<u64>,
	#[serde(default)]
	pub include_optional: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallDepsResult {
	pub installed: Vec<String>,
	pub rescued: Vec<String>,
	pub failed: Vec<(String, String)>,
}

fn installed_mod_ids(instance_dir: &Path) -> (HashSet<String>, HashSet<u64>) {
	let mut mr = HashSet::new();
	let mut cf = HashSet::new();
	for m in list_instance_mods(instance_dir) {
		if let Some(pid) = m.modrinth_project_id {
			mr.insert(pid.to_lowercase());
		}
		if let Some(mid) = m.mod_id {
			cf.insert(mid);
		}
	}
	(mr, cf)
}

fn sort_cf_compat(files: &mut [Value]) {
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
		db.cmp(da).then_with(|| {
			b.get("id")
				.and_then(|v| v.as_u64())
				.unwrap_or(0)
				.cmp(&a.get("id").and_then(|v| v.as_u64()).unwrap_or(0))
		})
	});
}

fn pick_cf_compatible_file(
	all_files: &[Value],
	mc_ver: &str,
	loader: LoaderType,
) -> Option<Value> {
	let tag = loader_tag_cf(loader);
	let mut compat: Vec<Value> = all_files
		.iter()
		.filter(|f| {
			let gvs: Vec<&str> = f
				.get("gameVersions")
				.and_then(|v| v.as_array())
				.map(|a| a.iter().filter_map(|x| x.as_str()).collect())
				.unwrap_or_default();
			if !mc_ver.is_empty() && !gvs.is_empty() && !gvs.contains(&mc_ver) {
				return false;
			}
			if tag.is_empty() {
				return true;
			}
			if loader == LoaderType::Neoforge && mc_ver == "1.20.1" {
				return gvs.contains(&"NeoForge") || gvs.contains(&"Forge");
			}
			gvs.contains(&tag)
				|| (!gvs.contains(&"Forge")
					&& !gvs.contains(&"Fabric")
					&& !gvs.contains(&"NeoForge"))
		})
		.cloned()
		.collect();
	if compat.is_empty() {
		return None;
	}
	sort_cf_compat(&mut compat);
	compat.into_iter().next()
}

fn mr_loader_filters(loader: LoaderType, mc_ver: &str) -> Option<Vec<String>> {
	if loader == LoaderType::Vanilla {
		return None;
	}
	if loader == LoaderType::Neoforge && mc_ver == "1.20.1" {
		Some(vec!["neoforge".into(), "forge".into()])
	} else {
		Some(vec![loader.as_str().to_string()])
	}
}

async fn resolve_mr_deps_queue(
	http: &Client,
	seeds: Vec<(String, Option<String>, Option<String>)>,
	mc_ver: &str,
	loader: LoaderType,
	installed_mr: &HashSet<String>,
	include_optional: bool,
	cancel: &CancellationToken,
) -> Result<(Vec<ResolvedDependency>, usize, Vec<String>), AppError> {
	let mut root_ids: HashSet<String> = HashSet::new();
	let mut queued_req: HashSet<String> = installed_mr.clone();
	let mut seen_opt: HashSet<String> = HashSet::new();
	let mut expanded: HashSet<String> = HashSet::new();
	let mut queue: VecDeque<(String, Option<String>, usize, bool, Option<String>)> =
		VecDeque::new();
	let mut found: Vec<ResolvedDependency> = Vec::new();
	let mut found_idx: HashMap<String, usize> = HashMap::new();
	let mut warnings: Vec<String> = Vec::new();
	let mut already = 0usize;

	let loaders_filter = mr_loader_filters(loader, mc_ver);
	let gv_filter = if mc_ver.is_empty() {
		None
	} else {
		Some(vec![mc_ver.to_string()])
	};

	for (root_pid, root_vid, root_title) in seeds {
		let root_lc = root_pid.to_lowercase();
		root_ids.insert(root_lc.clone());
		queued_req.insert(root_lc);

		let ver = if let Some(vid) = root_vid.filter(|s| !s.is_empty()) {
			match get_modrinth_version(http, &vid, cancel).await {
				Ok(v) => Some(v),
				Err(e) if e.is_cancelled() => return Err(e),
				Err(_) => None,
			}
		} else {
			None
		};
		let ver = match ver {
			Some(v) => Some(v),
			None => get_modrinth_versions(
				http,
				&root_pid,
				loaders_filter.as_deref(),
				gv_filter.as_deref(),
				cancel,
			)
			.await
			.ok()
			.and_then(|list| {
				pick_best_modrinth_version_strict(&list, Some(mc_ver), Some(loader.as_str()), false)
			}),
		};
		if let Some(v) = ver
			&& let Some(deps) = v.get("dependencies").and_then(|d| d.as_array())
		{
			for dep in deps {
				let is_req = match dep.get("dependency_type").and_then(|x| x.as_str()) {
					Some("required") => true,
					Some("optional") if include_optional => false,
					_ => continue,
				};
				let d_pid = dep
					.get("project_id")
					.and_then(|x| x.as_str())
					.map(String::from);
				let d_vid = dep
					.get("version_id")
					.and_then(|x| x.as_str())
					.map(String::from);
				if let Some(ref pid) = d_pid {
					let lc = pid.to_lowercase();
					if root_ids.contains(&lc) {
						continue;
					}
					if installed_mr.contains(&lc) {
						if is_req {
							already += 1;
						}
						continue;
					}
					if is_req {
						if queued_req.insert(lc) {
							queue.push_front((pid.clone(), d_vid, 1, true, root_title.clone()));
						}
					} else if !queued_req.contains(&lc) && seen_opt.insert(lc) {
						queue.push_back((pid.clone(), d_vid, 1, false, root_title.clone()));
					}
				} else if let Some(vid) = d_vid {
					queue.push_back((String::new(), Some(vid), 1, is_req, root_title.clone()));
				}
			}
		}
	}

	while let Some((pid_in, vid_in, depth, is_req, req_by)) = queue.pop_front() {
		if depth > MAX_DEP_DEPTH || found.len() >= MAX_DEP_ITEMS {
			warnings.push(tr(
				"Достигнут лимит глубины/количества зависимостей.",
				"Reached dependency depth/count limit.",
			));
			break;
		}
		if cancel.is_cancelled() {
			return Err(AppError::Cancelled);
		}

		let mut pid = pid_in;
		let mut picked_ver: Option<Value> = None;

		if let Some(ref vid) = vid_in
			&& let Ok(v) = get_modrinth_version(http, vid, cancel).await
		{
			if pid.is_empty()
				&& let Some(p) = v.get("project_id").and_then(|x| x.as_str())
			{
				pid = p.to_string();
			}
			let gvs_ok = v
				.get("game_versions")
				.and_then(|a| a.as_array())
				.map(|arr| {
					arr.is_empty() || arr.iter().any(|x| x.as_str() == Some(mc_ver))
				})
				.unwrap_or(true);
			if gvs_ok {
				picked_ver = Some(v);
			}
		}

		if pid.is_empty() {
			continue;
		}
		let pid_lc = pid.to_lowercase();
		if root_ids.contains(&pid_lc) || installed_mr.contains(&pid_lc) {
			if is_req && installed_mr.contains(&pid_lc) {
				already += 1;
			}
			continue;
		}

		// Если уже добавлен как optional, а теперь пришёл как required — повышаем статус
		if let Some(&idx) = found_idx.get(&pid_lc) {
			if is_req && !found[idx].required {
				found[idx].required = true;
				found[idx].dependency_type = "required".into();
				if req_by.is_some() {
					found[idx].required_by = req_by;
				}
			}
			if !is_req || !expanded.insert(pid_lc) {
				continue;
			}
			if picked_ver.is_none()
				&& let Ok(vers) = get_modrinth_versions(
					http,
					&pid,
					loaders_filter.as_deref(),
					gv_filter.as_deref(),
					cancel,
				)
				.await
			{
				picked_ver = pick_best_modrinth_version_strict(
					&vers,
					Some(mc_ver),
					Some(loader.as_str()),
					false,
				);
			}
			if let Some(ref ver) = picked_ver
				&& depth < MAX_DEP_DEPTH
				&& let Some(deps) = ver.get("dependencies").and_then(|d| d.as_array())
			{
				let parent_title = Some(found[idx].title.clone());
				for dep in deps {
					let child_req = match dep.get("dependency_type").and_then(|x| x.as_str()) {
						Some("required") => true,
						_ => continue,
					};
					let Some(npid) = dep.get("project_id").and_then(|x| x.as_str()) else {
						continue;
					};
					let nlc = npid.to_lowercase();
					if root_ids.contains(&nlc) || installed_mr.contains(&nlc) {
						continue;
					}
					if queued_req.insert(nlc) {
						let nvid = dep
							.get("version_id")
							.and_then(|x| x.as_str())
							.map(String::from);
						queue.push_front((
							npid.to_string(),
							nvid,
							depth + 1,
							child_req,
							parent_title.clone(),
						));
					}
				}
			}
			continue;
		}

		// Если optional уже был вытеснен required-задачей — пропускаем
		if !is_req && queued_req.contains(&pid_lc) {
			continue;
		}

		if picked_ver.is_none()
			&& let Ok(vers) = get_modrinth_versions(
				http,
				&pid,
				loaders_filter.as_deref(),
				gv_filter.as_deref(),
				cancel,
			)
			.await
		{
			picked_ver = pick_best_modrinth_version_strict(
				&vers,
				Some(mc_ver),
				Some(loader.as_str()),
				false,
			);
		}

		let proj = get_modrinth_project(http, &pid, cancel).await.ok();
		let title = proj
			.as_ref()
			.and_then(|p| p.get("title").and_then(|x| x.as_str()))
			.unwrap_or(&pid)
			.to_string();
		let slug = proj
			.as_ref()
			.and_then(|p| p.get("slug").and_then(|x| x.as_str()))
			.unwrap_or(&pid);

		let Some(ver) = picked_ver else {
			if is_req {
				warnings.push(format!(
					"{} «{title}» ({mc_ver} / {})",
					tr("Не найдена совместимая версия для", "No compatible version found for"),
					loader.as_str()
				));
			}
			continue;
		};

		let Some(pf) = pick_modrinth_primary_file(&ver) else {
			continue;
		};

		// Рекурсия выполняется ТОЛЬКО для обязательных зависимостей
		if is_req
			&& expanded.insert(pid_lc.clone())
			&& depth < MAX_DEP_DEPTH
			&& let Some(deps) = ver.get("dependencies").and_then(|d| d.as_array())
		{
			for dep in deps {
				if dep.get("dependency_type").and_then(|x| x.as_str()) != Some("required") {
					continue;
				}
				let d_pid = dep
					.get("project_id")
					.and_then(|x| x.as_str())
					.map(String::from);
				let d_vid = dep
					.get("version_id")
					.and_then(|x| x.as_str())
					.map(String::from);
				if let Some(ref npid) = d_pid {
					let nlc = npid.to_lowercase();
					if root_ids.contains(&nlc) {
						continue;
					}
					if installed_mr.contains(&nlc) {
						already += 1;
						continue;
					}
					if queued_req.insert(nlc) {
						queue.push_front((npid.clone(), d_vid, depth + 1, true, Some(title.clone())));
					}
				} else if let Some(nvid) = d_vid {
					queue.push_front((String::new(), Some(nvid), depth + 1, true, Some(title.clone())));
				}
			}
		}

		let idx = found.len();
		found_idx.insert(pid_lc, idx);
		found.push(ResolvedDependency {
			provider: "modrinth".into(),
			project_id: pid.clone(),
			mod_id: None,
			version_id: ver.get("id").and_then(|x| x.as_str()).map(String::from),
			file_id: None,
			title,
			file_name: Some(pf.filename),
			version_name: ver
				.get("version_number")
				.or_else(|| ver.get("name"))
				.and_then(|x| x.as_str())
				.map(String::from),
			logo_url: proj
				.as_ref()
				.and_then(|p| p.get("icon_url").and_then(|x| x.as_str()).map(String::from)),
			summary: proj
				.as_ref()
				.and_then(|p| p.get("description").and_then(|x| x.as_str()).map(String::from)),
			website_url: Some(format!("https://modrinth.com/mod/{slug}")),
			download_url: Some(pf.url),
			sha1: pf.sha1,
			sha512: pf.sha512,
			required_by: req_by,
			required: is_req,
			dependency_type: if is_req { "required" } else { "optional" }.into(),
			downloadable: true,
			restricted: false,
			depth,
		});
	}

	Ok((found, already, warnings))
}

#[allow(clippy::too_many_arguments)]
async fn resolve_cf_deps_queue(
	http: &Client,
	cf_key: &str,
	seeds: Vec<(u64, Option<u64>, Option<String>)>,
	mc_ver: &str,
	loader: LoaderType,
	installed_cf: &HashSet<u64>,
	include_optional: bool,
	cancel: &CancellationToken,
) -> Result<(Vec<ResolvedDependency>, usize, Vec<String>), AppError> {
	if cf_key.is_empty() {
		return Ok((Vec::new(), 0, Vec::new()));
	}
	let mut root_ids: HashSet<u64> = HashSet::new();
	let mut queued_req: HashSet<u64> = installed_cf.clone();
	let mut seen_opt: HashSet<u64> = HashSet::new();
	let mut expanded: HashSet<u64> = HashSet::new();
	let mut queue: VecDeque<(u64, usize, bool, Option<String>)> = VecDeque::new();
	let mut found: Vec<ResolvedDependency> = Vec::new();
	let mut found_idx: HashMap<u64, usize> = HashMap::new();
	let mut warnings: Vec<String> = Vec::new();
	let mut already = 0usize;

	for (root_mid, root_fid, root_title) in seeds {
		root_ids.insert(root_mid);
		queued_req.insert(root_mid);
		let file_val = if let Some(fid) = root_fid {
			request_json(
				http,
				&format!("{CF_API}/mods/{root_mid}/files/{fid}"),
				cf_key,
				Method::GET,
				None,
				cancel,
			)
			.await
			.ok()
			.and_then(|v| v.get("data").cloned())
		} else {
			get_curseforge_files(http, cf_key, root_mid, 0, 30, Some(mc_ver), cancel)
				.await
				.ok()
				.and_then(|v| v.get("data").and_then(|a| a.as_array()).cloned())
				.and_then(|arr| pick_cf_compatible_file(&arr, mc_ver, loader))
		};

		if let Some(fv) = file_val
			&& let Some(deps) = fv.get("dependencies").and_then(|d| d.as_array())
		{
			for dep in deps {
				// CurseForge relationType: 2 = OptionalDependency, 3 = RequiredDependency
				let is_req = match dep.get("relationType").and_then(|x| x.as_u64()) {
					Some(3) => true,
					Some(2) if include_optional => false,
					_ => continue,
				};
				let Some(dep_mid) = dep.get("modId").and_then(|x| x.as_u64()) else {
					continue;
				};
				if root_ids.contains(&dep_mid) {
					continue;
				}
				if installed_cf.contains(&dep_mid) {
					if is_req {
						already += 1;
					}
					continue;
				}
				if is_req {
					if queued_req.insert(dep_mid) {
						queue.push_front((dep_mid, 1, true, root_title.clone()));
					}
				} else if !queued_req.contains(&dep_mid) && seen_opt.insert(dep_mid) {
					queue.push_back((dep_mid, 1, false, root_title.clone()));
				}
			}
		}
	}

	let mut pending_meta_ids: Vec<u64> = Vec::new();

	while let Some((mid, depth, is_req, req_by)) = queue.pop_front() {
		if depth > MAX_DEP_DEPTH || found.len() >= MAX_DEP_ITEMS {
			warnings.push(tr(
				"Достигнут лимит глубины/количества зависимостей.",
				"Reached dependency depth/count limit.",
			));
			break;
		}
		if cancel.is_cancelled() {
			return Err(AppError::Cancelled);
		}

		// Повышение optional -> required если такой мод уже был добавлен
		if let Some(&idx) = found_idx.get(&mid) {
			if is_req && !found[idx].required {
				found[idx].required = true;
				found[idx].dependency_type = "required".into();
				if req_by.is_some() {
					found[idx].required_by = req_by;
				}
			}
			if !is_req || !expanded.insert(mid) {
				continue;
			}
			if let Some(fid) = found[idx].file_id
				&& let Ok(res) = request_json(
					http,
					&format!("{CF_API}/mods/{mid}/files/{fid}"),
					cf_key,
					Method::GET,
					None,
					cancel,
				)
				.await
				&& depth < MAX_DEP_DEPTH
				&& let Some(deps) = res
					.get("data")
					.and_then(|d| d.get("dependencies"))
					.and_then(|d| d.as_array())
			{
				let parent = found[idx].version_name.clone().or_else(|| Some(format!("#{mid}")));
				for dep in deps {
					if dep.get("relationType").and_then(|x| x.as_u64()) != Some(3) {
						continue;
					}
					let Some(dep_mid) = dep.get("modId").and_then(|x| x.as_u64()) else {
						continue;
					};
					if root_ids.contains(&dep_mid) || installed_cf.contains(&dep_mid) {
						continue;
					}
					if queued_req.insert(dep_mid) {
						queue.push_front((dep_mid, depth + 1, true, parent.clone()));
					}
				}
			}
			continue;
		}

		if !is_req && queued_req.contains(&mid) {
			continue;
		}

		let files = match get_curseforge_files(http, cf_key, mid, 0, 40, Some(mc_ver), cancel).await
		{
			Ok(res) => res
				.get("data")
				.and_then(|v| v.as_array())
				.cloned()
				.unwrap_or_default(),
			Err(e) if e.is_cancelled() => return Err(e),
			Err(_) => {
				if is_req {
					warnings.push(format!(
						"CurseForge #{mid}: {}",
						tr("не удалось загрузить файлы", "failed to load files")
					));
				}
				continue;
			}
		};

		let Some(chosen) = pick_cf_compatible_file(&files, mc_ver, loader) else {
			if is_req {
				warnings.push(format!(
					"{} CurseForge #{mid} ({mc_ver} / {})",
					tr("Не найдена совместимая версия для", "No compatible version found for"),
					loader.as_str()
				));
			}
			continue;
		};

		let fid = chosen.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
		let avail = chosen.get("isAvailable").and_then(|v| v.as_bool()) != Some(false);
		let dl_url = if avail {
			resolve_cf_download_url(
				http,
				cf_key,
				Some(mid),
				Some(fid),
				chosen.get("downloadUrl").and_then(|v| v.as_str()),
				cancel,
			)
			.await
			.unwrap_or_default()
		} else {
			String::new()
		};

		let fname = chosen
			.get("fileName")
			.and_then(|v| v.as_str())
			.map(String::from);
		let disp = chosen
			.get("displayName")
			.or_else(|| chosen.get("fileName"))
			.and_then(|v| v.as_str())
			.map(String::from);

		// Рекурсия выполняется ТОЛЬКО для обязательных зависимостей
		if is_req
			&& expanded.insert(mid)
			&& depth < MAX_DEP_DEPTH
			&& let Some(deps) = chosen.get("dependencies").and_then(|d| d.as_array())
		{
			for dep in deps {
				if dep.get("relationType").and_then(|x| x.as_u64()) != Some(3) {
					continue;
				}
				let Some(dep_mid) = dep.get("modId").and_then(|x| x.as_u64()) else {
					continue;
				};
				if root_ids.contains(&dep_mid) {
					continue;
				}
				if installed_cf.contains(&dep_mid) {
					already += 1;
					continue;
				}
				if queued_req.insert(dep_mid) {
					queue.push_front((
						dep_mid,
						depth + 1,
						true,
						disp.clone().or_else(|| Some(format!("#{mid}"))),
					));
				}
			}
		}

		let idx = found.len();
		found_idx.insert(mid, idx);
		pending_meta_ids.push(mid);
		found.push(ResolvedDependency {
			provider: "curseforge".into(),
			project_id: mid.to_string(),
			mod_id: Some(mid),
			version_id: Some(fid.to_string()),
			file_id: Some(fid),
			title: format!("CurseForge #{mid}"),
			file_name: fname,
			version_name: disp,
			logo_url: None,
			summary: None,
			website_url: Some(format!("https://www.curseforge.com/projects/{mid}")),
			download_url: if dl_url.is_empty() { None } else { Some(dl_url.clone()) },
			sha1: None,
			sha512: None,
			required_by: req_by,
			required: is_req,
			dependency_type: if is_req { "required" } else { "optional" }.into(),
			downloadable: !dl_url.is_empty(),
			restricted: dl_url.is_empty(),
			depth,
		});
	}

	if !pending_meta_ids.is_empty() {
		let meta_map = resolve_project_metadata_map(http, cf_key, &pending_meta_ids, cancel).await?;
		for item in &mut found {
			if let Some(mid) = item.mod_id
				&& let Some(info) = meta_map.get(&mid)
			{
				if let Some(ref name) = info.name {
					item.title = name.clone();
				}
				item.logo_url = info.logo_url.clone();
				item.summary = info.summary.clone();
				if let Some(ref web) = info.website_url {
					item.website_url = Some(web.clone());
				}
			}
		}
	}

	Ok((found, already, warnings))
}

pub async fn resolve_dependencies(
	state: &AppState,
	args: ResolveDepsArgs,
	cancel: &CancellationToken,
) -> Result<DependencyPlan, AppError> {
	let inst_dir = resolve_safe_sub_path(&state.instances_dir(), &args.instance_id)
		.map_err(AppError::Other)?;
	if !inst_dir.exists() {
		return Err(AppError::Other("Профиль не найден.".into()));
	}
	let meta = ensure_profile_meta(state, &args.instance_id, &inst_dir);
	let primary = meta
		.mod_loaders
		.iter()
		.find(|l| l.primary == Some(true))
		.or_else(|| meta.mod_loaders.first());
	let (loader, _) = parse_mod_loader_id(primary.map(|l| l.id.as_str()));
	let mc_ver = meta.minecraft_version;
	let (installed_mr, installed_cf) = installed_mod_ids(&inst_dir);
	let cf_key = crate::config::curseforge_api_key();

	let is_single_mod = args.provider.is_some();
	// Для одного мода опциональные показываем по умолчанию (снятые), для всего профиля — по явному запросу
	let include_optional = args.include_optional.unwrap_or(is_single_mod);

	let mut mr_seeds = Vec::new();
	let mut cf_seeds = Vec::new();

	match args.provider.as_deref() {
		Some("modrinth") => {
			if let Some(pid) = args.project_id.filter(|s| !s.is_empty()) {
				mr_seeds.push((pid, args.version_id, None));
			}
		}
		Some("curseforge") => {
			let mid = args
				.mod_id
				.or_else(|| args.project_id.as_deref().and_then(|s| s.parse().ok()));
			if let Some(mid) = mid {
				cf_seeds.push((mid, args.file_id, None));
			}
		}
		_ => {
			for m in list_instance_mods(&inst_dir) {
				if !m.enabled {
					continue;
				}
				let title = m.mod_name.clone().or_else(|| Some(m.base_name.clone()));
				if let Some(pid) = m.modrinth_project_id {
					mr_seeds.push((pid, m.modrinth_version_id, title));
				} else if let Some(mid) = m.mod_id {
					cf_seeds.push((mid, m.file_id, title));
				}
			}
		}
	}

	let (mr_res, cf_res) = tokio::join!(
		resolve_mr_deps_queue(
			&state.http,
			mr_seeds,
			&mc_ver,
			loader,
			&installed_mr,
			include_optional,
			cancel
		),
		resolve_cf_deps_queue(
			&state.http,
			&cf_key,
			cf_seeds,
			&mc_ver,
			loader,
			&installed_cf,
			include_optional,
			cancel
		)
	);

	let (mut items, mut already, mut warnings) = mr_res?;
	let (cf_items, cf_already, cf_warnings) = cf_res?;
	items.extend(cf_items);
	already += cf_already;
	warnings.extend(cf_warnings);

	items.sort_by(|a, b| {
		b.required
			.cmp(&a.required)
			.then_with(|| a.depth.cmp(&b.depth))
			.then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
	});

	let required_count = items.iter().filter(|i| i.required).count();
	let optional_count = items.len() - required_count;

	Ok(DependencyPlan {
		items,
		required_count,
		optional_count,
		already_installed: already,
		warnings,
	})
}
pub async fn install_dependencies(
	state: &AppState,
	instance_id: &str,
	items: Vec<ResolvedDependency>,
	cancel: &CancellationToken,
) -> Result<InstallDepsResult, AppError> {
	let inst_dir = resolve_safe_sub_path(&state.instances_dir(), instance_id)
		.map_err(AppError::Other)?;
	if !inst_dir.exists() {
		return Err(AppError::Other("Профиль не найден.".into()));
	}
	let mut meta = ensure_profile_meta(state, instance_id, &inst_dir);
	let primary = meta
		.mod_loaders
		.iter()
		.find(|l| l.primary == Some(true))
		.or_else(|| meta.mod_loaders.first());
	let (loader, _) = parse_mod_loader_id(primary.map(|l| l.id.as_str()));
	let mc_ver = meta.minecraft_version.clone();
	let mods_dir = resolve_safe_sub_path(&inst_dir, "mods").map_err(AppError::Other)?;
	fs::create_dir_all(&mods_dir)?;
	let cf_key = crate::config::curseforge_api_key();
	let (installed_mr, installed_cf) = installed_mod_ids(&inst_dir);

	let targets: Vec<ResolvedDependency> = items
		.into_iter()
		.filter(|d| {
			if d.provider == "modrinth" {
				!installed_mr.contains(&d.project_id.to_lowercase())
			} else if let Some(mid) = d.mod_id {
				!installed_cf.contains(&mid)
			} else {
				true
			}
		})
		.collect();

	struct Outcome {
		title: String,
		file_name: String,
		record: ModMetaRecord,
		rescued: bool,
	}

	let outcomes: Arc<Mutex<Vec<Outcome>>> = Arc::new(Mutex::new(Vec::new()));
	let failed: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));

	let http_c = state.http.clone();
	let key_c = cf_key.clone();
	let mc_c = mc_ver.clone();
	let mods_c = mods_dir.clone();
	let cancel_c = cancel.clone();
	let outcomes_c = outcomes.clone();
	let failed_c = failed.clone();

	run_pool(targets, 4, cancel, move |dep, _| {
		let http_c = http_c.clone();
		let key_c = key_c.clone();
		let mc_c = mc_c.clone();
		let mods_c = mods_c.clone();
		let cancel_c = cancel_c.clone();
		let outcomes_c = outcomes_c.clone();
		let failed_c = failed_c.clone();
		async move {
			if cancel_c.is_cancelled() {
				return Err(AppError::Cancelled);
			}
			let label = dep.title.clone();
			let res: Result<Outcome, AppError> = async {
				if dep.provider == "modrinth" {
					let (url, raw_name, sha1, sha512) =
						if let Some(url) = dep.download_url.clone().filter(|s| !s.is_empty()) {
							(
								url,
								dep.file_name
									.clone()
									.unwrap_or_else(|| format!("{}.jar", dep.project_id)),
								dep.sha1.clone(),
								dep.sha512.clone(),
							)
						} else if let Some(ref vid) = dep.version_id {
							let ver = get_modrinth_version(&http_c, vid, &cancel_c).await?;
							let pf = pick_modrinth_primary_file(&ver).ok_or_else(|| {
								AppError::Other(tr(
									"У выбранной версии нет файла.",
									"The selected version has no file.",
								))
							})?;
							(pf.url, pf.filename, pf.sha1, pf.sha512)
						} else {
							return Err(AppError::Other(tr(
								"Нет ссылки на скачивание.",
								"No download URL available.",
							)));
						};
					let fname = safe_file_name(&raw_name);
					let dest = resolve_safe_sub_path(&mods_c, &fname).map_err(AppError::Other)?;
					download_file(&http_c, &url, &dest, "", &cancel_c).await?;
					if sha1.is_some() && !file_matches_sha1(&dest, sha1.as_deref()) {
						let _ = fs::remove_file(&dest);
						return Err(AppError::Other(format!(
							"{} {fname} (SHA1)",
							tr("Хэш файла не совпал:", "File hash mismatch:")
						)));
					}
					if sha512.is_some() && !file_matches_sha512(&dest, sha512.as_deref()) {
						let _ = fs::remove_file(&dest);
						return Err(AppError::Other(format!(
							"{} {fname} (SHA512)",
							tr("Хэш файла не совпал:", "File hash mismatch:")
						)));
					}
					let record = ModMetaRecord {
						provider: Some("modrinth".into()),
						modrinth_project_id: Some(dep.project_id.clone()),
						modrinth_version_id: dep.version_id.clone(),
						sha1: sha1.or_else(|| hash_file_sync(&dest, HashAlgo::Sha1).ok()),
						mod_name: Some(dep.title.clone()),
						summary: dep.summary.clone(),
						logo_url: dep.logo_url.clone(),
						website_url: dep.website_url.clone(),
						display_name: dep.version_name.clone().or_else(|| Some(fname.clone())),
						..Default::default()
					};
					return Ok(Outcome {
						title: dep.title.clone(),
						file_name: fname,
						record,
						rescued: false,
					});
				}

				// CurseForge: прямая загрузка, при запрете — спасение через Modrinth
				let dl = dep.download_url.clone().unwrap_or_default();
				if !dl.is_empty() && !dep.restricted {
					let raw_name = dep
						.file_name
						.clone()
						.unwrap_or_else(|| format!("{}.jar", dep.project_id));
					let fname = safe_file_name(&raw_name);
					let dest = resolve_safe_sub_path(&mods_c, &fname).map_err(AppError::Other)?;
					match download_file(&http_c, &dl, &dest, &key_c, &cancel_c).await {
						Ok(_) => {
							let record = ModMetaRecord {
								provider: Some("curseforge".into()),
								mod_id: dep.mod_id,
								file_id: dep.file_id,
								mod_name: Some(dep.title.clone()),
								summary: dep.summary.clone(),
								logo_url: dep.logo_url.clone(),
								website_url: dep.website_url.clone(),
								display_name: dep
									.version_name
									.clone()
									.or_else(|| Some(fname.clone())),
								..Default::default()
							};
							return Ok(Outcome {
								title: dep.title.clone(),
								file_name: fname,
								record,
								rescued: false,
							});
						}
						Err(e) if e.is_cancelled() => return Err(e),
						Err(e) if e.is_forbidden() => {}
						Err(e) => return Err(e),
					}
				}

				let mr = find_and_download_from_modrinth_fallback(
					&http_c,
					&dep.title,
					None,
					"mod",
					Some(&mc_c),
					Some(loader.as_str()),
					&mods_c,
					false,
					&cancel_c,
				)
				.await?
				.ok_or_else(|| {
					AppError::Other(tr(
						"CurseForge ограничил загрузку, и на Modrinth версия не найдена.",
						"CurseForge restricted the download and no Modrinth version was found.",
					))
				})?;
				let record = ModMetaRecord {
					provider: Some("modrinth".into()),
					modrinth_project_id: Some(mr.project_id),
					modrinth_version_id: Some(mr.version_id),
					sha1: mr.sha1,
					mod_name: Some(mr.project_title),
					summary: Some(mr.summary),
					logo_url: mr.icon_url,
					website_url: Some(mr.website_url),
					display_name: Some(mr.file_name.clone()),
					..Default::default()
				};
				Ok(Outcome {
					title: dep.title.clone(),
					file_name: mr.file_name,
					record,
					rescued: true,
				})
			}
			.await;

			match res {
				Ok(o) => {
					if let Ok(mut list) = outcomes_c.lock() {
						list.push(o);
					}
					Ok(())
				}
				Err(e) if e.is_cancelled() => Err(e),
				Err(e) => {
					if let Ok(mut list) = failed_c.lock() {
						list.push((label, e.to_string()));
					}
					Ok(())
				}
			}
		}
	})
	.await?;

	let mut installed = Vec::new();
	let mut rescued = Vec::new();
	let mut cache = read_mods_meta_cache(&inst_dir);
	if let Ok(mut list) = outcomes.lock() {
		for o in list.drain(..) {
			if o.rescued {
				rescued.push(o.title.clone());
			}
			installed.push(o.title);
			cache.insert(o.file_name, o.record);
		}
	}
	let _ = write_mods_meta_cache(&inst_dir, &cache);
	update_custom_mod_counts(&inst_dir, &mut meta);

	let failed = failed
		.lock()
		.map(|mut list| list.drain(..).collect())
		.unwrap_or_default();

	Ok(InstallDepsResult {
		installed,
		rescued,
		failed,
	})
}
// ============================================================================
// 2. ЭКСПОРТ СБОРКИ (.mrpack / CurseForge .zip)
// ============================================================================

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportFolderInfo {
	pub name: String,
	pub files: u64,
	pub size_bytes: u64,
	pub recommended: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportPreview {
	pub name: String,
	pub version: String,
	pub author: String,
	pub minecraft_version: String,
	pub loader_type: String,
	pub loader_version: String,
	pub total_mods: usize,
	pub modrinth_mods: usize,
	pub curseforge_mods: usize,
	pub unindexed_mods: usize,
	pub override_folders: Vec<ExportFolderInfo>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportModpackArgs {
	pub instance_id: String,
	pub format: String, // "mrpack" | "curseforge"
	pub dest_path: String,
	pub name: String,
	pub version: String,
	pub author: String,
	pub summary: Option<String>,
	#[serde(default)]
	pub overrides: Vec<String>,
	#[serde(default = "default_true")]
	pub include_unindexed_mods: bool,
	#[serde(default)]
	pub include_disabled_mods: bool,
}

fn default_true() -> bool {
	true
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportModpackResult {
	pub path: String,
	pub format: String,
	pub indexed_mods: usize,
	pub bundled_mods: usize,
	pub skipped_mods: usize,
	pub override_files: u64,
	pub size_bytes: u64,
}

fn walk_dir_stats(path: &Path) -> (u64, u64) {
	if path.is_file() {
		return (1, fs::metadata(path).map(|m| m.len()).unwrap_or(0));
	}
	let mut files = 0u64;
	let mut bytes = 0u64;
	let mut stack = vec![path.to_path_buf()];
	while let Some(dir) = stack.pop() {
		let Ok(rd) = fs::read_dir(dir) else { continue };
		for entry in rd.flatten() {
			let Ok(ft) = entry.file_type() else { continue };
			if ft.is_dir() {
				stack.push(entry.path());
			} else if ft.is_file() {
				files += 1;
				bytes = bytes.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
			}
		}
	}
	(files, bytes)
}

pub fn build_export_preview(state: &AppState, instance_id: &str) -> Result<ExportPreview, String> {
	let inst_dir = resolve_safe_sub_path(&state.instances_dir(), instance_id)?;
	if !inst_dir.exists() {
		return Err("Профиль не найден.".into());
	}
	let meta = ensure_profile_meta(state, instance_id, &inst_dir);
	let primary = meta
		.mod_loaders
		.iter()
		.find(|l| l.primary == Some(true))
		.or_else(|| meta.mod_loaders.first());
	let (loader, lv) = parse_mod_loader_id(primary.map(|l| l.id.as_str()));

	let mods = list_instance_mods(&inst_dir);
	let mut mr = 0usize;
	let mut cf = 0usize;
	let mut un = 0usize;
	for m in &mods {
		if m.provider.as_deref() == Some("modrinth") && m.modrinth_version_id.is_some() {
			mr += 1;
		} else if m.mod_id.is_some() && m.file_id.is_some() {
			cf += 1;
		} else {
			un += 1;
		}
	}

	let mut override_folders = Vec::new();
	for &name in EXPORT_OVERRIDE_CANDIDATES {
		let p = inst_dir.join(name);
		if !p.exists() {
			continue;
		}
		let (files, size_bytes) = walk_dir_stats(&p);
		if files == 0 {
			continue;
		}
		let recommended = matches!(
			name,
			"config" | "defaultconfigs" | "kubejs" | "scripts" | "datapacks" | "icon.png"
		);
		override_folders.push(ExportFolderInfo {
			name: name.to_string(),
			files,
			size_bytes,
			recommended,
		});
	}

	Ok(ExportPreview {
		name: meta.name,
		version: meta.version,
		author: meta.author,
		minecraft_version: meta.minecraft_version,
		loader_type: loader.as_str().to_string(),
		loader_version: lv.filter(|s| s != "latest").unwrap_or_default(),
		total_mods: mods.len(),
		modrinth_mods: mr,
		curseforge_mods: cf,
		unindexed_mods: un,
		override_folders,
	})
}

fn should_skip_override_file(name: &str) -> bool {
	let lc = name.to_ascii_lowercase();
	lc.ends_with(".tmp") || lc.ends_with(".bak") || lc == "thumbs.db" || lc == ".ds_store"
}

fn add_path_to_zip(
	zip: &mut ZipWriter<File>,
	base_dir: &Path,
	src: &Path,
	zip_prefix: &str,
	opts: SimpleFileOptions,
) -> Result<u64, String> {
	let mut added = 0u64;
	if src.is_file() {
		let name = src
			.file_name()
			.and_then(|s| s.to_str())
			.unwrap_or("file");
		if should_skip_override_file(name) {
			return Ok(0);
		}
		let rel = if zip_prefix.is_empty() {
			name.to_string()
		} else {
			format!("{zip_prefix}/{name}")
		};
		zip.start_file(rel, opts).map_err(|e| e.to_string())?;
		let mut f = File::open(src).map_err(|e| e.to_string())?;
		io::copy(&mut f, zip).map_err(|e| e.to_string())?;
		return Ok(1);
	}

	let mut stack = vec![src.to_path_buf()];
	while let Some(dir) = stack.pop() {
		let Ok(rd) = fs::read_dir(&dir) else { continue };
		for entry in rd.flatten() {
			let Ok(ft) = entry.file_type() else { continue };
			if ft.is_symlink() {
				continue;
			}
			let p = entry.path();
			let fname = entry.file_name().to_string_lossy().into_owned();
			if should_skip_override_file(&fname) {
				continue;
			}
			if ft.is_dir() {
				stack.push(p);
			} else if ft.is_file() {
				let rel_to_base = p
					.strip_prefix(base_dir)
					.map_err(|e| e.to_string())?
					.to_string_lossy()
					.replace('\\', "/");
				let entry_name = if zip_prefix.is_empty() {
					rel_to_base
				} else {
					format!("{zip_prefix}/{rel_to_base}")
				};
				zip.start_file(entry_name, opts).map_err(|e| e.to_string())?;
				let mut f = File::open(&p).map_err(|e| e.to_string())?;
				io::copy(&mut f, zip).map_err(|e| e.to_string())?;
				added += 1;
			}
		}
	}
	Ok(added)
}

async fn fetch_modrinth_versions_batch(
	http: &Client,
	ids: &[String],
	cancel: &CancellationToken,
) -> HashMap<String, Value> {
	let mut map = HashMap::new();
	let mut unique = Vec::new();
	for id in ids {
		if !id.is_empty() && !unique.contains(id) {
			unique.push(id.clone());
		}
	}
	for chunk in unique.chunks(100) {
		let ids_json = serde_json::to_string(chunk).unwrap_or_else(|_| "[]".into());
		let url = format!("{MODRINTH_API}/versions?ids={}", enc_seg(&ids_json));
		if let Ok(val) = request_json(http, &url, "", Method::GET, None, cancel).await
			&& let Some(arr) = val.as_array()
		{
			for v in arr {
				if let Some(id) = v.get("id").and_then(|x| x.as_str()) {
					map.insert(id.to_string(), v.clone());
				}
			}
		}
	}
	map
}

pub async fn export_modpack(
	state: &AppState,
	args: ExportModpackArgs,
	cancel: &CancellationToken,
) -> Result<ExportModpackResult, AppError> {
	let inst_dir = resolve_safe_sub_path(&state.instances_dir(), &args.instance_id)
		.map_err(AppError::Other)?;
	if !inst_dir.exists() {
		return Err(AppError::Other("Профиль не найден.".into()));
	}
	let is_mrpack = args.format.eq_ignore_ascii_case("mrpack");
	let meta = ensure_profile_meta(state, &args.instance_id, &inst_dir);
	let primary = meta
		.mod_loaders
		.iter()
		.find(|l| l.primary == Some(true))
		.or_else(|| meta.mod_loaders.first());
	let (loader, lv_opt) = parse_mod_loader_id(primary.map(|l| l.id.as_str()));
	let loader_ver = lv_opt.filter(|s| !s.is_empty() && s != "latest");

	let all_mods = list_instance_mods(&inst_dir);
	let mods: Vec<_> = all_mods
		.into_iter()
		.filter(|m| args.include_disabled_mods || m.enabled)
		.collect();

	let mods_dir = inst_dir.join("mods");
	let mut indexed_mr_files: Vec<Value> = Vec::new();
	let mut indexed_cf_entries: Vec<ManifestModEntry> = Vec::new();
	let mut modlist_rows: Vec<(String, String)> = Vec::new();
	let mut unindexed_paths: Vec<PathBuf> = Vec::new();
	let mut skipped_mods = 0usize;

	if is_mrpack {
		let mr_vids: Vec<String> = mods
			.iter()
			.filter(|m| m.provider.as_deref() == Some("modrinth"))
			.filter_map(|m| m.modrinth_version_id.clone())
			.collect();
		let ver_map = fetch_modrinth_versions_batch(&state.http, &mr_vids, cancel).await;

		for m in &mods {
			if m.provider.as_deref() == Some("modrinth")
				&& let Some(ref vid) = m.modrinth_version_id
				&& let Some(ver) = ver_map.get(vid)
				&& let Some(pf) = pick_modrinth_primary_file(ver)
				&& let Some(sha1) = pf.sha1
				&& let Some(sha512) = pf.sha512
			{
				let file_size = pf.size.unwrap_or(m.size_bytes);
				indexed_mr_files.push(json!({
					"path": format!("mods/{}", m.file_name),
					"hashes": { "sha1": sha1, "sha512": sha512 },
					"env": { "client": "required", "server": "required" },
					"downloads": [pf.url],
					"fileSize": file_size,
				}));
				continue;
			}
			if args.include_unindexed_mods {
				unindexed_paths.push(mods_dir.join(&m.file_name));
			} else {
				skipped_mods += 1;
			}
		}
	} else {
		for m in &mods {
			if let (Some(mid), Some(fid)) = (m.mod_id, m.file_id) {
				indexed_cf_entries.push(ManifestModEntry {
					project_id: mid,
					file_id: fid,
					required: Some(m.enabled),
				});
				let title = m.mod_name.clone().unwrap_or_else(|| m.base_name.clone());
				let link = m
					.website_url
					.clone()
					.unwrap_or_else(|| format!("https://www.curseforge.com/projects/{mid}"));
				modlist_rows.push((title, link));
				continue;
			}
			if args.include_unindexed_mods {
				unindexed_paths.push(mods_dir.join(&m.file_name));
			} else {
				skipped_mods += 1;
			}
		}
	}

	let dest_path = PathBuf::from(args.dest_path.trim());
	let allowed_overrides: HashSet<&str> = EXPORT_OVERRIDE_CANDIDATES.iter().copied().collect();
	let selected_overrides: Vec<String> = args
		.overrides
		.into_iter()
		.filter(|o| allowed_overrides.contains(o.as_str()))
		.collect();

	let pack_name = if args.name.trim().is_empty() {
		meta.name.clone()
	} else {
		args.name.trim().to_string()
	};
	let pack_ver = if args.version.trim().is_empty() {
		meta.version.clone()
	} else {
		args.version.trim().to_string()
	};
	let pack_author = if args.author.trim().is_empty() {
		meta.author.clone()
	} else {
		args.author.trim().to_string()
	};
	let pack_summary = args.summary.unwrap_or_default().trim().to_string();
	let mc_ver = meta.minecraft_version.clone();

	let indexed_count = if is_mrpack {
		indexed_mr_files.len()
	} else {
		indexed_cf_entries.len()
	};
	let bundled_count = unindexed_paths.len();

	let dest_c = dest_path.clone();
	let inst_c = inst_dir.clone();

	let override_files = tokio::task::spawn_blocking(move || -> Result<u64, String> {
		if let Some(parent) = dest_c.parent() {
			fs::create_dir_all(parent).map_err(|e| e.to_string())?;
		}
		let tmp_path = dest_c.with_extension("export-tmp");
		let file = File::create(&tmp_path).map_err(|e| e.to_string())?;
		let mut zip = ZipWriter::new(file);
		let opts = SimpleFileOptions::default()
			.compression_method(CompressionMethod::Deflated);

		if is_mrpack {
			let mut deps = serde_json::Map::new();
			deps.insert("minecraft".into(), Value::String(mc_ver));
			if let Some(lv) = loader_ver {
				match loader {
					LoaderType::Fabric => {
						deps.insert("fabric-loader".into(), Value::String(lv));
					}
					LoaderType::Forge => {
						deps.insert("forge".into(), Value::String(lv));
					}
					LoaderType::Neoforge => {
						deps.insert("neoforge".into(), Value::String(lv));
					}
					LoaderType::Vanilla => {}
				}
			}
			let mut idx = json!({
				"formatVersion": 1,
				"game": "minecraft",
				"versionId": pack_ver,
				"name": pack_name,
				"files": indexed_mr_files,
				"dependencies": deps,
			});
			if !pack_summary.is_empty()
				&& let Some(obj) = idx.as_object_mut()
			{
				obj.insert("summary".into(), Value::String(pack_summary));
			}
			zip.start_file("modrinth.index.json", opts)
				.map_err(|e| e.to_string())?;
			zip.write_all(serde_json::to_string_pretty(&idx).unwrap_or_default().as_bytes())
				.map_err(|e| e.to_string())?;
		} else {
			let mod_loaders = if loader == LoaderType::Vanilla {
				Vec::new()
			} else {
				vec![ModLoaderRef {
					id: format!(
						"{}-{}",
						loader.as_str(),
						loader_ver.unwrap_or_else(|| "latest".into())
					),
					primary: Some(true),
				}]
			};
			let manifest = ModpackManifest {
				manifest_type: "minecraftModpack".into(),
				manifest_version: 1,
				name: pack_name.clone(),
				version: pack_ver,
				author: pack_author,
				minecraft: ManifestMinecraft {
					version: mc_ver,
					mod_loaders,
				},
				files: indexed_cf_entries,
				overrides: "overrides".into(),
			};
			zip.start_file("manifest.json", opts)
				.map_err(|e| e.to_string())?;
			zip.write_all(
				serde_json::to_string_pretty(&manifest)
					.unwrap_or_default()
					.as_bytes(),
			)
			.map_err(|e| e.to_string())?;

			let mut html = String::from("<ul>\n");
			for (title, url) in modlist_rows {
				let safe_t = title
					.replace('&', "&amp;")
					.replace('<', "&lt;")
					.replace('>', "&gt;");
				html.push_str(&format!("<li><a href=\"{url}\">{safe_t}</a></li>\n"));
			}
			html.push_str("</ul>\n");
			zip.start_file("modlist.html", opts)
				.map_err(|e| e.to_string())?;
			zip.write_all(html.as_bytes()).map_err(|e| e.to_string())?;
		}

		let mut total_ov = 0u64;
		for mod_path in &unindexed_paths {
			if mod_path.is_file() {
				total_ov += add_path_to_zip(&mut zip, &inst_c, mod_path, "overrides/mods", opts)?;
			}
		}
		for ov in &selected_overrides {
			let p = inst_c.join(ov);
			if p.exists() {
				total_ov += add_path_to_zip(&mut zip, &inst_c, &p, "overrides", opts)?;
			}
		}

		zip.finish().map_err(|e| e.to_string())?;
		if let Err(e) = fs::rename(&tmp_path, &dest_c) {
			let _ = fs::remove_file(&dest_c);
			fs::rename(&tmp_path, &dest_c).map_err(|e2| {
				let _ = fs::remove_file(&tmp_path);
				format!("{e} / {e2}")
			})?;
		}
		Ok(total_ov)
	})
	.await
	.map_err(|e| AppError::Other(e.to_string()))?
	.map_err(AppError::Other)?;

	let size_bytes = fs::metadata(&dest_path).map(|m| m.len()).unwrap_or(0);
	Ok(ExportModpackResult {
		path: dest_path.to_string_lossy().into_owned(),
		format: if is_mrpack { "mrpack" } else { "curseforge" }.into(),
		indexed_mods: indexed_count,
		bundled_mods: bundled_count,
		skipped_mods,
		override_files,
		size_bytes,
	})
}

pub fn default_export_filename(name: &str, version: &str, format: &str) -> String {
	let base = safe_name(&format!("{name}-{version}"));
	if format.eq_ignore_ascii_case("mrpack") {
		format!("{base}.mrpack")
	} else {
		format!("{base}.zip")
	}
}

// ============================================================================
// 3. АНАЛИЗАТОР КРАШЕЙ
// ============================================================================

static CLASS_VER_RE: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"class file version (\d+)\.\d+").unwrap());
static SUSPECTED_RE: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"(?i)(?:Suspected Mods?|Mod ID|Mod File):\s*(.+)").unwrap());
static MISSING_DEP_RE: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(r"(?i)Mod '([^']+)' \(([^)]+)\) .* requires").unwrap()
});
static TIME_RE: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"(?m)^Time:\s*(.+)$").unwrap());
static MC_VER_RE: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"(?m)Minecraft Version:\s*([^\r\n]+)").unwrap());
static JAVA_VER_RE: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"(?m)Java Version:\s*([^\r\n]+)").unwrap());

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashIssue {
	pub id: String,
	pub severity: String, // "critical" | "warning" | "info"
	pub title: String,
	pub summary: String,
	pub recommendation: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub matched_line: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashAnalysis {
	pub source: String, // "crash-report" | "latest-log" | "none"
	#[serde(skip_serializing_if = "Option::is_none")]
	pub file_name: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub file_path: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub timestamp: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub exception: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub minecraft_version: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub java_version: Option<String>,
	pub issues: Vec<CrashIssue>,
	pub suspected_mods: Vec<String>,
	pub raw_excerpt: String,
	pub full_length: usize,
}

fn find_line_containing(text: &str, needle_lc: &str) -> Option<String> {
	text.lines()
		.find(|l| l.to_lowercase().contains(needle_lc))
		.map(|l| l.trim().chars().take(240).collect())
}

fn class_version_to_java(major: u32) -> Option<u32> {
	match major {
		52 => Some(8),
		55 => Some(11),
		60 => Some(16),
		61 => Some(17),
		65 => Some(21),
		69 => Some(25),
		_ => None,
	}
}

fn find_latest_crash_file(instance_dir: &Path) -> Option<(String, PathBuf, String)> {
	let crash_dir = instance_dir.join("crash-reports");
	let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
	if let Ok(rd) = fs::read_dir(&crash_dir) {
		for entry in rd.flatten() {
			let p = entry.path();
			if !p.is_file() {
				continue;
			}
			let ext = p
				.extension()
				.and_then(|s| s.to_str())
				.map(|s| s.to_ascii_lowercase())
				.unwrap_or_default();
			if ext != "txt" && ext != "log" {
				continue;
			}
			let mt = entry
				.metadata()
				.and_then(|m| m.modified())
				.unwrap_or(UNIX_EPOCH);
			if newest.as_ref().map(|(t, _)| mt > *t).unwrap_or(true) {
				newest = Some((mt, p));
			}
		}
	}
	if let Some((_, p)) = newest
		&& let Ok(text) = read_file_lossy(&p, 512 * 1024)
	{
		return Some(("crash-report".into(), p, text));
	}

	let latest_log = instance_dir.join("logs").join("latest.log");
	if latest_log.is_file()
		&& let Ok(text) = read_file_lossy(&latest_log, 512 * 1024)
	{
		return Some(("latest-log".into(), latest_log, text));
	}

	None
}

fn read_file_lossy(path: &Path, max_bytes: u64) -> io::Result<String> {
	let mut f = File::open(path)?;
	let len = f.metadata()?.len();
	let mut buf = Vec::new();
	if len > max_bytes {
		use io::Seek;
		f.seek(io::SeekFrom::End(-(max_bytes as i64)))?;
	}
	f.read_to_end(&mut buf)?;
	Ok(String::from_utf8_lossy(&buf).into_owned())
}

pub fn analyze_latest_crash(
	state: &AppState,
	instance_id: &str,
	extra_log: Option<&str>,
) -> Result<CrashAnalysis, String> {
	let inst_dir = resolve_safe_sub_path(&state.instances_dir(), instance_id)?;
	if !inst_dir.exists() {
		return Err("Профиль не найден.".into());
	}

	let (source, file_path, text) = match find_latest_crash_file(&inst_dir) {
		Some((src, path, content)) => (src, Some(path), content),
		None => {
			if let Some(log) = extra_log.map(str::trim).filter(|s| !s.is_empty()) {
				("latest-log".into(), None, log.to_string())
			} else {
				return Ok(CrashAnalysis {
					source: "none".into(),
					file_name: None,
					file_path: None,
					timestamp: None,
					exception: None,
					minecraft_version: None,
					java_version: None,
					issues: Vec::new(),
					suspected_mods: Vec::new(),
					raw_excerpt: String::new(),
					full_length: 0,
				});
			}
		}
	};

	let lower = text.to_lowercase();
	let mut issues = Vec::new();

	// 1. OutOfMemoryError
	if lower.contains("outofmemoryerror")
		|| lower.contains("java heap space")
		|| lower.contains("gc overhead limit exceeded")
	{
		issues.push(CrashIssue {
			id: "oom".into(),
			severity: "critical".into(),
			title: tr("Нехватка оперативной памяти (OutOfMemory)", "Out of memory (OOM)"),
			summary: tr(
				"JVM исчерпала выделенный объём оперативной памяти.",
				"The JVM ran out of allocated heap memory.",
			),
			recommendation: tr(
				"Увеличьте выделение RAM в настройках профиля (например, +1–2 ГБ) или отключите тяжёлые моды/ресурспаки.",
				"Increase RAM in profile settings (e.g. +1–2 GB) or disable heavy mods/resource packs.",
			),
			matched_line: find_line_containing(&text, "outofmemoryerror")
				.or_else(|| find_line_containing(&text, "java heap space")),
		});
	}

	// 2. Неподходящая версия Java
	if lower.contains("unsupportedclassversionerror")
		|| lower.contains("compiled by a more recent version of the java runtime")
	{
		let req_java = CLASS_VER_RE
			.captures(&text)
			.and_then(|c| c.get(1)?.as_str().parse::<u32>().ok())
			.and_then(class_version_to_java);
		let rec = match req_java {
			Some(j) => format!(
				"{} Java {j}.",
				tr(
					"Один из модов требует более новую среду. Установите и выберите",
					"A mod requires a newer runtime. Install and use"
				)
			),
			None => tr(
				"Установите подходящую версию Java (8 для ≤1.16.5, 17 для 1.17–1.20.4, 21 для 1.20.5+).",
				"Install the matching Java runtime (8 for ≤1.16.5, 17 for 1.17–1.20.4, 21 for 1.20.5+).",
			),
		};
		issues.push(CrashIssue {
			id: "java-version".into(),
			severity: "critical".into(),
			title: tr("Несовместимая версия Java", "Incompatible Java version"),
			summary: tr(
				"Мод или ядро скомпилированы под более новую версию Java.",
				"A mod or loader was compiled for a newer Java version.",
			),
			recommendation: rec,
			matched_line: find_line_containing(&text, "unsupportedclassversionerror")
				.or_else(|| find_line_containing(&text, "more recent version of the java")),
		});
	}

	// 3. Недостающая / несовместимая зависимость
	if lower.contains("incompatible mods found")
		|| lower.contains("mod resolution failed")
		|| lower.contains("missing or unsupported mandatory dependencies")
		|| lower.contains("missingmodsexception")
		|| lower.contains("requires version")
	{
		let dep_hint = MISSING_DEP_RE
			.captures(&text)
			.map(|c| format!("{} ({})", &c[1], &c[2]));
		issues.push(CrashIssue {
			id: "missing-dependency".into(),
			severity: "critical".into(),
			title: tr("Отсутствует или конфликтует зависимость мода", "Missing or incompatible mod dependency"),
			summary: match dep_hint {
				Some(h) => format!("{} {h}.", tr("Проблема у мода:", "Affected mod:")),
				None => tr(
					"Не найден обязательный мод-библиотека или не совпадает версия.",
					"A required library mod is missing or its version mismatches.",
				),
			},
			recommendation: tr(
				"Нажмите «Проверить зависимости» во вкладке «Моды» — лаунчер найдёт недостающие библиотеки автоматически.",
				"Click “Check dependencies” in the Mods tab to automatically install missing libraries.",
			),
			matched_line: find_line_containing(&text, "incompatible mods found")
				.or_else(|| find_line_containing(&text, "mandatory dependencies"))
				.or_else(|| find_line_containing(&text, "missingmodsexception"))
				.or_else(|| find_line_containing(&text, "requires version")),
		});
	}

	// 4. Дублирующиеся моды
	if lower.contains("duplicatemodsfoundexception") || lower.contains("duplicate mods found") {
		issues.push(CrashIssue {
			id: "duplicate-mods".into(),
			severity: "critical".into(),
			title: tr("Обнаружены дубликаты модов", "Duplicate mods detected"),
			summary: tr(
				"В папке mods находятся две копии одного и того же мода.",
				"Two copies of the same mod were found in the mods folder.",
			),
			recommendation: tr(
				"Откройте вкладку «Моды» и удалите устаревшую копию.",
				"Open the Mods tab and delete the older copy.",
			),
			matched_line: find_line_containing(&text, "duplicate"),
		});
	}

	// 5. Ошибка Mixin
	if lower.contains("mixinapplyerror")
		|| lower.contains("mixintransformererror")
		|| lower.contains("critical injection failure")
	{
		issues.push(CrashIssue {
			id: "mixin".into(),
			severity: "critical".into(),
			title: tr("Конфликт Mixin (несовместимость модов)", "Mixin conflict (mod incompatibility)"),
			summary: tr(
				"Два мода пытаются несовместимо изменить один и тот же код Minecraft.",
				"Two mods tried to patch the same Minecraft code incompatibly.",
			),
			recommendation: tr(
				"Проверьте список подозреваемых модов ниже, обновите их или временно отключите последний добавленный мод.",
				"Check suspected mods below, update them, or temporarily disable the latest added mod.",
			),
			matched_line: find_line_containing(&text, "mixinapplyerror")
				.or_else(|| find_line_containing(&text, "mixintransformererror"))
				.or_else(|| find_line_containing(&text, "critical injection failure")),
		});
	}

	// 6. Видеодрайвер / OpenGL / GLFW
	if lower.contains("glfw error")
		|| lower.contains("pixel format not accelerated")
		|| lower.contains("nvoglv")
		|| lower.contains("atio6axx")
		|| lower.contains("igxelpicd")
	{
		issues.push(CrashIssue {
			id: "gpu-opengl".into(),
			severity: "critical".into(),
			title: tr("Ошибка видеодрайвера или OpenGL/GLFW", "GPU driver or OpenGL/GLFW error"),
			summary: tr(
				"Игра не смогла инициализировать графический контекст или драйвер упал.",
				"The game failed to initialize graphics or the GPU driver crashed.",
			),
			recommendation: tr(
				"Обновите драйвер видеокарты, убедитесь что игра использует дискретный GPU, или отключите шейдеры.",
				"Update your GPU drivers, force the dedicated GPU, or disable shaders.",
			),
			matched_line: find_line_containing(&text, "glfw error")
				.or_else(|| find_line_containing(&text, "pixel format"))
				.or_else(|| find_line_containing(&text, "nvoglv"))
				.or_else(|| find_line_containing(&text, "atio6axx")),
		});
	}

	// 7. Ошибка тика сущности / блока / повреждённый мир
	if lower.contains("ticking entity")
		|| lower.contains("ticking block entity")
		|| lower.contains("exception ticking world")
	{
		issues.push(CrashIssue {
			id: "ticking".into(),
			severity: "warning".into(),
			title: tr("Ошибка тика сущности или блока в мире", "Ticking entity/block error"),
			summary: tr(
				"Конкретный моб, предмет или блок вызывает падение при обновлении мира.",
				"A specific entity or block entity crashes the world tick.",
			),
			recommendation: tr(
				"Сделайте бэкап мира. Можно временно обновить подозреваемый мод или включить удаление проблемных сущностей в конфиге Forge/NeoForge.",
				"Back up your world. Update the suspected mod or enable erroring-entity removal in Forge/NeoForge config.",
			),
			matched_line: find_line_containing(&text, "ticking entity")
				.or_else(|| find_line_containing(&text, "ticking block entity")),
		});
	}

	// 8. Повреждённый конфиг / zip / session.lock
	if lower.contains("configparsingexception")
		|| lower.contains("parsingerror")
		|| lower.contains("malformed config")
	{
		issues.push(CrashIssue {
			id: "config".into(),
			severity: "warning".into(),
			title: tr("Повреждён файл конфигурации", "Corrupted config file"),
			summary: tr(
				"Не удалось разобрать один из файлов в папке config/.",
				"Failed to parse a file inside the config/ directory.",
			),
			recommendation: tr(
				"Удалите или исправьте повреждённый файл в папке config/, чтобы мод создал его заново.",
				"Remove or fix the broken file in config/ so the mod regenerates it.",
			),
			matched_line: find_line_containing(&text, "config")
				.filter(|l| l.to_lowercase().contains("fail") || l.to_lowercase().contains("error")),
		});
	}

	if lower.contains("session.lock") || lower.contains("accessdeniedexception") {
		issues.push(CrashIssue {
			id: "file-lock".into(),
			severity: "warning".into(),
			title: tr("Файл заблокирован другим процессом", "File locked by another process"),
			summary: tr(
				"Нет доступа к файлу мира или мода (возможно, предыдущий процесс Java не закрылся).",
				"Access denied to a world or mod file (an earlier Java process may still be running).",
			),
			recommendation: tr(
				"Закройте зависшие процессы javaw.exe / java.exe и проверьте антивирус.",
				"Close stuck javaw.exe / java.exe processes and check antivirus exclusions.",
			),
			matched_line: find_line_containing(&text, "accessdeniedexception")
				.or_else(|| find_line_containing(&text, "session.lock")),
		});
	}

	if lower.contains("pkix path building failed") || lower.contains("sslhandshakeexception") {
		issues.push(CrashIssue {
			id: "ssl".into(),
			severity: "info".into(),
			title: tr("Ошибка SSL-сертификата", "SSL certificate error"),
			summary: tr(
				"Java не смогла проверить HTTPS-сертификат (частая проблема старой Java 8).",
				"Java failed to validate an HTTPS certificate (common on outdated Java 8).",
			),
			recommendation: tr(
				"Обновите Java в Настройках → Java и загрузчики или проверьте системную дату.",
				"Reinstall/update Java in Settings → Java & loaders and verify your system clock.",
			),
			matched_line: find_line_containing(&text, "sslhandshakeexception")
				.or_else(|| find_line_containing(&text, "pkix")),
		});
	}

	// Поиск подозреваемых модов
	let mut suspected: Vec<String> = Vec::new();
	fn push_suspected(list: &mut Vec<String>, s: &str) {
		let cleaned = s.trim().trim_matches(|c| c == '"' || c == '\'' || c == ',');
		if cleaned.len() >= 2 && cleaned.len() <= 80 && !list.iter().any(|x| x == cleaned) {
			list.push(cleaned.to_string());
		}
	}

	for line in text.lines() {
		if let Some(caps) = SUSPECTED_RE.captures(line)
			&& let Some(m) = caps.get(1)
		{
			for part in m.as_str().split(',') {
				let p = part.trim();
				if !p.is_empty() && p.to_lowercase() != "unknown" && p.to_lowercase() != "none" {
					push_suspected(&mut suspected, p);
				}
			}
		}
	}

	// Доп. сопоставление имён jar-файлов из mods/ по тексту краш-репорта
	let installed = list_instance_mods(&inst_dir);
	for m in &installed {
		if suspected.len() >= 8 {
			break;
		}
		let jar_lc = m.base_name.to_lowercase();
		if jar_lc.len() >= 6 && lower.contains(&jar_lc) {
			let label = m.mod_name.clone().unwrap_or_else(|| m.base_name.clone());
			push_suspected(&mut suspected, &label);
		}
	}

	let exception = text
		.lines()
		.skip_while(|l| !l.starts_with("Description:") && !l.contains("Exception") && !l.contains("Error:"))
		.find(|l| {
			let t = l.trim();
			!t.is_empty() && (t.contains("Exception") || t.contains("Error:") || t.starts_with("Description:"))
		})
		.map(|l| l.trim().chars().take(240).collect::<String>());

	let timestamp = TIME_RE
		.captures(&text)
		.and_then(|c| c.get(1))
		.map(|m| m.as_str().trim().to_string());
	let minecraft_version = MC_VER_RE
		.captures(&text)
		.and_then(|c| c.get(1))
		.map(|m| m.as_str().trim().to_string());
	let java_version = JAVA_VER_RE
		.captures(&text)
		.and_then(|c| c.get(1))
		.map(|m| m.as_str().trim().to_string());

	let lines: Vec<&str> = text.lines().collect();
	let raw_excerpt = if lines.len() <= 140 {
		text.clone()
	} else {
		let head = lines[..50].join("\n");
		let tail = lines[lines.len() - 60..].join("\n");
		format!("{head}\n\n... ({} lines omitted) ...\n\n{tail}", lines.len() - 110)
	};

	Ok(CrashAnalysis {
		source,
		file_name: file_path
			.as_ref()
			.and_then(|p| p.file_name())
			.map(|s| s.to_string_lossy().into_owned()),
		file_path: file_path.map(|p| p.to_string_lossy().into_owned()),
		timestamp,
		exception,
		minecraft_version,
		java_version,
		issues,
		suspected_mods: suspected,
		raw_excerpt,
		full_length: text.len(),
	})
}

pub async fn upload_crash_to_mclogs(
	state: &AppState,
	instance_id: &str,
	extra_log: Option<&str>,
) -> Result<String, String> {
	let inst_dir = resolve_safe_sub_path(&state.instances_dir(), instance_id)?;
	let content = match find_latest_crash_file(&inst_dir) {
		Some((_, _, text)) => text,
		None => extra_log
			.map(str::to_string)
			.filter(|s| !s.trim().is_empty())
			.ok_or_else(|| "Краш-репорт или лог не найден.".to_string())?,
	};
	let body = url::form_urlencoded::Serializer::new(String::new())
		.append_pair("content", &content)
		.finish();
	let resp = state
		.http
		.post("https://api.mclo.gs/1/log")
		.header(
			reqwest::header::CONTENT_TYPE,
			"application/x-www-form-urlencoded",
		)
		.body(body)
		.timeout(Duration::from_secs(25))
		.send()
		.await
		.map_err(|e| e.to_string())?;
	let val: Value = resp.json().await.map_err(|e| e.to_string())?;
	if val.get("success").and_then(|v| v.as_bool()) == Some(true)
		&& let Some(url) = val.get("url").and_then(|v| v.as_str())
	{
		return Ok(url.to_string());
	}
	Err(val
		.get("error")
		.and_then(|v| v.as_str())
		.unwrap_or("mclo.gs вернул ошибку.")
		.to_string())
}