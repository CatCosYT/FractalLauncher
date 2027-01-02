use std::collections::HashMap;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path as AxumPath, State as AxumState};
use axum::http::{HeaderMap, Method as AxumMethod, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use chrono::Utc;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use rand::rngs::OsRng;
use reqwest::multipart::{Form, Part};
use reqwest::{Client, Method};
use rsa::RsaPrivateKey;
use rsa::RsaPublicKey;
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::{EncodePublicKey, LineEnding};
use rsa::signature::{SignatureEncoding, Signer};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

use crate::utils::{
	AppError, HashAlgo, USER_AGENT, download_file, hash_file_sync, keyring_delete_json,
	keyring_read_json, keyring_save_json, request_json, request_text,
};

const ELY_AUTHSERVER: &str = "https://authserver.ely.by";
const ELY_SKINSYSTEM: &str = "https://skinsystem.ely.by";
const ELY_AUTHLIB_INJECTOR_API: &str = "https://account.ely.by/api/authlib-injector";
const KEYRING_SERVICE: &str = "FractalLauncher";
const KEYRING_USER: &str = "ely_account";

const OFFICIAL_STEVE_PNG_URL: &str =
	"https://assets.mcasset.cloud/1.21.4/assets/minecraft/textures/entity/player/wide/steve.png";
const OFFICIAL_ALEX_PNG_URL: &str =
	"https://assets.mcasset.cloud/1.21.4/assets/minecraft/textures/entity/player/slim/alex.png";

const AUTHLIB_INJECTOR_META_URLS: &[&str] = &[
	"https://authlib-injector.yushi.moe/artifact/latest.json",
	"https://bmclapi2.bangbang93.com/mirrors/authlib-injector/artifact/latest.json",
];

const PNG_SIG: &[u8] = &[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
const MAX_PROXY_HINTS: usize = 256;
const MAX_TEXTURE_CACHE: usize = 64;

static DEFAULT_SKIN_CACHE: LazyLock<Mutex<HashMap<String, String>>> =
	LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElyAccount {
	pub username: String,
	pub uuid: String,
	pub access_token: String,
	pub client_token: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub login_input: Option<String>,
	pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElyPublicAccount {
	pub username: String,
	pub uuid: String,
	pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElyState {
	pub logged_in: bool,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub username: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub uuid: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElyLoginResult {
	pub ok: bool,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub account: Option<ElyPublicAccount>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub needs_two_factor: Option<bool>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElySkinInfo {
	pub username: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub skin_data_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub cape_data_url: Option<String>,
	pub model: String,
	pub has_skin: bool,
	pub has_cape: bool,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub is_default: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedSkinFile {
	pub file_path: String,
	pub data_url: String,
	pub file_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElySkinActionResult {
	pub ok: bool,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub open_web_required: Option<bool>,
	pub message: String,
}

fn encode_seg(s: &str) -> String {
	utf8_percent_encode(s, NON_ALPHANUMERIC).to_string()
}

fn is_png_bytes(bytes: &[u8]) -> bool {
	bytes.len() >= 24 && &bytes[..8] == PNG_SIG
}

fn validate_skin_png_dimensions(bytes: &[u8]) -> Result<(), String> {
	if !is_png_bytes(bytes) || &bytes[12..16] != b"IHDR" {
		return Err("Выбранный файл не является корректным PNG-изображением.".into());
	}
	let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
	let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
	let valid_size = (32..=2048).contains(&width) && (32..=2048).contains(&height);
	let valid_ratio = width == height || width == height.saturating_mul(2);
	if !valid_size || !valid_ratio {
		return Err(format!(
			"Неподдерживаемый размер скина ({width}×{height}). Ожидается 64×64, 64×32 или HD с соотношением 1:1 / 2:1."
		));
	}
	Ok(())
}

fn get_or_create_client_token(data_dir: &Path) -> String {
	let token_path = data_dir.join("ely.clientToken");
	if let Ok(existing) = fs::read_to_string(&token_path) {
		let trimmed = existing.trim();
		if !trimmed.is_empty() {
			return trimmed.to_string();
		}
	}
	let created = Uuid::new_v4().simple().to_string();
	let _ = fs::create_dir_all(data_dir);
	let _ = fs::write(&token_path, &created);
	created
}

pub fn read_ely_account() -> Option<ElyAccount> {
	let parsed: ElyAccount = keyring_read_json(KEYRING_SERVICE, KEYRING_USER)?;
	if parsed.access_token.is_empty() || parsed.uuid.is_empty() || parsed.username.is_empty() {
		return None;
	}
	Some(parsed)
}

pub fn save_ely_account(account: &ElyAccount) -> Result<(), String> {
	keyring_save_json(KEYRING_SERVICE, KEYRING_USER, account)
}

pub fn delete_ely_account() {
	keyring_delete_json(KEYRING_SERVICE, KEYRING_USER);
}

pub fn get_ely_state() -> ElyState {
	match read_ely_account() {
		Some(acc) => ElyState {
			logged_in: true,
			username: Some(acc.username),
			uuid: Some(acc.uuid),
			updated_at: Some(acc.updated_at),
		},
		None => ElyState {
			logged_in: false,
			username: None,
			uuid: None,
			updated_at: None,
		},
	}
}

pub fn format_uuid_with_hyphens(raw_uuid: &str) -> String {
	let clean: String = raw_uuid.chars().filter(|c| *c != '-').collect();
	if clean.len() != 32 {
		return raw_uuid.to_string();
	}
	format!(
		"{}-{}-{}-{}-{}",
		&clean[0..8],
		&clean[8..12],
		&clean[12..16],
		&clean[16..20],
		&clean[20..32]
	)
}

fn parse_ely_error(err: &AppError) -> String {
	if let AppError::Http { message, .. } = err {
		let trimmed = message
			.split_once(": ")
			.map(|(_, rest)| rest)
			.unwrap_or(message);
		if let Ok(v) = serde_json::from_str::<Value>(trimmed)
			&& let Some(msg) = v.get("errorMessage").and_then(|x| x.as_str())
		{
			return msg.to_string();
		}
	}
	err.to_string()
}

pub async fn login_ely_raw(
	http: &Client,
	data_dir: &Path,
	username: &str,
	password: &str,
	totp: Option<&str>,
) -> Result<ElyAccount, (bool, String)> {
	let login = username.trim();
	if login.is_empty() || password.is_empty() {
		return Err((false, "Введите логин (или E-mail) и пароль Ely.by.".into()));
	}

	let client_token = get_or_create_client_token(data_dir);
	let full_password = match totp.map(str::trim).filter(|s| !s.is_empty()) {
		Some(code) => format!("{password}:{code}"),
		None => password.to_string(),
	};
	let body = json!({
		"username": login,
		"password": full_password,
		"clientToken": client_token,
		"requestUser": true,
	});
	let cancel = CancellationToken::new();
	let url = format!("{ELY_AUTHSERVER}/auth/authenticate");

	match request_json(http, &url, "", Method::POST, Some(&body), &cancel).await {
		Ok(res) => {
			let access_token = res.get("accessToken").and_then(|v| v.as_str()).unwrap_or("");
			let prof_id = res
				.get("selectedProfile")
				.and_then(|p| p.get("id"))
				.and_then(|v| v.as_str())
				.unwrap_or("");
			let prof_name = res
				.get("selectedProfile")
				.and_then(|p| p.get("name"))
				.and_then(|v| v.as_str())
				.unwrap_or("");
			if access_token.is_empty() || prof_id.is_empty() || prof_name.is_empty() {
				return Err((false, "Неожиданный ответ сервера Ely.by.".into()));
			}
			Ok(ElyAccount {
				username: prof_name.to_string(),
				uuid: prof_id.to_string(),
				access_token: access_token.to_string(),
				client_token: res
					.get("clientToken")
					.and_then(|v| v.as_str())
					.unwrap_or(&client_token)
					.to_string(),
				login_input: Some(login.to_string()),
				updated_at: Utc::now().to_rfc3339(),
			})
		}
		Err(err) => {
			let msg = parse_ely_error(&err);
			let lower = msg.to_lowercase();
			if lower.contains("two factor auth") {
				Err((
					true,
					"Аккаунт защищён двухфакторной аутентификацией (2FA). Введите код из приложения."
						.into(),
				))
			} else if lower.contains("invalid credentials") {
				Err((
					totp.map(str::trim).filter(|s| !s.is_empty()).is_some(),
					"Неверный логин, пароль или код 2FA.".into(),
				))
			} else {
				Err((false, msg))
			}
		}
	}
}

pub async fn login_ely(
	http: &Client,
	data_dir: &Path,
	username: &str,
	password: &str,
	totp: Option<&str>,
) -> ElyLoginResult {
	match login_ely_raw(http, data_dir, username, password, totp).await {
		Ok(acc) => {
			if let Err(e) = save_ely_account(&acc) {
				return ElyLoginResult {
					ok: false,
					account: None,
					needs_two_factor: Some(false),
					error: Some(format!(
						"Не удалось сохранить сессию в хранилище системы: {e}"
					)),
				};
			}
			ElyLoginResult {
				ok: true,
				account: Some(ElyPublicAccount {
					username: acc.username,
					uuid: acc.uuid,
					updated_at: acc.updated_at,
				}),
				needs_two_factor: None,
				error: None,
			}
		}
		Err((needs_2fa, msg)) => ElyLoginResult {
			ok: false,
			account: None,
			needs_two_factor: Some(needs_2fa),
			error: Some(msg),
		},
	}
}

pub async fn validate_or_refresh_ely_account(
	http: &Client,
	acc: ElyAccount,
) -> Option<ElyAccount> {
	let cancel = CancellationToken::new();

	let mut headers = HeaderMap::new();
	headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
	let val_url = format!("{ELY_AUTHSERVER}/auth/validate");
	let val_body = json!({ "accessToken": acc.access_token }).to_string();

	if request_text(
		http,
		&val_url,
		Method::POST,
		Some(headers),
		Some(val_body),
		Duration::from_secs(15),
		&cancel,
	)
	.await
	.is_ok()
	{
		return Some(acc);
	}

	let ref_url = format!("{ELY_AUTHSERVER}/auth/refresh");
	let ref_body = json!({
		"accessToken": acc.access_token,
		"clientToken": acc.client_token,
		"requestUser": true,
	});
	let refreshed = request_json(http, &ref_url, "", Method::POST, Some(&ref_body), &cancel)
		.await
		.ok()?;
	let new_token = refreshed.get("accessToken")?.as_str()?;
	let new_uuid = refreshed
		.get("selectedProfile")
		.and_then(|p| p.get("id"))
		.and_then(|v| v.as_str())
		.unwrap_or(&acc.uuid);
	let new_name = refreshed
		.get("selectedProfile")
		.and_then(|p| p.get("name"))
		.and_then(|v| v.as_str())
		.unwrap_or(&acc.username);
	Some(ElyAccount {
		username: new_name.to_string(),
		uuid: new_uuid.to_string(),
		access_token: new_token.to_string(),
		client_token: refreshed
			.get("clientToken")
			.and_then(|v| v.as_str())
			.unwrap_or(&acc.client_token)
			.to_string(),
		login_input: acc.login_input,
		updated_at: Utc::now().to_rfc3339(),
	})
}

#[allow(dead_code)]
pub async fn validate_or_refresh_ely(http: &Client) -> Option<ElyAccount> {
	let acc = read_ely_account()?;
	let next = validate_or_refresh_ely_account(http, acc).await?;
	let _ = save_ely_account(&next);
	Some(next)
}

pub async fn logout_ely_account(http: &Client, acc: &ElyAccount) {
	let mut headers = HeaderMap::new();
	headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
	let url = format!("{ELY_AUTHSERVER}/auth/invalidate");
	let body = json!({
		"accessToken": acc.access_token,
		"clientToken": acc.client_token,
	})
	.to_string();
	let cancel = CancellationToken::new();
	let _ = request_text(
		http,
		&url,
		Method::POST,
		Some(headers),
		Some(body),
		Duration::from_secs(10),
		&cancel,
	)
	.await;
}

pub async fn logout_ely(http: &Client) {
	if let Some(acc) = read_ely_account() {
		logout_ely_account(http, &acc).await;
	}
	delete_ely_account();
}

async fn fetch_png_bytes(http: &Client, url: &str) -> Option<Vec<u8>> {
	let mut current = Url::parse(url).ok()?;
	for _ in 0..=5 {
		let resp = http
			.get(current.clone())
			.header(header::USER_AGENT, USER_AGENT)
			.header(header::ACCEPT, "image/png,image/*;q=0.8")
			.timeout(Duration::from_secs(15))
			.send()
			.await
			.ok()?;

		let status = resp.status();
		if status.is_redirection()
			&& let Some(loc) = resp.headers().get(header::LOCATION).and_then(|v| v.to_str().ok())
		{
			current = current.join(loc).ok()?;
			continue;
		}

		if !status.is_success() {
			return None;
		}

		let bytes = resp.bytes().await.ok()?;
		return if is_png_bytes(&bytes) {
			Some(bytes.to_vec())
		} else {
			None
		};
	}
	None
}

pub async fn fetch_skin_png_to_cache(
	http: &Client,
	url: &str,
	cache_dir: &Path,
	_file_name: &str,
) -> Result<PickedSkinFile, String> {
	let parsed = Url::parse(url).map_err(|_| "Некорректная ссылка на скин.".to_string())?;
	if parsed.scheme() != "https" {
		return Err("Разрешены только HTTPS-ссылки на скины.".into());
	}
	let tex_dir = cache_dir.join("textures");
	let hash = hex::encode(Sha256::digest(url.as_bytes()));
	let path = tex_dir.join(format!("{}.png", &hash[..32]));

	if path.is_file() {
		let max_age = if url.contains("textures.minecraft.net/texture/")
			|| url.contains("assets.mcasset.cloud/")
		{
			Duration::from_secs(30 * 24 * 3600)
		} else {
			Duration::from_secs(6 * 3600)
		};
		let fresh = fs::metadata(&path)
			.and_then(|m| m.modified())
			.ok()
			.and_then(|m| m.elapsed().ok())
			.map(|e| e < max_age)
			.unwrap_or(false);
		if fresh && let Ok(ok) = validate_and_read_skin_png(&path) {
			return Ok(ok);
		}
	}

	let bytes = fetch_png_bytes(http, url)
		.await
		.or_else(|| fs::read(&path).ok())
		.ok_or_else(|| "Не удалось скачать скин (или файл не является PNG).".to_string())?;
	if bytes.len() > 2 * 1024 * 1024 {
		return Err("Файл скина не должен превышать 2 МБ.".into());
	}
	validate_skin_png_dimensions(&bytes)?;
	fs::create_dir_all(&tex_dir).map_err(|e| e.to_string())?;
	let tmp = path.with_extension("tmp");
	fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
	let _ = fs::rename(&tmp, &path);
	validate_and_read_skin_png(&path)
}

pub async fn fetch_png_as_data_url(http: &Client, url: &str) -> Option<String> {
	fetch_png_bytes(http, url)
		.await
		.map(|b| format!("data:image/png;base64,{}", BASE64.encode(b)))
}

async fn fetch_skin_and_cape(
	http: &Client,
	username: &str,
) -> (Option<Vec<u8>>, Option<Vec<u8>>, Option<String>) {
	let mut model: Option<String> = None;
	let mut tex_skin_url = String::new();
	let mut tex_cape_url = String::new();

	let cancel = CancellationToken::new();
	let enc = encode_seg(username);

	for tex_url in [
		format!("{ELY_SKINSYSTEM}/textures/{enc}?proxy=true"),
		format!("{ELY_SKINSYSTEM}/textures/{enc}"),
	] {
		if let Ok(raw) = request_text(
			http,
			&tex_url,
			Method::GET,
			None,
			None,
			Duration::from_secs(10),
			&cancel,
		)
		.await
			&& !raw.trim().is_empty()
			&& let Ok(parsed) = serde_json::from_str::<Value>(&raw)
		{
			if let Some(u) = parsed
				.get("SKIN")
				.and_then(|s| s.get("url"))
				.and_then(|v| v.as_str())
			{
				tex_skin_url = u.to_string();
			}
			if parsed
				.get("SKIN")
				.and_then(|s| s.get("metadata"))
				.and_then(|m| m.get("model"))
				.and_then(|v| v.as_str())
				== Some("slim")
			{
				model = Some("slim".into());
			} else if !tex_skin_url.is_empty() {
				model = Some("classic".into());
			}
			if let Some(u) = parsed
				.get("CAPE")
				.and_then(|c| c.get("url"))
				.and_then(|v| v.as_str())
			{
				tex_cape_url = u.to_string();
			}
			if !tex_skin_url.is_empty() {
				break;
			}
		}
	}

	let ts = SystemTime::now()
		.duration_since(UNIX_EPOCH)
		.unwrap_or_default()
		.as_millis();

	let mut skin_buf: Option<Vec<u8>> = None;
	if !tex_skin_url.is_empty() {
		let https_var = tex_skin_url.replacen("http://", "https://", 1);
		skin_buf = fetch_png_bytes(http, &https_var).await;
		if skin_buf.is_none() && https_var != tex_skin_url {
			skin_buf = fetch_png_bytes(http, &tex_skin_url).await;
		}
	}

	if skin_buf.is_none() {
		for url in [
			format!("{ELY_SKINSYSTEM}/skins/{enc}.png?t={ts}"),
			format!("{ELY_SKINSYSTEM}/skins/{enc}?t={ts}"),
			format!("http://skinsystem.ely.by/skins/{enc}.png?t={ts}"),
		] {
			if let Some(bytes) = fetch_png_bytes(http, &url).await {
				skin_buf = Some(bytes);
				break;
			}
		}
	}

	let mut cape_buf: Option<Vec<u8>> = None;
	if !tex_cape_url.is_empty() {
		let https_var = tex_cape_url.replacen("http://", "https://", 1);
		cape_buf = fetch_png_bytes(http, &https_var).await;
		if cape_buf.is_none() && https_var != tex_cape_url {
			cape_buf = fetch_png_bytes(http, &tex_cape_url).await;
		}
	}

	if cape_buf.is_none() {
		for url in [
			format!("{ELY_SKINSYSTEM}/cloaks/{enc}.png?t={ts}"),
			format!("{ELY_SKINSYSTEM}/cloaks/{enc}?t={ts}"),
			format!("http://skinsystem.ely.by/cloaks/{enc}.png?t={ts}"),
		] {
			if let Some(bytes) = fetch_png_bytes(http, &url).await {
				cape_buf = Some(bytes);
				break;
			}
		}
	}

	(skin_buf, cape_buf, model)
}

fn extract_default_skin_from_local_jars(mc_dir: &Path, model: &str) -> Option<Vec<u8>> {
	let versions_dir = mc_dir.join("versions");
	let entries = fs::read_dir(&versions_dir).ok()?;
	let candidates: &[&str] = if model == "slim" {
		&[
			"assets/minecraft/textures/entity/player/slim/alex.png",
			"assets/minecraft/textures/entity/alex.png",
		]
	} else {
		&[
			"assets/minecraft/textures/entity/player/wide/steve.png",
			"assets/minecraft/textures/entity/steve.png",
		]
	};

	for entry in entries.flatten() {
		let dir = entry.path();
		if !dir.is_dir() {
			continue;
		}
		let Some(name) = entry.file_name().to_str().map(str::to_string) else {
			continue;
		};
		let jar_path = dir.join(format!("{name}.jar"));
		if !jar_path.is_file() {
			continue;
		}
		let Ok(file) = fs::File::open(&jar_path) else {
			continue;
		};
		let Ok(mut archive) = zip::ZipArchive::new(file) else {
			continue;
		};
		for target in candidates {
			if let Ok(mut zf) = archive.by_name(target) {
				let mut buf = Vec::new();
				if zf.read_to_end(&mut buf).is_ok() && is_png_bytes(&buf) {
					return Some(buf);
				}
			}
		}
	}
	None
}

pub async fn default_skin_data_url_with_dir(
	http: &Client,
	model: &str,
	mc_dir: Option<&Path>,
) -> Option<String> {
	if let Ok(cache) = DEFAULT_SKIN_CACHE.lock()
		&& let Some(hit) = cache.get(model)
	{
		return Some(hit.clone());
	}

	let mut skin_buf: Option<Vec<u8>> = if let Some(dir) = mc_dir {
		let dir_owned = dir.to_path_buf();
		let model_owned = model.to_string();
		tokio::task::spawn_blocking(move || {
			extract_default_skin_from_local_jars(&dir_owned, &model_owned)
		})
		.await
		.ok()
		.flatten()
	} else {
		None
	};

	if skin_buf.is_none() {
		let official_url = if model == "slim" {
			OFFICIAL_ALEX_PNG_URL
		} else {
			OFFICIAL_STEVE_PNG_URL
		};
		skin_buf = fetch_png_bytes(http, official_url).await;
	}

	if skin_buf.is_none() {
		let name = if model == "slim" { "Alex" } else { "Steve" };
		let (mojang_buf, _, _) = fetch_mojang_skin_and_cape(http, name).await;
		skin_buf = mojang_buf;
	}

	let data_url = skin_buf.map(|b| format!("data:image/png;base64,{}", BASE64.encode(b)))?;
	if let Ok(mut cache) = DEFAULT_SKIN_CACHE.lock() {
		cache.insert(model.to_string(), data_url.clone());
	}
	Some(data_url)
}

#[allow(dead_code)]
pub async fn default_skin_data_url(http: &Client, model: &str) -> Option<String> {
	default_skin_data_url_with_dir(http, model, None).await
}

pub async fn get_ely_skin_info_with_dir(
	http: &Client,
	username: &str,
	preferred_model: &str,
	mc_dir: Option<&Path>,
) -> ElySkinInfo {
	let model_pref = if preferred_model == "slim" {
		"slim"
	} else {
		"classic"
	};
	let clean = username.trim();
	if clean.is_empty() {
		return ElySkinInfo {
			username: String::new(),
			skin_data_url: default_skin_data_url_with_dir(http, model_pref, mc_dir).await,
			cape_data_url: None,
			model: model_pref.into(),
			has_skin: false,
			has_cape: false,
			is_default: Some(true),
		};
	}

	let (mut skin_buf, mut cape_buf, mut detected_model) = fetch_skin_and_cape(http, clean).await;

	if skin_buf.is_none() || cape_buf.is_none() {
		let (m_skin, m_cape, m_model) = fetch_mojang_skin_and_cape(http, clean).await;
		if skin_buf.is_none() && m_skin.is_some() {
			skin_buf = m_skin;
			detected_model = m_model;
		}
		if cape_buf.is_none() {
			cape_buf = m_cape;
		}
	}
	let cape_data_url = cape_buf.map(|b| format!("data:image/png;base64,{}", BASE64.encode(b)));

	if let Some(buf) = skin_buf {
		return ElySkinInfo {
			username: clean.to_string(),
			skin_data_url: Some(format!("data:image/png;base64,{}", BASE64.encode(buf))),
			has_cape: cape_data_url.is_some(),
			cape_data_url,
			model: detected_model.unwrap_or_else(|| model_pref.into()),
			has_skin: true,
			is_default: Some(false),
		};
	}

	ElySkinInfo {
		username: clean.to_string(),
		skin_data_url: default_skin_data_url_with_dir(http, model_pref, mc_dir).await,
		has_cape: cape_data_url.is_some(),
		cape_data_url,
		model: model_pref.into(),
		has_skin: false,
		is_default: Some(true),
	}
}

pub async fn get_ely_skin_info(
	http: &Client,
	username: &str,
	preferred_model: &str,
) -> ElySkinInfo {
	get_ely_skin_info_with_dir(http, username, preferred_model, None).await
}

pub async fn upload_skin_bytes_to_ely_account(
	http: &Client,
	acc: &ElyAccount,
	png_bytes: Vec<u8>,
	model: &str,
) -> Result<ElySkinActionResult, String> {
	if png_bytes.len() > 2 * 1024 * 1024 {
		return Err("Файл скина не должен превышать 2 МБ.".into());
	}
	validate_skin_png_dimensions(&png_bytes)?;
	let model_val = if model == "slim" { "slim" } else { "" }.to_string();

	let part = Part::bytes(png_bytes)
		.file_name("skin.png")
		.mime_str("image/png")
		.map_err(|e| e.to_string())?;
	let form = Form::new().text("model", model_val).part("file", part);

	let uuid_clean: String = acc.uuid.chars().filter(|c| *c != '-').collect();
	let url = format!("{ELY_AUTHLIB_INJECTOR_API}/api/user/profile/{uuid_clean}/skin");

	match http
		.put(&url)
		.bearer_auth(&acc.access_token)
		.multipart(form)
		.timeout(Duration::from_secs(20))
		.send()
		.await
	{
		Ok(resp) if resp.status().is_success() => Ok(ElySkinActionResult {
			ok: true,
			open_web_required: None,
			message: "Скин успешно загружен в ваш профиль Ely.by.".into(),
		}),
		Ok(resp) => Ok(ElySkinActionResult {
			ok: false,
			open_web_required: Some(true),
			message: format!(
				"Сервер Ely.by вернул HTTP {} для прямой загрузки. Откройте кабинет скинов Ely.by.",
				resp.status().as_u16()
			),
		}),
		Err(_) => Ok(ElySkinActionResult {
			ok: false,
			open_web_required: Some(true),
			message: "Не удалось отправить скин напрямую. Используйте кабинет скинов Ely.by.".into(),
		}),
	}
}

pub async fn upload_skin_to_ely_account(
	http: &Client,
	acc: &ElyAccount,
	file_path: &str,
	model: &str,
) -> Result<ElySkinActionResult, String> {
	let path = Path::new(file_path);
	if !path.exists() {
		return Err("Файл скина не найден.".into());
	}
	let png_bytes = fs::read(path).map_err(|e| e.to_string())?;
	upload_skin_bytes_to_ely_account(http, acc, png_bytes, model).await
}

pub async fn upload_skin_to_ely(
	http: &Client,
	file_path: &str,
	model: &str,
) -> Result<ElySkinActionResult, String> {
	let Some(acc) = validate_or_refresh_ely(http).await else {
		return Err("Сначала войдите в аккаунт Ely.by.".into());
	};
	upload_skin_to_ely_account(http, &acc, file_path, model).await
}

pub async fn reset_skin_on_ely_account(
	http: &Client,
	acc: &ElyAccount,
) -> Result<ElySkinActionResult, String> {
	let uuid_clean: String = acc.uuid.chars().filter(|c| *c != '-').collect();
	let url = format!("{ELY_AUTHLIB_INJECTOR_API}/api/user/profile/{uuid_clean}/skin");

	match http
		.delete(&url)
		.bearer_auth(&acc.access_token)
		.timeout(Duration::from_secs(15))
		.send()
		.await
	{
		Ok(resp) if resp.status().is_success() => Ok(ElySkinActionResult {
			ok: true,
			open_web_required: None,
			message: "Скин сброшен.".into(),
		}),
		_ => Ok(ElySkinActionResult {
			ok: false,
			open_web_required: Some(true),
			message: "Сброс скина доступен в кабинете скинов Ely.by.".into(),
		}),
	}
}

pub async fn reset_skin_on_ely(http: &Client) -> Result<ElySkinActionResult, String> {
	let Some(acc) = validate_or_refresh_ely(http).await else {
		return Err("Сначала войдите в аккаунт Ely.by.".into());
	};
	reset_skin_on_ely_account(http, &acc).await
}

pub fn validate_and_read_skin_png(file_path: &Path) -> Result<PickedSkinFile, String> {
	let bytes = fs::read(file_path).map_err(|e| e.to_string())?;
	if bytes.len() > 2 * 1024 * 1024 {
		return Err("Файл скина не должен превышать 2 МБ.".into());
	}
	validate_skin_png_dimensions(&bytes)?;
	Ok(PickedSkinFile {
		file_path: file_path.to_string_lossy().into_owned(),
		file_name: file_path
			.file_name()
			.map(|s| s.to_string_lossy().into_owned())
			.unwrap_or_else(|| "skin.png".into()),
		data_url: format!("data:image/png;base64,{}", BASE64.encode(bytes)),
	})
}

pub async fn open_ely_skins_window(app: AppHandle, target_url: &str) -> Result<(), String> {
	let parsed = Url::parse(target_url).map_err(|_| "Некорректный URL.".to_string())?;
	if parsed.scheme() != "https" && parsed.scheme() != "http" {
		return Err("Разрешены только HTTP/HTTPS ссылки.".into());
	}

	if let Some(existing) = app.get_webview_window("ely-skins") {
		let _ = existing.set_focus();
		return Ok(());
	}

	let win = WebviewWindowBuilder::new(&app, "ely-skins", WebviewUrl::External(parsed))
		.title("Управление скином")
		.inner_size(1120.0, 780.0)
		.build()
		.map_err(|e| e.to_string())?;

	let (tx, rx) = oneshot::channel::<()>();
	let tx_cell = Arc::new(Mutex::new(Some(tx)));
	win.on_window_event(move |event| {
		if matches!(event, WindowEvent::Destroyed)
			&& let Ok(mut guard) = tx_cell.lock()
			&& let Some(sender) = guard.take()
		{
			let _ = sender.send(());
		}
	});

	let _ = rx.await;
	Ok(())
}

pub async fn ensure_authlib_injector(
	http: &Client,
	data_dir: &Path,
	cancel: &CancellationToken,
) -> Result<PathBuf, AppError> {
	let rt_dir = data_dir.join("runtime");
	let jar_path = rt_dir.join("authlib-injector.jar");
	if jar_path.exists() && fs::metadata(&jar_path).map(|m| m.len()).unwrap_or(0) > 10_000 {
		return Ok(jar_path);
	}

	fs::create_dir_all(&rt_dir)?;
	let mut download_url = String::new();
	let mut expected_sha256 = String::new();

	for meta_url in AUTHLIB_INJECTOR_META_URLS {
		if let Ok(info) = request_json(http, meta_url, "", Method::GET, None, cancel).await
			&& let Some(u) = info.get("download_url").and_then(|v| v.as_str())
		{
			download_url = u.to_string();
			expected_sha256 = info
				.get("checksums")
				.and_then(|c| c.get("sha256"))
				.and_then(|v| v.as_str())
				.unwrap_or("")
				.to_string();
			break;
		}
	}

	if download_url.is_empty()
		&& let Ok(gh) = request_json(
			http,
			"https://api.github.com/repos/yushijinhun/authlib-injector/releases/latest",
			"",
			Method::GET,
			None,
			cancel,
		)
		.await
		&& let Some(assets) = gh.get("assets").and_then(|v| v.as_array())
	{
		for a in assets {
			if let Some(name) = a.get("name").and_then(|v| v.as_str())
				&& name.ends_with(".jar")
				&& let Some(u) = a.get("browser_download_url").and_then(|v| v.as_str())
			{
				download_url = u.to_string();
				if let Some(digest) = a.get("digest").and_then(|v| v.as_str())
					&& let Some(hash) = digest.strip_prefix("sha256:")
				{
					expected_sha256 = hash.to_string();
				}
				break;
			}
		}
	}

	if download_url.is_empty() {
		return Err(AppError::Other(
			"Не удалось получить ссылку на authlib-injector для Ely.by.".into(),
		));
	}

	download_file(http, &download_url, &jar_path, "", cancel).await?;

	if !expected_sha256.is_empty() {
		let actual = hash_file_sync(&jar_path, HashAlgo::Sha256)?;
		if !actual.eq_ignore_ascii_case(&expected_sha256) {
			let _ = fs::remove_file(&jar_path);
			return Err(AppError::Other(
				"Контрольная сумма authlib-injector.jar не совпала.".into(),
			));
		}
	}

	Ok(jar_path)
}

async fn fetch_mojang_skin_and_cape(
	http: &Client,
	username: &str,
) -> (Option<Vec<u8>>, Option<Vec<u8>>, Option<String>) {
	let cancel = CancellationToken::new();
	let enc = encode_seg(username);

	let uuid_url = format!("https://api.mojang.com/users/profiles/minecraft/{enc}");
	let Ok(raw_prof) = request_text(
		http,
		&uuid_url,
		Method::GET,
		None,
		None,
		Duration::from_secs(8),
		&cancel,
	)
	.await
	else {
		return (None, None, None);
	};

	let Ok(prof_json) = serde_json::from_str::<Value>(&raw_prof) else {
		return (None, None, None);
	};
	let Some(uuid) = prof_json.get("id").and_then(|v| v.as_str()) else {
		return (None, None, None);
	};

	let sess_url = format!("https://sessionserver.mojang.com/session/minecraft/profile/{uuid}");
	let Ok(raw_sess) = request_text(
		http,
		&sess_url,
		Method::GET,
		None,
		None,
		Duration::from_secs(8),
		&cancel,
	)
	.await
	else {
		return (None, None, None);
	};

	let Ok(sess_json) = serde_json::from_str::<Value>(&raw_sess) else {
		return (None, None, None);
	};
	let Some(val_b64) = sess_json
		.get("properties")
		.and_then(|v| v.as_array())
		.and_then(|arr| {
			arr.iter()
				.find(|p| p.get("name").and_then(|n| n.as_str()) == Some("textures"))
				.and_then(|p| p.get("value"))
				.and_then(|v| v.as_str())
		})
	else {
		return (None, None, None);
	};

	let Ok(decoded_bytes) = BASE64.decode(val_b64) else {
		return (None, None, None);
	};
	let Ok(decoded) = serde_json::from_slice::<Value>(&decoded_bytes) else {
		return (None, None, None);
	};

	let model = if decoded
		.get("textures")
		.and_then(|t| t.get("SKIN"))
		.and_then(|s| s.get("metadata"))
		.and_then(|m| m.get("model"))
		.and_then(|v| v.as_str())
		== Some("slim")
	{
		Some("slim".into())
	} else {
		Some("classic".into())
	};

	let skin_buf = match decoded
		.get("textures")
		.and_then(|t| t.get("SKIN"))
		.and_then(|s| s.get("url"))
		.and_then(|v| v.as_str())
	{
		Some(u) => fetch_png_bytes(http, u).await,
		None => None,
	};

	let cape_buf = match decoded
		.get("textures")
		.and_then(|t| t.get("CAPE"))
		.and_then(|c| c.get("url"))
		.and_then(|v| v.as_str())
	{
		Some(u) => fetch_png_bytes(http, u).await,
		None => None,
	};

	(skin_buf, cape_buf, model)
}

pub async fn lookup_ely_profile_by_username(
	http: &Client,
	username: &str,
) -> Option<(String, String)> {
	let clean = username.trim();
	if clean.is_empty() {
		return None;
	}
	let cancel = CancellationToken::new();

	let url1 = format!(
		"{ELY_AUTHLIB_INJECTOR_API}/api/users/profiles/minecraft/{}",
		encode_seg(clean)
	);
	if let Ok(raw) = request_text(
		http,
		&url1,
		Method::GET,
		None,
		None,
		Duration::from_secs(10),
		&cancel,
	)
	.await
		&& let Ok(v) = serde_json::from_str::<Value>(&raw)
		&& let (Some(id), Some(name)) = (
			v.get("id").and_then(|x| x.as_str()),
			v.get("name").and_then(|x| x.as_str()),
		)
	{
		return Some((id.to_string(), name.to_string()));
	}

	let url2 = format!("{ELY_AUTHLIB_INJECTOR_API}/api/profiles/minecraft");
	let body = json!([clean]);
	if let Ok(v) = request_json(http, &url2, "", Method::POST, Some(&body), &cancel).await
		&& let Some(first) = v.as_array().and_then(|a| a.first())
		&& let (Some(id), Some(name)) = (
			first.get("id").and_then(|x| x.as_str()),
			first.get("name").and_then(|x| x.as_str()),
		)
	{
		return Some((id.to_string(), name.to_string()));
	}

	let url3 = format!(
		"{ELY_AUTHSERVER}/api/users/profiles/minecraft/{}",
		encode_seg(clean)
	);
	if let Ok(raw) = request_text(
		http,
		&url3,
		Method::GET,
		None,
		None,
		Duration::from_secs(10),
		&cancel,
	)
	.await
		&& let Ok(v) = serde_json::from_str::<Value>(&raw)
		&& let (Some(id), Some(name)) = (
			v.get("id").and_then(|x| x.as_str()),
			v.get("name").and_then(|x| x.as_str()),
		)
	{
		return Some((id.to_string(), name.to_string()));
	}

	None
}

#[derive(Clone)]
struct ProxyPlayerHint {
	username: String,
	ely_uuid: Option<String>,
}

struct ProxyKeys {
	priv_key: RsaPrivateKey,
	pub_pem: String,
}

#[derive(Clone)]
struct ProxyShared {
	http: Client,
	port: u16,
	keys: Arc<ProxyKeys>,
	hints: Arc<Mutex<HashMap<String, ProxyPlayerHint>>>,
	textures: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

pub struct ElyProxyManager {
	inner: Mutex<Option<(u16, oneshot::Sender<()>)>>,
	keys: Mutex<Option<Arc<ProxyKeys>>>,
	hints: Arc<Mutex<HashMap<String, ProxyPlayerHint>>>,
	textures: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

impl Default for ElyProxyManager {
	fn default() -> Self {
		Self {
			inner: Mutex::new(None),
			keys: Mutex::new(None),
			hints: Arc::new(Mutex::new(HashMap::new())),
			textures: Arc::new(Mutex::new(HashMap::new())),
		}
	}
}

impl ElyProxyManager {
	pub fn register_hint(&self, uuids: &[Option<&str>], username: &str, ely_uuid: Option<&str>) {
		let ely_clean = ely_uuid.map(|u| {
			u.chars()
				.filter(|c| *c != '-')
				.collect::<String>()
				.to_lowercase()
		});
		let Ok(mut map) = self.hints.lock() else {
			return;
		};
		for raw in uuids.iter().flatten() {
			let clean: String = raw
				.chars()
				.filter(|c| *c != '-')
				.collect::<String>()
				.to_lowercase();
			if clean.is_empty() {
				continue;
			}
			if !map.contains_key(&clean)
				&& map.len() >= MAX_PROXY_HINTS
				&& let Some(first) = map.keys().next().cloned()
			{
				map.remove(&first);
			}
			map.insert(
				clean,
				ProxyPlayerHint {
					username: username.to_string(),
					ely_uuid: ely_clean.clone(),
				},
			);
		}
	}

	pub async fn start(&self, http: &Client) -> Result<u16, String> {
		if let Ok(guard) = self.inner.lock()
			&& let Some((port, _)) = *guard
		{
			return Ok(port);
		}

		let keys = {
			let existing = self.keys.lock().ok().and_then(|g| g.clone());
			match existing {
				Some(k) => k,
				None => {
					let generated = tokio::task::spawn_blocking(
						|| -> Result<Arc<ProxyKeys>, String> {
							let priv_key =
								RsaPrivateKey::new(&mut OsRng, 2048).map_err(|e| e.to_string())?;
							let pub_key = RsaPublicKey::from(&priv_key);
							let pub_pem = pub_key
								.to_public_key_pem(LineEnding::LF)
								.map_err(|e| e.to_string())?;
							Ok(Arc::new(ProxyKeys { priv_key, pub_pem }))
						},
					)
					.await
					.map_err(|e| e.to_string())??;
					if let Ok(mut g) = self.keys.lock() {
						*g = Some(generated.clone());
					}
					generated
				}
			}
		};

		let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
			.await
			.map_err(|e| e.to_string())?;
		let port = listener.local_addr().map_err(|e| e.to_string())?.port();

		let shared = ProxyShared {
			http: http.clone(),
			port,
			keys,
			hints: self.hints.clone(),
			textures: self.textures.clone(),
		};

		let router = Router::new()
			.route("/", get(proxy_meta_handler))
			.route("/texture/{file}", get(proxy_texture_handler))
			.route(
				"/sessionserver/session/minecraft/profile/{uuid}",
				get(proxy_profile_handler),
			)
			.route(
				"/session/minecraft/profile/{uuid}",
				get(proxy_profile_handler),
			)
			.fallback(any(proxy_forward_handler))
			.with_state(shared);

		let (tx, rx) = oneshot::channel::<()>();
		tokio::spawn(async move {
			let _ = axum::serve(listener, router)
				.with_graceful_shutdown(async move {
					let _ = rx.await;
				})
				.await;
		});

		if let Ok(mut guard) = self.inner.lock() {
			*guard = Some((port, tx));
		}
		Ok(port)
	}

	pub fn stop(&self) {
		if let Ok(mut tex) = self.textures.lock() {
			tex.clear();
		}
		if let Ok(mut guard) = self.inner.lock()
			&& let Some((_, tx)) = guard.take()
		{
			let _ = tx.send(());
		}
	}
}

async fn proxy_meta_handler(AxumState(st): AxumState<ProxyShared>) -> Response {
	let body = json!({
		"meta": {
			"serverName": "Ely.by",
			"implementationName": "FractalLauncher Ely.by Proxy",
			"implementationVersion": "1.0.0",
			"feature.no_mojang_namespace": true
		},
		"skinDomains": ["127.0.0.1", "localhost", "ely.by", ".ely.by"],
		"signaturePublickey": st.keys.pub_pem
	});
	(
		StatusCode::OK,
		[(header::CONTENT_TYPE, "application/json; charset=utf-8")],
		body.to_string(),
	)
		.into_response()
}

async fn proxy_texture_handler(
	AxumState(st): AxumState<ProxyShared>,
	AxumPath(file): AxumPath<String>,
) -> Response {
	let Some(key) = file.strip_suffix(".png") else {
		return StatusCode::NOT_FOUND.into_response();
	};
	let bytes = st.textures.lock().ok().and_then(|m| m.get(key).cloned());
	match bytes {
		Some(buf) => (
			StatusCode::OK,
			[(header::CONTENT_TYPE, "image/png")],
			buf,
		)
			.into_response(),
		None => StatusCode::NOT_FOUND.into_response(),
	}
}

fn cache_texture_url(st: &ProxyShared, buf: Vec<u8>) -> String {
	let hash_hex = hex::encode(Sha256::digest(&buf));
	let key = hash_hex[..32].to_string();
	if let Ok(mut map) = st.textures.lock() {
		if !map.contains_key(&key)
			&& map.len() >= MAX_TEXTURE_CACHE
			&& let Some(first) = map.keys().next().cloned()
		{
			map.remove(&first);
		}
		map.insert(key.clone(), buf);
	}
	format!("http://127.0.0.1:{}/texture/{key}.png", st.port)
}

async fn proxy_profile_handler(
	AxumState(st): AxumState<ProxyShared>,
	AxumPath(req_uuid): AxumPath<String>,
) -> Response {
	let clean_uuid: String = req_uuid
		.chars()
		.filter(|c| *c != '-')
		.collect::<String>()
		.to_lowercase();
	let hint = st.hints.lock().ok().and_then(|m| m.get(&clean_uuid).cloned());
	let target_uuid = hint
		.as_ref()
		.and_then(|h| h.ely_uuid.as_deref())
		.unwrap_or(&clean_uuid)
		.to_string();
	let mut profile_name = hint.as_ref().map(|h| h.username.clone()).unwrap_or_default();
	let mut skin_buf: Option<Vec<u8>> = None;
	let mut cape_buf: Option<Vec<u8>> = None;
	let mut model = "classic".to_string();

	let cancel = CancellationToken::new();
	let prof_url = format!(
		"{ELY_AUTHLIB_INJECTOR_API}/sessionserver/session/minecraft/profile/{target_uuid}?unsigned=true"
	);
	if let Ok(raw) = request_text(
		&st.http,
		&prof_url,
		Method::GET,
		None,
		None,
		Duration::from_secs(10),
		&cancel,
	)
	.await
		&& let Ok(parsed) = serde_json::from_str::<Value>(&raw)
	{
		if let Some(n) = parsed.get("name").and_then(|v| v.as_str()) {
			profile_name = n.to_string();
		}
		if let Some(props) = parsed.get("properties").and_then(|v| v.as_array())
			&& let Some(val_b64) = props
				.iter()
				.find(|p| p.get("name").and_then(|n| n.as_str()) == Some("textures"))
				.and_then(|p| p.get("value"))
				.and_then(|v| v.as_str())
			&& let Ok(decoded_bytes) = BASE64.decode(val_b64)
			&& let Ok(decoded) = serde_json::from_slice::<Value>(&decoded_bytes)
		{
			if decoded
				.get("textures")
				.and_then(|t| t.get("SKIN"))
				.and_then(|s| s.get("metadata"))
				.and_then(|m| m.get("model"))
				.and_then(|v| v.as_str())
				== Some("slim")
			{
				model = "slim".into();
			}
			let skin_url = decoded
				.get("textures")
				.and_then(|t| t.get("SKIN"))
				.and_then(|s| s.get("url"))
				.and_then(|v| v.as_str())
				.map(String::from);
			let cape_url = decoded
				.get("textures")
				.and_then(|t| t.get("CAPE"))
				.and_then(|c| c.get("url"))
				.and_then(|v| v.as_str())
				.map(String::from);
			if let Some(su) = skin_url {
				let h = su.replacen("http://", "https://", 1);
				skin_buf = fetch_png_bytes(&st.http, &h).await;
				if skin_buf.is_none() && h != su {
					skin_buf = fetch_png_bytes(&st.http, &su).await;
				}
			}
			if let Some(cu) = cape_url {
				let h = cu.replacen("http://", "https://", 1);
				cape_buf = fetch_png_bytes(&st.http, &h).await;
				if cape_buf.is_none() && h != cu {
					cape_buf = fetch_png_bytes(&st.http, &cu).await;
				}
			}
		}
	}

	if (skin_buf.is_none() || cape_buf.is_none()) && !profile_name.is_empty() {
		let (s, c, m) = fetch_skin_and_cape(&st.http, &profile_name).await;
		if skin_buf.is_none() && s.is_some() {
			skin_buf = s;
			if let Some(dm) = m {
				model = dm;
			}
		}
		if c.is_some() && cape_buf.is_none() {
			cape_buf = c;
		}
	}

	if skin_buf.is_none() && cape_buf.is_none() {
		if profile_name.is_empty() {
			return StatusCode::NO_CONTENT.into_response();
		}
		let body = json!({
			"id": clean_uuid,
			"name": profile_name,
			"properties": []
		});
		return (
			StatusCode::OK,
			[(header::CONTENT_TYPE, "application/json; charset=utf-8")],
			body.to_string(),
		)
			.into_response();
	}

	let mut textures = serde_json::Map::new();
	if let Some(sb) = skin_buf {
		let u = cache_texture_url(&st, sb);
		if model == "slim" {
			textures.insert("SKIN".into(), json!({ "url": u, "metadata": { "model": "slim" } }));
		} else {
			textures.insert("SKIN".into(), json!({ "url": u }));
		}
	}
	if let Some(cb) = cape_buf {
		let u = cache_texture_url(&st, cb);
		textures.insert("CAPE".into(), json!({ "url": u }));
	}

	let now_ms = SystemTime::now()
		.duration_since(UNIX_EPOCH)
		.unwrap_or_default()
		.as_millis() as u64;
	let payload = json!({
		"timestamp": now_ms,
		"profileId": clean_uuid,
		"profileName": if profile_name.is_empty() { &clean_uuid } else { &profile_name },
		"signatureRequired": true,
		"textures": textures
	});
	let value_b64 = BASE64.encode(payload.to_string().as_bytes());
	let signing_key = SigningKey::<Sha1>::new(st.keys.priv_key.clone());
	let signature_b64 = BASE64.encode(signing_key.sign(value_b64.as_bytes()).to_bytes());

	let resp = json!({
		"id": clean_uuid,
		"name": if profile_name.is_empty() { &clean_uuid } else { &profile_name },
		"properties": [{ "name": "textures", "value": value_b64, "signature": signature_b64 }]
	});
	(
		StatusCode::OK,
		[(header::CONTENT_TYPE, "application/json; charset=utf-8")],
		resp.to_string(),
	)
		.into_response()
}

async fn proxy_forward_handler(
	AxumState(st): AxumState<ProxyShared>,
	method: AxumMethod,
	uri: Uri,
	body: Bytes,
) -> Response {
	let path_q = uri.path_and_query().map(|pq| pq.as_str()).unwrap_or("/");
	let target = format!("{ELY_AUTHLIB_INJECTOR_API}{path_q}");
	let req_method = Method::from_bytes(method.as_str().as_bytes()).unwrap_or(Method::GET);

	let mut headers = HeaderMap::new();
	headers.insert(header::ACCEPT, "application/json".parse().unwrap());
	headers.insert(header::USER_AGENT, USER_AGENT.parse().unwrap());

	let has_body_method = matches!(req_method, Method::POST | Method::PUT | Method::PATCH);
	let body_opt = if !body.is_empty() && has_body_method {
		headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
		Some(String::from_utf8_lossy(&body).into_owned())
	} else {
		None
	};

	let cancel = CancellationToken::new();
	match request_text(
		&st.http,
		&target,
		req_method,
		Some(headers),
		body_opt,
		Duration::from_secs(20),
		&cancel,
	)
	.await
	{
		Ok(text) if text.trim().is_empty() => StatusCode::NO_CONTENT.into_response(),
		Ok(text) => {
			let trimmed = text.trim_start();
			let content_type = if trimmed.starts_with('{') || trimmed.starts_with('[') {
				"application/json; charset=utf-8"
			} else {
				"text/plain; charset=utf-8"
			};
			(StatusCode::OK, [(header::CONTENT_TYPE, content_type)], text).into_response()
		}
		Err(AppError::Http { status, message }) => {
			let trimmed = message
				.split_once(": ")
				.map(|(_, r)| r)
				.unwrap_or(&message)
				.trim()
				.to_string();
			let code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);

			if trimmed.starts_with('{') || trimmed.starts_with('[') {
				(
					code,
					[(header::CONTENT_TYPE, "application/json; charset=utf-8")],
					trimmed,
				)
					.into_response()
			} else {
				let fallback_json = json!({
					"error": "ProxyUpstreamError",
					"errorMessage": trimmed
				})
				.to_string();
				(
					code,
					[(header::CONTENT_TYPE, "application/json; charset=utf-8")],
					fallback_json,
				)
					.into_response()
			}
		}
		Err(_) => {
			let fallback_json = json!({
				"error": "BadGateway",
				"errorMessage": "Upstream Ely.by server is unreachable"
			})
			.to_string();
			(
				StatusCode::BAD_GATEWAY,
				[(header::CONTENT_TYPE, "application/json; charset=utf-8")],
				fallback_json,
			)
				.into_response()
		}
	}
}