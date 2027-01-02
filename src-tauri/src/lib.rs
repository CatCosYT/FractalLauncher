mod accounts;
mod config;
mod curseforge;
mod discord_rpc;
mod ely;
mod game_activity;
mod i18n;
mod instances;
mod l10n;
mod modpackindex;
mod modrinth;
mod msa;
mod runtime;
mod tray;
mod pack_tools;
mod updater;
mod utils;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use tauri::http::Response;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use accounts::{
	AccountActionResult, AccountsState, UnifiedSkinActionResult, UnifiedSkinInfo,
	add_ely_account, add_msa_account, add_offline_account, equip_account_history_skin,
	get_account_skin, get_accounts_state, remove_account, reset_account_skin, set_account_cape,
	set_active_account, upload_account_skin_from_source,
};
use config::{
	AppState, LauncherPaths, LauncherSettingsResponse, PathsConfig, StorageStats,
	UserSettingsPatch, curseforge_api_key, resolve_absolute_path,
};
use curseforge::{
	CF_API, CfCategory, CurseForgeFilesArgs, CurseForgeSearchArgs, get_curseforge_categories,
	get_curseforge_details, get_curseforge_files, read_manifest_from_zip,
	resolve_cf_download_url, search_curseforge,
};
use ely::{
	ElyLoginResult, ElySkinActionResult, ElySkinInfo, ElyState, PickedSkinFile,
	get_ely_skin_info, get_ely_state, login_ely, logout_ely, open_ely_skins_window,
	reset_skin_on_ely, upload_skin_to_ely, validate_and_read_skin_png,
};
use instances::{
	InstallModpackResult, InstanceContentPayload, ModMetaRecord, ModUpdateOption,
	ModpackInstallInfo, ProfileModItem, build_instance_content, cf_query_url,
	copy_icon_into_instance, create_instance_flow, create_instance_icon_url, download_folder_for,
	ensure_profile_meta, finish_install_ctx, icon_file_to_data_url, identify_mods_by_fingerprint,
	install_modpack_from_archive, install_modrinth_modpack_flow,
	install_modrinth_modpack_from_archive, launch_game_flow, list_instance_mods, loader_tag_for,
	make_cf_install_emit, make_install_ctx, mr_type_for, read_mods_meta_cache,
	refresh_instances_list, run_cf_modpack_from_catalog, sanitize_nick, sort_cf_files,
	update_custom_mod_counts, write_instance_meta, write_mods_meta_cache,
};
use modpackindex::{MpiAuthorItem, MpiModItem, MpiPackModsResult, MpiSearchArgs, MpiTagItem};
use modrinth::{
	ModrinthCategory, ModrinthSearchArgs, check_modrinth_updates_by_sha1,
	find_and_download_from_modrinth_fallback, get_modrinth_categories, get_modrinth_project,
	get_modrinth_projects_batch, get_modrinth_versions, pick_best_modrinth_version,
	pick_modrinth_primary_file, search_modrinth, slim_modrinth_versions,
};
use msa::{
	MsaLoginResult, MsaLoginUrlResult, MsaSkinInfo, MsaState, begin_msa_login,
	complete_msa_login, get_msa_skin_info, get_msa_state, logout_msa,
	start_msa_callback_server, upload_msa_skin,
};
use runtime::{
	InstalledLoaderInfo, JavaRuntimeInfo, LoaderType, LoaderVersionOption,
	MinecraftVersionsResponse, get_loader_versions, get_minecraft_versions,
	install_java_runtime, install_loader, list_installed_loaders, list_java_runtimes,
	make_runtime_emitter, parse_mod_loader_id,
};
use utils::{
	HashAlgo, dir_size_bytes_async, download_file, hash_file_sync, move_folder_contents,
	request_json, resolve_safe_sub_path, run_pool, safe_name,
};

#[derive(Serialize)]
struct OkResult {
	ok: bool,
}

#[derive(Serialize)]
struct StopResult {
	stopped: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClearCacheResult {
	freed_bytes: u64,
}

#[derive(Serialize)]
struct CancelResult {
	ok: bool,
	active: bool,
}

fn validate_asset_folder(folder: &str) -> Result<&'static str, String> {
	match folder {
		"mods" => Ok("mods"),
		"resourcepacks" => Ok("resourcepacks"),
		"shaderpacks" => Ok("shaderpacks"),
		_ => Err(format!("Недопустимая папка контента: «{folder}».")),
	}
}

#[tauri::command]
fn accounts_get_state(state: State<'_, AppState>) -> AccountsState {
	get_accounts_state(&state)
}

#[tauri::command]
fn accounts_set_active(state: State<'_, AppState>, id: String) -> Result<AccountsState, String> {
	set_active_account(&state, &id)
}

#[tauri::command]
fn accounts_add_offline(
	state: State<'_, AppState>,
	username: String,
) -> Result<AccountActionResult, String> {
	add_offline_account(&state, &username)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddElyAccountArgs {
	username: String,
	password: String,
	totp: Option<String>,
}

#[tauri::command]
async fn accounts_login_ely(
	state: State<'_, AppState>,
	args: AddElyAccountArgs,
) -> Result<AccountActionResult, String> {
	Ok(add_ely_account(&state, &args.username, &args.password, args.totp.as_deref()).await)
}

#[tauri::command]
async fn accounts_login_msa(
	app: AppHandle,
	state: State<'_, AppState>,
) -> Result<AccountActionResult, String> {
	Ok(add_msa_account(&state, |url| {
		let _ = app.opener().open_url(url, None::<&str>);
	})
	.await)
}

#[tauri::command]
async fn accounts_remove(state: State<'_, AppState>, id: String) -> Result<AccountsState, String> {
	remove_account(&state, &id).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountSkinQuery {
	account_id: Option<String>,
	username: Option<String>,
	model: Option<String>,
	force_refresh: Option<bool>,
}

#[tauri::command]
async fn accounts_get_skin(
	state: State<'_, AppState>,
	args: Option<AccountSkinQuery>,
) -> Result<UnifiedSkinInfo, String> {
	let a = args.unwrap_or(AccountSkinQuery {
		account_id: None,
		username: None,
		model: None,
		force_refresh: None,
	});
	get_account_skin(
		&state,
		a.account_id.as_deref(),
		a.username.as_deref(),
		a.model.as_deref().unwrap_or("classic"),
		a.force_refresh.unwrap_or(false),
	)
	.await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountUploadSkinArgs {
	account_id: Option<String>,
	file_path: Option<String>,
	data_url: Option<String>,
	model: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EquipHistorySkinArgs {
	account_id: Option<String>,
	url: String,
	model: String,
}

#[tauri::command]
async fn accounts_equip_history_skin(
	state: State<'_, AppState>,
	args: EquipHistorySkinArgs,
) -> Result<UnifiedSkinActionResult, String> {
	equip_account_history_skin(&state, args.account_id.as_deref(), &args.url, &args.model).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetAccountCapeArgs {
	account_id: Option<String>,
	cape_id: Option<String>,
}

#[tauri::command]
async fn accounts_set_cape(
	state: State<'_, AppState>,
	args: SetAccountCapeArgs,
) -> Result<UnifiedSkinActionResult, String> {
	set_account_cape(&state, args.account_id.as_deref(), args.cape_id.as_deref()).await
}

#[tauri::command]
async fn accounts_upload_skin(
	state: State<'_, AppState>,
	args: AccountUploadSkinArgs,
) -> Result<UnifiedSkinActionResult, String> {
	upload_account_skin_from_source(
		&state,
		args.account_id.as_deref(),
		args.file_path.as_deref(),
		args.data_url.as_deref(),
		&args.model,
	)
	.await
}

#[tauri::command]
async fn accounts_reset_skin(
	state: State<'_, AppState>,
	account_id: Option<String>,
) -> Result<UnifiedSkinActionResult, String> {
	reset_account_skin(&state, account_id.as_deref()).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MsaUploadSkinArgs {
	file_path: String,
	variant: String,
}

#[tauri::command]
fn msa_get_state() -> MsaState {
	get_msa_state()
}

#[tauri::command]
async fn msa_begin_login(state: State<'_, AppState>) -> Result<MsaLoginUrlResult, String> {
	begin_msa_login(&state.http).await
}

#[tauri::command]
async fn msa_open_browser_and_wait(
	app: AppHandle,
	state: State<'_, AppState>,
) -> Result<MsaLoginResult, String> {
	let (url, _expected_state, verifier, rx, shutdown_tx) = start_msa_callback_server().await?;
	let _ = app.opener().open_url(&url, None::<&str>);
	let code_result = tokio::time::timeout(Duration::from_secs(600), rx)
		.await
		.map_err(|_| "Таймаут ожидания авторизации в браузере (10 минут).".to_string())?;
	let _ = shutdown_tx.send(());
	let code = code_result
		.map_err(|e| format!("Callback-сервер: {e}"))?
		.map_err(|e| e)?;
	complete_msa_login(&state.http, &code, &verifier).await
}

#[tauri::command]
async fn msa_logout(state: State<'_, AppState>) -> Result<OkResult, String> {
	logout_msa(&state.http).await;
	let _ = state.update_settings(UserSettingsPatch {
		account_mode: Some("offline".into()),
		..Default::default()
	});
	Ok(OkResult { ok: true })
}

#[tauri::command]
async fn msa_get_skin(state: State<'_, AppState>) -> Result<MsaSkinInfo, String> {
	get_msa_skin_info(&state.http).await
}

#[tauri::command]
async fn msa_upload_skin(
	state: State<'_, AppState>,
	args: MsaUploadSkinArgs,
) -> Result<OkResult, String> {
	upload_msa_skin(&state.http, &args.file_path, &args.variant).await?;
	Ok(OkResult { ok: true })
}

// --- ModpackIndex API commands ---

#[tauri::command]
async fn mpi_search_mods(
	state: State<'_, AppState>,
	query: String,
	limit: Option<u32>,
) -> Result<Vec<MpiModItem>, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	modpackindex::search_mods(&state.http, &query, limit.unwrap_or(10), &cancel)
		.await
		.map_err(|e| e.to_string())
}

#[tauri::command]
async fn mpi_search_authors(
	state: State<'_, AppState>,
	query: String,
	limit: Option<u32>,
) -> Result<Vec<MpiAuthorItem>, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	modpackindex::search_authors(&state.http, &query, limit.unwrap_or(8), &cancel)
		.await
		.map_err(|e| e.to_string())
}

#[tauri::command]
async fn mpi_get_tags(state: State<'_, AppState>) -> Result<Vec<MpiTagItem>, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	modpackindex::get_tags(&state.http, &cancel)
		.await
		.map_err(|e| e.to_string())
}

#[tauri::command]
async fn mpi_search_modpacks(
	state: State<'_, AppState>,
	args: MpiSearchArgs,
) -> Result<serde_json::Value, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	let res = modpackindex::search_modpacks(&state.http, &args, &cancel)
		.await
		.map_err(|e| e.to_string())?;

	let cf_key = curseforge_api_key();
	let cf_ids: Vec<u64> = res.items.iter().filter_map(|p| p.curse_id).collect();
	let mr_ids: Vec<String> = res
		.items
		.iter()
		.filter_map(|p| p.modrinth_id.clone().or_else(|| p.modrinth_slug.clone()))
		.collect();

	let cf_fut = async {
		let mut out: Vec<serde_json::Value> = Vec::new();
		if !cf_key.is_empty() && !cf_ids.is_empty() {
			let url = format!("{CF_API}/mods");
			for chunk in cf_ids.chunks(50) {
				let body = serde_json::json!({ "modIds": chunk });
				if let Ok(v) = request_json(
					&state.http,
					&url,
					&cf_key,
					reqwest::Method::POST,
					Some(&body),
					&cancel,
				)
				.await
					&& let Some(arr) = v.get("data").and_then(|x| x.as_array())
				{
					out.extend(arr.iter().cloned());
				}
			}
		}
		out
	};
	let mr_fut = async {
		if mr_ids.is_empty() {
			HashMap::new()
		} else {
			get_modrinth_projects_batch(&state.http, &mr_ids, &cancel).await
		}
	};

	let (cf_projects, mr_map) = tokio::join!(cf_fut, mr_fut);

	Ok(serde_json::json!({
		"total": res.total,
		"page": res.page,
		"limit": res.limit,
		"hasMore": res.has_more,
		"finderUrl": res.finder_url,
		"items": res.items,
		"cfProjects": cf_projects,
		"mrProjects": mr_map.into_values().collect::<Vec<_>>(),
	}))
}

#[tauri::command]
async fn mpi_get_modpack_mods(
	state: State<'_, AppState>,
	modpack_id: u64,
	limit: Option<u32>,
	page: Option<u32>,
) -> Result<MpiPackModsResult, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	modpackindex::get_modpack_mods(
		&state.http,
		modpack_id,
		limit.unwrap_or(100),
		page.unwrap_or(1),
		&cancel,
	)
	.await
	.map_err(|e| e.to_string())
}

// --- CurseForge & Modrinth commands ---

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfDownloadLatestArgs {
	task_id: Option<String>,
	project_id: u64,
	project_name: String,
	kind: String,
	game_version: Option<String>,
}

#[tauri::command]
async fn curseforge_download_latest(
	state: State<'_, AppState>,
	args: CfDownloadLatestArgs,
) -> Result<serde_json::Value, String> {
	let tid = args.task_id.as_deref();
	let cancel = make_install_ctx(&state, tid);
	let key = curseforge_api_key();
	let folder = download_folder_for(&state.data_dir(), &args.kind, &args.project_name);
	let mr_type = mr_type_for(&args.kind);

	let res: Result<serde_json::Value, utils::AppError> = async {
		let cf_try: Result<serde_json::Value, utils::AppError> = async {
			let mut files_res = get_curseforge_files(
				&state.http,
				&key,
				args.project_id,
				0,
				20,
				args.game_version.as_deref(),
				&cancel,
			)
			.await?;
			let mut files = files_res
				.get("data")
				.and_then(|v| v.as_array())
				.cloned()
				.unwrap_or_default();
			if files.is_empty() && args.game_version.is_some() {
				files_res =
					get_curseforge_files(&state.http, &key, args.project_id, 0, 20, None, &cancel)
						.await?;
				files = files_res
					.get("data")
					.and_then(|v| v.as_array())
					.cloned()
					.unwrap_or_default();
			}
			if files.is_empty() {
				return Err("У этого проекта нет доступных файлов.".into());
			}
			sort_cf_files(&mut files);
			let chosen = &files[0];
			let fid = chosen.get("id").and_then(|v| v.as_u64());
			let dl = resolve_cf_download_url(
				&state.http,
				&key,
				Some(args.project_id),
				fid,
				chosen.get("downloadUrl").and_then(|v| v.as_str()),
				&cancel,
			)
			.await?;
			if dl.is_empty() {
				return Err("CurseForge ограничил прямую загрузку файла.".into());
			}
			let raw_name = chosen
				.get("fileName")
				.and_then(|v| v.as_str())
				.unwrap_or("download.zip");
			let fname = safe_name(
				Path::new(raw_name)
					.file_name()
					.and_then(|s| s.to_str())
					.unwrap_or(raw_name),
			);
			let target = folder.join(&fname);
			download_file(&state.http, &dl, &target, &key, &cancel).await?;
			Ok(serde_json::json!({
				"path": target.to_string_lossy(),
				"fileName": fname,
				"provider": "curseforge"
			}))
		}
		.await;

		match cf_try {
			Ok(v) => Ok(v),
			Err(e) if e.is_cancelled() => Err(e),
			Err(cf_err) => {
				if let Some(mr) = find_and_download_from_modrinth_fallback(
					&state.http,
					&args.project_name,
					None,
					mr_type,
					None,
					None,
					&folder,
					false,
					&cancel,
				)
				.await?
				{
					Ok(serde_json::json!({
						"path": mr.file_path.to_string_lossy(),
						"fileName": mr.file_name,
						"provider": "modrinth",
						"projectTitle": mr.project_title
					}))
				} else {
					Err(cf_err)
				}
			}
		}
	}
	.await;

	finish_install_ctx(&state, tid);
	res.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfDownloadItem {
	task_id: Option<String>,
	url: Option<String>,
	mod_id: Option<u64>,
	file_id: Option<u64>,
	file_name: String,
	project_name: String,
	kind: String,
}

#[tauri::command]
async fn curseforge_download(
	state: State<'_, AppState>,
	item: CfDownloadItem,
) -> Result<serde_json::Value, String> {
	let tid = item.task_id.as_deref();
	let cancel = make_install_ctx(&state, tid);
	let key = curseforge_api_key();
	let folder = download_folder_for(&state.data_dir(), &item.kind, &item.project_name);
	let mr_type = mr_type_for(&item.kind);

	let res: Result<serde_json::Value, utils::AppError> = async {
		let dl = resolve_cf_download_url(
			&state.http,
			&key,
			item.mod_id,
			item.file_id,
			item.url.as_deref(),
			&cancel,
		)
		.await?;
		if !dl.is_empty() {
			let fname = safe_name(
				Path::new(&item.file_name)
					.file_name()
					.and_then(|s| s.to_str())
					.unwrap_or(&item.file_name),
			);
			let target = folder.join(&fname);
			match download_file(&state.http, &dl, &target, &key, &cancel).await {
				Ok(_) => {
					return Ok(serde_json::json!({
						"path": target.to_string_lossy(),
						"fileName": fname,
						"provider": "curseforge"
					}));
				}
				Err(e) if e.is_cancelled() => return Err(e),
				Err(e) if e.is_forbidden() => {}
				Err(e) => return Err(e),
			}
		}
		if let Some(mr) = find_and_download_from_modrinth_fallback(
			&state.http,
			&item.project_name,
			None,
			mr_type,
			None,
			None,
			&folder,
			false,
			&cancel,
		)
		.await?
		{
			return Ok(serde_json::json!({
				"path": mr.file_path.to_string_lossy(),
				"fileName": mr.file_name,
				"provider": "modrinth",
				"projectTitle": mr.project_title
			}));
		}
		Err("CurseForge запретил скачивание, а на Modrinth подходящая версия не найдена.".into())
	}
	.await;

	finish_install_ctx(&state, tid);
	res.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfInstallToInstanceArgs {
	task_id: Option<String>,
	url: Option<String>,
	mod_id: Option<u64>,
	file_id: Option<u64>,
	file_name: String,
	instance_id: String,
	kind: String,
	mod_meta: Option<ModMetaRecord>,
}

#[tauri::command]
async fn curseforge_install_to_instance(
	state: State<'_, AppState>,
	args: CfInstallToInstanceArgs,
) -> Result<serde_json::Value, String> {
	let tid = args.task_id.as_deref();
	let cancel = make_install_ctx(&state, tid);
	let key = curseforge_api_key();

	let res: Result<serde_json::Value, utils::AppError> = async {
		let inst_dir = resolve_safe_sub_path(&state.instances_dir(), &args.instance_id)
			.map_err(utils::AppError::Other)?;
		if !inst_dir.exists() {
			return Err("Выбранный профиль не найден.".into());
		}
		let mut meta = ensure_profile_meta(&state, &args.instance_id, &inst_dir);
		let primary = meta
			.mod_loaders
			.iter()
			.find(|l| l.primary == Some(true))
			.or_else(|| meta.mod_loaders.first());
		let (loader_type, _) = parse_mod_loader_id(primary.map(|l| l.id.as_str()));
		let sub = match args.kind.as_str() {
			"resourcepacks" => "resourcepacks",
			"shaders" => "shaderpacks",
			_ => "mods",
		};
		let target_dir = resolve_safe_sub_path(&inst_dir, sub).map_err(utils::AppError::Other)?;
		fs::create_dir_all(&target_dir)?;

		let mut provider = "curseforge";
		let mut final_path: Option<PathBuf> = None;
		let mut final_name = String::new();
		let mut rescued: Option<modrinth::ModrinthFallbackResult> = None;

		let dl = resolve_cf_download_url(
			&state.http,
			&key,
			args.mod_id,
			args.file_id,
			args.url.as_deref(),
			&cancel,
		)
		.await?;
		if !dl.is_empty() {
			let safe_f = safe_name(
				Path::new(&args.file_name)
					.file_name()
					.and_then(|s| s.to_str())
					.unwrap_or(&args.file_name),
			);
			let dest =
				resolve_safe_sub_path(&target_dir, &safe_f).map_err(utils::AppError::Other)?;
			match download_file(&state.http, &dl, &dest, &key, &cancel).await {
				Ok(_) => {
					final_path = Some(dest);
					final_name = safe_f;
				}
				Err(e) if e.is_cancelled() => return Err(e),
				Err(e) if e.is_forbidden() => {}
				Err(e) => return Err(e),
			}
		}

		if final_path.is_none() {
			let q = args
				.mod_meta
				.as_ref()
				.and_then(|m| m.mod_name.as_deref().or(m.display_name.as_deref()))
				.unwrap_or(&args.file_name);
			let mr = find_and_download_from_modrinth_fallback(
				&state.http,
				q,
				None,
				mr_type_for(&args.kind),
				Some(&meta.minecraft_version),
				Some(loader_type.as_str()),
				&target_dir,
				false,
				&cancel,
			)
			.await?
			.ok_or_else(|| {
				utils::AppError::Other(
					"CurseForge запретил загрузку, и на Modrinth версия не найдена.".into(),
				)
			})?;
			provider = "modrinth";
			final_name = mr.file_name.clone();
			final_path = Some(mr.file_path.clone());
			rescued = Some(mr);
		}

		if sub == "mods" {
			let mut cache = read_mods_meta_cache(&inst_dir);
			if provider == "curseforge" {
				if let Some(mut mm) = args.mod_meta {
					mm.provider = Some("curseforge".into());
					cache.insert(final_name.clone(), mm);
				}
			} else if let Some(mr) = rescued {
				cache.insert(
					final_name.clone(),
					ModMetaRecord {
						provider: Some("modrinth".into()),
						modrinth_project_id: Some(mr.project_id),
						modrinth_version_id: Some(mr.version_id),
						sha1: mr.sha1,
						mod_name: Some(mr.project_title),
						summary: Some(mr.summary),
						logo_url: mr.icon_url,
						website_url: Some(mr.website_url),
						display_name: args
							.mod_meta
							.and_then(|m| m.display_name)
							.or(Some(args.file_name)),
						..Default::default()
					},
				);
			}
			let _ = write_mods_meta_cache(&inst_dir, &cache);
			update_custom_mod_counts(&inst_dir, &mut meta);
		}

		Ok(serde_json::json!({
			"path": final_path.unwrap().to_string_lossy(),
			"fileName": final_name,
			"provider": provider
		}))
	}
	.await;

	finish_install_ctx(&state, tid);
	res.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfInstallProjectArgs {
	task_id: Option<String>,
	instance_id: String,
	project_id: u64,
	kind: String,
	mc_version: Option<String>,
	mod_loader: Option<String>,
}

#[tauri::command]
async fn curseforge_install_project_to_profile(
	state: State<'_, AppState>,
	args: CfInstallProjectArgs,
) -> Result<serde_json::Value, String> {
	let tid = args.task_id.as_deref();
	let cancel = make_install_ctx(&state, tid);
	let key = curseforge_api_key();

	let res: Result<serde_json::Value, utils::AppError> = async {
		let inst_dir = resolve_safe_sub_path(&state.instances_dir(), &args.instance_id)
			.map_err(utils::AppError::Other)?;
		if !inst_dir.exists() {
			return Err("Профиль не найден.".into());
		}
		let mut meta = ensure_profile_meta(&state, &args.instance_id, &inst_dir);
		let mc_ver = args
			.mc_version
			.as_deref()
			.map(str::trim)
			.filter(|s| !s.is_empty())
			.unwrap_or(&meta.minecraft_version)
			.to_string();
		let primary = meta
			.mod_loaders
			.iter()
			.find(|l| l.primary == Some(true))
			.or_else(|| meta.mod_loaders.first());
		let (parsed_loader, _) = parse_mod_loader_id(primary.map(|l| l.id.as_str()));
		let active_loader = args
			.mod_loader
			.as_deref()
			.map(str::trim)
			.filter(|s| !s.is_empty())
			.unwrap_or(parsed_loader.as_str())
			.to_string();
		let loader_tag = match active_loader.to_lowercase().as_str() {
			"fabric" => "Fabric",
			"forge" => "Forge",
			"neoforge" => "NeoForge",
			_ => "",
		};

		let mod_url = format!("{CF_API}/mods/{}", args.project_id);
		let (mod_res, files_res) = tokio::join!(
			request_json(
				&state.http,
				&mod_url,
				&key,
				reqwest::Method::GET,
				None,
				&cancel
			),
			get_curseforge_files(
				&state.http,
				&key,
				args.project_id,
				0,
				50,
				Some(&mc_ver),
				&cancel
			),
		);
		let mod_data = mod_res?.get("data").cloned().unwrap_or(serde_json::Value::Null);
		let all_files = files_res?
			.get("data")
			.and_then(|v| v.as_array())
			.cloned()
			.unwrap_or_default();

		let mut pool: Vec<serde_json::Value> = all_files
			.iter()
			.filter(|f| {
				let gvs: Vec<&str> = f
					.get("gameVersions")
					.and_then(|v| v.as_array())
					.map(|a| a.iter().filter_map(|x| x.as_str()).collect())
					.unwrap_or_default();
				if !mc_ver.is_empty() && !gvs.is_empty() && !gvs.contains(&mc_ver.as_str()) {
					return false;
				}
				if args.kind != "mods" || loader_tag.is_empty() {
					return true;
				}
				if active_loader.eq_ignore_ascii_case("neoforge") && mc_ver == "1.20.1" {
					return gvs.contains(&"NeoForge") || gvs.contains(&"Forge");
				}
				gvs.contains(&loader_tag)
					|| (!gvs.contains(&"Forge")
						&& !gvs.contains(&"Fabric")
						&& !gvs.contains(&"NeoForge"))
			})
			.cloned()
			.collect();
		if pool.is_empty() {
			pool = all_files;
		}
		sort_cf_files(&mut pool);
		let chosen = pool.first();

		let sub = match args.kind.as_str() {
			"resourcepacks" => "resourcepacks",
			"shaders" => "shaderpacks",
			_ => "mods",
		};
		let target_dir = resolve_safe_sub_path(&inst_dir, sub).map_err(utils::AppError::Other)?;
		fs::create_dir_all(&target_dir)?;

		let mut provider = "curseforge";
		let mut final_path: Option<PathBuf> = None;
		let mut final_name = String::new();
		let mut installed_mid: Option<u64> = None;
		let mut installed_fid: Option<u64> = None;
		let mut installed_disp = String::new();
		let mut rescued: Option<modrinth::ModrinthFallbackResult> = None;

		if let Some(ch) = chosen {
			let fid = ch.get("id").and_then(|v| v.as_u64());
			let dl = resolve_cf_download_url(
				&state.http,
				&key,
				Some(args.project_id),
				fid,
				ch.get("downloadUrl").and_then(|v| v.as_str()),
				&cancel,
			)
			.await?;
			if !dl.is_empty() {
				let raw_fn = ch
					.get("fileName")
					.and_then(|v| v.as_str())
					.unwrap_or("mod.jar");
				let safe_f = safe_name(
					Path::new(raw_fn)
						.file_name()
						.and_then(|s| s.to_str())
						.unwrap_or(raw_fn),
				);
				let dest =
					resolve_safe_sub_path(&target_dir, &safe_f).map_err(utils::AppError::Other)?;
				match download_file(&state.http, &dl, &dest, &key, &cancel).await {
					Ok(_) => {
						final_path = Some(dest);
						final_name = safe_f;
						installed_mid = Some(args.project_id);
						installed_fid = fid;
						installed_disp = ch
    						.get("displayName")
							.or_else(|| ch.get("fileName"))
							.and_then(|v| v.as_str())
							.unwrap_or(&final_name)
							.to_string();
					}
					Err(e) if e.is_cancelled() => return Err(e),
					Err(e) if e.is_forbidden() => {}
					Err(e) => return Err(e),
				}
			}
		}

		if final_path.is_none() {
			let q = mod_data.get("name").and_then(|v| v.as_str()).unwrap_or("");
			let slug = mod_data.get("slug").and_then(|v| v.as_str());
			let mr = find_and_download_from_modrinth_fallback(
				&state.http,
				q,
				slug,
				mr_type_for(&args.kind),
				Some(&mc_ver),
				Some(&active_loader),
				&target_dir,
				false,
				&cancel,
			)
			.await?
			.ok_or_else(|| {
				utils::AppError::Other(
					"Автор ограничил загрузку через API, и на Modrinth подходящая версия не найдена."
						.into(),
				)
			})?;
			provider = "modrinth";
			final_name = mr.file_name.clone();
			installed_disp = mr.project_title.clone();
			final_path = Some(mr.file_path.clone());
			rescued = Some(mr);
		}

		if sub == "mods" {
			let mut cache = read_mods_meta_cache(&inst_dir);
			let logo = mod_data.get("logo");
			let cf_logo = logo
				.and_then(|l| l.get("thumbnailUrl"))
				.or_else(|| logo.and_then(|l| l.get("url")))
				.and_then(|v| v.as_str())
				.map(String::from);
			let cf_author = mod_data
				.get("authors")
				.and_then(|a| a.as_array())
				.and_then(|a| a.first())
				.and_then(|x| x.get("name"))
				.and_then(|v| v.as_str())
				.map(String::from);
			let cf_summary = mod_data
				.get("summary")
				.and_then(|v| v.as_str())
				.map(String::from);
			let cf_web = mod_data
				.get("links")
				.and_then(|l| l.get("websiteUrl"))
				.and_then(|v| v.as_str())
				.map(String::from);

			if provider == "curseforge" {
				cache.insert(
					final_name.clone(),
					ModMetaRecord {
						provider: Some("curseforge".into()),
						mod_id: installed_mid,
						file_id: installed_fid,
						mod_name: mod_data.get("name").and_then(|v| v.as_str()).map(String::from),
						author: cf_author,
						summary: cf_summary,
						logo_url: cf_logo,
						website_url: cf_web,
						display_name: Some(installed_disp.clone()),
						file_date: chosen
							.and_then(|c| c.get("fileDate").and_then(|v| v.as_str()).map(String::from)),
						..Default::default()
					},
				);
			} else if let Some(mr) = rescued {
				cache.insert(
					final_name.clone(),
					ModMetaRecord {
						provider: Some("modrinth".into()),
						modrinth_project_id: Some(mr.project_id),
						modrinth_version_id: Some(mr.version_id),
						sha1: mr.sha1,
						mod_name: Some(mr.project_title),
						author: cf_author,
						summary: cf_summary.or(Some(mr.summary)),
						logo_url: cf_logo.or(mr.icon_url),
						website_url: cf_web.or(Some(mr.website_url)),
						display_name: Some(installed_disp.clone()),
						..Default::default()
					},
				);
			}
			let _ = write_mods_meta_cache(&inst_dir, &cache);
			update_custom_mod_counts(&inst_dir, &mut meta);
		}

		Ok(serde_json::json!({
			"path": final_path.unwrap().to_string_lossy(),
			"fileName": final_name,
			"modId": installed_mid,
			"fileId": installed_fid,
			"displayName": installed_disp,
			"provider": provider
		}))
	}
	.await;

	finish_install_ctx(&state, tid);
	res.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfInstallModpackArgs {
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
}

#[tauri::command]
async fn curseforge_install_modpack(
	app: AppHandle,
	state: State<'_, AppState>,
	args: CfInstallModpackArgs,
) -> Result<InstallModpackResult, String> {
	let tid = args.task_id.clone();
	let cancel = make_install_ctx(&state, tid.as_deref());
	let emit = make_cf_install_emit(app);
	let res = run_cf_modpack_from_catalog(
		&state,
		&emit,
		&cancel,
		args.task_id,
		args.project_id,
		args.file_id,
		args.project_name,
		args.file_name,
		args.download_url,
		args.logo_url,
		args.website_url,
		args.summary,
		args.description,
	)
	.await;
	finish_install_ctx(&state, tid.as_deref());
	res.map_err(|e| e.to_string())
}

#[tauri::command]
async fn curseforge_pick_modpack_zip(app: AppHandle) -> Result<Option<serde_json::Value>, String> {
	tokio::task::spawn_blocking(move || {
		let picked = app
			.dialog()
			.file()
			.add_filter("Сборки CurseForge (.zip)", &["zip"])
			.blocking_pick_file();
		let Some(fp) = picked else { return None };
		let path = fp.into_path().ok()?;
		let fname = path
			.file_name()
			.map(|s| s.to_string_lossy().into_owned())
			.unwrap_or_default();
		Some(serde_json::json!({ "filePath": path.to_string_lossy(), "fileName": fname }))
	})
	.await
	.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportModpackArgs {
	task_id: Option<String>,
	file_path: String,
}

#[tauri::command]
async fn instances_import_modpack(
	app: AppHandle,
	state: State<'_, AppState>,
	args: ImportModpackArgs,
) -> Result<InstallModpackResult, String> {
	let p = PathBuf::from(args.file_path.trim());
	if !p.exists() || !p.is_file() {
		return Err("Файл сборки не найден.".into());
	}
	let ext = p
		.extension()
		.and_then(|s| s.to_str())
		.map(|s| s.to_lowercase())
		.unwrap_or_default();
	match ext.as_str() {
		"zip" => {
			let tid = args.task_id.clone();
			let cancel = make_install_ctx(&state, tid.as_deref());
			let emit = make_cf_install_emit(app);
			let tid_async = tid.clone();
			let res: Result<InstallModpackResult, utils::AppError> = async {
				emit(curseforge::InstallProgress {
					task_id: tid_async.clone(),
					project_id: 0,
					file_id: 0,
					stage: "manifest".into(),
					message: "Читаем manifest.json...".into(),
					completed: None,
					total: None,
				});
				let p_c = p.clone();
				let manifest = tokio::task::spawn_blocking(move || read_manifest_from_zip(&p_c))
					.await
					.map_err(|e| utils::AppError::Other(e.to_string()))?
					.map_err(utils::AppError::Other)?;
				let fname = p
					.file_name()
					.map(|s| s.to_string_lossy().into_owned())
					.unwrap_or_else(|| "modpack.zip".into());
				let ver_hint = if manifest.version.is_empty() {
					fname.clone()
				} else {
					manifest.version.clone()
				};
				install_modpack_from_archive(
					&state,
					&p,
					manifest,
					ModpackInstallInfo {
						task_id: tid_async,
						project_name: fname.trim_end_matches(".zip").to_string(),
						project_id: None,
						file_id: None,
						file_name: Some(fname),
						version_hint: Some(ver_hint),
						logo_url: None,
						website_url: None,
						summary: None,
						description: None,
					},
					&emit,
					&cancel,
				)
				.await
			}
			.await;
			finish_install_ctx(&state, tid.as_deref());
			res.map_err(|e| e.to_string())
		}
		"mrpack" => {
			let tid = args.task_id.clone();
			let cancel = make_install_ctx(&state, tid.as_deref());
			let emit = make_cf_install_emit(app);
			let res =
				install_modrinth_modpack_from_archive(&state, &p, tid.clone(), &emit, &cancel)
					.await;
			finish_install_ctx(&state, tid.as_deref());
			res.map_err(|e| e.to_string())
		}
		_ => Err(
			"Неподдерживаемый формат. Ожидаются файлы .zip (CurseForge) или .mrpack (Modrinth)."
				.into(),
		),
	}
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportZipArgs {
	task_id: Option<String>,
	file_path: String,
}

#[tauri::command]
async fn curseforge_import_modpack_zip(
	app: AppHandle,
	state: State<'_, AppState>,
	args: ImportZipArgs,
) -> Result<InstallModpackResult, String> {
	let tid = args.task_id.clone();
	let cancel = make_install_ctx(&state, tid.as_deref());
	let emit = make_cf_install_emit(app);
	let res: Result<InstallModpackResult, utils::AppError> = async {
		let p = PathBuf::from(args.file_path.trim());
		if !p.exists() || !p.is_file() {
			return Err("Файл сборки не найден.".into());
		}
		if !p.to_string_lossy().to_lowercase().ends_with(".zip") {
			return Err("Ожидается ZIP-архив сборки CurseForge.".into());
		}
		emit(curseforge::InstallProgress {
			task_id: tid.clone(),
			project_id: 0,
			file_id: 0,
			stage: "manifest".into(),
			message: "Читаем и проверяем manifest.json...".into(),
			completed: None,
			total: None,
		});
		let p_c = p.clone();
		let manifest = tokio::task::spawn_blocking(move || read_manifest_from_zip(&p_c))
			.await
			.map_err(|e| utils::AppError::Other(e.to_string()))?
			.map_err(utils::AppError::Other)?;
		let fname = p
			.file_name()
			.map(|s| s.to_string_lossy().into_owned())
			.unwrap_or_else(|| "modpack.zip".into());
		let ver_hint = if manifest.version.is_empty() {
			fname.clone()
		} else {
			manifest.version.clone()
		};
		install_modpack_from_archive(
			&state,
			&p,
			manifest,
			ModpackInstallInfo {
				task_id: tid.clone(),
				project_name: fname.trim_end_matches(".zip").to_string(),
				project_id: None,
				file_id: None,
				file_name: Some(fname),
				version_hint: Some(ver_hint),
				logo_url: None,
				website_url: None,
				summary: None,
				description: None,
			},
			&emit,
			&cancel,
		)
		.await
	}
	.await;
	finish_install_ctx(&state, tid.as_deref());
	res.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MrDownloadVerArgs {
	task_id: Option<String>,
	url: String,
	file_name: String,
	project_name: String,
	kind: String,
}

#[tauri::command]
async fn modrinth_download_version(
	state: State<'_, AppState>,
	args: MrDownloadVerArgs,
) -> Result<serde_json::Value, String> {
	let tid = args.task_id.as_deref();
	let cancel = make_install_ctx(&state, tid);
	let folder = download_folder_for(&state.data_dir(), &args.kind, &args.project_name);
	let fname = utils::safe_file_name(
		Path::new(&args.file_name)
			.file_name()
			.and_then(|s| s.to_str())
			.unwrap_or(&args.file_name),
	);
	let target = folder.join(&fname);
	let res = download_file(&state.http, &args.url, &target, "", &cancel).await;
	finish_install_ctx(&state, tid);
	res.map(|_| serde_json::json!({ "path": target.to_string_lossy(), "fileName": fname }))
		.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MrDownloadLatestArgs {
	task_id: Option<String>,
	project_id: String,
	project_name: String,
	project_type: String,
	game_version: Option<String>,
	mod_loader: Option<String>,
}

#[tauri::command]
async fn modrinth_download_latest(
	state: State<'_, AppState>,
	args: MrDownloadLatestArgs,
) -> Result<serde_json::Value, String> {
	let tid = args.task_id.as_deref();
	let cancel = make_install_ctx(&state, tid);
	let res: Result<serde_json::Value, utils::AppError> = async {
		let gv_filter = args
			.game_version
			.as_deref()
			.map(str::trim)
			.filter(|s| !s.is_empty())
			.map(|s| vec![s.to_string()]);
		let loaders_filter = args
			.mod_loader
			.as_deref()
			.map(str::trim)
			.filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("vanilla"))
			.map(|s| {
				if s.eq_ignore_ascii_case("neoforge")
					&& args.game_version.as_deref().map(str::trim) == Some("1.20.1")
				{
					vec!["neoforge".to_string(), "forge".to_string()]
				} else {
					vec![s.to_lowercase()]
				}
			});
		let versions = get_modrinth_versions(
			&state.http,
			&args.project_id,
			loaders_filter.as_deref(),
			gv_filter.as_deref(),
			&cancel,
		)
		.await?;
		let best = pick_best_modrinth_version(
			&versions,
			args.game_version.as_deref(),
			args.mod_loader.as_deref(),
		)
		.ok_or_else(|| {
			utils::AppError::Other("Не найдена подходящая версия проекта на Modrinth.".into())
		})?;
		let file = pick_modrinth_primary_file(&best).ok_or_else(|| {
			utils::AppError::Other("У выбранной версии Modrinth отсутствует файл.".into())
		})?;
		let folder = download_folder_for(&state.data_dir(), &args.project_type, &args.project_name);
		let fname = utils::safe_file_name(
			Path::new(&file.filename)
				.file_name()
				.and_then(|s| s.to_str())
				.unwrap_or(&file.filename),
		);
		let target = folder.join(&fname);
		download_file(&state.http, &file.url, &target, "", &cancel).await?;
		Ok(serde_json::json!({ "path": target.to_string_lossy(), "fileName": fname }))
	}
	.await;
	finish_install_ctx(&state, tid);
	res.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MrInstallToProfileArgs {
	task_id: Option<String>,
	instance_id: String,
	project_id: String,
	version_id: Option<String>,
	kind: String,
	mc_version: Option<String>,
	mod_loader: Option<String>,
}

#[tauri::command]
async fn modrinth_install_to_profile(
	state: State<'_, AppState>,
	args: MrInstallToProfileArgs,
) -> Result<serde_json::Value, String> {
	let tid = args.task_id.as_deref();
	let cancel = make_install_ctx(&state, tid);
	let res: Result<serde_json::Value, utils::AppError> = async {
		let inst_dir = resolve_safe_sub_path(&state.instances_dir(), &args.instance_id)
			.map_err(utils::AppError::Other)?;
		if !inst_dir.exists() {
			return Err("Профиль не найден.".into());
		}
		let mut meta = ensure_profile_meta(&state, &args.instance_id, &inst_dir);
		let primary = meta
			.mod_loaders
			.iter()
			.find(|l| l.primary == Some(true))
			.or_else(|| meta.mod_loaders.first());
		let (parsed_loader, _) = parse_mod_loader_id(primary.map(|l| l.id.as_str()));
		let mc_ver = args
			.mc_version
			.as_deref()
			.map(str::trim)
			.filter(|s| !s.is_empty())
			.unwrap_or(&meta.minecraft_version)
			.to_string();
		let loader = args
			.mod_loader
			.as_deref()
			.map(str::trim)
			.filter(|s| !s.is_empty())
			.unwrap_or(parsed_loader.as_str())
			.to_string();

		let mr_kind = mr_type_for(&args.kind);
		let sub = match mr_kind {
			"resourcepack" => "resourcepacks",
			"shader" => "shaderpacks",
			_ => "mods",
		};

		let (project, chosen) = if let Some(vid) =
			args.version_id.as_deref().filter(|s| !s.trim().is_empty())
		{
			let (proj_res, ver_res) = tokio::join!(
				get_modrinth_project(&state.http, &args.project_id, &cancel),
				modrinth::get_modrinth_version(&state.http, vid, &cancel),
			);
			(proj_res?, ver_res?)
		} else {
			let loaders_filter = if mr_kind == "mod" && !loader.is_empty() && loader != "vanilla" {
				if loader.eq_ignore_ascii_case("neoforge") && mc_ver == "1.20.1" {
					Some(vec!["neoforge".to_string(), "forge".to_string()])
				} else {
					Some(vec![loader.to_lowercase()])
				}
			} else {
				None
			};
			let gv_filter = if mc_ver.is_empty() {
				None
			} else {
				Some(vec![mc_ver.clone()])
			};
			let (proj_res, vers_res) = tokio::join!(
				get_modrinth_project(&state.http, &args.project_id, &cancel),
				get_modrinth_versions(
					&state.http,
					&args.project_id,
					loaders_filter.as_deref(),
					gv_filter.as_deref(),
					&cancel,
				),
			);
			let project = proj_res?;
			let versions = vers_res?;
			let picked = modrinth::pick_best_modrinth_version_strict(
				&versions,
				Some(&mc_ver),
				if mr_kind == "mod" {
					Some(&loader)
				} else {
					None
				},
				false,
			)
			.ok_or_else(|| {
				utils::AppError::Other(format!(
					"Не найдена совместимая версия для MC {mc_ver} ({loader})."
				))
			})?;
			(project, picked)
		};

		let file = pick_modrinth_primary_file(&chosen)
			.ok_or_else(|| utils::AppError::Other("У выбранной версии отсутствует файл.".into()))?;
		let target_dir = resolve_safe_sub_path(&inst_dir, sub).map_err(utils::AppError::Other)?;
		fs::create_dir_all(&target_dir)?;
		let fname = utils::safe_file_name(&file.filename);
		let dest = resolve_safe_sub_path(&target_dir, &fname).map_err(utils::AppError::Other)?;
		download_file(&state.http, &file.url, &dest, "", &cancel).await?;

		if file.sha1.is_some() && !utils::file_matches_sha1(&dest, file.sha1.as_deref()) {
			let _ = fs::remove_file(&dest);
			return Err(utils::AppError::Other(format!(
				"Хэш SHA1 файла {fname} не совпал."
			)));
		}
		if file.sha512.is_some() && !utils::file_matches_sha512(&dest, file.sha512.as_deref()) {
			let _ = fs::remove_file(&dest);
			return Err(utils::AppError::Other(format!(
				"Хэш SHA512 файла {fname} не совпал."
			)));
		}

		let disp = chosen
			.get("name")
			.or_else(|| chosen.get("version_number"))
			.and_then(|v| v.as_str())
			.unwrap_or(&fname)
			.to_string();
		if sub == "mods" {
			let sha1 = file
				.sha1
				.or_else(|| hash_file_sync(&dest, HashAlgo::Sha1).ok());
			let pid = project
				.get("id")
				.and_then(|v| v.as_str())
				.unwrap_or(&args.project_id);
			let slug = project.get("slug").and_then(|v| v.as_str()).unwrap_or(pid);
			let mut cache = read_mods_meta_cache(&inst_dir);
			cache.insert(
				fname.clone(),
				ModMetaRecord {
					provider: Some("modrinth".into()),
					modrinth_project_id: Some(pid.to_string()),
					modrinth_version_id: chosen
						.get("id")
						.and_then(|v| v.as_str())
						.map(String::from),
					sha1,
					mod_name: project
						.get("title")
						.and_then(|v| v.as_str())
						.map(String::from),
					summary: project
						.get("description")
						.and_then(|v| v.as_str())
						.map(String::from),
					logo_url: project
						.get("icon_url")
						.and_then(|v| v.as_str())
						.map(String::from),
					website_url: Some(format!("https://modrinth.com/mod/{slug}")),
					display_name: Some(disp.clone()),
					file_date: chosen
						.get("date_published")
						.and_then(|v| v.as_str())
						.map(String::from),
					..Default::default()
				},
			);
			let _ = write_mods_meta_cache(&inst_dir, &cache);
			update_custom_mod_counts(&inst_dir, &mut meta);
		}
		Ok(serde_json::json!({
			"path": dest.to_string_lossy(),
			"fileName": fname,
			"displayName": disp
		}))
	}
	.await;
	finish_install_ctx(&state, tid);
	res.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MrInstallModpackArgs {
	task_id: Option<String>,
	project_id: String,
	version_id: Option<String>,
}

#[tauri::command]
async fn modrinth_install_modpack(
	app: AppHandle,
	state: State<'_, AppState>,
	args: MrInstallModpackArgs,
) -> Result<InstallModpackResult, String> {
	let tid = args.task_id.clone();
	let cancel = make_install_ctx(&state, tid.as_deref());
	let emit = make_cf_install_emit(app);
	let res = install_modrinth_modpack_flow(
		&state,
		args.task_id,
		&args.project_id,
		args.version_id.as_deref(),
		&emit,
		&cancel,
	)
	.await;
	finish_install_ctx(&state, tid.as_deref());
	res.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateInstanceArgs {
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
	install_environment: Option<bool>,
}

fn slugify_instance_id(name: &str) -> String {
	let mut out = String::new();
	for ch in name.chars() {
		let c = ch.to_ascii_lowercase();
		if c.is_ascii_alphanumeric() {
			out.push(c);
		} else if (ch == ' ' || ch == '-' || ch == '_')
			&& !out.is_empty()
			&& !out.ends_with('-')
		{
			out.push('-');
		}
	}
	let trimmed = out.trim_matches('-').to_string();
	if trimmed.is_empty() {
		format!("profile-{}", chrono::Utc::now().timestamp())
	} else {
		trimmed
	}
}

fn copy_dir_filtered(src: &Path, dst: &Path, top_level: bool) -> Result<(), String> {
	fs::create_dir_all(dst).map_err(|e| e.to_string())?;
	for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
		let entry = entry.map_err(|e| e.to_string())?;
		let name = entry.file_name();
		let name_lc = name.to_string_lossy().to_lowercase();
		if top_level && (name_lc == "logs" || name_lc == "crash-reports") {
			continue;
		}
		let ft = entry.file_type().map_err(|e| e.to_string())?;
		let from = entry.path();
		let to = dst.join(&name);
		if ft.is_dir() {
			copy_dir_filtered(&from, &to, false)?;
		} else if ft.is_file() {
			fs::copy(&from, &to).map_err(|e| e.to_string())?;
		}
	}
	Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DuplicateInstanceArgs {
	source_id: String,
	new_name: String,
}

#[tauri::command]
async fn instances_duplicate(
	state: State<'_, AppState>,
	args: DuplicateInstanceArgs,
) -> Result<serde_json::Value, String> {
	let new_name = args.new_name.trim().to_string();
	if new_name.is_empty() {
		return Err("Укажите название копии профиля.".into());
	}
	let src_dir = resolve_safe_sub_path(&state.instances_dir(), &args.source_id)?;
	if !src_dir.exists() {
		return Err("Исходный профиль не найден.".into());
	}
	let root = state.instances_dir();
	let base_slug = slugify_instance_id(&new_name);
	let mut new_id = base_slug.clone();
	let mut n = 2;
	while root.join(&new_id).exists() {
		new_id = format!("{base_slug}-{n}");
		n += 1;
	}
	let dest_dir = resolve_safe_sub_path(&root, &new_id)?;
	let (src_c, dest_c) = (src_dir.clone(), dest_dir.clone());
	tokio::task::spawn_blocking(move || copy_dir_filtered(&src_c, &dest_c, true))
		.await
		.map_err(|e| e.to_string())??;
	let meta_path = dest_dir.join("instance.json");
	if meta_path.exists() {
		let raw = fs::read_to_string(&meta_path).map_err(|e| e.to_string())?;
		let mut v: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
		if let Some(obj) = v.as_object_mut() {
			obj.insert("id".into(), serde_json::json!(new_id));
			obj.insert("name".into(), serde_json::json!(new_name));
			obj.insert(
				"installedAt".into(),
				serde_json::json!(chrono::Utc::now().to_rfc3339()),
			);
			obj.insert("playTimeSeconds".into(), serde_json::json!(0));
			obj.insert("launchCount".into(), serde_json::json!(0));
			obj.insert("lastSessionSeconds".into(), serde_json::json!(0));
			obj.remove("lastPlayedAt");
		}
		fs::write(&meta_path, serde_json::to_string_pretty(&v).unwrap_or_default())
			.map_err(|e| e.to_string())?;
	} else {
		let mut meta = ensure_profile_meta(&state, &new_id, &dest_dir);
		meta.name = new_name.clone();
		write_instance_meta(&dest_dir, &meta)?;
	}
	Ok(serde_json::json!({
		"id": new_id,
		"path": dest_dir.to_string_lossy(),
		"name": new_name
	}))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateShortcutArgs {
	instance_id: String,
	name: String,
}

#[tauri::command]
async fn modrinth_pick_modpack_mrpack(
	app: AppHandle,
) -> Result<Option<serde_json::Value>, String> {
	tokio::task::spawn_blocking(move || {
		let picked = app
			.dialog()
			.file()
			.add_filter("Сборки Modrinth (.mrpack)", &["mrpack"])
			.blocking_pick_file();
		let Some(fp) = picked else { return None };
		let path = fp.into_path().ok()?;
		let fname = path
			.file_name()
			.map(|s| s.to_string_lossy().into_owned())
			.unwrap_or_default();
		Some(serde_json::json!({ "filePath": path.to_string_lossy(), "fileName": fname }))
	})
	.await
	.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportMrpackArgs {
	task_id: Option<String>,
	file_path: String,
}

#[tauri::command]
async fn modrinth_import_modpack_mrpack(
	app: AppHandle,
	state: State<'_, AppState>,
	args: ImportMrpackArgs,
) -> Result<InstallModpackResult, String> {
	let tid = args.task_id.clone();
	let cancel = make_install_ctx(&state, tid.as_deref());
	let emit = make_cf_install_emit(app);
	let tid_async = tid.clone();
	let res: Result<InstallModpackResult, utils::AppError> = async {
		let p = PathBuf::from(args.file_path.trim());
		if !p.exists() || !p.is_file() {
			return Err("Файл сборки не найден.".into());
		}
		if !p.to_string_lossy().to_lowercase().ends_with(".mrpack") {
			return Err("Ожидается архив .mrpack.".into());
		}
		emit(curseforge::InstallProgress {
			task_id: tid_async.clone(),
			project_id: 0,
			file_id: 0,
			stage: "start".into(),
			message: "Начинаем импорт .mrpack...".into(),
			completed: None,
			total: None,
		});
		install_modrinth_modpack_from_archive(&state, &p, tid_async, &emit, &cancel).await
	}
	.await;
	finish_install_ctx(&state, tid.as_deref());
	res.map_err(|e| e.to_string())
}

#[tauri::command]
async fn instances_pick_modpack_file(
	app: AppHandle,
) -> Result<Option<serde_json::Value>, String> {
	tokio::task::spawn_blocking(move || {
		let picked = app
			.dialog()
			.file()
			.add_filter("Сборки Minecraft", &["zip", "mrpack"])
			.blocking_pick_file();
		let Some(fp) = picked else { return None };
		let path = fp.into_path().ok()?;
		let fname = path
			.file_name()
			.map(|s| s.to_string_lossy().into_owned())
			.unwrap_or_default();
		Some(serde_json::json!({ "filePath": path.to_string_lossy(), "fileName": fname }))
	})
	.await
	.map_err(|e| e.to_string())
}

#[tauri::command]
async fn instances_create_shortcut(
	app: AppHandle,
	state: State<'_, AppState>,
	args: CreateShortcutArgs,
) -> Result<serde_json::Value, String> {
	let inst_dir = resolve_safe_sub_path(&state.instances_dir(), &args.instance_id)?;
	if !inst_dir.exists() {
		return Err("Профиль не найден.".into());
	}
	let desktop = app.path().desktop_dir().map_err(|e| e.to_string())?;
	fs::create_dir_all(&desktop).map_err(|e| e.to_string())?;
	let safe = safe_name(&args.name);
	let safe = if safe.trim().is_empty() {
		"Minecraft".to_string()
	} else {
		safe
	};
	let exe = std::env::current_exe().map_err(|e| e.to_string())?;
	let arg = format!("--launch-instance={}", args.instance_id);
	#[allow(unused_variables)]
	let icon_path: Option<PathBuf> = fs::read_to_string(inst_dir.join("instance.json"))
		.ok()
		.and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
		.and_then(|v| v.get("iconFile").and_then(|x| x.as_str()).map(String::from))
		.map(|f| inst_dir.join(f))
		.filter(|p| p.exists());
	#[cfg(windows)]
	let result_path: PathBuf = {
		let lnk = desktop.join(format!("{safe}.lnk"));
		let q = |s: &str| s.replace('\'', "''");
		let workdir = exe
			.parent()
			.map(|p| p.to_string_lossy().into_owned())
			.unwrap_or_default();
		let script = format!(
			"$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.Arguments='{}';$s.WorkingDirectory='{}';$s.Description='{}';$s.IconLocation='{},0';$s.Save()",
			q(&lnk.to_string_lossy()),
			q(&exe.to_string_lossy()),
			q(&arg),
			q(&workdir),
			q(&format!("Запустить «{}» через Fractal Launcher", args.name)),
			q(&exe.to_string_lossy())
		);
		use std::os::windows::process::CommandExt;
		let out = std::process::Command::new("powershell")
			.args(["-NoProfile", "-NonInteractive", "-Command", &script])
			.creation_flags(0x0800_0000)
			.output()
			.map_err(|e| e.to_string())?;
		if !out.status.success() {
			return Err(format!(
				"Не удалось создать ярлык: {}",
				String::from_utf8_lossy(&out.stderr).trim()
			));
		}
		lnk
	};
	#[cfg(target_os = "macos")]
	let result_path: PathBuf = {
		let cmd_path = desktop.join(format!("{safe}.command"));
		let script = format!(
			"#!/bin/bash\n\"{}\" \"{}\" >/dev/null 2>&1 &\n",
			exe.to_string_lossy(),
			arg
		);
		fs::write(&cmd_path, script).map_err(|e| e.to_string())?;
		use std::os::unix::fs::PermissionsExt;
		fs::set_permissions(&cmd_path, fs::Permissions::from_mode(0o755))
			.map_err(|e| e.to_string())?;
		cmd_path
	};
	#[cfg(all(unix, not(target_os = "macos")))]
	let result_path: PathBuf = {
		let file = desktop.join(format!("fractal-{}.desktop", args.instance_id));
		let icon_line = icon_path
			.map(|p| p.to_string_lossy().into_owned())
			.unwrap_or_else(|| "applications-games".into());
		let body = format!(
			"[Desktop Entry]\nType=Application\nVersion=1.0\nName={} — Fractal\nComment=Запустить профиль Minecraft через Fractal Launcher\nExec=\"{}\" \"{}\"\nTerminal=false\nCategories=Game;\nIcon={}\n",
			args.name,
			exe.to_string_lossy(),
			arg,
			icon_line
		);
		fs::write(&file, body).map_err(|e| e.to_string())?;
		use std::os::unix::fs::PermissionsExt;
		fs::set_permissions(&file, fs::Permissions::from_mode(0o755))
			.map_err(|e| e.to_string())?;
		let _ = std::process::Command::new("gio")
			.args(["set", &file.to_string_lossy(), "metadata::trusted", "true"])
			.output();
		file
	};
	Ok(serde_json::json!({ "path": result_path.to_string_lossy() }))
}

static PENDING_LAUNCH: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
	std::sync::OnceLock::new();

#[tauri::command]
fn instances_take_pending_launch() -> Option<String> {
	PENDING_LAUNCH
		.get_or_init(|| {
			let id = std::env::args()
				.find_map(|a| a.strip_prefix("--launch-instance=").map(str::to_string));
			std::sync::Mutex::new(id)
		})
		.lock()
		.ok()
		.and_then(|mut g| g.take())
}

#[tauri::command]
async fn instances_create(
	app: AppHandle,
	state: State<'_, AppState>,
	args: CreateInstanceArgs,
) -> Result<serde_json::Value, String> {
	create_instance_flow(
		app,
		&state,
		args.name,
		args.mc_version,
		args.loader,
		args.loader_version,
		args.ram_mb,
		args.player_name,
		args.jvm_args,
		args.summary,
		args.description,
		args.logo_url,
		args.icon_source_path,
		args.install_environment.unwrap_or(true),
	)
	.await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateInstanceArgs {
	id: String,
	name: Option<String>,
	version: Option<String>,
	author: Option<String>,
	minecraft_version: Option<String>,
	loader_type: Option<LoaderType>,
	loader_version: Option<String>,
	ram_mb: Option<serde_json::Value>,
	player_name: Option<String>,
	jvm_args: Option<String>,
	summary: Option<String>,
	description: Option<String>,
	logo_url: Option<String>,
	clear_icon: Option<bool>,
}

#[tauri::command]
fn instances_update(
	state: State<'_, AppState>,
	args: UpdateInstanceArgs,
) -> Result<serde_json::Value, String> {
	let dir = resolve_safe_sub_path(&state.instances_dir(), &args.id)?;
	let mut meta = ensure_profile_meta(&state, &args.id, &dir);
	if let Some(n) = args.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
		meta.name = n.into();
	}
	if let Some(v) = args.version {
		meta.version = if v.trim().is_empty() {
			"1.0.0".into()
		} else {
			v.trim().into()
		};
	}
	if let Some(a) = args.author {
		meta.author = if a.trim().is_empty() {
			"Player".into()
		} else {
			a.trim().into()
		};
	}
	if let Some(mc) = args
		.minecraft_version
		.as_deref()
		.map(str::trim)
		.filter(|s| !s.is_empty())
	{
		meta.minecraft_version = mc.into();
	}
	if let Some(lt) = args.loader_type {
		meta.mod_loaders = if lt == LoaderType::Vanilla {
			Vec::new()
		} else {
			let lv = args
				.loader_version
				.as_deref()
				.map(str::trim)
				.filter(|s| !s.is_empty())
				.unwrap_or("latest");
			vec![modrinth::ModLoaderRef {
				id: format!("{}-{lv}", lt.as_str()),
				primary: Some(true),
			}]
		};
	}
	if let Some(rv) = args.ram_mb {
		if rv.is_null() {
			meta.ram_mb = None;
		} else if let Some(n) = rv.as_u64() {
			let sys = state.system_info();
			meta.ram_mb = Some((n as u32).clamp(sys.min_ram_mb, sys.max_ram_mb));
		}
	}
	if let Some(p) = args.player_name {
		let cleaned = sanitize_nick(&p);
		meta.player_name = if p.trim().is_empty() {
			None
		} else {
			Some(cleaned)
		};
	}
	if let Some(j) = args.jvm_args {
		meta.jvm_args = if j.trim().is_empty() {
			None
		} else {
			Some(j.trim().into())
		};
	}
	if let Some(s) = args.summary {
		meta.summary = if s.trim().is_empty() {
			None
		} else {
			Some(s.trim().into())
		};
	}
	if let Some(d) = args.description {
		meta.description = if d.trim().is_empty() {
			None
		} else {
			Some(d.trim().into())
		};
	}
	if let Some(l) = args.logo_url {
		meta.logo_url = if l.trim().is_empty() {
			None
		} else {
			Some(l.trim().into())
		};
	}
	if args.clear_icon == Some(true)
		&& let Some(old_file) = meta.icon_file.take()
		&& let Ok(old_path) = resolve_safe_sub_path(&dir, &old_file)
	{
		let _ = fs::remove_file(old_path);
	}
	write_instance_meta(&dir, &meta)?;
	let icon_data_url = create_instance_icon_url(&dir, &meta);
	Ok(serde_json::json!({ "meta": meta, "iconDataUrl": icon_data_url }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChooseIconArgs {
	instance_id: Option<String>,
}

#[tauri::command]
async fn instances_choose_icon(
	app: AppHandle,
	state: State<'_, AppState>,
	args: Option<ChooseIconArgs>,
) -> Result<Option<serde_json::Value>, String> {
	let picked = tokio::task::spawn_blocking(move || {
		app.dialog()
			.file()
			.add_filter("Изображения", &["png", "jpg", "jpeg", "webp", "gif"])
			.blocking_pick_file()
			.and_then(|fp| fp.into_path().ok())
	})
	.await
	.map_err(|e| e.to_string())?;
	let Some(src) = picked else { return Ok(None) };
	let stat = fs::metadata(&src).map_err(|e| e.to_string())?;
	if stat.len() > 5 * 1024 * 1024 {
		return Err("Размер изображения не должен превышать 5 МБ.".into());
	}
	if let Some(inst_id) = args.and_then(|a| a.instance_id) {
		let dir = resolve_safe_sub_path(&state.instances_dir(), &inst_id)?;
		if !dir.join("instance.json").exists() {
			return Err("Профиль не найден.".into());
		}
		let icon_file = copy_icon_into_instance(&src, &dir)?;
		let mut meta = ensure_profile_meta(&state, &inst_id, &dir);
		meta.icon_file = Some(icon_file.clone());
		write_instance_meta(&dir, &meta)?;
		let url = create_instance_icon_url(&dir, &meta);
		Ok(Some(
			serde_json::json!({ "iconFile": icon_file, "iconDataUrl": url }),
		))
	} else {
		Ok(Some(serde_json::json!({
			"sourcePath": src.to_string_lossy(),
			"iconDataUrl": icon_file_to_data_url(&src)
		})))
	}
}

#[tauri::command]
fn instances_delete(state: State<'_, AppState>, id: String) -> Result<OkResult, String> {
	if state.running_instance_ids().contains(&id) {
		return Err("Сначала остановите запущенную игру.".into());
	}
	let dir = resolve_safe_sub_path(&state.instances_dir(), &id)?;
	if !dir.exists() {
		return Err("Сборка не найдена.".into());
	}
	fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
	Ok(OkResult { ok: true })
}

#[tauri::command]
fn instances_list(state: State<'_, AppState>) -> Vec<instances::InstalledInstance> {
	refresh_instances_list(&state)
}

#[tauri::command]
fn instances_get_content(
	state: State<'_, AppState>,
	instance_id: String,
) -> Result<InstanceContentPayload, String> {
	build_instance_content(&state, &instance_id)
}

#[tauri::command]
async fn instances_identify_mods(
	state: State<'_, AppState>,
	instance_id: String,
) -> Result<Vec<ProfileModItem>, String> {
	let dir = resolve_safe_sub_path(&state.instances_dir(), &instance_id)?;
	if !dir.exists() {
		return Err("Сборка не найдена.".into());
	}
	let cancel = tokio_util::sync::CancellationToken::new();
	identify_mods_by_fingerprint(&state.http, &curseforge_api_key(), &dir, &cancel)
		.await
		.map_err(|e| e.to_string())
}

#[tauri::command]
async fn curseforge_file_changelog(
	state: State<'_, AppState>,
	mod_id: u64,
	file_id: u64,
) -> Result<String, String> {
	let key = curseforge_api_key();
	if key.is_empty() {
		return Ok(String::new());
	}
	let cancel = tokio_util::sync::CancellationToken::new();
	let url = format!("{CF_API}/mods/{mod_id}/files/{file_id}/changelog");
	let res = request_json(&state.http, &url, &key, reqwest::Method::GET, None, &cancel)
		.await
		.map_err(|e| e.to_string())?;
	Ok(res
		.get("data")
		.and_then(|v| v.as_str())
		.unwrap_or("")
		.to_string())
}

#[tauri::command]
async fn instances_check_mod_updates(
	state: State<'_, AppState>,
	instance_id: String,
) -> Result<Vec<ProfileModItem>, String> {
	let dir = resolve_safe_sub_path(&state.instances_dir(), &instance_id)?;
	if !dir.exists() {
		return Err("Профиль не найден.".into());
	}
	let key = curseforge_api_key();
	let meta = ensure_profile_meta(&state, &instance_id, &dir);
	let cancel = tokio_util::sync::CancellationToken::new();
	let mut mods = identify_mods_by_fingerprint(&state.http, &key, &dir, &cancel)
		.await
		.map_err(|e| e.to_string())?;

	let primary = meta
		.mod_loaders
		.iter()
		.find(|l| l.primary == Some(true))
		.or_else(|| meta.mod_loaders.first());
	let (parsed_loader, _) = parse_mod_loader_id(primary.map(|l| l.id.as_str()));
	let mc_ver = meta.minecraft_version;
	let loader_tag = loader_tag_for(parsed_loader);

	// --- CurseForge: параллельная проверка версий через run_pool ---
	if !key.is_empty() {
		let cf_targets: Vec<(usize, u64, u64, String)> = mods
			.iter()
			.enumerate()
			.filter_map(|(idx, m)| {
				let (Some(mid), Some(cur_fid)) = (m.mod_id, m.file_id) else {
					return None;
				};
				Some((idx, mid, cur_fid, m.file_date.clone().unwrap_or_default()))
			})
			.collect();

		let cf_results: Arc<Mutex<HashMap<usize, Vec<ModUpdateOption>>>> =
			Arc::new(Mutex::new(HashMap::new()));
		let http_c = state.http.clone();
		let key_c = key.clone();
		let mc_ver_c = mc_ver.clone();
		let cancel_c = cancel.clone();
		let cf_results_c = cf_results.clone();

		run_pool(cf_targets, 6, &cancel, move |(idx, mid, cur_fid, cur_date), _| {
			let http_c = http_c.clone();
			let key_c = key_c.clone();
			let mc_ver_c = mc_ver_c.clone();
			let cancel_c = cancel_c.clone();
			let cf_results_c = cf_results_c.clone();
			async move {
				let url = cf_query_url(
					&format!("{CF_API}/mods/{mid}/files"),
					&[
						("gameVersion", mc_ver_c.clone()),
						("pageSize", "50".into()),
						("index", "0".into()),
					],
				);
				let res = match request_json(
					&http_c,
					&url,
					&key_c,
					reqwest::Method::GET,
					None,
					&cancel_c,
				)
				.await
				{
					Ok(r) => r,
					Err(e) if e.is_cancelled() => return Err(e),
					Err(_) => return Ok(()),
				};

				let mut compat: Vec<serde_json::Value> = res
					.get("data")
					.and_then(|v| v.as_array())
					.map(|arr| {
						arr.iter()
							.filter(|f| {
								let gvs: Vec<&str> = f
									.get("gameVersions")
									.and_then(|v| v.as_array())
									.map(|a| a.iter().filter_map(|x| x.as_str()).collect())
									.unwrap_or_default();
								if !gvs.contains(&mc_ver_c.as_str()) {
									return false;
								}
								if loader_tag.is_empty() {
									return true;
								}
								if parsed_loader == LoaderType::Neoforge && mc_ver_c == "1.20.1" {
									return gvs.contains(&"NeoForge") || gvs.contains(&"Forge");
								}
								gvs.contains(&loader_tag)
									|| (!gvs.contains(&"Forge")
										&& !gvs.contains(&"Fabric")
										&& !gvs.contains(&"NeoForge"))
							})
							.cloned()
							.collect()
					})
					.unwrap_or_default();

				compat.sort_by(|a, b| {
					let da = a.get("fileDate").and_then(|v| v.as_str()).unwrap_or("");
					let db = b.get("fileDate").and_then(|v| v.as_str()).unwrap_or("");
					db.cmp(da).then_with(|| {
						b.get("id")
							.and_then(|v| v.as_u64())
							.unwrap_or(0)
							.cmp(&a.get("id").and_then(|v| v.as_u64()).unwrap_or(0))
					})
				});

				let options: Vec<ModUpdateOption> = compat
					.iter()
					.filter_map(|f| {
						let lid = f.get("id").and_then(|v| v.as_u64())?;
						if lid == 0 || lid == cur_fid {
							return None;
						}
						let next_date = f.get("fileDate").and_then(|v| v.as_str()).unwrap_or("");
						let is_newer = if !cur_date.is_empty() && !next_date.is_empty() {
							next_date > cur_date.as_str()
								|| (next_date == cur_date.as_str() && lid > cur_fid)
						} else {
							lid > cur_fid
						};
						if !is_newer {
							return None;
						}
						let rt = match f.get("releaseType").and_then(|v| v.as_u64()) {
							Some(1) => "release",
							Some(2) => "beta",
							_ => "alpha",
						};
						let fname = f.get("fileName").and_then(|v| v.as_str()).map(String::from);
						let disp = f
							.get("displayName")
							.or_else(|| f.get("fileName"))
							.and_then(|v| v.as_str())
							.unwrap_or("")
							.to_string();
						Some(ModUpdateOption {
							provider: "curseforge".into(),
							version_id: lid.to_string(),
							file_id: Some(lid),
							display_name: disp.clone(),
							version_number: Some(disp),
							file_name: fname,
							release_type: rt.into(),
							file_date: if next_date.is_empty() {
								None
							} else {
								Some(next_date.to_string())
							},
							download_url: f
								.get("downloadUrl")
								.and_then(|v| v.as_str())
								.map(String::from),
							changelog: None,
						})
					})
					.collect();

				if !options.is_empty()
					&& let Ok(mut map) = cf_results_c.lock()
				{
					map.insert(idx, options);
				}
				Ok(())
			}
		})
		.await
		.map_err(|e| e.to_string())?;

		if let Ok(mut map) = cf_results.lock() {
			for (idx, options) in map.drain() {
				if let Some(m) = mods.get_mut(idx)
					&& !options.is_empty()
				{
					let best = options
						.iter()
						.find(|o| o.release_type == "release")
						.unwrap_or(&options[0]);
					m.update_available = Some(true);
					m.latest_provider = Some("curseforge".into());
					m.latest_version_id = Some(best.version_id.clone());
					m.latest_file_id = best.file_id;
					m.latest_file_name = best.file_name.clone();
					m.latest_display_name = Some(best.display_name.clone());
					m.latest_download_url = best.download_url.clone();
					m.available_updates = options;
				}
			}
		}
	}

	// --- Modrinth: батч-проверка + параллельная догрузка всех версий и changelog ---
	let mr_hashes: Vec<String> = mods
		.iter()
		.filter(|m| m.provider.as_deref() == Some("modrinth"))
		.filter_map(|m| m.sha1.clone())
		.collect();

	if !mr_hashes.is_empty() {
		let loaders = if parsed_loader == LoaderType::Neoforge && mc_ver == "1.20.1" {
			vec!["neoforge".into(), "forge".into()]
		} else if !loader_tag.is_empty() {
			vec![loader_tag.to_lowercase()]
		} else {
			Vec::new()
		};
		let gvs = if mc_ver.is_empty() {
			Vec::new()
		} else {
			vec![mc_ver]
		};
		let upd_map =
			check_modrinth_updates_by_sha1(&state.http, &mr_hashes, &loaders, &gvs, &cancel).await;

		let mr_targets: Vec<(usize, Option<String>, String, String, String, serde_json::Value)> =
			mods.iter()
				.enumerate()
				.filter_map(|(idx, m)| {
					let sha = m.sha1.as_ref()?;
					let latest = upd_map.get(&sha.to_lowercase())?;
					let lid = latest
						.get("id")
						.or_else(|| latest.get("versionId"))
						.and_then(|v| v.as_str())?;
					if m.modrinth_version_id.as_deref() == Some(lid) {
						return None;
					}
					Some((
						idx,
						m.modrinth_project_id.clone(),
						m.modrinth_version_id.clone().unwrap_or_default(),
						m.file_date.clone().unwrap_or_default(),
						lid.to_string(),
						latest.clone(),
					))
				})
				.collect();

		let mr_results: Arc<Mutex<HashMap<usize, Vec<ModUpdateOption>>>> =
			Arc::new(Mutex::new(HashMap::new()));
		let http_c = state.http.clone();
		let loaders_c = Arc::new(loaders);
		let gvs_c = Arc::new(gvs);
		let cancel_c = cancel.clone();
		let mr_results_c = mr_results.clone();

		run_pool(
			mr_targets,
			6,
			&cancel,
			move |(idx, pid_opt, cur_vid, cur_date, lid, latest), _| {
				let http_c = http_c.clone();
				let loaders_c = loaders_c.clone();
				let gvs_c = gvs_c.clone();
				let cancel_c = cancel_c.clone();
				let mr_results_c = mr_results_c.clone();
				async move {
					let mut options: Vec<ModUpdateOption> = Vec::new();
					if let Some(ref pid) = pid_opt {
						match get_modrinth_versions(
							&http_c,
							pid,
							Some(&loaders_c),
							Some(&gvs_c),
							&cancel_c,
						)
						.await
						{
							Ok(all_vers) => {
								let eff_cur_date = if !cur_date.is_empty() {
									cur_date.as_str()
								} else {
									all_vers
										.iter()
										.find(|v| {
											v.get("id").and_then(|x| x.as_str())
												== Some(cur_vid.as_str())
										})
										.and_then(|v| {
											v.get("date_published").and_then(|x| x.as_str())
										})
										.unwrap_or("")
								};

								for v in &all_vers {
									let Some(vid) = v.get("id").and_then(|x| x.as_str()) else {
										continue;
									};
									if vid == cur_vid {
										continue;
									}
									let Some(pf) = pick_modrinth_primary_file(v) else {
										continue;
									};
									let vdate = v
										.get("date_published")
										.and_then(|x| x.as_str())
										.unwrap_or("");
									if !eff_cur_date.is_empty()
										&& !vdate.is_empty()
										&& vdate <= eff_cur_date
									{
										continue;
									}
									let rt = match v.get("version_type").and_then(|x| x.as_str()) {
										Some("beta") => "beta",
										Some("alpha") => "alpha",
										_ => "release",
									};
									let vnum = v
										.get("version_number")
										.and_then(|x| x.as_str())
										.map(String::from);
									let disp = v
										.get("name")
										.or_else(|| v.get("version_number"))
										.and_then(|x| x.as_str())
										.unwrap_or(vid)
										.to_string();
									options.push(ModUpdateOption {
										provider: "modrinth".into(),
										version_id: vid.to_string(),
										file_id: None,
										display_name: disp,
										version_number: vnum,
										file_name: Some(pf.filename),
										release_type: rt.into(),
										file_date: if vdate.is_empty() {
											None
										} else {
											Some(vdate.to_string())
										},
										download_url: Some(pf.url),
										changelog: v
											.get("changelog")
											.and_then(|x| x.as_str())
											.map(String::from),
									});
								}
								options.sort_by(|a, b| {
									b.file_date
										.as_deref()
										.unwrap_or("")
										.cmp(a.file_date.as_deref().unwrap_or(""))
								});
							}
							Err(e) if e.is_cancelled() => return Err(e),
							Err(_) => {}
						}
					}

					if options.is_empty() {
						let rt = match latest.get("version_type").and_then(|x| x.as_str()) {
							Some("beta") => "beta",
							Some("alpha") => "alpha",
							_ => "release",
						};
						let vnum = latest
							.get("version_number")
							.and_then(|x| x.as_str())
							.map(String::from);
						let disp = vnum
							.clone()
							.or_else(|| {
								latest
									.get("name")
									.and_then(|x| x.as_str())
									.map(String::from)
							})
							.unwrap_or_else(|| lid.clone());
						options.push(ModUpdateOption {
							provider: "modrinth".into(),
							version_id: lid,
							file_id: None,
							display_name: disp,
							version_number: vnum,
							file_name: None,
							release_type: rt.into(),
							file_date: latest
								.get("date_published")
								.and_then(|x| x.as_str())
								.map(String::from),
							download_url: None,
							changelog: latest
								.get("changelog")
								.and_then(|x| x.as_str())
								.map(String::from),
						});
					}

					if let Ok(mut map) = mr_results_c.lock() {
						map.insert(idx, options);
					}
					Ok(())
				}
			},
		)
		.await
		.map_err(|e| e.to_string())?;

		if let Ok(mut map) = mr_results.lock() {
			for (idx, options) in map.drain() {
				if let Some(m) = mods.get_mut(idx)
					&& !options.is_empty()
				{
					let best = options
						.iter()
						.find(|o| o.release_type == "release")
						.unwrap_or(&options[0]);
					m.update_available = Some(true);
					m.latest_provider = Some("modrinth".into());
					m.latest_version_id = Some(best.version_id.clone());
					m.latest_file_name = best.file_name.clone();
					m.latest_download_url = best.download_url.clone();
					m.latest_display_name = Some(
						best.version_number
							.clone()
							.unwrap_or_else(|| best.display_name.clone()),
					);
					m.available_updates = options;
				}
			}
		}
	}

	Ok(mods)
}

#[tauri::command]
async fn runtime_pick_java_exe(app: AppHandle) -> Result<Option<String>, String> {
	tokio::task::spawn_blocking(move || {
		let mut dlg = app.dialog().file();
		#[cfg(windows)]
		{
			dlg = dlg.add_filter("Java Executable (java.exe)", &["exe"]);
		}
		let Some(fp) = dlg.blocking_pick_file() else {
			return Ok(None);
		};
		let path = fp.into_path().map_err(|e| e.to_string())?;
		if !path.is_file() {
			return Err("Выбранный объект не является файлом.".into());
		}
		let fname = path
			.file_name()
			.and_then(|s| s.to_str())
			.unwrap_or("")
			.to_lowercase();
		if fname != "java" && fname != "java.exe" && fname != "javaw.exe" {
			return Err("Выберите исполняемый файл java (java.exe).".into());
		}
		Ok(Some(path.to_string_lossy().into_owned()))
	})
	.await
	.map_err(|e| e.to_string())?
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetCustomJavaArgs {
	major_version: u32,
	java_path: Option<String>,
}

#[tauri::command]
fn runtime_set_custom_java(
	state: State<'_, AppState>,
	args: SetCustomJavaArgs,
) -> Result<LauncherSettingsResponse, String> {
	let mut map = HashMap::new();
	let val = args.java_path.unwrap_or_default().trim().to_string();
	if !val.is_empty() {
		let p = Path::new(&val);
		if !p.exists() || !p.is_file() {
			return Err("Указанный файл Java не найден на диске.".into());
		}
	}
	map.insert(args.major_version.to_string(), val);
	let updated = state.update_settings(UserSettingsPatch {
		custom_java_paths: Some(map),
		..Default::default()
	})?;
	Ok(state.settings_response(updated))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateModArgs {
	task_id: Option<String>,
	instance_id: String,
	file_name: String,
	provider: Option<String>,
	mod_id: Option<u64>,
	new_file_id: Option<u64>,
	new_version_id: Option<String>,
}

#[tauri::command]
async fn instances_update_mod(
	state: State<'_, AppState>,
	args: UpdateModArgs,
) -> Result<Vec<ProfileModItem>, String> {
	let tid = args.task_id.as_deref();
	let cancel = make_install_ctx(&state, tid);
	let res: Result<Vec<ProfileModItem>, utils::AppError> = async {
		let inst_dir = resolve_safe_sub_path(&state.instances_dir(), &args.instance_id)
			.map_err(utils::AppError::Other)?;
		let mods_dir = inst_dir.join("mods");
		let old_path =
			resolve_safe_sub_path(&mods_dir, &args.file_name).map_err(utils::AppError::Other)?;
		let was_disabled = args.file_name.to_lowercase().ends_with(".disabled");
		let old_base = if was_disabled {
			args.file_name[..args.file_name.len() - ".disabled".len()].to_string()
		} else {
			args.file_name.clone()
		};

		if args.provider.as_deref() == Some("modrinth")
			&& let Some(ref vid) = args.new_version_id
		{
			let url = format!("https://api.modrinth.com/v2/version/{vid}");
			let ver = request_json(&state.http, &url, "", reqwest::Method::GET, None, &cancel)
				.await?;
			let pf = pick_modrinth_primary_file(&ver)
				.ok_or_else(|| utils::AppError::Other("У этой версии Modrinth нет файлов.".into()))?;
			let clean_base = utils::safe_file_name(
				Path::new(&pf.filename)
					.file_name()
					.and_then(|s| s.to_str())
					.unwrap_or(&pf.filename),
			);
			let final_name = if was_disabled {
				format!("{clean_base}.disabled")
			} else {
				clean_base.clone()
			};
			let dest =
				resolve_safe_sub_path(&mods_dir, &final_name).map_err(utils::AppError::Other)?;
			download_file(&state.http, &pf.url, &dest, "", &cancel).await?;

			if pf.sha1.is_some() && !utils::file_matches_sha1(&dest, pf.sha1.as_deref()) {
				let _ = fs::remove_file(&dest);
				return Err(utils::AppError::Other(format!(
					"Хэш SHA1 файла {clean_base} не совпал."
				)));
			}
			if pf.sha512.is_some() && !utils::file_matches_sha512(&dest, pf.sha512.as_deref()) {
				let _ = fs::remove_file(&dest);
				return Err(utils::AppError::Other(format!(
					"Хэш SHA512 файла {clean_base} не совпал."
				)));
			}

			if old_path != dest && old_path.exists() {
				let _ = fs::remove_file(&old_path);
			}
			let mut cache = read_mods_meta_cache(&inst_dir);
			let mut rec = cache.remove(&old_base).unwrap_or_default();
			rec.provider = Some("modrinth".into());
			rec.modrinth_project_id = ver
				.get("project_id")
				.and_then(|v| v.as_str())
				.map(String::from)
				.or(rec.modrinth_project_id);
			rec.modrinth_version_id = Some(vid.clone());
			rec.sha1 = pf.sha1.or_else(|| hash_file_sync(&dest, HashAlgo::Sha1).ok());
			rec.fingerprint = None;
			rec.size_bytes = None;
			rec.mtime_ms = None;
			rec.display_name = ver
				.get("name")
				.and_then(|v| v.as_str())
				.map(String::from)
				.or(Some(pf.filename));
			rec.file_date = ver
				.get("date_published")
				.and_then(|v| v.as_str())
				.map(String::from);
			cache.insert(clean_base, rec);
			let _ = write_mods_meta_cache(&inst_dir, &cache);
			return Ok(list_instance_mods(&inst_dir));
		}

		let key = curseforge_api_key();
		let (Some(mid), Some(nfid)) = (args.mod_id, args.new_file_id) else {
			return Err("Не указаны параметры обновления (provider/modId/newFileId).".into());
		};
		let url = format!("{CF_API}/mods/{mid}/files/{nfid}");
		let fi = request_json(&state.http, &url, &key, reqwest::Method::GET, None, &cancel)
			.await?
			.get("data")
			.cloned()
			.ok_or_else(|| {
				utils::AppError::Other("Не удалось получить данные новой версии мода.".into())
			})?;
		let dl = resolve_cf_download_url(
			&state.http,
			&key,
			Some(mid),
			Some(nfid),
			fi.get("downloadUrl").and_then(|v| v.as_str()),
			&cancel,
		)
		.await?;
		if dl.is_empty() {
			return Err("CurseForge запретил автоматическое обновление этого мода.".into());
		}
		let raw_fn = fi
			.get("fileName")
			.and_then(|v| v.as_str())
			.unwrap_or("mod.jar");
		let clean_base = utils::safe_file_name(
			Path::new(raw_fn)
				.file_name()
				.and_then(|s| s.to_str())
				.unwrap_or(raw_fn),
		);
		let final_name = if was_disabled {
			format!("{clean_base}.disabled")
		} else {
			clean_base.clone()
		};
		let dest =
			resolve_safe_sub_path(&mods_dir, &final_name).map_err(utils::AppError::Other)?;
		download_file(&state.http, &dl, &dest, &key, &cancel).await?;
		if old_path != dest && old_path.exists() {
			let _ = fs::remove_file(&old_path);
		}
		let mut cache = read_mods_meta_cache(&inst_dir);
		let mut rec = cache.remove(&old_base).unwrap_or_default();
		rec.provider = Some("curseforge".into());
		rec.mod_id = Some(mid);
		rec.file_id = Some(nfid);
		rec.fingerprint = None;
		rec.size_bytes = None;
		rec.mtime_ms = None;
		rec.display_name = fi
			.get("displayName")
			.or_else(|| fi.get("fileName"))
			.and_then(|v| v.as_str())
			.map(String::from);
		rec.file_date = fi
			.get("fileDate")
			.and_then(|v| v.as_str())
			.map(String::from);
		cache.insert(clean_base, rec);
		let _ = write_mods_meta_cache(&inst_dir, &cache);
		Ok(list_instance_mods(&inst_dir))
	}
	.await;
	finish_install_ctx(&state, tid);
	res.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AssetArgs {
	instance_id: String,
	folder: String,
	file_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckUpdateArgs {
	current_version: String,
	include_prerelease: Option<bool>,
}

#[tauri::command]
async fn app_check_update(
	state: State<'_, AppState>,
	args: CheckUpdateArgs,
) -> Result<updater::AppUpdateInfo, String> {
	updater::check_github_update(
		&state.http,
		&args.current_version,
		args.include_prerelease.unwrap_or(true),
	)
	.await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallUpdateArgs {
	task_id: Option<String>,
	download_url: String,
	asset_name: String,
	asset_size: Option<u64>,
	asset_sha256: Option<String>,
}

#[tauri::command]
async fn app_install_update(
	app: AppHandle,
	state: State<'_, AppState>,
	args: InstallUpdateArgs,
) -> Result<(), String> {
	updater::download_and_run_installer(
		&app,
		&state,
		args.task_id.as_deref(),
		&args.download_url,
		&args.asset_name,
		args.asset_size,
		args.asset_sha256.as_deref(),
	)
	.await
}

#[tauri::command]
fn instances_toggle_asset(
	state: State<'_, AppState>,
	args: AssetArgs,
) -> Result<serde_json::Value, String> {
	let folder = validate_asset_folder(&args.folder)?;
	let inst_dir = resolve_safe_sub_path(&state.instances_dir(), &args.instance_id)?;
	let folder_dir = resolve_safe_sub_path(&inst_dir, folder)?;
	let current = resolve_safe_sub_path(&folder_dir, &args.file_name)?;
	if !current.exists() {
		return Err("Файл не найден.".into());
	}
	let is_disabled = args.file_name.to_lowercase().ends_with(".disabled");
	let next_name = if is_disabled {
		args.file_name[..args.file_name.len() - ".disabled".len()].to_string()
	} else {
		format!("{}.disabled", args.file_name)
	};
	let next_path = resolve_safe_sub_path(&folder_dir, &next_name)?;
	fs::rename(&current, &next_path).map_err(|e| e.to_string())?;
	if folder == "mods" {
		let mut meta = ensure_profile_meta(&state, &args.instance_id, &inst_dir);
		update_custom_mod_counts(&inst_dir, &mut meta);
	}
	Ok(serde_json::json!({ "fileName": next_name, "enabled": is_disabled }))
}

#[tauri::command]
fn instances_delete_asset(
	state: State<'_, AppState>,
	args: AssetArgs,
) -> Result<OkResult, String> {
	let folder = validate_asset_folder(&args.folder)?;
	let inst_dir = resolve_safe_sub_path(&state.instances_dir(), &args.instance_id)?;
	let folder_dir = resolve_safe_sub_path(&inst_dir, folder)?;
	let target = resolve_safe_sub_path(&folder_dir, &args.file_name)?;
	if !target.exists() {
		return Err("Файл не найден.".into());
	}
	if target.is_dir() {
		fs::remove_dir_all(&target).map_err(|e| e.to_string())?;
	} else {
		fs::remove_file(&target).map_err(|e| e.to_string())?;
	}
	if folder == "mods" {
		let base_name = if args.file_name.to_lowercase().ends_with(".disabled") {
			args.file_name[..args.file_name.len() - ".disabled".len()].to_string()
		} else {
			args.file_name.clone()
		};
		let mut cache = read_mods_meta_cache(&inst_dir);
		if cache.remove(&base_name).is_some() || cache.remove(&args.file_name).is_some() {
			let _ = write_mods_meta_cache(&inst_dir, &cache);
		}
		let mut meta = ensure_profile_meta(&state, &args.instance_id, &inst_dir);
		update_custom_mod_counts(&inst_dir, &mut meta);
	}
	Ok(OkResult { ok: true })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportAssetArgs {
	instance_id: String,
	folder: String,
}

#[tauri::command]
async fn instances_import_asset(
	app: AppHandle,
	state: State<'_, AppState>,
	args: ImportAssetArgs,
) -> Result<serde_json::Value, String> {
	let folder = validate_asset_folder(&args.folder)?;
	let inst_dir = resolve_safe_sub_path(&state.instances_dir(), &args.instance_id)?;
	let folder_dir = resolve_safe_sub_path(&inst_dir, folder)?;
	fs::create_dir_all(&folder_dir).map_err(|e| e.to_string())?;
	let is_mods = folder == "mods";
	let picked = tokio::task::spawn_blocking(move || {
		let mut dlg = app.dialog().file();
		if is_mods {
			dlg = dlg.add_filter("Моды (.jar)", &["jar"]);
		} else {
			dlg = dlg.add_filter("Пакеты (.zip)", &["zip"]);
		}
		dlg.blocking_pick_files()
	})
	.await
	.map_err(|e| e.to_string())?;
	let mut imported = 0u64;
	if let Some(files) = picked {
		for fp in files {
			if let Ok(src) = fp.into_path() {
				let raw_name = src
					.file_name()
					.map(|s| s.to_string_lossy().into_owned())
					.unwrap_or_default();
				let dest = resolve_safe_sub_path(&folder_dir, &safe_name(&raw_name))?;
				fs::copy(&src, &dest).map_err(|e| e.to_string())?;
				imported += 1;
			}
		}
	}
	Ok(serde_json::json!({ "imported": imported }))
}

#[derive(Deserialize)]
struct OpenInstanceFolderArgs {
	id: String,
	sub: Option<String>,
}

#[tauri::command]
fn instances_open_folder(
	app: AppHandle,
	state: State<'_, AppState>,
	args: OpenInstanceFolderArgs,
) -> Result<OkResult, String> {
	let inst_dir = resolve_safe_sub_path(&state.instances_dir(), &args.id)?;
	let target = match args.sub.as_deref() {
		Some(sub) if !sub.is_empty() => resolve_safe_sub_path(&inst_dir, sub)?,
		_ => inst_dir,
	};
	fs::create_dir_all(&target).map_err(|e| e.to_string())?;
	app.opener()
		.open_path(target.to_string_lossy().as_ref(), None::<&str>)
		.map_err(|e| e.to_string())?;
	Ok(OkResult { ok: true })
}

#[tauri::command]
async fn game_launch(
	app: AppHandle,
	state: State<'_, AppState>,
	instance_id: String,
) -> Result<serde_json::Value, String> {
	launch_game_flow(app, &state, instance_id).await
}

#[tauri::command]
fn ely_get_state() -> ElyState {
	get_ely_state()
}

#[derive(Deserialize)]
struct LoginElyArgs {
	username: String,
	password: String,
	totp: Option<String>,
}

#[tauri::command]
async fn ely_login(
	state: State<'_, AppState>,
	args: LoginElyArgs,
) -> Result<ElyLoginResult, String> {
	let res = login_ely(
		&state.http,
		&state.bootstrap_dir,
		&args.username,
		&args.password,
		args.totp.as_deref(),
	)
	.await;
	if res.ok {
		let _ = state.update_settings(UserSettingsPatch {
			account_mode: Some("ely".into()),
			..Default::default()
		});
	}
	Ok(res)
}

#[tauri::command]
async fn ely_logout(state: State<'_, AppState>) -> Result<OkResult, String> {
	logout_ely(&state.http).await;
	let _ = state.update_settings(UserSettingsPatch {
		account_mode: Some("offline".into()),
		..Default::default()
	});
	Ok(OkResult { ok: true })
}

#[tauri::command]
async fn ely_get_skin(
	state: State<'_, AppState>,
	arg: Option<serde_json::Value>,
) -> Result<ElySkinInfo, String> {
	let (req_user, req_model) = match arg {
		Some(serde_json::Value::String(s)) => (Some(s), "classic".to_string()),
		Some(serde_json::Value::Object(obj)) => (
			obj.get("username")
				.and_then(|v| v.as_str())
				.map(String::from),
			obj.get("model")
				.and_then(|v| v.as_str())
				.unwrap_or("classic")
				.to_string(),
		),
		_ => (None, "classic".to_string()),
	};
	let target = req_user
		.map(|s| s.trim().to_string())
		.filter(|s| !s.is_empty())
		.or_else(|| get_ely_state().username)
		.unwrap_or_else(|| state.read_settings().player_name);
	Ok(get_ely_skin_info(&state.http, &target, &req_model).await)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FetchSkinPngArgs {
	url: String,
	file_name: Option<String>,
}

#[tauri::command]
async fn ely_fetch_skin_png(
	state: State<'_, AppState>,
	args: FetchSkinPngArgs,
) -> Result<PickedSkinFile, String> {
	let cache_dir = state.data_dir().join("skins-cache");
	let name = args.file_name.as_deref().unwrap_or("skin");
	ely::fetch_skin_png_to_cache(&state.http, &args.url, &cache_dir, name).await
}

#[tauri::command]
async fn ely_pick_skin_file(app: AppHandle) -> Result<Option<PickedSkinFile>, String> {
	tokio::task::spawn_blocking(move || {
		let picked = app
			.dialog()
			.file()
			.add_filter("Скин PNG (64x64 / 64x32)", &["png"])
			.blocking_pick_file();
		let Some(fp) = picked else { return Ok(None) };
		let path = fp.into_path().map_err(|e| e.to_string())?;
		validate_and_read_skin_png(&path).map(Some)
	})
	.await
	.map_err(|e| e.to_string())?
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UploadElySkinArgs {
	file_path: String,
	model: String,
}

#[tauri::command]
async fn ely_upload_skin(
	state: State<'_, AppState>,
	args: UploadElySkinArgs,
) -> Result<ElySkinActionResult, String> {
	upload_skin_to_ely(&state.http, &args.file_path, &args.model).await
}

#[tauri::command]
async fn ely_reset_skin(state: State<'_, AppState>) -> Result<ElySkinActionResult, String> {
	reset_skin_on_ely(&state.http).await
}

#[tauri::command]
async fn ely_open_skins_portal(app: AppHandle, url: Option<String>) -> Result<OkResult, String> {
	let target = url.unwrap_or_else(|| "https://ely.by/skins".into());
	open_ely_skins_window(app, &target).await?;
	Ok(OkResult { ok: true })
}

#[tauri::command]
async fn curseforge_categories(
	state: State<'_, AppState>,
	class_id: u32,
) -> Result<Vec<CfCategory>, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	get_curseforge_categories(&state.http, &curseforge_api_key(), class_id, &cancel)
		.await
		.map_err(|e| e.to_string())
}

#[tauri::command]
async fn curseforge_search(
	state: State<'_, AppState>,
	args: CurseForgeSearchArgs,
) -> Result<serde_json::Value, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	search_curseforge(&state.http, &curseforge_api_key(), &args, &cancel)
		.await
		.map_err(|e| e.to_string())
}

#[tauri::command]
async fn curseforge_details(
	state: State<'_, AppState>,
	mod_id: u64,
) -> Result<serde_json::Value, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	get_curseforge_details(&state.http, &curseforge_api_key(), mod_id, &cancel)
		.await
		.map_err(|e| e.to_string())
}

#[tauri::command]
async fn curseforge_files(
	state: State<'_, AppState>,
	args: CurseForgeFilesArgs,
) -> Result<serde_json::Value, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	get_curseforge_files(
		&state.http,
		&curseforge_api_key(),
		args.mod_id,
		args.index.unwrap_or(0),
		args.page_size.unwrap_or(50),
		None,
		&cancel,
	)
	.await
	.map_err(|e| e.to_string())
}

#[tauri::command]
async fn modrinth_categories(
	state: State<'_, AppState>,
	project_type: String,
) -> Result<Vec<ModrinthCategory>, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	get_modrinth_categories(&state.http, &project_type, &cancel)
		.await
		.map_err(|e| e.to_string())
}

#[tauri::command]
async fn modrinth_search(
	state: State<'_, AppState>,
	args: ModrinthSearchArgs,
) -> Result<serde_json::Value, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	search_modrinth(&state.http, &args, &cancel)
		.await
		.map_err(|e| e.to_string())
}

#[tauri::command]
async fn modrinth_details(
	state: State<'_, AppState>,
	id_or_slug: String,
) -> Result<serde_json::Value, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	let (proj_res, vers_res) = tokio::join!(
		get_modrinth_project(&state.http, &id_or_slug, &cancel),
		get_modrinth_versions(&state.http, &id_or_slug, None, None, &cancel),
	);
	let project = proj_res.map_err(|e| e.to_string())?;
	let versions = slim_modrinth_versions(vers_res.map_err(|e| e.to_string())?);
	Ok(serde_json::json!({ "project": project, "versions": versions }))
}

#[tauri::command]
fn runtime_list_java(state: State<'_, AppState>) -> Vec<JavaRuntimeInfo> {
	list_java_runtimes(&state.data_dir())
}

#[tauri::command]
async fn runtime_install_java(
	app: AppHandle,
	state: State<'_, AppState>,
	major_or_component: serde_json::Value,
) -> Result<JavaRuntimeInfo, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	let emit = make_runtime_emitter(app);
	install_java_runtime(
		&state.http,
		&state.data_dir(),
		&major_or_component,
		&cancel,
		Some(&emit),
	)
	.await
	.map_err(|e| e.to_string())
}

#[tauri::command]
async fn runtime_get_mc_versions(
	state: State<'_, AppState>,
) -> Result<MinecraftVersionsResponse, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	get_minecraft_versions(&state.http, &cancel)
		.await
		.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetLoaderVersionsArgs {
	loader: LoaderType,
	mc_version: String,
}

#[tauri::command]
async fn runtime_get_loader_versions(
	state: State<'_, AppState>,
	args: GetLoaderVersionsArgs,
) -> Result<Vec<LoaderVersionOption>, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	get_loader_versions(&state.http, args.loader, &args.mc_version, &cancel)
		.await
		.map_err(|e| e.to_string())
}

#[tauri::command]
fn runtime_list_loaders(state: State<'_, AppState>) -> Vec<InstalledLoaderInfo> {
	list_installed_loaders(&state.data_dir())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallLoaderArgs {
	loader: LoaderType,
	mc_version: String,
	loader_version: Option<String>,
}

#[tauri::command]
async fn runtime_install_loader(
	app: AppHandle,
	state: State<'_, AppState>,
	args: InstallLoaderArgs,
) -> Result<InstalledLoaderInfo, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	let emit = make_runtime_emitter(app);
	let custom_javas = state.read_settings().custom_java_paths;
	install_loader(
		&state.http,
		&state.data_dir(),
		args.loader,
		&args.mc_version,
		args.loader_version.as_deref(),
		Some(&custom_javas),
		&cancel,
		Some(&emit),
	)
	.await
	.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
struct OpenRuntimeFolderArgs {
	kind: String,
}

#[tauri::command]
fn runtime_open_folder(
	app: AppHandle,
	state: State<'_, AppState>,
	args: OpenRuntimeFolderArgs,
) -> Result<OkResult, String> {
	let target = if args.kind == "runtime" {
		state.runtime_dir()
	} else {
		state.minecraft_dir()
	};
	fs::create_dir_all(&target).map_err(|e| e.to_string())?;
	app.opener()
		.open_path(target.to_string_lossy().as_ref(), None::<&str>)
		.map_err(|e| e.to_string())?;
	Ok(OkResult { ok: true })
}

#[tauri::command]
fn game_stop(app: AppHandle, state: State<'_, AppState>, instance_id: String) -> StopResult {
	let stopped = match state.running_games.lock() {
		Ok(mut m) => {
			if let Some(sender) = m.remove(&instance_id) {
				let _ = sender.send(());
				true
			} else {
				false
			}
		}
		Err(_) => false,
	};
	if stopped {
		tray::refresh_tray(&app);
	}
	StopResult { stopped }
}

#[tauri::command]
fn settings_get(state: State<'_, AppState>) -> LauncherSettingsResponse {
	let s = state.read_settings();
	state.settings_response(s)
}

#[tauri::command]
fn settings_update(
	app: AppHandle,
	state: State<'_, AppState>,
	next: UserSettingsPatch,
) -> Result<LauncherSettingsResponse, String> {
	let updated = state.update_settings(next)?;
	crate::l10n::init(&updated.language);
	tray::refresh_tray(&app);
	Ok(state.settings_response(updated))
}

#[tauri::command]
fn settings_get_paths(state: State<'_, AppState>) -> LauncherPaths {
	state.launcher_paths()
}

#[tauri::command]
fn rpc_get_status(state: State<'_, AppState>) -> discord_rpc::RpcStatus {
	state.discord_rpc.status()
}

#[tauri::command]
fn discord_rpc_update(state: State<'_, AppState>, payload: serde_json::Value) {
	state.discord_rpc.update_patch(payload);
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetPathsArgs {
	data_dir: Option<String>,
	instances_dir: Option<String>,
	move_existing: Option<bool>,
}

#[tauri::command]
async fn settings_set_paths(
	state: State<'_, AppState>,
	args: SetPathsArgs,
) -> Result<LauncherPaths, String> {
	if !state.running_instance_ids().is_empty() {
		return Err("Сначала остановите запущенную игру перед изменением путей.".into());
	}
	let prev = state.read_paths();
	let next_data = args
		.data_dir
		.as_deref()
		.filter(|s| !s.trim().is_empty())
		.map(resolve_absolute_path)
		.unwrap_or_else(|| PathBuf::from(&prev.data_dir));
	let next_instances = args
		.instances_dir
		.as_deref()
		.filter(|s| !s.trim().is_empty())
		.map(resolve_absolute_path)
		.unwrap_or_else(|| PathBuf::from(&prev.instances_dir));

	let move_existing = args.move_existing.unwrap_or(false);
	let next_data_c = next_data.clone();
	let next_instances_c = next_instances.clone();
	tokio::task::spawn_blocking(move || -> Result<(), String> {
		if move_existing {
			let prev_inst = PathBuf::from(&prev.instances_dir);
			let prev_data = PathBuf::from(&prev.data_dir);
			if prev_inst != next_instances_c {
				move_folder_contents(&prev_inst, &next_instances_c)?;
			}
			if prev_data != next_data_c {
				for sub in ["minecraft", "runtime", "downloads", "skins-cache"] {
					let old_sub = prev_data.join(sub);
					let new_sub = next_data_c.join(sub);
					if old_sub.exists() {
						move_folder_contents(&old_sub, &new_sub)?;
					}
				}
			}
		}
		fs::create_dir_all(&next_data_c).map_err(|e| e.to_string())?;
		fs::create_dir_all(&next_instances_c).map_err(|e| e.to_string())?;
		Ok(())
	})
	.await
	.map_err(|e| e.to_string())??;

	state.save_paths(&PathsConfig {
		data_dir: next_data.to_string_lossy().into_owned(),
		instances_dir: next_instances.to_string_lossy().into_owned(),
	})?;
	Ok(state.launcher_paths())
}

#[tauri::command]
fn settings_reset_paths(state: State<'_, AppState>) -> Result<LauncherPaths, String> {
	if !state.running_instance_ids().is_empty() {
		return Err("Сначала остановите запущенную игру перед сбросом путей.".into());
	}
	fs::create_dir_all(&state.default_data_dir).map_err(|e| e.to_string())?;
	fs::create_dir_all(&state.default_instances_dir).map_err(|e| e.to_string())?;
	state.save_paths(&PathsConfig {
		data_dir: state.default_data_dir.to_string_lossy().into_owned(),
		instances_dir: state.default_instances_dir.to_string_lossy().into_owned(),
	})?;
	Ok(state.launcher_paths())
}

#[tauri::command]
async fn settings_get_storage_stats(state: State<'_, AppState>) -> Result<StorageStats, String> {
	let data_dir = state.data_dir();
	let instances_dir = state.instances_dir();
	let runtime_dir = state.runtime_dir();
	let mc_dir = state.minecraft_dir();
	let dl_dir = data_dir.join("downloads");
	let (dl_sz, inst_sz, rt_sz, mc_sz) = tokio::join!(
		dir_size_bytes_async(dl_dir),
		dir_size_bytes_async(instances_dir.clone()),
		dir_size_bytes_async(runtime_dir),
		dir_size_bytes_async(mc_dir)
	);
	let count = {
		let mut c = 0usize;
		if let Ok(mut rd) = tokio::fs::read_dir(&instances_dir).await {
			while let Ok(Some(e)) = rd.next_entry().await {
				if let Ok(ft) = e.file_type().await
					&& ft.is_dir()
				{
					c += 1;
				}
			}
		}
		c
	};
	Ok(StorageStats {
		data_dir: data_dir.to_string_lossy().into_owned(),
		instances_dir: instances_dir.to_string_lossy().into_owned(),
		config_dir: state.bootstrap_dir.to_string_lossy().into_owned(),
		default_data_dir: state.default_data_dir.to_string_lossy().into_owned(),
		default_instances_dir: state.default_instances_dir.to_string_lossy().into_owned(),
		downloads_size_bytes: dl_sz,
		instances_size_bytes: inst_sz,
		runtime_size_bytes: rt_sz,
		minecraft_size_bytes: mc_sz,
		instances_count: count,
	})
}

#[tauri::command]
async fn settings_clear_downloads_cache(
	state: State<'_, AppState>,
) -> Result<ClearCacheResult, String> {
	let dl_dir = state.data_dir().join("downloads");
	let freed_bytes = dir_size_bytes_async(dl_dir.clone()).await;
	if dl_dir.exists() {
		tokio::fs::remove_dir_all(&dl_dir)
			.await
			.map_err(|e| e.to_string())?;
	}
	tokio::fs::create_dir_all(&dl_dir)
		.await
		.map_err(|e| e.to_string())?;
	Ok(ClearCacheResult { freed_bytes })
}

#[tauri::command]
fn settings_open_data_folder(
	app: AppHandle,
	state: State<'_, AppState>,
	kind: String,
) -> Result<OkResult, String> {
	let data_dir = state.data_dir();
	let target = match kind.as_str() {
		"config" => state.bootstrap_dir.clone(),
		"instances" => state.instances_dir(),
		"downloads" => data_dir.join("downloads"),
		"minecraft" => state.minecraft_dir(),
		"runtime" => state.runtime_dir(),
		_ => data_dir,
	};
	fs::create_dir_all(&target).map_err(|e| e.to_string())?;
	app.opener()
		.open_path(target.to_string_lossy().as_ref(), None::<&str>)
		.map_err(|e| e.to_string())?;
	Ok(OkResult { ok: true })
}

#[tauri::command]
fn downloads_cancel(state: State<'_, AppState>, task_id: String) -> CancelResult {
	if task_id.is_empty() {
		return CancelResult {
			ok: false,
			active: false,
		};
	}
	let active = state.cancels.cancel(&task_id);
	CancelResult { ok: true, active }
}

#[tauri::command]
async fn dialog_choose_directory(app: AppHandle) -> Result<Option<String>, String> {
	tokio::task::spawn_blocking(move || {
		app.dialog()
			.file()
			.blocking_pick_folder()
			.and_then(|fp| fp.into_path().ok())
			.map(|p| p.to_string_lossy().into_owned())
	})
	.await
	.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountLabelArgs {
	id: String,
	label: Option<String>,
}

#[tauri::command]
fn accounts_set_label(
	state: State<'_, AppState>,
	args: AccountLabelArgs,
) -> Result<AccountsState, String> {
	accounts::set_account_label(&state, &args.id, args.label.as_deref())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountsReorderArgs {
	ids: Vec<String>,
}

#[tauri::command]
fn accounts_reorder(
	state: State<'_, AppState>,
	args: AccountsReorderArgs,
) -> Result<AccountsState, String> {
	accounts::reorder_accounts(&state, &args.ids)
}

#[tauri::command]
fn accounts_touch(state: State<'_, AppState>, id: String) -> Result<AccountsState, String> {
	accounts::touch_account(&state, &id)
}

#[tauri::command]
fn i18n_list(state: State<'_, AppState>) -> i18n::LanguageList {
	i18n::list(&state)
}

#[tauri::command]
fn i18n_get(state: State<'_, AppState>, id: String) -> Result<i18n::LanguagePack, String> {
	i18n::get(&state, &id)
}

#[tauri::command]
fn i18n_missing_keys(state: State<'_, AppState>, id: String) -> Result<Vec<String>, String> {
	i18n::missing_keys(&state, &id)
}

#[tauri::command]
fn i18n_save(
	state: State<'_, AppState>,
	pack: i18n::LanguagePack,
) -> Result<i18n::LanguageMeta, String> {
	i18n::save(&state, pack)
}

#[tauri::command]
fn i18n_create(
	state: State<'_, AppState>,
	args: i18n::LanguageCreateArgs,
) -> Result<i18n::LanguageMeta, String> {
	i18n::create(&state, args)
}

#[tauri::command]
fn i18n_delete(state: State<'_, AppState>, id: String) -> Result<i18n::LanguageList, String> {
	i18n::delete(&state, &id)
}

#[tauri::command]
fn i18n_reset(state: State<'_, AppState>, id: String) -> Result<i18n::LanguagePack, String> {
	i18n::reset(&state, &id)
}

#[tauri::command]
fn i18n_set_active(
	app: AppHandle,
	state: State<'_, AppState>,
	id: String,
) -> Result<i18n::LanguageList, String> {
	let list = i18n::set_active(&state, &id)?;
	crate::l10n::init(&list.active_id);
	tray::refresh_tray(&app);
	Ok(list)
}

#[tauri::command]
fn i18n_sync_defaults(
	state: State<'_, AppState>,
	seeds: std::collections::BTreeMap<String, i18n::LanguageSeed>,
) -> Result<i18n::SyncDefaultsResult, String> {
	i18n::sync_defaults(&state, seeds)
}

#[tauri::command]
fn i18n_open_folder(app: AppHandle, state: State<'_, AppState>) -> Result<OkResult, String> {
	let dir = state.locales_dir();
	fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
	app.opener()
		.open_path(dir.to_string_lossy().as_ref(), None::<&str>)
		.map_err(|e| e.to_string())?;
	Ok(OkResult { ok: true })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct I18nImportArgs {
	replace: Option<bool>,
}

#[tauri::command]
async fn i18n_import(
	app: AppHandle,
	state: State<'_, AppState>,
	args: Option<I18nImportArgs>,
) -> Result<Option<i18n::LanguageMeta>, String> {
	let picked = tokio::task::spawn_blocking(move || {
		app.dialog()
			.file()
			.add_filter("Язык Fractal (.json)", &["json"])
			.blocking_pick_file()
			.and_then(|fp| fp.into_path().ok())
	})
	.await
	.map_err(|e| e.to_string())?;
	let Some(path) = picked else { return Ok(None) };
	let replace = args.and_then(|a| a.replace).unwrap_or(false);
	Ok(Some(i18n::import(&state, &path.to_string_lossy(), replace)?))
}

#[tauri::command]
async fn i18n_export(
	app: AppHandle,
	state: State<'_, AppState>,
	id: String,
) -> Result<Option<String>, String> {
	let picked = tokio::task::spawn_blocking(move || app.dialog().file().blocking_pick_folder())
		.await
		.map_err(|e| e.to_string())?;
	let Some(dir) = picked.and_then(|fp| fp.into_path().ok()) else {
		return Ok(None);
	};
	Ok(Some(i18n::export(&state, &id, &dir.to_string_lossy())?))
}

#[tauri::command]
async fn deps_resolve(
	state: State<'_, AppState>,
	args: pack_tools::ResolveDepsArgs,
) -> Result<pack_tools::DependencyPlan, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	pack_tools::resolve_dependencies(&state, args, &cancel)
		.await
		.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallDepsArgs {
	task_id: Option<String>,
	instance_id: String,
	items: Vec<pack_tools::ResolvedDependency>,
}

#[tauri::command]
async fn deps_install(
	state: State<'_, AppState>,
	args: InstallDepsArgs,
) -> Result<pack_tools::InstallDepsResult, String> {
	let tid = args.task_id.as_deref();
	let cancel = make_install_ctx(&state, tid);
	let res = pack_tools::install_dependencies(&state, &args.instance_id, args.items, &cancel).await;
	finish_install_ctx(&state, tid);
	res.map_err(|e| e.to_string())
}

#[tauri::command]
fn instances_export_preview(
	state: State<'_, AppState>,
	instance_id: String,
) -> Result<pack_tools::ExportPreview, String> {
	pack_tools::build_export_preview(&state, &instance_id)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PickExportPathArgs {
	name: String,
	version: String,
	format: String,
}

#[tauri::command]
async fn instances_pick_export_path(
	app: AppHandle,
	args: PickExportPathArgs,
) -> Result<Option<String>, String> {
	let default_name = pack_tools::default_export_filename(&args.name, &args.version, &args.format);
	let is_mrpack = args.format.eq_ignore_ascii_case("mrpack");
	tokio::task::spawn_blocking(move || {
		let dlg = app.dialog().file().set_file_name(&default_name);
		let dlg = if is_mrpack {
			dlg.add_filter("Modrinth Modpack (.mrpack)", &["mrpack"])
		} else {
			dlg.add_filter("CurseForge Modpack (.zip)", &["zip"])
		};
		dlg.blocking_save_file()
			.and_then(|fp| fp.into_path().ok())
			.map(|p| p.to_string_lossy().into_owned())
	})
	.await
	.map_err(|e| e.to_string())
}

#[tauri::command]
async fn instances_export_modpack(
	state: State<'_, AppState>,
	args: pack_tools::ExportModpackArgs,
) -> Result<pack_tools::ExportModpackResult, String> {
	let cancel = tokio_util::sync::CancellationToken::new();
	pack_tools::export_modpack(&state, args, &cancel)
		.await
		.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CrashAnalyzeArgs {
	instance_id: String,
	extra_log: Option<String>,
}

#[tauri::command]
fn crash_analyze(
	state: State<'_, AppState>,
	args: CrashAnalyzeArgs,
) -> Result<pack_tools::CrashAnalysis, String> {
	pack_tools::analyze_latest_crash(&state, &args.instance_id, args.extra_log.as_deref())
}

#[tauri::command]
async fn crash_upload_mclogs(
	state: State<'_, AppState>,
	args: CrashAnalyzeArgs,
) -> Result<String, String> {
	pack_tools::upload_crash_to_mclogs(&state, &args.instance_id, args.extra_log.as_deref()).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
	tauri::Builder::default()
		.plugin(tauri_plugin_dialog::init())
		.plugin(tauri_plugin_opener::init())
		.register_uri_scheme_protocol("fractal-icon", |ctx, req| {
			let state = ctx.app_handle().state::<AppState>();
			let path = req.uri().path();
			let parts: Vec<String> = path
				.split('/')
				.filter(|s| !s.is_empty())
				.map(|s| percent_decode_str(s).decode_utf8_lossy().into_owned())
				.collect();
			if parts.len() != 2 {
				return Response::builder().status(404).body(Vec::new()).unwrap();
			}
			let Ok(inst_dir) = resolve_safe_sub_path(&state.instances_dir(), &parts[0]) else {
				return Response::builder().status(403).body(Vec::new()).unwrap();
			};
			let Ok(icon_path) = resolve_safe_sub_path(&inst_dir, &parts[1]) else {
				return Response::builder().status(403).body(Vec::new()).unwrap();
			};
			match fs::read(&icon_path) {
				Ok(bytes) => {
					let mime = mime_guess::from_path(&icon_path)
						.first_or_octet_stream()
						.to_string();
					Response::builder()
						.status(200)
						.header("Content-Type", mime)
						.header("Cache-Control", "max-age=3600")
						.body(bytes)
						.unwrap()
				}
				Err(_) => Response::builder().status(404).body(Vec::new()).unwrap(),
			}
		})
		.setup(|app| {
			let state = AppState::new(app.handle());
			crate::l10n::init(&state.read_settings().language);
			runtime::migrate_legacy_forge_versions(&state.data_dir());
			app.manage(state);
			tray::setup_tray(app)?;
			Ok(())
		})
		.on_window_event(|window, event| {
			if let tauri::WindowEvent::CloseRequested { api, .. } = event {
				if window.label() == "main" {
					let state = window.app_handle().state::<AppState>();
					if state.read_settings().minimize_to_tray {
						api.prevent_close();
						let _ = window.hide();
					}
				}
			}
		})
		.invoke_handler(tauri::generate_handler![
			accounts_equip_history_skin,
			accounts_set_cape,
			accounts_get_state,
			accounts_set_active,
			accounts_add_offline,
			accounts_login_ely,
			accounts_login_msa,
			accounts_remove,
			accounts_get_skin,
			accounts_upload_skin,
			accounts_reset_skin,
			accounts_set_label,
			accounts_reorder,
			accounts_touch,
			runtime_pick_java_exe,
			runtime_set_custom_java,
			i18n_list,
			i18n_get,
			i18n_missing_keys,
			i18n_save,
			i18n_create,
			i18n_delete,
			i18n_reset,
			i18n_set_active,
			i18n_sync_defaults,
			i18n_open_folder,
			i18n_import,
			i18n_export,
			instances_import_modpack,
			settings_get,
			settings_update,
			settings_get_paths,
			settings_set_paths,
			settings_reset_paths,
			settings_get_storage_stats,
			settings_clear_downloads_cache,
			settings_open_data_folder,
			downloads_cancel,
			discord_rpc_update,
			rpc_get_status,
			dialog_choose_directory,
			runtime_list_java,
			runtime_install_java,
			runtime_get_mc_versions,
			runtime_get_loader_versions,
			runtime_list_loaders,
			runtime_install_loader,
			runtime_open_folder,
			game_stop,
			curseforge_categories,
			curseforge_search,
			curseforge_details,
			curseforge_files,
			curseforge_file_changelog,
			modrinth_categories,
			modrinth_search,
			modrinth_details,
			mpi_search_mods,
			mpi_search_authors,
			mpi_get_tags,
			mpi_search_modpacks,
			mpi_get_modpack_mods,
			ely_get_state,
			ely_login,
			ely_logout,
			ely_get_skin,
			ely_pick_skin_file,
			ely_upload_skin,
			ely_reset_skin,
			ely_open_skins_portal,
			ely_fetch_skin_png,
			curseforge_download_latest,
			curseforge_download,
			curseforge_install_to_instance,
			curseforge_install_project_to_profile,
			curseforge_install_modpack,
			curseforge_pick_modpack_zip,
			curseforge_import_modpack_zip,
			modrinth_download_version,
			modrinth_download_latest,
			modrinth_install_to_profile,
			modrinth_install_modpack,
			instances_create,
			instances_update,
			instances_choose_icon,
			instances_delete,
			instances_list,
			instances_get_content,
			instances_identify_mods,
			instances_check_mod_updates,
			instances_update_mod,
			instances_toggle_asset,
			instances_delete_asset,
			instances_import_asset,
			instances_open_folder,
			game_launch,
			instances_duplicate,
			instances_create_shortcut,
			instances_take_pending_launch,
			modrinth_pick_modpack_mrpack,
			modrinth_import_modpack_mrpack,
			instances_pick_modpack_file,
			msa_get_state,
			msa_begin_login,
			msa_open_browser_and_wait,
			msa_logout,
			msa_get_skin,
			msa_upload_skin,
			app_check_update,
			app_install_update,
			deps_resolve,
			deps_install,
			instances_export_preview,
			instances_pick_export_path,
			instances_export_modpack,
			crash_analyze,
			crash_upload_mclogs,
		])
		.build(tauri::generate_context!())
		.expect("error while building FractalLauncher")
		.run(|app_handle, event| {
			if let tauri::RunEvent::Exit = event {
				let state = app_handle.state::<AppState>();
				state.cancels.cancel_all();
				state.discord_rpc.shutdown();
				state.ely_proxy.stop();
			}
		});
}