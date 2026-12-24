use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use chrono::Utc;
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::{AppState, UserSettingsPatch, sanitize_player_name};
use crate::ely::{
	ElyAccount, default_skin_data_url_with_dir, delete_ely_account, fetch_png_as_data_url,
	get_ely_skin_info_with_dir, login_ely_raw, logout_ely_account, read_ely_account,
	reset_skin_on_ely_account, upload_skin_bytes_to_ely_account, validate_or_refresh_ely_account,
};
use crate::msa::{
	MsaAccount, complete_msa_login_raw, delete_msa_account, get_msa_skin_info_for_token,
	hide_msa_cape_for_token, read_msa_account, set_msa_active_cape_for_token,
	set_msa_skin_by_url_for_token, start_msa_callback_server, upload_msa_skin_bytes_for_token,
	validate_or_refresh_msa_account,
};
use crate::runtime::offline_uuid;
use crate::utils::{keyring_delete_json, keyring_read_json, keyring_save_json};

const KEYRING_SERVICE: &str = "FractalLauncher";
const PNG_SIG: &[u8] = &[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

const SKIN_CACHE_TTL: Duration = Duration::from_secs(300);
const SKIN_PROFILE_DISK_TTL_SECS: i64 = 3600;
const TEX_IMMUTABLE_TTL_SECS: u64 = 30 * 24 * 3600;
const TEX_DYNAMIC_TTL_SECS: u64 = 6 * 3600;
const MAX_SKIN_CACHE: usize = 64;
const MAX_DISK_TEXTURES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountProvider { Offline, Ely, Msa }

impl AccountProvider {
	pub fn as_str(&self) -> &'static str {
		match self { AccountProvider::Offline => "offline", AccountProvider::Ely => "ely", AccountProvider::Msa => "msa" }
	}
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredAccount {
	pub id: String,
	pub provider: AccountProvider,
	pub username: String,
	pub uuid: String,
	pub updated_at: String,
	#[serde(default)]
	pub created_at: String,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub last_used_at: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub label: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub owns_game: Option<bool>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountsStore {
	#[serde(skip_serializing_if = "Option::is_none")]
	active_id: Option<String>,
	#[serde(default)]
	accounts: Vec<StoredAccount>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountsState {
	#[serde(skip_serializing_if = "Option::is_none")]
	pub active_id: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub active: Option<StoredAccount>,
	pub accounts: Vec<StoredAccount>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountActionResult {
	pub ok: bool,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub account: Option<StoredAccount>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub needs_two_factor: Option<bool>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub owns_game: Option<bool>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountSkinHistoryItem {
	pub id: String,
	pub url: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub data_url: Option<String>,
	pub model: String,
	pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountCapeItem {
	pub id: String,
	pub alias: String,
	pub url: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub data_url: Option<String>,
	pub active: bool,
	pub provider: AccountProvider,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedSkinInfo {
	pub provider: AccountProvider,
	pub username: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub skin_data_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub skin_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub cape_data_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub cape_url: Option<String>,
	pub model: String,
	pub has_skin: bool,
	pub has_cape: bool,
	pub can_upload: bool,
	#[serde(default)]
	pub skins_history: Vec<AccountSkinHistoryItem>,
	#[serde(default)]
	pub capes: Vec<AccountCapeItem>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedSkinActionResult {
	pub ok: bool,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub open_web_required: Option<bool>,
	pub message: String,
}

pub enum ResolvedLaunchAuth { Offline { username: String }, Ely(ElyAccount), Msa(MsaAccount) }

fn lock(state: &AppState) -> std::sync::MutexGuard<'_, ()> { state.accounts_lock.lock().unwrap_or_else(|e| e.into_inner()) }
fn secret_key(id: &str) -> String { format!("account_secret:{id}") }
fn read_secret<T: for<'de> Deserialize<'de>>(id: &str) -> Option<T> { keyring_read_json(KEYRING_SERVICE, &secret_key(id)) }
fn save_secret<T: Serialize>(id: &str, value: &T) -> Result<(), String> { keyring_save_json(KEYRING_SERVICE, &secret_key(id), value) }
fn delete_secret(id: &str) { keyring_delete_json(KEYRING_SERVICE, &secret_key(id)); }

fn skins_cache_dir(state: &AppState) -> PathBuf { state.data_dir().join("skins-cache") }
fn sha256_short(input: &str) -> String { hex::encode(Sha256::digest(input.as_bytes()))[..32].to_string() }

fn read_store_raw(state: &AppState) -> AccountsStore {
	let path = state.accounts_file();
	let Ok(raw) = fs::read_to_string(&path) else { return AccountsStore::default() };
	if let Ok(store) = serde_json::from_str::<AccountsStore>(&raw) { return store; }
	let bak = path.with_extension("bak");
	if let Ok(raw_bak) = fs::read_to_string(&bak) && let Ok(store) = serde_json::from_str::<AccountsStore>(&raw_bak) {
		eprintln!("[accounts] accounts.json повреждён — восстановлен из accounts.bak");
		let _ = fs::copy(&bak, &path);
		return store;
	}
	let q = state.bootstrap_dir.join(format!("accounts.corrupt-{}.json", Utc::now().timestamp()));
	let _ = fs::rename(&path, &q);
	eprintln!("[accounts] accounts.json повреждён — сохранён как {}", q.display());
	AccountsStore::default()
}

fn write_store(state: &AppState, store: &AccountsStore) -> Result<(), String> {
	fs::create_dir_all(&state.bootstrap_dir).map_err(|e| e.to_string())?;
	let path = state.accounts_file();
	let json = serde_json::to_string_pretty(store).map_err(|e| e.to_string())?;
	let tmp = path.with_extension("tmp");
	fs::write(&tmp, &json).map_err(|e| e.to_string())?;
	if path.exists() { let _ = fs::copy(&path, path.with_extension("bak")); }
	fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
	Ok(())
}

fn make_account_id(provider: AccountProvider, uuid: &str) -> String {
	let clean: String = uuid.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
	format!("{}:{}", provider.as_str(), clean.to_lowercase())
}

fn sync_settings_with_active(state: &AppState, store: &AccountsStore) {
	if let Some(active) = store.active_id.as_deref().and_then(|id| store.accounts.iter().find(|a| a.id == id)) {
		let _ = state.update_settings(UserSettingsPatch {
			account_mode: Some(active.provider.as_str().to_string()),
			player_name: if active.provider == AccountProvider::Offline { Some(active.username.clone()) } else { None },
			..Default::default()
		});
	} else {
		let _ = state.update_settings(UserSettingsPatch { account_mode: Some("offline".into()), ..Default::default() });
	}
}

fn load_and_migrate_store(state: &AppState) -> AccountsStore {
	let mut store = read_store_raw(state);
	let mut changed = false;
	let now = Utc::now().to_rfc3339();
	for acc in &mut store.accounts {
		if acc.created_at.trim().is_empty() {
			acc.created_at = if acc.updated_at.trim().is_empty() { now.clone() } else { acc.updated_at.clone() };
			changed = true;
		}
	}
	if let Some(legacy_ely) = read_ely_account() {
		let id = make_account_id(AccountProvider::Ely, &legacy_ely.uuid);
		if save_secret(&id, &legacy_ely).is_ok() {
			upsert_account(&mut store, StoredAccount { id: id.clone(), provider: AccountProvider::Ely, username: legacy_ely.username, uuid: legacy_ely.uuid, updated_at: legacy_ely.updated_at.clone(), created_at: legacy_ely.updated_at, last_used_at: None, label: None, owns_game: None, expires_at: None }, false);
			delete_ely_account();
			if state.read_settings().account_mode == "ely" { store.active_id = Some(id); }
			changed = true;
		}
	}
	if let Some(legacy_msa) = read_msa_account() {
		let id = make_account_id(AccountProvider::Msa, &legacy_msa.uuid);
		if save_secret(&id, &legacy_msa).is_ok() {
			upsert_account(&mut store, StoredAccount { id: id.clone(), provider: AccountProvider::Msa, username: legacy_msa.username, uuid: legacy_msa.uuid, updated_at: legacy_msa.updated_at.clone(), created_at: legacy_msa.updated_at, last_used_at: None, label: None, owns_game: Some(true), expires_at: Some(legacy_msa.expires_at) }, false);
			delete_msa_account();
			if state.read_settings().account_mode == "msa" { store.active_id = Some(id); }
			changed = true;
		}
	}
	if store.accounts.is_empty() {
		let nick = sanitize_player_name(&state.read_settings().player_name);
		let uuid = offline_uuid(&nick);
		let id = make_account_id(AccountProvider::Offline, &uuid);
		store.accounts.push(StoredAccount { id: id.clone(), provider: AccountProvider::Offline, username: nick, uuid, updated_at: now.clone(), created_at: now, last_used_at: None, label: None, owns_game: None, expires_at: None });
		store.active_id = Some(id);
		changed = true;
	}
	if store.active_id.as_deref().map(|id| !store.accounts.iter().any(|a| a.id == id)).unwrap_or(true) {
		store.active_id = store.accounts.first().map(|a| a.id.clone());
		changed = true;
	}
	if changed { let _ = write_store(state, &store); sync_settings_with_active(state, &store); }
	store
}

fn upsert_account(store: &mut AccountsStore, mut account: StoredAccount, set_active: bool) {
	let id = account.id.clone();
	if let Some(pos) = store.accounts.iter().position(|a| a.id == id) {
		let old = &store.accounts[pos];
		account.created_at = if old.created_at.is_empty() { account.created_at.clone() } else { old.created_at.clone() };
		account.last_used_at = old.last_used_at.clone();
		account.label = old.label.clone();
		store.accounts[pos] = account;
	} else {
		if account.created_at.trim().is_empty() { account.created_at = Utc::now().to_rfc3339(); }
		store.accounts.push(account);
	}
	if set_active || store.active_id.is_none() { store.active_id = Some(id); }
}

fn to_state(store: AccountsStore) -> AccountsState {
	let active = store.active_id.as_deref().and_then(|id| store.accounts.iter().find(|a| a.id == id)).cloned();
	AccountsState { active_id: store.active_id, active, accounts: store.accounts }
}

fn touch_in(store: &mut AccountsStore, id: &str) {
	if let Some(acc) = store.accounts.iter_mut().find(|a| a.id == id) { acc.last_used_at = Some(Utc::now().to_rfc3339()); }
}

pub fn get_accounts_state(state: &AppState) -> AccountsState { let _g = lock(state); to_state(load_and_migrate_store(state)) }

pub fn set_active_account(state: &AppState, account_id: &str) -> Result<AccountsState, String> {
	let _g = lock(state);
	let mut store = load_and_migrate_store(state);
	if !store.accounts.iter().any(|a| a.id == account_id) { return Err("Аккаунт не найден.".into()); }
	store.active_id = Some(account_id.to_string());
	touch_in(&mut store, account_id);
	write_store(state, &store)?;
	sync_settings_with_active(state, &store);
	Ok(to_state(store))
}

pub fn touch_account(state: &AppState, account_id: &str) -> Result<AccountsState, String> {
	let _g = lock(state);
	let mut store = load_and_migrate_store(state);
	touch_in(&mut store, account_id);
	write_store(state, &store)?;
	Ok(to_state(store))
}

pub fn set_account_label(state: &AppState, account_id: &str, label: Option<&str>) -> Result<AccountsState, String> {
	let _g = lock(state);
	let mut store = load_and_migrate_store(state);
	let cleaned = label.map(|s| s.trim().chars().take(40).collect::<String>()).filter(|s| !s.is_empty());
	let Some(acc) = store.accounts.iter_mut().find(|a| a.id == account_id) else { return Err("Аккаунт не найден.".into()); };
	acc.label = cleaned;
	write_store(state, &store)?;
	Ok(to_state(store))
}

pub fn reorder_accounts(state: &AppState, ids: &[String]) -> Result<AccountsState, String> {
	let _g = lock(state);
	let mut store = load_and_migrate_store(state);
	if ids.len() != store.accounts.len() { return Err("Новый порядок должен содержать все аккаунты.".into()); }
	let mut next = Vec::with_capacity(ids.len());
	for id in ids {
		let acc = store.accounts.iter().find(|a| a.id == *id).cloned().ok_or_else(|| format!("Аккаунт «{id}» не найден."))?;
		if next.iter().any(|a: &StoredAccount| a.id == acc.id) { return Err("В новом порядке есть повторы.".into()); }
		next.push(acc);
	}
	store.accounts = next;
	write_store(state, &store)?;
	Ok(to_state(store))
}

pub fn add_offline_account(state: &AppState, username: &str) -> Result<AccountActionResult, String> {
	let clean = sanitize_player_name(username.trim());
	if clean.len() < 3 {
		return Ok(AccountActionResult { ok: false, account: None, needs_two_factor: None, owns_game: None, error: Some("Никнейм должен содержать минимум 3 символа (латиница, цифры, _).".into()) });
	}
	let _g = lock(state);
	let uuid = offline_uuid(&clean);
	let id = make_account_id(AccountProvider::Offline, &uuid);
	let now = Utc::now().to_rfc3339();
	let acc = StoredAccount { id, provider: AccountProvider::Offline, username: clean, uuid, updated_at: now.clone(), created_at: now, last_used_at: None, label: None, owns_game: None, expires_at: None };
	let mut store = load_and_migrate_store(state);
	upsert_account(&mut store, acc.clone(), true);
	write_store(state, &store)?;
	sync_settings_with_active(state, &store);
	Ok(AccountActionResult { ok: true, account: Some(acc), needs_two_factor: None, owns_game: None, error: None })
}

pub async fn add_ely_account(state: &AppState, username: &str, password: &str, totp: Option<&str>) -> AccountActionResult {
	match login_ely_raw(&state.http, &state.bootstrap_dir, username, password, totp).await {
		Ok(raw_acc) => {
			let _g = lock(state);
			let id = make_account_id(AccountProvider::Ely, &raw_acc.uuid);
			let mut store = load_and_migrate_store(state);
			let existed = store.accounts.iter().any(|a| a.id == id);
			if let Err(e) = save_secret(&id, &raw_acc) {
				return AccountActionResult { ok: false, account: None, needs_two_factor: Some(false), owns_game: None, error: Some(format!("Не удалось сохранить сессию в хранилище системы: {e}")) };
			}
			let pub_acc = StoredAccount { id: id.clone(), provider: AccountProvider::Ely, username: raw_acc.username, uuid: raw_acc.uuid, updated_at: raw_acc.updated_at.clone(), created_at: raw_acc.updated_at, last_used_at: None, label: None, owns_game: None, expires_at: None };
			upsert_account(&mut store, pub_acc.clone(), true);
			if let Err(e) = write_store(state, &store) {
				if !existed { delete_secret(&id); }
				return AccountActionResult { ok: false, account: None, needs_two_factor: Some(false), owns_game: None, error: Some(e) };
			}
			sync_settings_with_active(state, &store);
			AccountActionResult { ok: true, account: Some(pub_acc), needs_two_factor: None, owns_game: None, error: None }
		}
		Err((needs_2fa, msg)) => AccountActionResult { ok: false, account: None, needs_two_factor: Some(needs_2fa), owns_game: None, error: Some(msg) },
	}
}

pub async fn add_msa_account(state: &AppState, open_url: impl FnOnce(&str)) -> AccountActionResult {
	let (url, _expected_state, verifier, rx, shutdown_tx) = match start_msa_callback_server().await {
		Ok(v) => v,
		Err(e) => return AccountActionResult { ok: false, account: None, needs_two_factor: None, owns_game: None, error: Some(e) },
	};
	open_url(&url);
	let code_result = tokio::time::timeout(Duration::from_secs(600), rx).await;
	let _ = shutdown_tx.send(());
	let code = match code_result {
		Ok(Ok(Ok(c))) => c,
		Ok(Ok(Err(e))) => return AccountActionResult { ok: false, account: None, needs_two_factor: None, owns_game: None, error: Some(e) },
		Ok(Err(e)) => return AccountActionResult { ok: false, account: None, needs_two_factor: None, owns_game: None, error: Some(format!("Callback-сервер: {e}")) },
		Err(_) => return AccountActionResult { ok: false, account: None, needs_two_factor: None, owns_game: None, error: Some("Таймаут ожидания авторизации в браузере (10 минут).".into()) },
	};
	match complete_msa_login_raw(&state.http, &code, &verifier).await {
		Ok((raw_acc, owns_game)) => {
			let _g = lock(state);
			let id = make_account_id(AccountProvider::Msa, &raw_acc.uuid);
			let mut store = load_and_migrate_store(state);
			let existed = store.accounts.iter().any(|a| a.id == id);
			if let Err(e) = save_secret(&id, &raw_acc) {
				return AccountActionResult { ok: false, account: None, needs_two_factor: None, owns_game: Some(owns_game), error: Some(format!("Не удалось сохранить сессию в хранилище системы: {e}")) };
			}
			let pub_acc = StoredAccount { id: id.clone(), provider: AccountProvider::Msa, username: raw_acc.username, uuid: raw_acc.uuid, updated_at: raw_acc.updated_at.clone(), created_at: raw_acc.updated_at, last_used_at: None, label: None, owns_game: Some(owns_game), expires_at: Some(raw_acc.expires_at) };
			upsert_account(&mut store, pub_acc.clone(), true);
			if let Err(e) = write_store(state, &store) {
				if !existed { delete_secret(&id); }
				return AccountActionResult { ok: false, account: None, needs_two_factor: None, owns_game: Some(owns_game), error: Some(e) };
			}
			sync_settings_with_active(state, &store);
			AccountActionResult { ok: true, account: Some(pub_acc), needs_two_factor: None, owns_game: Some(owns_game), error: None }
		}
		Err(e) => AccountActionResult { ok: false, account: None, needs_two_factor: None, owns_game: None, error: Some(e) },
	}
}

pub async fn remove_account(state: &AppState, account_id: &str) -> Result<AccountsState, String> {
	let (removed, mut store) = {
		let _g = lock(state);
		let mut store = load_and_migrate_store(state);
		let Some(pos) = store.accounts.iter().position(|a| a.id == account_id) else { return Ok(to_state(store)); };
		(store.accounts.remove(pos), store)
	};
	if removed.provider == AccountProvider::Ely && let Some(secret) = read_secret::<ElyAccount>(&removed.id) {
		logout_ely_account(&state.http, &secret).await;
	}
	delete_secret(&removed.id);
	invalidate_skin_cache_for_user_with_dir(&removed.username, Some(&skins_cache_dir(state)));
	let _g = lock(state);
	if store.active_id.as_deref() == Some(account_id) { store.active_id = store.accounts.first().map(|a| a.id.clone()); }
	write_store(state, &store)?;
	sync_settings_with_active(state, &store);
	Ok(to_state(store))
}

pub async fn resolve_active_launch_auth(state: &AppState, instance_player_override: Option<&str>) -> Result<ResolvedLaunchAuth, String> {
	let (acc, mut store) = {
		let _g = lock(state);
		let store = load_and_migrate_store(state);
		let acc = store.active_id.as_deref().and_then(|id| store.accounts.iter().find(|a| a.id == id)).cloned();
		(acc, store)
	};
	let Some(acc) = acc else {
		let name = instance_player_override.map(sanitize_player_name).unwrap_or_else(|| sanitize_player_name(&state.read_settings().player_name));
		return Ok(ResolvedLaunchAuth::Offline { username: name });
	};
	match acc.provider {
		AccountProvider::Offline => {
			let name = instance_player_override.map(str::trim).filter(|s| !s.is_empty()).map(sanitize_player_name).unwrap_or(acc.username.clone());
			let _g = lock(state); touch_in(&mut store, &acc.id); let _ = write_store(state, &store);
			Ok(ResolvedLaunchAuth::Offline { username: name })
		}
		AccountProvider::Ely => {
			let secret: ElyAccount = read_secret(&acc.id).ok_or_else(|| format!("Токен аккаунта Ely.by «{}» не найден. Войдите заново.", acc.username))?;
			let valid = validate_or_refresh_ely_account(&state.http, secret).await.ok_or_else(|| format!("Сессия Ely.by «{}» истекла. Войдите заново.", acc.username))?;
			let _g = lock(state); let _ = save_secret(&acc.id, &valid);
			if let Some(pos) = store.accounts.iter().position(|a| a.id == acc.id) { store.accounts[pos].username = valid.username.clone(); store.accounts[pos].updated_at = valid.updated_at.clone(); }
			touch_in(&mut store, &acc.id); let _ = write_store(state, &store);
			Ok(ResolvedLaunchAuth::Ely(valid))
		}
		AccountProvider::Msa => {
			let secret: MsaAccount = read_secret(&acc.id).ok_or_else(|| format!("Токен аккаунта Microsoft «{}» не найден. Войдите заново.", acc.username))?;
			let valid = validate_or_refresh_msa_account(&state.http, secret).await.ok_or_else(|| format!("Сессия Microsoft «{}» истекла. Войдите заново.", acc.username))?;
			let _g = lock(state); let _ = save_secret(&acc.id, &valid);
			if let Some(pos) = store.accounts.iter().position(|a| a.id == acc.id) { store.accounts[pos].username = valid.username.clone(); store.accounts[pos].updated_at = valid.updated_at.clone(); store.accounts[pos].expires_at = Some(valid.expires_at); }
			touch_in(&mut store, &acc.id); let _ = write_store(state, &store);
			Ok(ResolvedLaunchAuth::Msa(valid))
		}
	}
}

fn ely_capes_list(provider: AccountProvider, cape_data_url: Option<&String>) -> Vec<AccountCapeItem> {
	match cape_data_url {
		Some(data) => vec![AccountCapeItem { id: format!("{}-cape", provider.as_str()), alias: if provider == AccountProvider::Ely { "Ely.by".into() } else { "Cape".into() }, url: String::new(), data_url: Some(data.clone()), active: true, provider }],
		None => Vec::new(),
	}
}

async fn fetch_png_cached_data_url(http: &reqwest::Client, cache_dir: &Path, url: &str, force_refresh: bool) -> Option<String> {
	let tex_dir = cache_dir.join("textures");
	let fname = format!("{}.png", sha256_short(url));
	let path = tex_dir.join(&fname);
	let lower = url.to_ascii_lowercase();
	let immutable = lower.contains("textures.minecraft.net/texture/") || lower.contains("assets.mcasset.cloud/");
	let max_age = Duration::from_secs(if immutable { TEX_IMMUTABLE_TTL_SECS } else { TEX_DYNAMIC_TTL_SECS });

	if !force_refresh && path.is_file() {
		let fresh = fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).map(|e| e < max_age).unwrap_or(false);
		if fresh && let Some(du) = read_tex_as_data_url(&tex_dir, &fname) { return Some(du); }
	}
	if let Some(du) = fetch_png_as_data_url(http, url).await {
		let _ = save_data_url_to_tex(&tex_dir, &du, url);
		return Some(du);
	}
	read_tex_as_data_url(&tex_dir, &fname)
}

pub async fn get_account_skin(
	state: &AppState,
	account_id: Option<&str>,
	username_override: Option<&str>,
	preferred_model: &str,
	force_refresh: bool,
) -> Result<UnifiedSkinInfo, String> {
	let target_acc = {
		let _g = lock(state);
		let store = load_and_migrate_store(state);
		match account_id {
			Some(id) => store.accounts.iter().find(|a| a.id == id).cloned(),
			None => store.active_id.as_deref().and_then(|id| store.accounts.iter().find(|a| a.id == id)).cloned(),
		}
	};
	let model_norm = if preferred_model.eq_ignore_ascii_case("slim") { "slim" } else { "classic" };
	let cache_dir = skins_cache_dir(state);

	if let Some(nick) = username_override.map(str::trim).filter(|s| !s.is_empty()) {
		let provider = target_acc.as_ref().map(|a| a.provider).unwrap_or(AccountProvider::Offline);
		let can_upload = target_acc.as_ref().map(|a| a.provider != AccountProvider::Offline).unwrap_or(false);
		let cache_key = format!("override:{}:{}:{}:{}", provider.as_str(), nick.to_lowercase(), model_norm, can_upload);
		if !force_refresh {
			if let Some(c) = get_cached_skin(&cache_key) { return Ok(c); }
			if let Some(d) = read_disk_cached_skin(&cache_dir, &cache_key, false) { put_cached_skin(cache_key, d.clone()); return Ok(d); }
		}
		let info = get_ely_skin_info_with_dir(&state.http, nick, model_norm, Some(&state.minecraft_dir())).await;
		let capes = ely_capes_list(provider, info.cape_data_url.as_ref());
		let res = UnifiedSkinInfo { provider, username: info.username, skin_data_url: info.skin_data_url, skin_url: None, cape_data_url: info.cape_data_url, cape_url: None, model: info.model, has_skin: info.has_skin, has_cape: info.has_cape, can_upload, skins_history: Vec::new(), capes };
		write_disk_cached_skin(&cache_dir, &cache_key, &res);
		put_cached_skin(cache_key, res.clone());
		return Ok(res);
	}

	let Some(acc) = target_acc else {
		let nick = sanitize_player_name(&state.read_settings().player_name);
		let cache_key = format!("fallback:offline:{}:{}", nick.to_lowercase(), model_norm);
		if !force_refresh {
			if let Some(c) = get_cached_skin(&cache_key) { return Ok(c); }
			if let Some(d) = read_disk_cached_skin(&cache_dir, &cache_key, false) { put_cached_skin(cache_key, d.clone()); return Ok(d); }
		}
		let info = get_ely_skin_info_with_dir(&state.http, &nick, model_norm, Some(&state.minecraft_dir())).await;
		let capes = ely_capes_list(AccountProvider::Offline, info.cape_data_url.as_ref());
		let res = UnifiedSkinInfo { provider: AccountProvider::Offline, username: info.username, skin_data_url: info.skin_data_url, skin_url: None, cape_data_url: info.cape_data_url, cape_url: None, model: info.model, has_skin: info.has_skin, has_cape: info.has_cape, can_upload: false, skins_history: Vec::new(), capes };
		write_disk_cached_skin(&cache_dir, &cache_key, &res);
		put_cached_skin(cache_key, res.clone());
		return Ok(res);
	};

	let cache_key = format!("acc:{}:{}:{}:{}", acc.id, acc.provider.as_str(), acc.username.to_lowercase(), model_norm);
	if !force_refresh {
		if let Some(c) = get_cached_skin(&cache_key) { return Ok(c); }
		if let Some(d) = read_disk_cached_skin(&cache_dir, &cache_key, false) { put_cached_skin(cache_key, d.clone()); return Ok(d); }
	}

	let res = match acc.provider {
		AccountProvider::Msa => {
			let msa_fetch: Result<UnifiedSkinInfo, String> = async {
				let secret: MsaAccount = read_secret(&acc.id).ok_or_else(|| "Сессия Microsoft не найдена.".to_string())?;
				let valid = validate_or_refresh_msa_account(&state.http, secret).await.ok_or_else(|| "Сессия Microsoft истекла. Войдите заново.".to_string())?;
				let _ = save_secret(&acc.id, &valid);
				let msa_info = get_msa_skin_info_for_token(&state.http, &valid).await?;
				let model = if msa_info.skin_variant.as_deref().map(|v| v.eq_ignore_ascii_case("slim")).unwrap_or(false) { "slim" } else { "classic" };
				let fetched_skin = match msa_info.skin_url.as_deref() {
					Some(u) => fetch_png_cached_data_url(&state.http, &cache_dir, u, force_refresh).await,
					None => None,
				};
				let skin_data_url = match fetched_skin {
					Some(d) => Some(d),
					None => default_skin_data_url_with_dir(&state.http, model, Some(&state.minecraft_dir())).await,
				};
				let cape_data_url = match msa_info.cape_url.as_deref() {
					Some(u) => fetch_png_cached_data_url(&state.http, &cache_dir, u, force_refresh).await,
					None => None,
				};
				let skin_futs = msa_info.skins.iter().map(|s| {
					let (http, cd, active_url, active_data) = (&state.http, &cache_dir, msa_info.skin_url.as_deref(), skin_data_url.as_ref());
					async move {
						let data_url = if active_url == Some(s.url.as_str()) && msa_info.has_skin { active_data.cloned() } else { fetch_png_cached_data_url(http, cd, &s.url, false).await };
						AccountSkinHistoryItem { id: s.id.clone(), url: s.url.clone(), data_url, model: if s.variant.eq_ignore_ascii_case("slim") { "slim".into() } else { "classic".into() }, active: s.state.eq_ignore_ascii_case("ACTIVE") }
					}
				});
				let cape_futs = msa_info.capes.iter().map(|c| {
					let (http, cd, active_url, active_data) = (&state.http, &cache_dir, msa_info.cape_url.as_deref(), cape_data_url.as_ref());
					async move {
						let data_url = if active_url == Some(c.url.as_str()) { active_data.cloned() } else { fetch_png_cached_data_url(http, cd, &c.url, false).await };
						AccountCapeItem { id: c.id.clone(), alias: c.alias.clone(), url: c.url.clone(), data_url, active: c.state.eq_ignore_ascii_case("ACTIVE"), provider: AccountProvider::Msa }
					}
				});
				let (skins_history, capes) = tokio::join!(join_all(skin_futs), join_all(cape_futs));
				Ok(UnifiedSkinInfo { provider: AccountProvider::Msa, username: msa_info.username, skin_data_url, skin_url: msa_info.skin_url, cape_data_url, cape_url: msa_info.cape_url.clone(), model: model.into(), has_skin: msa_info.has_skin, has_cape: msa_info.cape_url.is_some(), can_upload: true, skins_history, capes })
			}.await;

			match msa_fetch {
				Ok(v) => v,
				Err(err) => {
					if let Some(stale) = read_disk_cached_skin(&cache_dir, &cache_key, true) {
						put_cached_skin(cache_key, stale.clone());
						return Ok(stale);
					}
					return Err(err);
				}
			}
		}
		AccountProvider::Ely | AccountProvider::Offline => {
			let info = get_ely_skin_info_with_dir(&state.http, &acc.username, model_norm, Some(&state.minecraft_dir())).await;
			if !info.has_skin && let Some(stale) = read_disk_cached_skin(&cache_dir, &cache_key, true) && stale.has_skin {
				put_cached_skin(cache_key, stale.clone());
				return Ok(stale);
			}
			let capes = ely_capes_list(acc.provider, info.cape_data_url.as_ref());
			UnifiedSkinInfo { provider: acc.provider, username: info.username, skin_data_url: info.skin_data_url, skin_url: None, cape_data_url: info.cape_data_url, cape_url: None, model: info.model, has_skin: info.has_skin, has_cape: info.has_cape, can_upload: acc.provider == AccountProvider::Ely, skins_history: Vec::new(), capes }
		}
	};

	write_disk_cached_skin(&cache_dir, &cache_key, &res);
	put_cached_skin(cache_key, res.clone());
	Ok(res)
}

fn resolve_target_account(state: &AppState, account_id: Option<&str>) -> Result<StoredAccount, String> {
	let _g = lock(state);
	let store = load_and_migrate_store(state);
	let Some(target_id) = account_id.or(store.active_id.as_deref()) else { return Err("Нет активного аккаунта.".into()); };
	store.accounts.iter().find(|a| a.id == target_id).cloned().ok_or_else(|| "Аккаунт не найден.".into())
}

fn decode_skin_data_url(raw: &str) -> Result<Vec<u8>, String> {
	let trimmed = raw.trim();
	let b64 = trimmed.split_once("base64,").map(|(_, r)| r).unwrap_or(trimmed);
	let bytes = BASE64.decode(b64.trim()).map_err(|_| "Некорректные данные PNG-скина.".to_string())?;
	if bytes.len() > 2 * 1024 * 1024 { return Err("Файл скина не должен превышать 2 МБ.".into()); }
	if bytes.len() < 24 || &bytes[..8] != PNG_SIG { return Err("Скин должен быть корректным PNG-изображением.".into()); }
	Ok(bytes)
}

pub async fn equip_account_history_skin(state: &AppState, account_id: Option<&str>, skin_url: &str, model: &str) -> Result<UnifiedSkinActionResult, String> {
	let target = resolve_target_account(state, account_id)?;
	if target.provider != AccountProvider::Msa { return Err("История скинов поддерживается только для аккаунтов Microsoft.".into()); }
	let secret: MsaAccount = read_secret(&target.id).ok_or_else(|| "Сессия Microsoft не найдена.".to_string())?;
	let valid = validate_or_refresh_msa_account(&state.http, secret).await.ok_or_else(|| "Сессия Microsoft истекла. Войдите заново.".to_string())?;
	let _ = save_secret(&target.id, &valid);
	set_msa_skin_by_url_for_token(&state.http, &valid.access_token, skin_url, model).await?;
	invalidate_skin_cache_for_user_with_dir(&target.username, Some(&skins_cache_dir(state)));
	Ok(UnifiedSkinActionResult { ok: true, open_web_required: None, message: "Скин из истории аккаунта успешно применён.".into() })
}

pub async fn set_account_cape(state: &AppState, account_id: Option<&str>, cape_id: Option<&str>) -> Result<UnifiedSkinActionResult, String> {
	let target = resolve_target_account(state, account_id)?;
	match target.provider {
		AccountProvider::Msa => {
			let secret: MsaAccount = read_secret(&target.id).ok_or_else(|| "Сессия Microsoft не найдена.".to_string())?;
			let valid = validate_or_refresh_msa_account(&state.http, secret).await.ok_or_else(|| "Сессия Microsoft истекла. Войдите заново.".to_string())?;
			let _ = save_secret(&target.id, &valid);
			match cape_id.map(str::trim).filter(|s| !s.is_empty()) {
				Some(cid) => {
					set_msa_active_cape_for_token(&state.http, &valid.access_token, cid).await?;
					invalidate_skin_cache_for_user_with_dir(&target.username, Some(&skins_cache_dir(state)));
					Ok(UnifiedSkinActionResult { ok: true, open_web_required: None, message: "Плащ экипирован.".into() })
				}
				None => {
					hide_msa_cape_for_token(&state.http, &valid.access_token).await?;
					invalidate_skin_cache_for_user_with_dir(&target.username, Some(&skins_cache_dir(state)));
					Ok(UnifiedSkinActionResult { ok: true, open_web_required: None, message: "Плащ снят.".into() })
				}
			}
		}
		AccountProvider::Ely => Ok(UnifiedSkinActionResult { ok: false, open_web_required: Some(true), message: "Ely.by не позволяет менять плащ через API лаунчера — откройте кабинет Ely.by.".into() }),
		AccountProvider::Offline => Err("Для оффлайн-аккаунта управление плащами недоступно.".into()),
	}
}

pub async fn upload_account_skin_from_source(state: &AppState, account_id: Option<&str>, file_path: Option<&str>, data_url: Option<&str>, model: &str) -> Result<UnifiedSkinActionResult, String> {
	let target = resolve_target_account(state, account_id)?;
	let png_bytes = if let Some(fp) = file_path.map(str::trim).filter(|s| !s.is_empty()) && Path::new(fp).is_file() {
		fs::read(fp).map_err(|e| e.to_string())?
	} else if let Some(du) = data_url.map(str::trim).filter(|s| !s.is_empty()) {
		decode_skin_data_url(du)?
	} else {
		return Err("Файл скина не найден.".into());
	};
	match target.provider {
		AccountProvider::Msa => {
			let secret: MsaAccount = read_secret(&target.id).ok_or_else(|| "Сессия Microsoft не найдена.".to_string())?;
			let valid = validate_or_refresh_msa_account(&state.http, secret).await.ok_or_else(|| "Сессия Microsoft истекла. Войдите заново.".to_string())?;
			let _ = save_secret(&target.id, &valid);
			let variant = if model.eq_ignore_ascii_case("slim") { "SLIM" } else { "CLASSIC" };
			upload_msa_skin_bytes_for_token(&state.http, &valid.access_token, png_bytes, variant).await?;
			invalidate_skin_cache_for_user_with_dir(&target.username, Some(&skins_cache_dir(state)));
			Ok(UnifiedSkinActionResult { ok: true, open_web_required: None, message: "Скин загружен в профиль Microsoft / Minecraft.".into() })
		}
		AccountProvider::Ely => {
			let secret: ElyAccount = read_secret(&target.id).ok_or_else(|| "Сессия Ely.by не найдена.".to_string())?;
			let valid = validate_or_refresh_ely_account(&state.http, secret).await.ok_or_else(|| "Сессия Ely.by истекла.".to_string())?;
			let _ = save_secret(&target.id, &valid);
			let res = upload_skin_bytes_to_ely_account(&state.http, &valid, png_bytes, model).await?;
			if res.ok { invalidate_skin_cache_for_user_with_dir(&target.username, Some(&skins_cache_dir(state))); }
			Ok(UnifiedSkinActionResult { ok: res.ok, open_web_required: res.open_web_required, message: res.message })
		}
		AccountProvider::Offline => Err("Для оффлайн-аккаунта загрузка скина недоступна. Используйте Microsoft или Ely.by.".into()),
	}
}

#[allow(dead_code)]
pub async fn upload_account_skin(state: &AppState, account_id: Option<&str>, file_path: &str, model: &str) -> Result<UnifiedSkinActionResult, String> {
	upload_account_skin_from_source(state, account_id, Some(file_path), None, model).await
}

pub async fn reset_account_skin(state: &AppState, account_id: Option<&str>) -> Result<UnifiedSkinActionResult, String> {
	let target = resolve_target_account(state, account_id)?;
	match target.provider {
		AccountProvider::Ely => {
			let secret: ElyAccount = read_secret(&target.id).ok_or_else(|| "Сессия Ely.by не найдена.".to_string())?;
			let valid = validate_or_refresh_ely_account(&state.http, secret).await.ok_or_else(|| "Сессия Ely.by истекла.".to_string())?;
			let _ = save_secret(&target.id, &valid);
			let res = reset_skin_on_ely_account(&state.http, &valid).await?;
			if res.ok { invalidate_skin_cache_for_user_with_dir(&target.username, Some(&skins_cache_dir(state))); }
			Ok(UnifiedSkinActionResult { ok: res.ok, open_web_required: res.open_web_required, message: res.message })
		}
		AccountProvider::Msa => Ok(UnifiedSkinActionResult { ok: false, open_web_required: Some(true), message: "Сброс скина Microsoft выполняется на сайте minecraft.net.".into() }),
		AccountProvider::Offline => Err("Для оффлайн-аккаунта сброс скина недоступен.".into()),
	}
}

// --- RAM + Дисковый кэш скинов и текстур ---

struct CachedSkin { info: UnifiedSkinInfo, fetched_at: Instant }
static SKIN_CACHE: LazyLock<Mutex<HashMap<String, CachedSkin>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn get_cached_skin(key: &str) -> Option<UnifiedSkinInfo> {
	let mut cache = SKIN_CACHE.lock().ok()?;
	if let Some(entry) = cache.get(key) {
		if entry.fetched_at.elapsed() < SKIN_CACHE_TTL { return Some(entry.info.clone()); }
		cache.remove(key);
	}
	None
}

fn put_cached_skin(key: String, info: UnifiedSkinInfo) {
	if let Ok(mut cache) = SKIN_CACHE.lock() {
		if !cache.contains_key(&key) && cache.len() >= MAX_SKIN_CACHE
			&& let Some(oldest_key) = cache.iter().min_by_key(|(_, v)| v.fetched_at).map(|(k, _)| k.clone())
		{
			cache.remove(&oldest_key);
		}
		cache.insert(key, CachedSkin { info, fetched_at: Instant::now() });
	}
}

fn write_atomic_bytes(dest: &Path, bytes: &[u8]) {
	if let Some(parent) = dest.parent() { let _ = fs::create_dir_all(parent); }
	let tmp = dest.with_extension("tmp");
	if fs::write(&tmp, bytes).is_ok() { let _ = fs::rename(&tmp, dest); }
}

fn prune_disk_textures(tex_dir: &Path) {
	let Ok(rd) = fs::read_dir(tex_dir) else { return };
	let mut files: Vec<(SystemTime, PathBuf)> = rd.flatten().filter_map(|e| {
		let p = e.path();
		if p.extension().and_then(|s| s.to_str()) != Some("png") { return None; }
		Some((e.metadata().ok()?.modified().ok()?, p))
	}).collect();
	if files.len() <= MAX_DISK_TEXTURES { return; }
	files.sort_by_key(|(m, _)| *m);
	for (_, p) in files.into_iter().take(MAX_DISK_TEXTURES / 4) { let _ = fs::remove_file(p); }
}

fn save_data_url_to_tex(tex_dir: &Path, data_url: &str, key_hint: &str) -> Option<String> {
	let b64 = data_url.split_once("base64,").map(|(_, r)| r)?;
	let bytes = BASE64.decode(b64.trim()).ok()?;
	if bytes.len() < 24 || &bytes[..8] != PNG_SIG { return None; }
	let fname = format!("{}.png", sha256_short(key_hint));
	write_atomic_bytes(&tex_dir.join(&fname), &bytes);
	prune_disk_textures(tex_dir);
	Some(fname)
}

fn read_tex_as_data_url(tex_dir: &Path, fname: &str) -> Option<String> {
	if fname.contains('/') || fname.contains('\\') || fname.contains("..") { return None; }
	let bytes = fs::read(tex_dir.join(fname)).ok()?;
	if bytes.len() < 24 || &bytes[..8] != PNG_SIG { return None; }
	Some(format!("data:image/png;base64,{}", BASE64.encode(bytes)))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiskHistoryItem { id: String, url: String, tex_file: Option<String>, model: String, active: bool }

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiskCapeItem { id: String, alias: String, url: String, tex_file: Option<String>, active: bool, provider: AccountProvider }

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiskSkinCacheEntry {
	fetched_at: i64,
	cache_key: String,
	provider: AccountProvider,
	username: String,
	skin_file: Option<String>,
	skin_url: Option<String>,
	cape_file: Option<String>,
	cape_url: Option<String>,
	model: String,
	has_skin: bool,
	has_cape: bool,
	can_upload: bool,
	skins_history: Vec<DiskHistoryItem>,
	capes: Vec<DiskCapeItem>,
}

fn profile_cache_path(cache_dir: &Path, key: &str) -> PathBuf {
	cache_dir.join("profiles").join(format!("{}.json", sha256_short(key)))
}

fn read_disk_cached_skin(cache_dir: &Path, key: &str, allow_stale: bool) -> Option<UnifiedSkinInfo> {
	let raw = fs::read_to_string(profile_cache_path(cache_dir, key)).ok()?;
	let entry: DiskSkinCacheEntry = serde_json::from_str(&raw).ok()?;
	if !allow_stale && (Utc::now().timestamp() - entry.fetched_at) > SKIN_PROFILE_DISK_TTL_SECS { return None; }
	let tex_dir = cache_dir.join("textures");
	let skin_data_url = entry.skin_file.as_deref().and_then(|f| read_tex_as_data_url(&tex_dir, f));
	if entry.has_skin && skin_data_url.is_none() { return None; }
	let cape_data_url = entry.cape_file.as_deref().and_then(|f| read_tex_as_data_url(&tex_dir, f));
	let skins_history = entry.skins_history.into_iter().map(|h| AccountSkinHistoryItem {
		data_url: h.tex_file.as_deref().and_then(|f| read_tex_as_data_url(&tex_dir, f)),
		id: h.id, url: h.url, model: h.model, active: h.active,
	}).collect();
	let capes = entry.capes.into_iter().map(|c| AccountCapeItem {
		data_url: c.tex_file.as_deref().and_then(|f| read_tex_as_data_url(&tex_dir, f)),
		id: c.id, alias: c.alias, url: c.url, active: c.active, provider: c.provider,
	}).collect();
	Some(UnifiedSkinInfo {
		provider: entry.provider, username: entry.username, skin_data_url, skin_url: entry.skin_url,
		cape_data_url, cape_url: entry.cape_url, model: entry.model, has_skin: entry.has_skin,
		has_cape: entry.has_cape, can_upload: entry.can_upload, skins_history, capes,
	})
}

fn write_disk_cached_skin(cache_dir: &Path, key: &str, info: &UnifiedSkinInfo) {
	let tex_dir = cache_dir.join("textures");
	let skin_file = info.skin_data_url.as_deref().and_then(|d| {
		save_data_url_to_tex(&tex_dir, d, info.skin_url.as_deref().unwrap_or(key))
	});
	let cape_file = info.cape_data_url.as_deref().and_then(|d| {
		save_data_url_to_tex(&tex_dir, d, info.cape_url.as_deref().unwrap_or(&format!("cape:{key}")))
	});
	let skins_history = info.skins_history.iter().map(|h| DiskHistoryItem {
		id: h.id.clone(), url: h.url.clone(),
		tex_file: h.data_url.as_deref().and_then(|d| save_data_url_to_tex(&tex_dir, d, &h.url)),
		model: h.model.clone(), active: h.active,
	}).collect();
	let capes = info.capes.iter().map(|c| DiskCapeItem {
		id: c.id.clone(), alias: c.alias.clone(), url: c.url.clone(),
		tex_file: c.data_url.as_deref().and_then(|d| {
			let hint = if c.url.is_empty() { format!("cape:{key}:{}", c.id) } else { c.url.clone() };
			save_data_url_to_tex(&tex_dir, d, &hint)
		}),
		active: c.active, provider: c.provider,
	}).collect();
	let entry = DiskSkinCacheEntry {
		fetched_at: Utc::now().timestamp(), cache_key: key.to_string(), provider: info.provider,
		username: info.username.clone(), skin_file, skin_url: info.skin_url.clone(), cape_file,
		cape_url: info.cape_url.clone(), model: info.model.clone(), has_skin: info.has_skin,
		has_cape: info.has_cape, can_upload: info.can_upload, skins_history, capes,
	};
	if let Ok(json) = serde_json::to_vec(&entry) {
		write_atomic_bytes(&profile_cache_path(cache_dir, key), &json);
	}
}

pub fn invalidate_skin_cache_for_user_with_dir(username: &str, cache_dir: Option<&Path>) {
	let needle = format!(":{}:", username.trim().to_lowercase());
	if let Ok(mut cache) = SKIN_CACHE.lock() { cache.retain(|k, _| !k.contains(&needle)); }
	if let Some(dir) = cache_dir && let Ok(rd) = fs::read_dir(dir.join("profiles")) {
		for entry in rd.flatten() {
			let p = entry.path();
			if let Ok(raw) = fs::read_to_string(&p)
				&& let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw)
				&& v.get("cacheKey").and_then(|k| k.as_str()).map(|k| k.contains(&needle)).unwrap_or(false)
			{
				let _ = fs::remove_file(p);
			}
		}
	}
}

#[allow(dead_code)]
pub fn invalidate_skin_cache_for_user(username: &str) {
	invalidate_skin_cache_for_user_with_dir(username, None);
}

#[allow(dead_code)]
pub fn clear_skin_cache() {
	if let Ok(mut cache) = SKIN_CACHE.lock() { cache.clear(); }
}