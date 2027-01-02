use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::{
	Arc, Mutex,
	atomic::{AtomicU64, AtomicUsize, Ordering},
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use keyring::Entry;
use md5::Md5;
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue, LOCATION};
use reqwest::{Client, Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use tokio::io::AsyncWriteExt;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use url::Url;

pub const MAX_REDIRECTS: usize = 8;
pub const HASH_CHUNK_SIZE: usize = 64 * 1024;
pub const USER_AGENT: &str = concat!(
	"FractalLauncher/",
	env!("CARGO_PKG_VERSION"),
	" (https://github.com/CatCosYT/FractalLauncher; catcosyt@gmail.com)"
);

const KEYRING_CHUNK_UTF16_LIMIT: usize = 1000;
static TMP_FILE_SEQ: AtomicU64 = AtomicU64::new(1);

fn unique_temp_path(dest: &Path, tag: &str) -> PathBuf {
	let seq = TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
	let stamp = SystemTime::now()
		.duration_since(UNIX_EPOCH)
		.unwrap_or_default()
		.as_millis();
	let mut os = dest.as_os_str().to_owned();
	os.push(format!(".{tag}-{}-{stamp}-{seq}", std::process::id()));
	PathBuf::from(os)
}

pub fn atomic_write_string(path: &Path, contents: &str, make_backup: bool) -> Result<(), String> {
	if let Some(parent) = path.parent() {
		fs::create_dir_all(parent).map_err(|e| e.to_string())?;
	}
	let tmp = unique_temp_path(path, "tmp");
	fs::write(&tmp, contents).map_err(|e| e.to_string())?;
	if make_backup && path.exists() {
		let _ = fs::copy(path, path.with_extension("bak"));
	}
	if let Err(e) = fs::rename(&tmp, path) {
		let _ = fs::remove_file(path);
		if let Err(e2) = fs::rename(&tmp, path) {
			let _ = fs::remove_file(&tmp);
			return Err(format!("{e} / {e2}"));
		}
	}
	Ok(())
}

#[derive(Serialize, Deserialize)]
struct KeyringChunkManifest {
	#[serde(rename = "__keyringChunks")]
	chunks: usize,
}

fn keyring_chunk_key(key: &str, idx: usize) -> String {
	format!("{key}:chunk:{idx}")
}

fn split_utf16_safe(s: &str, max_utf16_units: usize) -> Vec<String> {
	let mut chunks = Vec::new();
	let mut cur = String::new();
	let mut units = 0usize;
	for ch in s.chars() {
		let u = ch.len_utf16();
		if units + u > max_utf16_units && !cur.is_empty() {
			chunks.push(std::mem::take(&mut cur));
			units = 0;
		}
		cur.push(ch);
		units += u;
	}
	if !cur.is_empty() {
		chunks.push(cur);
	}
	chunks
}

fn read_keyring_chunk_count(service: &str, key: &str) -> usize {
	Entry::new(service, key)
		.ok()
		.and_then(|e| e.get_password().ok())
		.and_then(|raw| serde_json::from_str::<KeyringChunkManifest>(&raw).ok())
		.map(|m| m.chunks)
		.unwrap_or(0)
}

fn delete_keyring_chunks(service: &str, key: &str, from: usize, to: usize) {
	for i in from..to {
		if let Ok(e) = Entry::new(service, &keyring_chunk_key(key, i)) {
			let _ = e.delete_credential();
		}
	}
}

pub fn keyring_read_json<T: for<'de> Deserialize<'de>>(service: &str, key: &str) -> Option<T> {
	let raw = Entry::new(service, key).ok()?.get_password().ok()?;
	if let Ok(manifest) = serde_json::from_str::<KeyringChunkManifest>(&raw) {
		if manifest.chunks == 0 || manifest.chunks > 64 {
			return None;
		}
		let mut assembled = String::new();
		for i in 0..manifest.chunks {
			let part = Entry::new(service, &keyring_chunk_key(key, i))
				.ok()?
				.get_password()
				.ok()?;
			assembled.push_str(&part);
		}
		return serde_json::from_str(&assembled).ok();
	}
	serde_json::from_str(&raw).ok()
}

pub fn keyring_save_json<T: Serialize>(service: &str, key: &str, value: &T) -> Result<(), String> {
	let raw = serde_json::to_string(value).map_err(|e| e.to_string())?;
	let prev_chunks = read_keyring_chunk_count(service, key);

	if raw.encode_utf16().count() <= KEYRING_CHUNK_UTF16_LIMIT {
		let entry = Entry::new(service, key).map_err(|e| e.to_string())?;
		entry.set_password(&raw).map_err(|e| e.to_string())?;
		delete_keyring_chunks(service, key, 0, prev_chunks);
		return Ok(());
	}

	let chunks = split_utf16_safe(&raw, KEYRING_CHUNK_UTF16_LIMIT);
	for (i, chunk) in chunks.iter().enumerate() {
		let entry = Entry::new(service, &keyring_chunk_key(key, i)).map_err(|e| e.to_string())?;
		if let Err(e) = entry.set_password(chunk) {
			if prev_chunks == 0 {
				delete_keyring_chunks(service, key, 0, i);
			}
			return Err(e.to_string());
		}
	}

	let manifest = serde_json::to_string(&KeyringChunkManifest {
		chunks: chunks.len(),
	})
	.map_err(|e| e.to_string())?;
	let main_entry = Entry::new(service, key).map_err(|e| e.to_string())?;
	main_entry.set_password(&manifest).map_err(|e| e.to_string())?;

	if prev_chunks > chunks.len() {
		delete_keyring_chunks(service, key, chunks.len(), prev_chunks);
	}
	Ok(())
}

pub fn keyring_delete_json(service: &str, key: &str) {
	let prev_chunks = read_keyring_chunk_count(service, key);
	if let Ok(entry) = Entry::new(service, key) {
		let _ = entry.delete_credential();
	}
	delete_keyring_chunks(service, key, 0, prev_chunks);
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurseForgeHash {
	pub value: String,
	pub algo: i32,
}

#[derive(Debug, Clone, Copy)]
pub enum HashAlgo {
	Sha1,
	Sha256,
	Sha512,
	Md5,
}

#[derive(Debug, Clone)]
pub enum AppError {
	Http { status: u16, message: String },
	Cancelled,
	Other(String),
}

impl AppError {
	pub fn is_cancelled(&self) -> bool {
		matches!(self, AppError::Cancelled)
	}

	pub fn is_forbidden(&self) -> bool {
		matches!(self, AppError::Http { status: 403 | 451, .. })
	}
}

impl std::fmt::Display for AppError {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			AppError::Http { message, .. } => write!(f, "{message}"),
			AppError::Cancelled => write!(f, "Загрузка отменена пользователем."),
			AppError::Other(msg) => write!(f, "{msg}"),
		}
	}
}

impl From<String> for AppError {
	fn from(s: String) -> Self {
		AppError::Other(s)
	}
}

impl From<&str> for AppError {
	fn from(s: &str) -> Self {
		AppError::Other(s.to_string())
	}
}

impl From<std::io::Error> for AppError {
	fn from(e: std::io::Error) -> Self {
		AppError::Other(e.to_string())
	}
}

impl From<AppError> for String {
	fn from(e: AppError) -> Self {
		e.to_string()
	}
}

#[derive(Default)]
pub struct CancelRegistry {
	active: Mutex<HashMap<String, CancellationToken>>,
	pending: Mutex<HashSet<String>>,
}

impl CancelRegistry {
	pub fn register(&self, task_id: Option<&str>) -> CancellationToken {
		let token = CancellationToken::new();
		if let Some(id) = task_id.filter(|s| !s.is_empty()) {
			let pre_cancelled = self
				.pending
				.lock()
				.ok()
				.map(|mut p| p.remove(id))
				.unwrap_or(false);
			if pre_cancelled {
				token.cancel();
			}
			if let Ok(mut map) = self.active.lock() {
				map.insert(id.to_string(), token.clone());
			}
		}
		token
	}

	pub fn remove(&self, task_id: Option<&str>) {
		if let Some(id) = task_id.filter(|s| !s.is_empty())
			&& let Ok(mut map) = self.active.lock()
		{
			map.remove(id);
		}
	}

	pub fn cancel(&self, task_id: &str) -> bool {
		if task_id.is_empty() {
			return false;
		}
		if let Ok(map) = self.active.lock()
			&& let Some(token) = map.get(task_id)
		{
			token.cancel();
			return true;
		}
		if let Ok(mut pending) = self.pending.lock() {
			pending.insert(task_id.to_string());
		}
		false
	}

	pub fn cancel_all(&self) {
		if let Ok(map) = self.active.lock() {
			for token in map.values() {
				token.cancel();
			}
		}
	}
}

pub fn throw_if_cancelled(token: &CancellationToken) -> Result<(), AppError> {
	if token.is_cancelled() {
		Err(AppError::Cancelled)
	} else {
		Ok(())
	}
}

pub fn safe_name(value: &str) -> String {
	let cleaned: String = value
		.chars()
		.map(|c| {
			if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 0x20 {
				'_'
			} else {
				c
			}
		})
		.collect();
	let trimmed = cleaned.trim_end_matches(['.', ' ']);
	let limited: String = trimmed.chars().take(90).collect();
	if limited.is_empty() {
		"download".to_string()
	} else {
		limited
	}
}

pub fn is_curseforge_api_host(host: &str) -> bool {
	host.eq_ignore_ascii_case("api.curseforge.com")
}

pub fn resolve_safe_sub_path(base_dir: &Path, relative_path: &str) -> Result<PathBuf, String> {
	if relative_path.is_empty() || relative_path.contains('\0') {
		return Err(format!("Недопустимый путь: \"{relative_path}\""));
	}
	let normalized = relative_path.replace('\\', "/");
	if normalized.starts_with('/') {
		return Err(format!("Запрещён абсолютный путь: \"{relative_path}\""));
	}
	let bytes = normalized.as_bytes();
	if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
		return Err(format!("Запрещён абсолютный путь: \"{relative_path}\""));
	}

	let mut result = base_dir.to_path_buf();
	let mut count = 0usize;
	for seg in normalized.split('/').filter(|s| !s.is_empty()) {
		if seg == "." || seg == ".." || seg.contains(':') || seg.chars().any(|c| (c as u32) < 0x20) {
			return Err(format!("Обнаружен небезопасный сегмент пути: \"{relative_path}\""));
		}
		result.push(seg);
		count += 1;
	}
	if count == 0 {
		return Err(format!("Пустой путь: \"{relative_path}\""));
	}

	let base_comps: Vec<Component<'_>> = base_dir.components().collect();
	let target_comps: Vec<Component<'_>> = result.components().collect();
	if target_comps.len() <= base_comps.len() || target_comps[..base_comps.len()] != base_comps[..] {
		return Err(format!("Путь выходит за пределы каталога: \"{relative_path}\""));
	}
	Ok(result)
}

pub fn normalize_archive_path(raw: &str) -> String {
	let s = raw.replace('\\', "/");
	s.strip_prefix("./").unwrap_or(&s).to_string()
}

pub fn is_nested_path(a: &Path, b: &Path) -> bool {
	let sa = a.to_string_lossy().to_lowercase();
	let sb = b.to_string_lossy().to_lowercase();
	if sa == sb {
		return false;
	}
	let sep = std::path::MAIN_SEPARATOR;
	sa.starts_with(&format!("{sb}{sep}")) || sb.starts_with(&format!("{sa}{sep}"))
}

pub fn move_folder_contents(src_dir: &Path, dest_dir: &Path) -> Result<(), String> {
	if !src_dir.exists() || src_dir == dest_dir {
		return Ok(());
	}
	if is_nested_path(src_dir, dest_dir) {
		return Err(format!(
			"Нельзя перенести содержимое между вложенными папками: {} → {}",
			src_dir.display(),
			dest_dir.display()
		));
	}
	fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
	for entry in fs::read_dir(src_dir).map_err(|e| e.to_string())? {
		let entry = entry.map_err(|e| e.to_string())?;
		let src_item = entry.path();
		let dest_item = dest_dir.join(entry.file_name());
		if fs::rename(&src_item, &dest_item).is_err() {
			copy_recursive(&src_item, &dest_item)?;
			if src_item.is_dir() {
				fs::remove_dir_all(&src_item).map_err(|e| e.to_string())?;
			} else {
				fs::remove_file(&src_item).map_err(|e| e.to_string())?;
			}
		}
	}
	Ok(())
}

fn copy_recursive(src: &Path, dst: &Path) -> Result<(), String> {
	if src.is_dir() {
		fs::create_dir_all(dst).map_err(|e| e.to_string())?;
		for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
			let entry = entry.map_err(|e| e.to_string())?;
			copy_recursive(&entry.path(), &dst.join(entry.file_name()))?;
		}
	} else {
		if let Some(parent) = dst.parent() {
			fs::create_dir_all(parent).map_err(|e| e.to_string())?;
		}
		fs::copy(src, dst).map_err(|e| e.to_string())?;
	}
	Ok(())
}

pub fn hash_file_sync(path: &Path, algo: HashAlgo) -> Result<String, String> {
	let mut file = File::open(path).map_err(|e| e.to_string())?;
	let mut buf = vec![0u8; HASH_CHUNK_SIZE];
	macro_rules! run_hash {
		($hasher:expr) => {{
			let mut h = $hasher;
			loop {
				let n = file.read(&mut buf).map_err(|e| e.to_string())?;
				if n == 0 {
					break;
				}
				h.update(&buf[..n]);
			}
			hex::encode(h.finalize())
		}};
	}
	let digest = match algo {
		HashAlgo::Sha1 => run_hash!(Sha1::new()),
		HashAlgo::Sha256 => run_hash!(Sha256::new()),
		HashAlgo::Sha512 => run_hash!(Sha512::new()),
		HashAlgo::Md5 => run_hash!(Md5::new()),
	};
	Ok(digest)
}

pub fn file_matches_sha1(path: &Path, expected: Option<&str>) -> bool {
	let Ok(meta) = fs::metadata(path) else {
		return false;
	};
	match expected.filter(|s| !s.is_empty()) {
		None => meta.len() > 0,
		Some(exp) => hash_file_sync(path, HashAlgo::Sha1)
			.map(|actual| actual.eq_ignore_ascii_case(exp))
			.unwrap_or(false),
	}
}

pub fn file_matches_sha512(path: &Path, expected: Option<&str>) -> bool {
	if !path.exists() {
		return false;
	}
	match expected.filter(|s| !s.is_empty()) {
		None => true,
		Some(exp) => hash_file_sync(path, HashAlgo::Sha512)
			.map(|actual| actual.eq_ignore_ascii_case(exp))
			.unwrap_or(false),
	}
}

pub fn file_matches_hashes(path: &Path, hashes: Option<&[CurseForgeHash]>) -> bool {
	if !path.exists() {
		return false;
	}
	let Some(list) = hashes.filter(|l| !l.is_empty()) else {
		return false;
	};
	for h in list {
		if h.value.is_empty() {
			continue;
		}
		let algo = match h.algo {
			1 => HashAlgo::Sha1,
			2 => HashAlgo::Md5,
			_ => continue,
		};
		let Ok(actual) = hash_file_sync(path, algo) else {
			return false;
		};
		if !actual.eq_ignore_ascii_case(&h.value) {
			return false;
		}
	}
	true
}

pub fn compute_cf_fingerprint_from_file(path: &Path) -> Result<u32, String> {
	const MULTIPLEX: u32 = 0x5bd1_e995;
	let mut file = File::open(path).map_err(|e| e.to_string())?;
	let mut buf = vec![0u8; HASH_CHUNK_SIZE];

	let mut normalized_len: u32 = 0;
	loop {
		let n = file.read(&mut buf).map_err(|e| e.to_string())?;
		if n == 0 {
			break;
		}
		for &b in &buf[..n] {
			if !matches!(b, 9 | 10 | 13 | 32) {
				normalized_len = normalized_len.wrapping_add(1);
			}
		}
	}

	file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;

	let mut hash: u32 = 1 ^ normalized_len;
	let mut chunk: u32 = 0;
	let mut shift: u32 = 0;

	loop {
		let n = file.read(&mut buf).map_err(|e| e.to_string())?;
		if n == 0 {
			break;
		}
		for &b in &buf[..n] {
			if !matches!(b, 9 | 10 | 13 | 32) {
				chunk |= (b as u32) << shift;
				shift += 8;
				if shift == 32 {
					let mut k = chunk.wrapping_mul(MULTIPLEX);
					k = (k ^ (k >> 24)).wrapping_mul(MULTIPLEX);
					hash = hash.wrapping_mul(MULTIPLEX) ^ k;
					chunk = 0;
					shift = 0;
				}
			}
		}
	}

	if shift > 0 {
		hash = (hash ^ chunk).wrapping_mul(MULTIPLEX);
	}
	hash = (hash ^ (hash >> 13)).wrapping_mul(MULTIPLEX);
	hash ^= hash >> 15;
	Ok(hash)
}

pub fn build_http_client() -> Client {
	Client::builder()
		.user_agent(USER_AGENT)
		.connect_timeout(Duration::from_secs(20))
		.redirect(reqwest::redirect::Policy::none())
		.build()
		.expect("Failed to initialize reqwest HTTP client")
}

fn is_redirect_status(status: StatusCode) -> bool {
	matches!(
		status,
		StatusCode::MOVED_PERMANENTLY
			| StatusCode::FOUND
			| StatusCode::SEE_OTHER
			| StatusCode::TEMPORARY_REDIRECT
			| StatusCode::PERMANENT_REDIRECT
	)
}

fn build_headers_for_url(url: &Url, extra: Option<&HeaderMap>) -> HeaderMap {
	let mut out = HeaderMap::new();
	if let Some(src) = extra {
		for (k, v) in src.iter() {
			if k.as_str().eq_ignore_ascii_case("content-length") {
				continue;
			}
			if k.as_str().eq_ignore_ascii_case("x-api-key") {
				let host = url.host_str().unwrap_or("");
				if !(url.scheme() == "https" && is_curseforge_api_host(host)) {
					continue;
				}
			}
			out.append(k.clone(), v.clone());
		}
	}
	out
}

pub async fn request_text(
	client: &Client,
	url: &str,
	method: Method,
	extra_headers: Option<HeaderMap>,
	body: Option<String>,
	timeout: Duration,
	cancel: &CancellationToken,
) -> Result<String, AppError> {
	let mut current_url =
		Url::parse(url).map_err(|_| AppError::Other("Некорректный URL запроса.".into()))?;
	let mut current_method = method;
	let mut current_body = body;

	for attempt in 0..=MAX_REDIRECTS {
		throw_if_cancelled(cancel)?;
		if !matches!(current_url.scheme(), "https" | "http") {
			return Err(AppError::Other(format!(
				"Неподдерживаемый протокол: {}",
				current_url.scheme()
			)));
		}

		let headers = build_headers_for_url(&current_url, extra_headers.as_ref());
		let mut req = client
			.request(current_method.clone(), current_url.clone())
			.headers(headers)
			.timeout(timeout);
		if let Some(ref b) = current_body {
			req = req.body(b.clone());
		}

		let resp = tokio::select! {
			_ = cancel.cancelled() => return Err(AppError::Cancelled),
			res = req.send() => res.map_err(|e| AppError::Other(e.to_string()))?,
		};

		let status = resp.status();
		if is_redirect_status(status)
			&& let Some(loc) = resp.headers().get(LOCATION).and_then(|v| v.to_str().ok())
		{
			if attempt >= MAX_REDIRECTS {
				return Err(AppError::Other("Слишком много перенаправлений при запросе.".into()));
			}
			current_url = current_url
				.join(loc)
				.map_err(|_| AppError::Other("Некорректный URL перенаправления.".into()))?;
			if matches!(
				status,
				StatusCode::MOVED_PERMANENTLY | StatusCode::FOUND | StatusCode::SEE_OTHER
			) && current_method == Method::POST
			{
				current_method = Method::GET;
				current_body = None;
			}
			continue;
		}

		let text = tokio::select! {
			_ = cancel.cancelled() => return Err(AppError::Cancelled),
			res = resp.text() => res.map_err(|e| AppError::Other(e.to_string()))?,
		};

		if !status.is_success() {
			let preview: String = text.chars().take(300).collect();
			return Err(AppError::Http {
				status: status.as_u16(),
				message: format!("HTTP {}: {preview}", status.as_u16()),
			});
		}
		return Ok(text);
	}

	Err(AppError::Other("Слишком много перенаправлений при запросе.".into()))
}

pub async fn request_json(
	client: &Client,
	url: &str,
	cf_api_key: &str,
	method: Method,
	body: Option<&Value>,
	cancel: &CancellationToken,
) -> Result<Value, AppError> {
	let parsed =
		Url::parse(url).map_err(|_| AppError::Other("Некорректный URL запроса.".into()))?;
	if parsed.scheme() != "https" {
		return Err(AppError::Other(
			"Запросы к JSON API допускаются только по HTTPS.".into(),
		));
	}

	let mut headers = HeaderMap::new();
	headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
	if !cf_api_key.is_empty()
		&& is_curseforge_api_host(parsed.host_str().unwrap_or(""))
		&& let Ok(hv) = HeaderValue::from_str(cf_api_key)
	{
		headers.insert("x-api-key", hv);
	}

	let payload = if let Some(v) = body {
		headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
		Some(serde_json::to_string(v).map_err(|e| AppError::Other(e.to_string()))?)
	} else {
		None
	};

	let raw = request_text(
		client,
		url,
		method,
		Some(headers),
		payload,
		Duration::from_secs(35),
		cancel,
	)
	.await?;

	serde_json::from_str(&raw)
		.map_err(|_| AppError::Other("Сервер вернул некорректный JSON.".into()))
}

pub fn safe_file_name(value: &str) -> String {
	let base = Path::new(value)
		.file_name()
		.and_then(|s| s.to_str())
		.unwrap_or(value);
	let cleaned: String = base
		.chars()
		.map(|c| {
			if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 0x20 {
				'_'
			} else {
				c
			}
		})
		.collect();
	let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
	if trimmed.is_empty() {
		return "download".to_string();
	}
	if trimmed.chars().count() <= 180 {
		return trimmed.to_string();
	}
	if let Some((stem, ext)) = trimmed.rsplit_once('.')
		&& !ext.is_empty()
		&& ext.len() <= 16
		&& !ext.contains(' ')
	{
		let keep = 180usize.saturating_sub(ext.chars().count() + 1);
		let stem_cut: String = stem.chars().take(keep).collect();
		return format!("{stem_cut}.{ext}");
	}
	trimmed.chars().take(180).collect()
}

fn is_retryable_status(status: StatusCode) -> bool {
	status == StatusCode::TOO_MANY_REQUESTS
		|| status == StatusCode::REQUEST_TIMEOUT
		|| status.is_server_error()
}

fn retry_delay_from_headers(headers: &HeaderMap, attempt: usize) -> Duration {
	if let Some(secs) = headers
		.get("retry-after")
		.and_then(|v| v.to_str().ok())
		.and_then(|s| s.trim().parse::<u64>().ok())
	{
		return Duration::from_secs(secs.clamp(1, 15));
	}
	Duration::from_millis((400u64 * (1u64 << attempt)).min(5000))
}

async fn commit_temp_file(tmp_path: &Path, dest: &Path) -> Result<(), AppError> {
	if let Err(e) = tokio::fs::rename(tmp_path, dest).await {
		let _ = tokio::fs::remove_file(dest).await;
		if let Err(e2) = tokio::fs::rename(tmp_path, dest).await {
			let _ = tokio::fs::remove_file(tmp_path).await;
			return Err(AppError::Other(format!(
				"Не удалось сохранить файл {}: {e} / {e2}",
				dest.display()
			)));
		}
	}
	Ok(())
}

pub async fn download_file_with_progress<F>(
	client: &Client,
	url: &str,
	dest: &Path,
	cf_api_key: &str,
	cancel: &CancellationToken,
	mut on_progress: F,
) -> Result<PathBuf, AppError>
where
	F: FnMut(u64, Option<u64>),
{
	let mut current_url =
		Url::parse(url).map_err(|_| AppError::Other("Некорректный URL загрузки.".into()))?;
	let mut base_headers = HeaderMap::new();
	base_headers.insert(ACCEPT, HeaderValue::from_static("*/*"));
	if !cf_api_key.is_empty()
		&& let Ok(hv) = HeaderValue::from_str(cf_api_key)
	{
		base_headers.insert("x-api-key", hv);
	}

	let resp = 'redir: {
		for attempt in 0..=MAX_REDIRECTS {
			throw_if_cancelled(cancel)?;
			if !matches!(current_url.scheme(), "https" | "http") {
				return Err(AppError::Other(format!(
					"Неподдерживаемый протокол загрузки: {}",
					current_url.scheme()
				)));
			}

			let headers = build_headers_for_url(&current_url, Some(&base_headers));
			let r = tokio::select! {
				_ = cancel.cancelled() => return Err(AppError::Cancelled),
				res = client.get(current_url.clone()).headers(headers).timeout(Duration::from_secs(300)).send() => {
					res.map_err(|e| AppError::Other(e.to_string()))?
				}
			};

			let status = r.status();
			if is_redirect_status(status)
				&& let Some(loc) = r.headers().get(LOCATION).and_then(|v| v.to_str().ok())
			{
				if attempt >= MAX_REDIRECTS {
					return Err(AppError::Other(
						"Превышен лимит перенаправлений при загрузке файла.".into(),
					));
				}
				current_url = current_url
					.join(loc)
					.map_err(|_| AppError::Other("Некорректный URL перенаправления.".into()))?;
				continue;
			}
			if !status.is_success() {
				return Err(AppError::Http {
					status: status.as_u16(),
					message: format!("Загрузка завершилась с HTTP {}", status.as_u16()),
				});
			}
			break 'redir r;
		}
		return Err(AppError::Other(
			"Превышен лимит перенаправлений при загрузке файла.".into(),
		));
	};

	let total_bytes = resp.content_length();
	on_progress(0, total_bytes);

	if let Some(parent) = dest.parent() {
		tokio::fs::create_dir_all(parent).await?;
	}

	let part_path = unique_temp_path(dest, "part");

	let write_res: Result<(), AppError> = async {
		let mut out = tokio::fs::File::create(&part_path).await?;
		let mut stream = resp.bytes_stream();
		let mut downloaded: u64 = 0;
		let mut last_emit = std::time::Instant::now();

		while let Some(chunk_res) = tokio::select! {
			_ = cancel.cancelled() => return Err(AppError::Cancelled),
			item = stream.next() => item,
		} {
			let chunk = chunk_res.map_err(|e| AppError::Other(e.to_string()))?;
			out.write_all(&chunk).await?;
			downloaded += chunk.len() as u64;
			if last_emit.elapsed() >= Duration::from_millis(100) {
				last_emit = std::time::Instant::now();
				on_progress(downloaded, total_bytes);
			}
		}
		out.flush().await?;
		drop(out);
		on_progress(downloaded, total_bytes.or(Some(downloaded)));
		Ok(())
	}
	.await;

	if let Err(err) = write_res {
		let _ = tokio::fs::remove_file(&part_path).await;
		return Err(err);
	}

	if cancel.is_cancelled() {
		let _ = tokio::fs::remove_file(&part_path).await;
		return Err(AppError::Cancelled);
	}

	commit_temp_file(&part_path, dest).await?;
	Ok(dest.to_path_buf())
}

pub async fn download_file(
	client: &Client,
	url: &str,
	dest: &Path,
	cf_api_key: &str,
	cancel: &CancellationToken,
) -> Result<PathBuf, AppError> {
	let parsed_url =
		Url::parse(url).map_err(|_| AppError::Other("Некорректный URL загрузки.".into()))?;

	let mut base_headers = HeaderMap::new();
	base_headers.insert(ACCEPT, HeaderValue::from_static("*/*"));
	if !cf_api_key.is_empty()
		&& let Ok(hv) = HeaderValue::from_str(cf_api_key)
	{
		base_headers.insert("x-api-key", hv);
	}

	const MAX_ATTEMPTS: usize = 3;
	let mut last_err: Option<AppError> = None;

	'attempt: for attempt in 0..MAX_ATTEMPTS {
		let mut current_url = parsed_url.clone();
		let mut retry_wait: Option<Duration> = None;

		let resp = 'redir: {
			let mut got = None;
			for redir in 0..=MAX_REDIRECTS {
				throw_if_cancelled(cancel)?;
				if !matches!(current_url.scheme(), "https" | "http") {
					return Err(AppError::Other(format!(
						"Неподдерживаемый протокол загрузки: {}",
						current_url.scheme()
					)));
				}
				let headers = build_headers_for_url(&current_url, Some(&base_headers));
				let sent = tokio::select! {
					_ = cancel.cancelled() => return Err(AppError::Cancelled),
					res = client
						.get(current_url.clone())
						.headers(headers)
						.timeout(Duration::from_secs(120))
						.send() => res,
				};
				let r = match sent {
					Ok(r) => r,
					Err(e) => {
						last_err = Some(AppError::Other(format!(
							"{} ({}): {e}",
							current_url.host_str().unwrap_or(""),
							e
						)));
						retry_wait = Some(Duration::from_millis(
							(400u64 * (1u64 << attempt)).min(5000),
						));
						break;
					}
				};
				let status = r.status();
				if is_redirect_status(status)
					&& let Some(loc) = r.headers().get(LOCATION).and_then(|v| v.to_str().ok())
				{
					if redir >= MAX_REDIRECTS {
						return Err(AppError::Other(
							"Превышен лимит перенаправлений при загрузке файла.".into(),
						));
					}
					current_url = current_url
						.join(loc)
						.map_err(|_| AppError::Other("Некорректный URL перенаправления.".into()))?;
					continue;
				}
				if !status.is_success() {
					let err = AppError::Http {
						status: status.as_u16(),
						message: format!(
							"Загрузка с {} завершилась с HTTP {}",
							current_url.host_str().unwrap_or("server"),
							status.as_u16()
						),
					};
					if is_retryable_status(status) && attempt + 1 < MAX_ATTEMPTS {
						retry_wait = Some(retry_delay_from_headers(r.headers(), attempt));
						last_err = Some(err);
						break;
					}
					return Err(err);
				}
				got = Some(r);
				break;
			}
			match got {
				Some(r) => break 'redir r,
				None => {
					if let Some(wait) = retry_wait
						&& attempt + 1 < MAX_ATTEMPTS
					{
						tokio::select! {
							_ = cancel.cancelled() => return Err(AppError::Cancelled),
							_ = tokio::time::sleep(wait) => {}
						}
						continue 'attempt;
					}
					return Err(
						last_err.unwrap_or_else(|| AppError::Other("Не удалось скачать файл.".into())),
					);
				}
			}
		};

		if let Some(parent) = dest.parent() {
			tokio::fs::create_dir_all(parent).await.map_err(|e| {
				AppError::Other(format!("Не удалось создать директорию для файла: {e}"))
			})?;
		}

		let tmp_path = unique_temp_path(dest, "part");

		// Файл создаётся и явно закрывается внутри блока ДО rename/remove (важно для Windows).
		let stream_res: Result<(), AppError> = async {
			let mut file = tokio::fs::File::create(&tmp_path).await.map_err(|e| {
				AppError::Other(format!("Не удалось создать временный файл: {e}"))
			})?;
			let res = stream_to_file(resp, &mut file, cancel).await;
			drop(file);
			res
		}
		.await;

		if let Err(e) = stream_res {
			let _ = tokio::fs::remove_file(&tmp_path).await;
			if e.is_cancelled() {
				return Err(e);
			}
			if attempt + 1 < MAX_ATTEMPTS {
				last_err = Some(e);
				tokio::select! {
					_ = cancel.cancelled() => return Err(AppError::Cancelled),
					_ = tokio::time::sleep(Duration::from_millis(
						(400u64 * (1u64 << attempt)).min(5000)
					)) => {}
				}
				continue 'attempt;
			}
			return Err(e);
		}

		if cancel.is_cancelled() {
			let _ = tokio::fs::remove_file(&tmp_path).await;
			return Err(AppError::Cancelled);
		}

		commit_temp_file(&tmp_path, dest).await?;
		return Ok(dest.to_path_buf());
	}

	Err(last_err.unwrap_or_else(|| AppError::Other("Не удалось скачать файл.".into())))
}

/// Стримит тело `Response` во временный файл с поддержкой отмены.
async fn stream_to_file(
	resp: reqwest::Response,
	file: &mut tokio::fs::File,
	cancel: &CancellationToken,
) -> Result<(), AppError> {
	let mut stream = resp.bytes_stream();

	loop {
		let chunk = tokio::select! {
			_ = cancel.cancelled() => return Err(AppError::Cancelled),
			c = stream.next() => c,
		};

		match chunk {
			Some(Ok(bytes)) => {
				file.write_all(&bytes)
					.await
					.map_err(|e| AppError::Other(format!("Ошибка записи файла: {e}")))?;
			}
			Some(Err(e)) => {
				return Err(AppError::Other(format!("Ошибка чтения потока загрузки: {e}")));
			}
			None => break,
		}
	}

	file.flush()
		.await
		.map_err(|e| AppError::Other(format!("Ошибка сброса буфера файла: {e}")))?;
	Ok(())
}

pub async fn run_pool<T, F, Fut>(
	items: Vec<T>,
	concurrency: usize,
	cancel: &CancellationToken,
	worker: F,
) -> Result<(), AppError>
where
	T: Send + Sync + 'static,
	F: Fn(T, usize) -> Fut + Send + Sync + 'static,
	Fut: std::future::Future<Output = Result<(), AppError>> + Send + 'static,
{
	if items.is_empty() {
		return Ok(());
	}
	throw_if_cancelled(cancel)?;

	let len = items.len();
	let workers = concurrency.max(1).min(len);
	let cursor = Arc::new(AtomicUsize::new(0));
	let worker_fn = Arc::new(worker);
	let slots: Arc<Vec<Mutex<Option<T>>>> = Arc::new(
		items.into_iter().map(|x| Mutex::new(Some(x))).collect(),
	);

	let mut set = JoinSet::new();
	for _ in 0..workers {
		let slots = slots.clone();
		let cursor = cursor.clone();
		let worker_fn = worker_fn.clone();
		let token = cancel.clone();
		set.spawn(async move {
			loop {
				if token.is_cancelled() {
					return Err(AppError::Cancelled);
				}
				let idx = cursor.fetch_add(1, Ordering::Relaxed);
				if idx >= len {
					break;
				}
				let item = slots[idx].lock().ok().and_then(|mut o| o.take());
				if let Some(item) = item {
					worker_fn(item, idx).await?;
				}
			}
			Ok(())
		});
	}

	while let Some(res) = set.join_next().await {
		match res {
			Ok(Ok(())) => {}
			Ok(Err(e)) => {
				set.abort_all();
				return Err(e);
			}
			Err(join_err) => {
				set.abort_all();
				return Err(AppError::Other(join_err.to_string()));
			}
		}
	}
	Ok(())
}

pub async fn dir_size_bytes_async(dir: PathBuf) -> u64 {
	let mut stack = vec![dir];
	let mut total = 0u64;

	while let Some(current) = stack.pop() {
		let Ok(mut rd) = tokio::fs::read_dir(&current).await else {
			continue;
		};
		let mut files = Vec::new();
		while let Ok(Some(entry)) = rd.next_entry().await {
			let Ok(ft) = entry.file_type().await else {
				continue;
			};
			if ft.is_dir() {
				stack.push(entry.path());
			} else if ft.is_file() {
				files.push(entry.path());
			}
		}
		for batch in files.chunks(64) {
			let futs = batch.iter().map(|p| tokio::fs::metadata(p));
			for res in futures_util::future::join_all(futs).await {
				if let Ok(meta) = res {
					total = total.saturating_add(meta.len());
				}
			}
		}
	}

	total
}