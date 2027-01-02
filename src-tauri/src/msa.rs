use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::{Query, State as AxumState};
use axum::response::{Html, IntoResponse};
use axum::routing::get;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::Utc;
use rand::RngCore;
use reqwest::{Client, Method};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::config::msa_client_id;
use crate::utils::{
	AppError, keyring_delete_json, keyring_read_json, keyring_save_json, request_json,
	request_text,
};

pub const MSA_REDIRECT_URI: &str = "http://localhost:17237/auth/callback";
pub const MSA_LOCAL_PORT: u16 = 17237;

const KEYRING_SERVICE: &str = "FractalLauncher";
const KEYRING_USER: &str = "msa_account";

const MSA_AUTHORIZE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
const MSA_TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const XBL_AUTH_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
const XSTS_AUTH_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
const MC_LOGIN_URL: &str = "https://api.minecraftservices.com/authentication/login_with_xbox";
const MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";
const MC_SKINS_URL: &str = "https://api.minecraftservices.com/minecraft/profile/skins";
const MC_CAPES_ACTIVE_URL: &str = "https://api.minecraftservices.com/minecraft/profile/capes/active";
const MC_ENTITLEMENTS_URL: &str = "https://api.minecraftservices.com/entitlements/mcstore";

const MSA_SCOPES: &str = "XboxLive.signin XboxLive.offline_access";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MsaAccount {
	pub username: String,
	pub uuid: String,
	pub access_token: String,
	pub refresh_token: String,
	pub expires_at: i64,
	pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MsaProfileSkin {
	pub id: String,
	pub state: String,
	pub url: String,
	pub variant: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub texture_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MsaProfileCape {
	pub id: String,
	pub state: String,
	pub url: String,
	pub alias: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MsaSkinInfo {
	pub username: String,
	pub uuid: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub skin_url: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub skin_variant: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub cape_url: Option<String>,
	pub has_skin: bool,
	#[serde(default)]
	pub skins: Vec<MsaProfileSkin>,
	#[serde(default)]
	pub capes: Vec<MsaProfileCape>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MsaPublicAccount {
	pub username: String,
	pub uuid: String,
	pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MsaState {
	pub logged_in: bool,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub username: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub uuid: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub updated_at: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MsaLoginUrlResult {
	pub url: String,
	pub state: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MsaLoginResult {
	pub ok: bool,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub account: Option<MsaPublicAccount>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub error: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub owns_game: Option<bool>,
}

fn html_escape(raw: &str) -> String {
	let mut out = String::with_capacity(raw.len());
	for ch in raw.chars() {
		match ch {
			'&' => out.push_str("&amp;"),
			'<' => out.push_str("&lt;"),
			'>' => out.push_str("&gt;"),
			'"' => out.push_str("&quot;"),
			'\'' => out.push_str("&#39;"),
			_ => out.push(ch),
		}
	}
	out
}

fn require_client_id() -> Result<String, AppError> {
	msa_client_id().ok_or_else(|| {
		AppError::Other(
			"MSA_CLIENT_ID не задан. Зарегистрируйте приложение в Azure и подайте заявку на https://aka.ms/mce-reviewappid."
				.into(),
		)
	})
}

fn generate_pkce() -> (String, String) {
	let mut verifier_bytes = [0u8; 32];
	rand::thread_rng().fill_bytes(&mut verifier_bytes);
	let verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
	let mut hasher = Sha256::new();
	hasher.update(verifier.as_bytes());
	let challenge = URL_SAFE_NO_PAD.encode(hasher.finalize());
	(verifier, challenge)
}

fn generate_state() -> String {
	let mut buf = [0u8; 16];
	rand::thread_rng().fill_bytes(&mut buf);
	URL_SAFE_NO_PAD.encode(buf)
}

pub fn read_msa_account() -> Option<MsaAccount> {
	let parsed: MsaAccount = keyring_read_json(KEYRING_SERVICE, KEYRING_USER)?;
	if parsed.access_token.is_empty() || parsed.uuid.is_empty() || parsed.username.is_empty() {
		return None;
	}
	Some(parsed)
}

pub fn save_msa_account(account: &MsaAccount) -> Result<(), String> {
	keyring_save_json(KEYRING_SERVICE, KEYRING_USER, account)
}

pub fn delete_msa_account() {
	keyring_delete_json(KEYRING_SERVICE, KEYRING_USER);
}

pub fn get_msa_state() -> MsaState {
	match read_msa_account() {
		Some(acc) => MsaState {
			logged_in: true,
			username: Some(acc.username),
			uuid: Some(acc.uuid),
			updated_at: Some(acc.updated_at),
			expires_at: Some(acc.expires_at),
		},
		None => MsaState {
			logged_in: false,
			username: None,
			uuid: None,
			updated_at: None,
			expires_at: None,
		},
	}
}

pub fn build_msa_login_url() -> Result<(String, String, String), String> {
	let client_id = require_client_id().map_err(|e| e.to_string())?;
	let (verifier, challenge) = generate_pkce();
	let state = generate_state();
	let url = format!(
		"{}?client_id={}&response_type=code&redirect_uri={}&scope={}&prompt=select_account&code_challenge={}&code_challenge_method=S256&state={}",
		MSA_AUTHORIZE_URL,
		urlencoding::encode(&client_id),
		urlencoding::encode(MSA_REDIRECT_URI),
		urlencoding::encode(MSA_SCOPES),
		urlencoding::encode(&challenge),
		urlencoding::encode(&state),
	);
	Ok((url, state, verifier))
}

pub async fn upload_msa_skin_bytes_for_token(
	http: &Client,
	access_token: &str,
	bytes: Vec<u8>,
	variant: &str,
) -> Result<(), String> {
	if bytes.len() > 2 * 1024 * 1024 {
		return Err("Файл скина не должен превышать 2 МБ.".into());
	}
	let form = reqwest::multipart::Form::new()
		.text("variant", variant.to_string())
		.part(
			"file",
			reqwest::multipart::Part::bytes(bytes)
				.file_name("skin.png")
				.mime_str("image/png")
				.map_err(|e| e.to_string())?,
		);
	let resp = http
		.post(MC_SKINS_URL)
		.bearer_auth(access_token)
		.multipart(form)
		.timeout(Duration::from_secs(30))
		.send()
		.await
		.map_err(|e| e.to_string())?;
	if !resp.status().is_success() {
		let status = resp.status().as_u16();
		let body = resp.text().await.unwrap_or_default();
		return Err(format!("Minecraft API вернул HTTP {status}: {body}"));
	}
	Ok(())
}

pub async fn set_msa_skin_by_url_for_token(
	http: &Client,
	access_token: &str,
	skin_url: &str,
	variant: &str,
) -> Result<(), String> {
	let body = json!({
		"variant": if variant.eq_ignore_ascii_case("slim") { "slim" } else { "classic" },
		"url": skin_url
	});
	let resp = http
		.post(MC_SKINS_URL)
		.bearer_auth(access_token)
		.json(&body)
		.timeout(Duration::from_secs(20))
		.send()
		.await
		.map_err(|e| e.to_string())?;
	if !resp.status().is_success() {
		let status = resp.status().as_u16();
		let body = resp.text().await.unwrap_or_default();
		return Err(format!("Minecraft API вернул HTTP {status}: {body}"));
	}
	Ok(())
}

pub async fn set_msa_active_cape_for_token(
	http: &Client,
	access_token: &str,
	cape_id: &str,
) -> Result<(), String> {
	let resp = http
		.put(MC_CAPES_ACTIVE_URL)
		.bearer_auth(access_token)
		.json(&json!({ "capeId": cape_id }))
		.timeout(Duration::from_secs(20))
		.send()
		.await
		.map_err(|e| e.to_string())?;
	if !resp.status().is_success() {
		let status = resp.status().as_u16();
		let body = resp.text().await.unwrap_or_default();
		return Err(format!("Minecraft API вернул HTTP {status}: {body}"));
	}
	Ok(())
}

pub async fn hide_msa_cape_for_token(http: &Client, access_token: &str) -> Result<(), String> {
	let resp = http
		.delete(MC_CAPES_ACTIVE_URL)
		.bearer_auth(access_token)
		.timeout(Duration::from_secs(20))
		.send()
		.await
		.map_err(|e| e.to_string())?;
	if !resp.status().is_success() {
		let status = resp.status().as_u16();
		let body = resp.text().await.unwrap_or_default();
		return Err(format!("Minecraft API вернул HTTP {status}: {body}"));
	}
	Ok(())
}

#[derive(Clone)]
struct CbShared {
	expected_state: String,
	tx: Arc<Mutex<Option<oneshot::Sender<Result<String, String>>>>>,
}

async fn cb_handler(
	AxumState(shared): AxumState<CbShared>,
	Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
	if let Some(err) = params.get("error") {
		let desc = params.get("error_description").cloned().unwrap_or_default();
		let error_msg = format!("{err}: {desc}");
		if let Ok(mut guard) = shared.tx.lock()
			&& let Some(sender) = guard.take()
		{
			let _ = sender.send(Err(error_msg.clone()));
		}
		return Html(CALLBACK_ERROR_HTML.replace("{ERROR}", &html_escape(&error_msg)));
	}
	let code = params.get("code").cloned().unwrap_or_default();
	let state = params.get("state").cloned().unwrap_or_default();
	if state != shared.expected_state || code.is_empty() {
		let error_msg = "Неверный state или отсутствует code.".to_string();
		if let Ok(mut guard) = shared.tx.lock()
			&& let Some(sender) = guard.take()
		{
			let _ = sender.send(Err(error_msg.clone()));
		}
		return Html(CALLBACK_ERROR_HTML.replace("{ERROR}", &html_escape(&error_msg)));
	}
	if let Ok(mut guard) = shared.tx.lock()
		&& let Some(sender) = guard.take()
	{
		let _ = sender.send(Ok(code));
	}
	Html(CALLBACK_OK_HTML.to_string())
}

const CALLBACK_OK_HTML: &str = r#"<!doctype html><html><head><meta charset="utf-8"><title>Fractal Launcher</title>
<style>body{margin:0;font-family:system-ui;background:#080a13;color:#f1f3fb;display:grid;place-items:center;height:100vh}
.box{text-align:center;padding:40px;border:1px solid #ffffff1a;border-radius:16px;background:#101425}
.ok{color:#3fd695;font-size:42px;margin-bottom:12px}</style></head>
<body><div class="box"><div class="ok">✓</div><h2>Авторизация успешна</h2>
<p>Можете закрыть эту вкладку и вернуться в лаунчер.</p></div></body></html>"#;

const CALLBACK_ERROR_HTML: &str = r#"<!doctype html><html><head><meta charset="utf-8"><title>Fractal Launcher</title>
<style>body{margin:0;font-family:system-ui;background:#080a13;color:#f1f3fb;display:grid;place-items:center;height:100vh}
.box{text-align:center;padding:40px;border:1px solid #ff2e4e44;border-radius:16px;background:#101425}
.err{color:#ff2e4e;font-size:42px;margin-bottom:12px}</style></head>
<body><div class="box"><div class="err">✕</div><h2>Ошибка авторизации</h2>
<p>{ERROR}</p></div></body></html>"#;

pub async fn start_msa_callback_server() -> Result<
	(
		String,
		String,
		String,
		oneshot::Receiver<Result<String, String>>,
		oneshot::Sender<()>,
	),
	String,
> {
	let (url, state, verifier) = build_msa_login_url()?;
	let (tx, rx) = oneshot::channel::<Result<String, String>>();
	let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

	let shared = CbShared {
		expected_state: state.clone(),
		tx: Arc::new(Mutex::new(Some(tx))),
	};

	let app = Router::new()
		.route("/auth/callback", get(cb_handler))
		.with_state(shared);

	let addr: SocketAddr = ([127, 0, 0, 1], MSA_LOCAL_PORT).into();
	let listener = tokio::net::TcpListener::bind(addr).await.map_err(|e| {
		format!("Не удалось занять порт {MSA_LOCAL_PORT}: {e}. Закройте другие приложения или измените порт.")
	})?;

	tokio::spawn(async move {
		let _ = axum::serve(listener, app)
			.with_graceful_shutdown(async {
				let _ = shutdown_rx.await;
			})
			.await;
	});

	Ok((url, state, verifier, rx, shutdown_tx))
}

async fn exchange_code_for_tokens(
	http: &Client,
	code: &str,
	verifier: &str,
) -> Result<(String, String, i64), AppError> {
	let client_id = require_client_id()?;
	let body = format!(
		"client_id={}&grant_type=authorization_code&code={}&redirect_uri={}&code_verifier={}",
		urlencoding::encode(&client_id),
		urlencoding::encode(code),
		urlencoding::encode(MSA_REDIRECT_URI),
		urlencoding::encode(verifier),
	);
	let resp = http
		.post(MSA_TOKEN_URL)
		.header(
			reqwest::header::CONTENT_TYPE,
			"application/x-www-form-urlencoded",
		)
		.body(body)
		.timeout(Duration::from_secs(30))
		.send()
		.await
		.map_err(|e| AppError::Other(format!("Сеть OAuth: {e}")))?;
	let status = resp.status();
	let text = resp.text().await.unwrap_or_default();
	if !status.is_success() {
		return Err(AppError::Other(format!(
			"OAuth HTTP {}: {text}",
			status.as_u16()
		)));
	}
	let v: Value = serde_json::from_str(&text)
		.map_err(|_| AppError::Other("Некорректный ответ от Microsoft OAuth.".into()))?;
	let access = v
		.get("access_token")
		.and_then(|x| x.as_str())
		.unwrap_or("")
		.to_string();
	let refresh = v
		.get("refresh_token")
		.and_then(|x| x.as_str())
		.unwrap_or("")
		.to_string();
	let expires_in = v.get("expires_in").and_then(|x| x.as_u64()).unwrap_or(3600);
	let expires_at = Utc::now().timestamp() + expires_in as i64 - 60;
	if access.is_empty() {
		return Err(AppError::Other(
			"Microsoft не вернул access_token.".into(),
		));
	}
	Ok((access, refresh, expires_at))
}

async fn refresh_msa_tokens(
	http: &Client,
	refresh_token: &str,
) -> Result<(String, String, i64), AppError> {
	let client_id = require_client_id()?;
	let body = format!(
		"client_id={}&grant_type=refresh_token&refresh_token={}&scope={}",
		urlencoding::encode(&client_id),
		urlencoding::encode(refresh_token),
		urlencoding::encode(MSA_SCOPES),
	);
	let cancel = CancellationToken::new();
	let mut h = reqwest::header::HeaderMap::new();
	h.insert(
		reqwest::header::CONTENT_TYPE,
		"application/x-www-form-urlencoded".parse().unwrap(),
	);
	let text = request_text(
		http,
		MSA_TOKEN_URL,
		Method::POST,
		Some(h),
		Some(body),
		Duration::from_secs(30),
		&cancel,
	)
	.await?;
	let v: Value = serde_json::from_str(&text)
		.map_err(|_| AppError::Other("Некорректный ответ refresh.".into()))?;
	let access = v
		.get("access_token")
		.and_then(|x| x.as_str())
		.unwrap_or("")
		.to_string();
	let refresh = v
		.get("refresh_token")
		.and_then(|x| x.as_str())
		.map(String::from)
		.unwrap_or_else(|| refresh_token.to_string());
	let expires_in = v.get("expires_in").and_then(|x| x.as_u64()).unwrap_or(3600);
	let expires_at = Utc::now().timestamp() + expires_in as i64 - 60;
	if access.is_empty() {
		return Err(AppError::Other(
			"Microsoft не вернул access_token при refresh.".into(),
		));
	}
	Ok((access, refresh, expires_at))
}

async fn get_xbl_token(http: &Client, msa_access: &str) -> Result<(String, String), AppError> {
	let body = json!({
		"Properties": {
			"AuthMethod": "RPS",
			"SiteName": "user.auth.xboxlive.com",
			"RpsTicket": format!("d={msa_access}")
		},
		"RelyingParty": "http://auth.xboxlive.com",
		"TokenType": "JWT"
	});

	let resp = http
		.post(XBL_AUTH_URL)
		.header(reqwest::header::CONTENT_TYPE, "application/json")
		.header("x-xbl-contract-version", "1")
		.header(reqwest::header::ACCEPT, "application/json")
		.json(&body)
		.timeout(Duration::from_secs(30))
		.send()
		.await
		.map_err(|e| AppError::Other(format!("Сеть Xbox Live: {e}")))?;

	let status = resp.status();
	let text = resp.text().await.unwrap_or_default();
	if !status.is_success() {
		return Err(AppError::Other(format!(
			"Xbox Live HTTP {}: {text}",
			status.as_u16()
		)));
	}

	let res: Value = serde_json::from_str(&text)
		.map_err(|_| AppError::Other("Некорректный ответ Xbox Live.".into()))?;

	let token = res
		.get("Token")
		.and_then(|x| x.as_str())
		.unwrap_or("")
		.to_string();
	let xui = res
		.get("DisplayClaims")
		.and_then(|d| d.get("xui"))
		.and_then(|x| x.as_array())
		.and_then(|a| a.first());
	let uhs = xui
		.and_then(|x| x.get("uhs"))
		.and_then(|v| v.as_str())
		.unwrap_or("")
		.to_string();

	if token.is_empty() || uhs.is_empty() {
		return Err(AppError::Other(
			"Не удалось получить Xbox Live token.".into(),
		));
	}
	Ok((token, uhs))
}

async fn get_xsts_token(http: &Client, xbl_token: &str) -> Result<String, AppError> {
	let body = json!({
		"Properties": {
			"SandboxId": "RETAIL",
			"UserTokens": [xbl_token]
		},
		"RelyingParty": "rp://api.minecraftservices.com/",
		"TokenType": "JWT"
	});

	let resp = http
		.post(XSTS_AUTH_URL)
		.header(reqwest::header::CONTENT_TYPE, "application/json")
		.header("x-xbl-contract-version", "1")
		.header(reqwest::header::ACCEPT, "application/json")
		.json(&body)
		.timeout(Duration::from_secs(30))
		.send()
		.await
		.map_err(|e| AppError::Other(format!("Сеть XSTS: {e}")))?;

	let status = resp.status();
	let text = resp.text().await.unwrap_or_default();

	if status.as_u16() == 401 {
		let detail = serde_json::from_str::<Value>(&text)
			.ok()
			.and_then(|v| v.get("XErr").and_then(|x| x.as_u64()))
			.map(|xerr| match xerr {
				2148916233 => "аккаунт не имеет профиля Xbox (нужно создать).",
				2148916235 => "аккаунт из региона, где Xbox Live недоступен.",
				2148916236 | 2148916237 => {
					"требуется подтверждение совершеннолетия (взрослый аккаунт)."
				}
				2148916238 => "детский аккаунт — нужно добавить в семейную группу.",
				_ => "неизвестная ошибка Xbox Live.",
			})
			.unwrap_or("неизвестная ошибка Xbox Live.");
		return Err(AppError::Other(format!(
			"XSTS отклонил запрос: {detail} ({text})"
		)));
	}

	if !status.is_success() {
		return Err(AppError::Other(format!(
			"XSTS HTTP {}: {text}",
			status.as_u16()
		)));
	}

	let v: Value = serde_json::from_str(&text)
		.map_err(|_| AppError::Other("Некорректный ответ XSTS.".into()))?;
	let token = v
		.get("Token")
		.and_then(|x| x.as_str())
		.unwrap_or("")
		.to_string();
	if token.is_empty() {
		return Err(AppError::Other("Пустой XSTS token.".into()));
	}
	Ok(token)
}

async fn get_minecraft_token(
	http: &Client,
	uhs: &str,
	xsts_token: &str,
) -> Result<(String, i64), AppError> {
	let body = json!({
		"identityToken": format!("XBL3.0 x={uhs};{xsts_token}")
	});
	let cancel = CancellationToken::new();
	let res = request_json(http, MC_LOGIN_URL, "", Method::POST, Some(&body), &cancel).await?;
	let access = res
		.get("access_token")
		.and_then(|x| x.as_str())
		.unwrap_or("")
		.to_string();
	let expires_in = res
		.get("expires_in")
		.and_then(|x| x.as_u64())
		.unwrap_or(86400);
	if access.is_empty() {
		return Err(AppError::Other(
			"Minecraft не вернул access_token.".into(),
		));
	}
	Ok((access, Utc::now().timestamp() + expires_in as i64 - 60))
}

async fn check_game_ownership(http: &Client, mc_token: &str) -> Result<bool, AppError> {
	let cancel = CancellationToken::new();
	let mut headers = reqwest::header::HeaderMap::new();
	headers.insert(
		reqwest::header::AUTHORIZATION,
		format!("Bearer {mc_token}").parse().unwrap(),
	);
	match request_text(
		http,
		MC_ENTITLEMENTS_URL,
		Method::GET,
		Some(headers),
		None,
		Duration::from_secs(20),
		&cancel,
	)
	.await
	{
		Ok(text) => {
			let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
			let items = v
				.get("items")
				.and_then(|x| x.as_array())
				.cloned()
				.unwrap_or_default();
			let has_game = items.iter().any(|i| {
				let name = i.get("name").and_then(|x| x.as_str()).unwrap_or("");
				let sig = i.get("signature").and_then(|x| x.as_str()).unwrap_or("");
				name == "product_minecraft" || name == "game_minecraft" || !sig.is_empty()
			});
			Ok(has_game)
		}
		Err(_) => Ok(false),
	}
}

async fn get_minecraft_profile(http: &Client, mc_token: &str) -> Result<(String, String), AppError> {
	let cancel = CancellationToken::new();
	let mut headers = reqwest::header::HeaderMap::new();
	headers.insert(
		reqwest::header::AUTHORIZATION,
		format!("Bearer {mc_token}").parse().unwrap(),
	);
	let text = request_text(
		http,
		MC_PROFILE_URL,
		Method::GET,
		Some(headers),
		None,
		Duration::from_secs(20),
		&cancel,
	)
	.await?;
	let v: Value = serde_json::from_str(&text)
		.map_err(|_| AppError::Other("Некорректный ответ профиля.".into()))?;
	if let Some(err) = v.get("error").and_then(|x| x.as_str()) {
		let msg = v.get("errorMessage").and_then(|x| x.as_str()).unwrap_or(err);
		if msg.contains("NotFound") || msg.contains("profile") {
			return Err(AppError::Other(
				"У этого аккаунта нет профиля Minecraft. Возможно, игра не куплена.".into(),
			));
		}
		return Err(AppError::Other(msg.to_string()));
	}
	let name = v
		.get("name")
		.and_then(|x| x.as_str())
		.unwrap_or("")
		.to_string();
	let id = v
		.get("id")
		.and_then(|x| x.as_str())
		.unwrap_or("")
		.to_string();
	if name.is_empty() || id.is_empty() {
		return Err(AppError::Other("Пустой профиль Minecraft.".into()));
	}
	Ok((name, format_uuid_with_hyphens(&id)))
}

fn format_uuid_with_hyphens(raw: &str) -> String {
	let clean: String = raw.chars().filter(|c| *c != '-').collect();
	if clean.len() != 32 {
		return raw.to_string();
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

pub async fn begin_msa_login(_http: &Client) -> Result<MsaLoginUrlResult, String> {
	let (url, state, _verifier) = build_msa_login_url()?;
	Ok(MsaLoginUrlResult { url, state })
}

pub async fn complete_msa_login_raw(
	http: &Client,
	code: &str,
	verifier: &str,
) -> Result<(MsaAccount, bool), String> {
	let (msa_access, msa_refresh, _msa_expires) = exchange_code_for_tokens(http, code, verifier)
		.await
		.map_err(|e| format!("Ошибка обмена кода: {e}"))?;
	let (xbl_token, uhs) = get_xbl_token(http, &msa_access)
		.await
		.map_err(|e| format!("Xbox Live: {e}"))?;
	let xsts_token = get_xsts_token(http, &xbl_token)
		.await
		.map_err(|e| format!("XSTS: {e}"))?;
	let (mc_token, mc_expires) = get_minecraft_token(http, &uhs, &xsts_token)
		.await
		.map_err(|e| format!("Minecraft auth: {e}"))?;
	let owns_game = check_game_ownership(http, &mc_token).await.unwrap_or(false);
	let (username, uuid) = get_minecraft_profile(http, &mc_token)
		.await
		.map_err(|e| format!("Профиль: {e}"))?;
	let acc = MsaAccount {
		username,
		uuid,
		access_token: mc_token,
		refresh_token: msa_refresh,
		expires_at: mc_expires,
		updated_at: Utc::now().to_rfc3339(),
	};
	Ok((acc, owns_game))
}

pub async fn complete_msa_login(
	http: &Client,
	code: &str,
	verifier: &str,
) -> Result<MsaLoginResult, String> {
	let (acc, owns_game) = complete_msa_login_raw(http, code, verifier).await?;
	save_msa_account(&acc).map_err(|e| format!("Не удалось сохранить сессию: {e}"))?;
	Ok(MsaLoginResult {
		ok: true,
		account: Some(MsaPublicAccount {
			username: acc.username,
			uuid: acc.uuid,
			updated_at: acc.updated_at,
		}),
		error: None,
		owns_game: Some(owns_game),
	})
}

pub async fn validate_or_refresh_msa_account(http: &Client, acc: MsaAccount) -> Option<MsaAccount> {
	let now = Utc::now().timestamp();
	if acc.expires_at > now + 60 {
		return Some(acc);
	}
	let (new_access, new_refresh, _) = refresh_msa_tokens(http, &acc.refresh_token).await.ok()?;
	let (xbl, uhs) = get_xbl_token(http, &new_access).await.ok()?;
	let xsts = get_xsts_token(http, &xbl).await.ok()?;
	let (mc_token, mc_expires) = get_minecraft_token(http, &uhs, &xsts).await.ok()?;
	Some(MsaAccount {
		username: acc.username,
		uuid: acc.uuid,
		access_token: mc_token,
		refresh_token: new_refresh,
		expires_at: mc_expires,
		updated_at: Utc::now().to_rfc3339(),
	})
}

#[allow(dead_code)]
pub async fn validate_or_refresh_msa(http: &Client) -> Option<MsaAccount> {
	let acc = read_msa_account()?;
	let next = validate_or_refresh_msa_account(http, acc).await?;
	let _ = save_msa_account(&next);
	Some(next)
}

pub async fn logout_msa(_http: &Client) {
	delete_msa_account();
}

pub async fn get_msa_skin_info_for_token(
	http: &Client,
	acc: &MsaAccount,
) -> Result<MsaSkinInfo, String> {
	let cancel = CancellationToken::new();
	let mut headers = reqwest::header::HeaderMap::new();
	headers.insert(
		reqwest::header::AUTHORIZATION,
		format!("Bearer {}", acc.access_token).parse().unwrap(),
	);
	let text = request_text(
		http,
		MC_PROFILE_URL,
		Method::GET,
		Some(headers),
		None,
		Duration::from_secs(20),
		&cancel,
	)
	.await
	.map_err(|e| e.to_string())?;

	let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);

	let skins: Vec<MsaProfileSkin> = v
		.get("skins")
		.and_then(|x| x.as_array())
		.map(|arr| {
			arr.iter()
				.filter_map(|s| {
					let url = s.get("url")?.as_str()?.replacen("http://", "https://", 1);
					Some(MsaProfileSkin {
						id: s.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string(),
						state: s
							.get("state")
							.and_then(|x| x.as_str())
							.unwrap_or("INACTIVE")
							.to_string(),
						url,
						variant: s
							.get("variant")
							.and_then(|x| x.as_str())
							.unwrap_or("CLASSIC")
							.to_string(),
						texture_key: s
							.get("textureKey")
							.and_then(|x| x.as_str())
							.map(String::from),
					})
				})
				.collect()
		})
		.unwrap_or_default();

	let active_skin = skins
		.iter()
		.find(|s| s.state.eq_ignore_ascii_case("ACTIVE"))
		.or_else(|| skins.first());

	let capes: Vec<MsaProfileCape> = v
		.get("capes")
		.and_then(|x| x.as_array())
		.map(|arr| {
			arr.iter()
				.filter_map(|c| {
					let url = c.get("url")?.as_str()?.replacen("http://", "https://", 1);
					Some(MsaProfileCape {
						id: c.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string(),
						state: c
							.get("state")
							.and_then(|x| x.as_str())
							.unwrap_or("INACTIVE")
							.to_string(),
						url,
						alias: c
							.get("alias")
							.and_then(|x| x.as_str())
							.unwrap_or("Cape")
							.to_string(),
					})
				})
				.collect()
		})
		.unwrap_or_default();

	let active_cape = capes
		.iter()
		.find(|c| c.state.eq_ignore_ascii_case("ACTIVE"));

	Ok(MsaSkinInfo {
		username: acc.username.clone(),
		uuid: acc.uuid.clone(),
		skin_url: active_skin.map(|s| s.url.clone()),
		skin_variant: active_skin.map(|s| s.variant.clone()),
		cape_url: active_cape.map(|c| c.url.clone()),
		has_skin: active_skin.is_some(),
		skins,
		capes,
	})
}

pub async fn get_msa_skin_info(http: &Client) -> Result<MsaSkinInfo, String> {
	let acc = validate_or_refresh_msa(http)
		.await
		.ok_or_else(|| "Сначала войдите через Microsoft.".to_string())?;
	get_msa_skin_info_for_token(http, &acc).await
}

pub async fn upload_msa_skin_for_token(
	http: &Client,
	access_token: &str,
	file_path: &str,
	variant: &str,
) -> Result<(), String> {
	let bytes = tokio::fs::read(file_path).await.map_err(|e| e.to_string())?;
	upload_msa_skin_bytes_for_token(http, access_token, bytes, variant).await
}

pub async fn upload_msa_skin(http: &Client, file_path: &str, variant: &str) -> Result<(), String> {
	let acc = validate_or_refresh_msa(http)
		.await
		.ok_or_else(|| "Сначала войдите через Microsoft.".to_string())?;
	upload_msa_skin_for_token(http, &acc.access_token, file_path, variant).await
}