use std::io::{Read, Write};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

const RECONNECT_DELAY: Duration = Duration::from_secs(30);
const RATE_LIMIT_RETRY_DELAY: Duration = Duration::from_secs(2);
const UPDATE_DEBOUNCE: Duration = Duration::from_millis(500);
const MAX_FRAME_BYTES: usize = 3 * 1024 * 1024; // 3 145 728 байт
const MAX_PENDING_FRAMES: usize = 16;

const DEFAULT_APP_NAME: &str = "Fractal Launcher";

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcButton {
	pub label: String,
	pub url: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RpcStatus {
	pub connected: bool,
	pub discord: bool,
	pub lolka: bool,
	/// "discord+lolka" | "discord" | "lolka"
	#[serde(skip_serializing_if = "Option::is_none")]
	pub client: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub client_version: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub lolka_version: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub protocol: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct RpcActivity {
	pub name: Option<String>,
	/// 0 – Playing, 2 – Listening, 3 – Watching, 5 – Competing
	pub activity_type: Option<u8>,
	/// 0 – name, 1 – state, 2 – details
	pub status_display_type: Option<u8>,
	pub details: Option<String>,
	pub details_url: Option<String>,
	pub state: Option<String>,
	pub state_url: Option<String>,
	pub start_timestamp_ms: Option<i64>,
	pub end_timestamp_ms: Option<i64>,
	pub large_image_key: Option<String>,
	pub large_image_text: Option<String>,
	pub large_image_url: Option<String>,
	pub small_image_key: Option<String>,
	pub small_image_text: Option<String>,
	pub small_image_url: Option<String>,
	pub buttons: Option<Vec<RpcButton>>,
}

impl RpcActivity {
	pub fn idle(start_ms: i64) -> Self {
		Self {
			name: Some(DEFAULT_APP_NAME.into()),
			state: Some("Выбирает сборку".into()),
			start_timestamp_ms: Some(start_ms),
			large_image_key: Some("app_logo".into()),
			large_image_text: Some(DEFAULT_APP_NAME.into()),
			..Default::default()
		}
	}

	pub fn merge_json(&mut self, patch: &Value) {
		let Some(obj) = patch.as_object() else { return };

		fn opt_str(
			map: &Map<String, Value>,
			key: &str,
			min_utf16: usize,
			max_utf16: usize,
			target: &mut Option<String>,
		) {
			if let Some(val) = map.get(key) {
				*target = val
					.as_str()
					.and_then(|s| clamp_utf16(s, min_utf16, max_utf16));
			}
		}

		fn opt_url(
			map: &Map<String, Value>,
			key: &str,
			max_utf16: usize,
			target: &mut Option<String>,
		) {
			if let Some(val) = map.get(key) {
				*target = val
					.as_str()
					.map(str::trim)
					.filter(|u| is_openable_uri(u, max_utf16))
					.map(str::to_string);
			}
		}

		opt_str(obj, "name", 1, 128, &mut self.name);
		opt_str(obj, "details", 2, 128, &mut self.details);
		opt_str(obj, "state", 2, 128, &mut self.state);
		opt_url(obj, "detailsUrl", 256, &mut self.details_url);
		opt_url(obj, "stateUrl", 256, &mut self.state_url);
		opt_str(obj, "largeImageKey", 1, 300, &mut self.large_image_key);
		opt_str(obj, "largeImageText", 2, 128, &mut self.large_image_text);
		opt_url(obj, "largeImageUrl", 256, &mut self.large_image_url);
		opt_str(obj, "smallImageKey", 1, 300, &mut self.small_image_key);
		opt_str(obj, "smallImageText", 2, 128, &mut self.small_image_text);
		opt_url(obj, "smallImageUrl", 256, &mut self.small_image_url);

		if let Some(t) = obj.get("type") {
			self.activity_type = t.as_u64().and_then(|n| match n {
				0 | 2 | 3 | 5 => Some(n as u8),
				_ => None,
			});
		}

		if let Some(sdt) = obj.get("statusDisplayType") {
			self.status_display_type = sdt.as_u64().and_then(|n| match n {
				0..=2 => Some(n as u8),
				_ => None,
			});
		}

		if let Some(ts_val) = obj.get("startTimestamp") {
			self.start_timestamp_ms = ts_val
				.as_f64()
				.filter(|n| n.is_finite() && *n >= 1.0)
				.map(|n| n as i64);
		}

		if let Some(end_val) = obj.get("endTimestamp") {
			self.end_timestamp_ms = end_val
				.as_f64()
				.filter(|n| n.is_finite() && *n >= 1.0)
				.map(|n| n as i64);
		}

		if let Some(btns_val) = obj.get("buttons") {
			self.buttons = btns_val.as_array().and_then(|arr| {
				let valid: Vec<RpcButton> = arr
					.iter()
					.take(2)
					.filter_map(|b| {
						let label = b.get("label")?.as_str().and_then(|s| clamp_utf16(s, 1, 32))?;
						let url = b.get("url")?.as_str()?.trim();
						if !is_openable_uri(url, 512) {
							return None;
						}
						Some(RpcButton {
							label,
							url: url.to_string(),
						})
					})
					.collect();
				if valid.is_empty() { None } else { Some(valid) }
			});
		}
	}

	fn to_rpc_json(&self, is_lolka: bool, fallback_logo_url: Option<&str>) -> Value {
		let mut act = Map::new();

		let app_name = self
			.name
			.as_deref()
			.and_then(|s| clamp_utf16(s, 1, 128))
			.unwrap_or_else(|| DEFAULT_APP_NAME.to_string());
		act.insert("name".into(), Value::String(app_name));

		if let Some(t) = self.activity_type
			&& matches!(t, 0 | 2 | 3 | 5)
		{
			act.insert("type".into(), json!(t));
		}

		if let Some(sdt) = self.status_display_type
			&& matches!(sdt, 0..=2)
		{
			act.insert("status_display_type".into(), json!(sdt));
		}

		if let Some(ref d) = self.details
			&& let Some(clamped) = clamp_utf16(d, 2, 128)
		{
			act.insert("details".into(), Value::String(clamped));
			if let Some(ref du) = self.details_url
				&& is_openable_uri(du, 256)
			{
				act.insert("details_url".into(), Value::String(du.clone()));
			}
		}

		if let Some(ref s) = self.state
			&& let Some(clamped) = clamp_utf16(s, 2, 128)
		{
			act.insert("state".into(), Value::String(clamped));
			if let Some(ref su) = self.state_url
				&& is_openable_uri(su, 256)
			{
				act.insert("state_url".into(), Value::String(su.clone()));
			}
		}

		let mut timestamps = Map::new();
		if let Some(ts) = normalize_timestamp_secs(self.start_timestamp_ms) {
			timestamps.insert("start".into(), json!(ts));
		}
		if let Some(te) = normalize_timestamp_secs(self.end_timestamp_ms) {
			timestamps.insert("end".into(), json!(te));
		}
		if !timestamps.is_empty() {
			act.insert("timestamps".into(), Value::Object(timestamps));
		}

		let mut assets = Map::new();
		let raw_large = self.large_image_key.as_deref().unwrap_or("app_logo");
		if let Some(lk) = resolve_image_value(raw_large, is_lolka, fallback_logo_url) {
			assets.insert("large_image".into(), Value::String(lk));
			if let Some(ref lt) = self.large_image_text
				&& let Some(clamped) = clamp_utf16(lt, 2, 128)
			{
				assets.insert("large_text".into(), Value::String(clamped));
			}
			if let Some(ref lu) = self.large_image_url
				&& is_openable_uri(lu, 256)
			{
				assets.insert("large_url".into(), Value::String(lu.clone()));
			}
		}

		if let Some(ref raw_small) = self.small_image_key
			&& let Some(sk) = resolve_image_value(raw_small, is_lolka, None)
		{
			assets.insert("small_image".into(), Value::String(sk));
			if let Some(ref st) = self.small_image_text
				&& let Some(clamped) = clamp_utf16(st, 2, 128)
			{
				assets.insert("small_text".into(), Value::String(clamped));
			}
			if let Some(ref su) = self.small_image_url
				&& is_openable_uri(su, 256)
			{
				assets.insert("small_url".into(), Value::String(su.clone()));
			}
		}
		if !assets.is_empty() {
			act.insert("assets".into(), Value::Object(assets));
		}

		if let Some(ref btns) = self.buttons {
			let valid: Vec<RpcButton> = btns
				.iter()
				.take(2)
				.filter_map(|b| {
					let label = clamp_utf16(&b.label, 1, 32)?;
					let url = b.url.trim();
					if !is_openable_uri(url, 512) {
						return None;
					}
					Some(RpcButton {
						label,
						url: url.to_string(),
					})
				})
				.collect();
			if !valid.is_empty() {
				act.insert(
					"buttons".into(),
					serde_json::to_value(valid).unwrap_or(Value::Null),
				);
			}
		}

		act.insert("instance".into(), Value::Bool(false));
		Value::Object(act)
	}
}

pub fn is_valid_client_id(raw: &str) -> bool {
	let s = raw.trim();
	(1..=20).contains(&s.len()) && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())
}

fn clamp_utf16(raw: &str, min_units: usize, max_units: usize) -> Option<String> {
	let trimmed = raw.trim();
	if trimmed.is_empty() {
		return None;
	}
	let mut out = String::new();
	let mut units = 0usize;
	for ch in trimmed.chars() {
		let ch_units = ch.len_utf16();
		if units + ch_units > max_units {
			break;
		}
		out.push(ch);
		units += ch_units;
	}
	let result = out.trim_end();
	if result.encode_utf16().count() < min_units {
		return None;
	}
	Some(result.to_string())
}

fn is_openable_uri(raw: &str, max_utf16: usize) -> bool {
	let s = raw.trim();
	if s.is_empty() || s.encode_utf16().count() > max_utf16 {
		return false;
	}
	let lower = s.to_ascii_lowercase();
	lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("steam://")
}

fn is_valid_lolka_image_url(raw: &str) -> bool {
	let s = raw.trim();
	if s.is_empty() || s.encode_utf16().count() > 300 {
		return false;
	}
	let lower = s.to_ascii_lowercase();
	if !lower.starts_with("https://") {
		return false;
	}
	let after_scheme = &lower["https://".len()..];
	let host = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
	let host_no_port = host.split(':').next().unwrap_or(host);
	!host_no_port.is_empty()
		&& host_no_port != "localhost"
		&& host_no_port != "127.0.0.1"
		&& host_no_port != "[::1]"
		&& !host_no_port.ends_with(".local")
}

fn resolve_image_value(raw: &str, is_lolka: bool, fallback_logo_url: Option<&str>) -> Option<String> {
	let trimmed = raw.trim();
	if trimmed.is_empty() {
		return None;
	}
	if is_lolka {
		let upgraded = if trimmed.to_ascii_lowercase().starts_with("http://") {
			format!("https://{}", &trimmed["http://".len()..])
		} else {
			trimmed.to_string()
		};
		if is_valid_lolka_image_url(&upgraded) {
			return Some(upgraded);
		}
		if trimmed == "app_logo"
			&& let Some(url) = fallback_logo_url
			&& is_valid_lolka_image_url(url)
		{
			return Some(url.to_string());
		}
		return None;
	}
	clamp_utf16(trimmed, 1, 300)
}

fn normalize_timestamp_secs(ts: Option<i64>) -> Option<i64> {
	let ts = ts?;
	if ts < 1 {
		return None;
	}
	let secs = if ts > 1_000_000_000_000 { ts / 1000 } else { ts };
	if secs >= 1 { Some(secs) } else { None }
}

pub fn plural_ru_static<'a>(n: usize, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
	let abs = n % 100;
	let d = abs % 10;
	if (11..=19).contains(&abs) {
		many
	} else if d == 1 {
		one
	} else if (2..=4).contains(&d) {
		few
	} else {
		many
	}
}

pub fn now_millis() -> i64 {
	SystemTime::now()
		.duration_since(UNIX_EPOCH)
		.unwrap_or_default()
		.as_millis() as i64
}

enum RpcCmd {
	Patch(Value),
	Set(RpcActivity),
	Shutdown,
}

#[derive(Debug, Clone)]
struct RpcConfig {
	discord_client_id: Option<String>,
	lolka_client_id: Option<String>,
	fallback_logo_url: Option<String>,
}

pub struct DiscordRpcService {
	tx: Option<Sender<RpcCmd>>,
	status: Arc<Mutex<RpcStatus>>,
	pub start_time_ms: i64,
}

impl DiscordRpcService {
	#[allow(dead_code)]
	pub fn start(client_id: String) -> Self {
		Self::start_with_lolka(client_id, String::new(), None)
	}

	pub fn start_with_lolka(
		discord_client_id: String,
		lolka_client_id: String,
		fallback_logo_url: Option<String>,
	) -> Self {
		let start_time_ms = now_millis();
		let status = Arc::new(Mutex::new(RpcStatus::default()));

		let d_trimmed = discord_client_id.trim();
		let l_trimmed = lolka_client_id.trim();
		if !d_trimmed.is_empty() && !is_valid_client_id(d_trimmed) {
			eprintln!("[rpc] Некорректный DISCORD_CLIENT_ID: \"{d_trimmed}\"");
		}
		if !l_trimmed.is_empty() && !is_valid_client_id(l_trimmed) {
			eprintln!("[rpc] Некорректный LOLKA_CLIENT_ID: \"{l_trimmed}\"");
		}

		let cfg = RpcConfig {
			discord_client_id: Some(d_trimmed.to_string()).filter(|s| is_valid_client_id(s)),
			lolka_client_id: Some(l_trimmed.to_string()).filter(|s| is_valid_client_id(s)),
			fallback_logo_url: fallback_logo_url
				.map(|s| s.trim().to_string())
				.filter(|s| is_valid_lolka_image_url(s)),
		};

		if cfg.discord_client_id.is_none() && cfg.lolka_client_id.is_none() {
			eprintln!("[rpc] Ни DISCORD_CLIENT_ID, ни LOLKA_CLIENT_ID не заданы — RPC отключён.");
			return Self {
				tx: None,
				status,
				start_time_ms,
			};
		}

		let (tx, rx) = mpsc::channel::<RpcCmd>();
		let initial = RpcActivity::idle(start_time_ms);
		let status_c = status.clone();

		let _ = thread::Builder::new()
			.name("rpc-ipc".into())
			.spawn(move || worker_loop(cfg, rx, initial, status_c));

		Self {
			tx: Some(tx),
			status,
			start_time_ms,
		}
	}

	pub fn status(&self) -> RpcStatus {
		self.status.lock().map(|s| s.clone()).unwrap_or_default()
	}

	pub fn update_patch(&self, patch: Value) {
		if let Some(ref tx) = self.tx {
			let _ = tx.send(RpcCmd::Patch(patch));
		}
	}

	pub fn set_activity(&self, activity: RpcActivity) {
		if let Some(ref tx) = self.tx {
			let _ = tx.send(RpcCmd::Set(activity));
		}
	}

	pub fn set_idle(&self) {
		if let Some(ref tx) = self.tx {
			let _ = tx.send(RpcCmd::Set(RpcActivity::idle(self.start_time_ms)));
		}
	}

	pub fn shutdown(&self) {
		if let Some(ref tx) = self.tx {
			let _ = tx.send(RpcCmd::Shutdown);
		}
	}
}

struct ReadyInfo {
	is_lolka: bool,
	version: Option<String>,
	protocol: Option<u32>,
}

struct ConnectedClient {
	pipe: IpcPipe,
	pipe_index: usize,
	is_lolka: bool,
	version: Option<String>,
	protocol: Option<u32>,
	last_sent_json: String,
	dirty: bool,
	retry_at: Option<Instant>,
}

impl ConnectedClient {
	fn from_ready(pipe: IpcPipe, pipe_index: usize, info: ReadyInfo) -> Self {
		Self {
			pipe,
			pipe_index,
			is_lolka: info.is_lolka,
			version: info.version,
			protocol: info.protocol,
			last_sent_json: String::new(),
			dirty: true,
			retry_at: None,
		}
	}

	fn close_gracefully(mut self) {
		let _ = send_clear_activity(&mut self.pipe);
		let _ = send_close(&mut self.pipe, 1000, "Client closed");
	}
}

fn build_status(discord: &Option<ConnectedClient>, lolka: &Option<ConnectedClient>) -> RpcStatus {
	let d_ok = discord.is_some();
	let l_ok = lolka.is_some();
	let client = match (d_ok, l_ok) {
		(true, true) => Some("discord+lolka".into()),
		(true, false) => Some("discord".into()),
		(false, true) => Some("lolka".into()),
		(false, false) => None,
	};
	let lolka_version = lolka.as_ref().and_then(|c| c.version.clone());
	let protocol = lolka
		.as_ref()
		.and_then(|c| c.protocol)
		.or_else(|| discord.as_ref().and_then(|c| c.protocol));
	RpcStatus {
		connected: d_ok || l_ok,
		discord: d_ok,
		lolka: l_ok,
		client,
		client_version: lolka_version.clone(),
		lolka_version,
		protocol,
	}
}

fn publish_status(
	slot: &Arc<Mutex<RpcStatus>>,
	discord: &Option<ConnectedClient>,
	lolka: &Option<ConnectedClient>,
) {
	if let Ok(mut guard) = slot.lock() {
		*guard = build_status(discord, lolka);
	}
}

fn worker_loop(
	cfg: RpcConfig,
	rx: mpsc::Receiver<RpcCmd>,
	mut current: RpcActivity,
	status: Arc<Mutex<RpcStatus>>,
) {
	let mut discord: Option<ConnectedClient> = None;
	let mut lolka: Option<ConnectedClient> = None;
	let mut last_scan_attempt: Option<Instant> = None;
	let mut flush_at: Option<Instant> = Some(Instant::now());

	loop {
		let now = Instant::now();
		let need_scan = discord.is_none() || lolka.is_none();

		let mut wait = Duration::from_secs(30);
		if let Some(deadline) = flush_at {
			wait = wait.min(deadline.saturating_duration_since(now));
		}
		for c in [&discord, &lolka].into_iter().flatten() {
			if let Some(r) = c.retry_at {
				wait = wait.min(r.saturating_duration_since(now));
			}
		}
		if need_scan {
			let next_scan = last_scan_attempt
				.map(|t| t + RECONNECT_DELAY)
				.unwrap_or(now);
			wait = wait.min(next_scan.saturating_duration_since(now));
		}

		match rx.recv_timeout(wait) {
			Ok(RpcCmd::Patch(patch)) => {
				current.merge_json(&patch);
				if let Some(ref mut c) = discord {
					c.dirty = true;
				}
				if let Some(ref mut c) = lolka {
					c.dirty = true;
				}
				flush_at = Some(Instant::now() + UPDATE_DEBOUNCE);
				continue;
			}
			Ok(RpcCmd::Set(act)) => {
				current = act;
				if let Some(ref mut c) = discord {
					c.dirty = true;
				}
				if let Some(ref mut c) = lolka {
					c.dirty = true;
				}
				flush_at = Some(Instant::now() + UPDATE_DEBOUNCE);
				continue;
			}
			Ok(RpcCmd::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
				if let Some(c) = discord.take() {
					c.close_gracefully();
				}
				if let Some(c) = lolka.take() {
					c.close_gracefully();
				}
				publish_status(&status, &discord, &lolka);
				break;
			}
			Err(RecvTimeoutError::Timeout) => {}
		}

		// Сканируем ВСЕ пайпы 0..10, чтобы найти и Discord, и Lolka X,
		// независимо от того, кто из них запустился первым.
		let can_scan = need_scan
			&& last_scan_attempt
				.map(|t| t.elapsed() >= RECONNECT_DELAY)
				.unwrap_or(true);
		if can_scan {
			last_scan_attempt = Some(Instant::now());
			let mut changed = false;
			scan_missing_clients(&cfg, &mut discord, &mut lolka, &mut changed);
			if changed {
				publish_status(&status, &discord, &lolka);
				flush_at = Some(Instant::now());
			}
		}

		let now = Instant::now();
		let debounced_due = flush_at.map(|d| now >= d).unwrap_or(false);
		if debounced_due {
			flush_at = None;
		}

		let mut disconnected_any = false;
		for (label, slot) in [("discord", &mut discord), ("lolka", &mut lolka)] {
			let Some(c) = slot.as_mut() else { continue };
			let retry_due = c.retry_at.map(|r| now >= r).unwrap_or(false);
			if !c.dirty || (!debounced_due && !retry_due) {
				continue;
			}
			c.retry_at = None;

			let act_json = current.to_rpc_json(c.is_lolka, cfg.fallback_logo_url.as_deref());
			let serialized = serde_json::to_string(&act_json).unwrap_or_default();
			if serialized == c.last_sent_json {
				c.dirty = false;
				continue;
			}

			match send_set_activity(&mut c.pipe, &act_json) {
				Ok(()) => {
					c.last_sent_json = serialized;
					c.dirty = false;
				}
				Err(SendError::RateLimited) => {
					eprintln!("[rpc:{label}] Превышен лимит команд (5011), повтор через 2 сек.");
					c.retry_at = Some(Instant::now() + RATE_LIMIT_RETRY_DELAY);
				}
				Err(SendError::Rejected(code, msg)) => {
					eprintln!("[rpc:{label}] SET_ACTIVITY отклонён (code={code:?}): {msg}");
					c.last_sent_json = serialized;
					c.dirty = false;
				}
				Err(SendError::Disconnected(reason)) => {
					eprintln!("[rpc:{label}] Соединение на пайпе {} закрыто: {reason}", c.pipe_index);
					*slot = None;
					disconnected_any = true;
				}
			}
		}

		if disconnected_any {
			publish_status(&status, &discord, &lolka);
		}
	}
}

fn scan_missing_clients(
	cfg: &RpcConfig,
	discord: &mut Option<ConnectedClient>,
	lolka: &mut Option<ConnectedClient>,
	changed: &mut bool,
) {
	let paths = candidate_ipc_paths();

	// 1. Если задан отдельный LOLKA_CLIENT_ID и слот Lolka X ещё пуст — сначала ищем Lolka X с ним.
	//    Это гарантирует прямое подключение к Lolka X даже если Lolka X запустилась первой, а Discord — вторым.
	if lolka.is_none()
		&& let Some(ref lolka_id) = cfg.lolka_client_id
	{
		for (idx, path) in paths.iter().enumerate() {
			if discord.as_ref().map(|c| c.pipe_index) == Some(idx) {
				continue;
			}
			let Some((pipe, info)) = try_handshake_path(path, lolka_id) else {
				continue;
			};
			if info.is_lolka {
				eprintln!(
					"[rpc] Подключена Lolka X (v{}, protocol={:?}) на {path} через LOLKA_CLIENT_ID",
					info.version.as_deref().unwrap_or("?"),
					info.protocol
				);
				*lolka = Some(ConnectedClient::from_ready(pipe, idx, info));
				*changed = true;
				break;
			} else {
				let mut p = pipe;
				let _ = send_close(&mut p, 1000, "Not Lolka IPC");
			}
		}
	}

	// 2. Ищем Discord (и Lolka X, если LOLKA_CLIENT_ID не задан и Discord/Lolka оба запущены).
	let Some(ref discord_id) = cfg.discord_client_id else {
		return;
	};
	for (idx, path) in paths.iter().enumerate() {
		if discord.is_some() && lolka.is_some() {
			break;
		}
		if discord.as_ref().map(|c| c.pipe_index) == Some(idx)
			|| lolka.as_ref().map(|c| c.pipe_index) == Some(idx)
		{
			continue;
		}
		let Some((pipe, info)) = try_handshake_path(path, discord_id) else {
			continue;
		};
		if info.is_lolka {
			if lolka.is_none() {
				eprintln!(
					"[rpc] Подключена Lolka X (v{}, protocol={:?}) на {path} через DISCORD_CLIENT_ID",
					info.version.as_deref().unwrap_or("?"),
					info.protocol
				);
				*lolka = Some(ConnectedClient::from_ready(pipe, idx, info));
				*changed = true;
			} else {
				let mut p = pipe;
				let _ = send_close(&mut p, 1000, "Already connected to Lolka");
			}
		} else if discord.is_none() {
			eprintln!("[rpc] Подключён Discord (или проброс Lolka→Discord) на {path}");
			*discord = Some(ConnectedClient::from_ready(pipe, idx, info));
			*changed = true;
		} else {
			let mut p = pipe;
			let _ = send_close(&mut p, 1000, "Already connected to Discord");
		}
	}
}

#[cfg(windows)]
type RawPipe = std::fs::File;

#[cfg(unix)]
type RawPipe = std::os::unix::net::UnixStream;

struct IpcPipe(RawPipe);

impl IpcPipe {
	fn write_raw_frame(&mut self, opcode: u32, bytes: &[u8]) -> std::io::Result<()> {
		if bytes.len() > MAX_FRAME_BYTES {
			return Err(std::io::Error::new(
				std::io::ErrorKind::InvalidData,
				"IPC frame exceeds 3 MiB limit",
			));
		}
		let mut header = [0u8; 8];
		header[..4].copy_from_slice(&opcode.to_le_bytes());
		header[4..].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
		self.0.write_all(&header)?;
		self.0.write_all(bytes)?;
		self.0.flush()
	}

	fn write_frame(&mut self, opcode: u32, payload: &Value) -> std::io::Result<()> {
		let bytes = serde_json::to_vec(payload)
			.map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
		self.write_raw_frame(opcode, &bytes)
	}

	fn read_frame(&mut self) -> std::io::Result<(u32, Vec<u8>)> {
		let mut header = [0u8; 8];
		self.0.read_exact(&mut header)?;
		let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
		let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
		if len > MAX_FRAME_BYTES {
			return Err(std::io::Error::new(
				std::io::ErrorKind::InvalidData,
				"IPC frame too large",
			));
		}
		let mut body = vec![0u8; len];
		self.0.read_exact(&mut body)?;
		Ok((opcode, body))
	}
}

#[cfg(windows)]
fn candidate_ipc_paths() -> Vec<String> {
	(0..10).map(|i| format!(r"\\.\pipe\discord-ipc-{i}")).collect()
}

#[cfg(windows)]
fn connect_pipe_path(path: &str) -> Option<IpcPipe> {
	use std::fs::OpenOptions;
	OpenOptions::new().read(true).write(true).open(path).ok().map(IpcPipe)
}

#[cfg(unix)]
fn candidate_ipc_paths() -> Vec<String> {
	let base = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
		.into_iter()
		.find_map(|key| {
			std::env::var(key)
				.ok()
				.map(|v| v.trim().to_string())
				.filter(|v| !v.is_empty())
		})
		.unwrap_or_else(|| "/tmp".into());
	let base = base.trim_end_matches('/');
	(0..10).map(|i| format!("{base}/discord-ipc-{i}")).collect()
}

#[cfg(unix)]
fn connect_pipe_path(path: &str) -> Option<IpcPipe> {
	use std::os::unix::net::UnixStream;
	let stream = UnixStream::connect(path).ok()?;
	let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
	let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
	Some(IpcPipe(stream))
}

fn parse_ready_info(body: &[u8]) -> Option<ReadyInfo> {
	let val: Value = serde_json::from_slice(body).ok()?;
	if val.get("evt").and_then(|v| v.as_str()) == Some("ERROR") {
		return None;
	}
	if let Some(lolka) = val.pointer("/data/lolka").and_then(|v| v.as_object()) {
		return Some(ReadyInfo {
			is_lolka: true,
			version: lolka
				.get("version")
				.and_then(|v| v.as_str())
				.map(str::to_string),
			protocol: lolka
				.get("protocol")
				.and_then(|v| v.as_u64())
				.map(|n| n as u32),
		});
	}
	Some(ReadyInfo {
		is_lolka: false,
		version: None,
		protocol: val.pointer("/data/v").and_then(|v| v.as_u64()).map(|n| n as u32),
	})
}

fn try_handshake_path(path: &str, client_id: &str) -> Option<(IpcPipe, ReadyInfo)> {
	let mut pipe = connect_pipe_path(path)?;
	let handshake = json!({ "v": 1, "client_id": client_id });
	if pipe.write_frame(OP_HANDSHAKE, &handshake).is_err() {
		return None;
	}
	for _ in 0..MAX_PENDING_FRAMES {
		let Ok((opcode, body)) = pipe.read_frame() else {
			return None;
		};
		match opcode {
			OP_PING => {
				if pipe.write_raw_frame(OP_PONG, &body).is_err() {
					return None;
				}
			}
			OP_PONG => continue,
			OP_CLOSE => {
				let msg = String::from_utf8_lossy(&body);
				eprintln!("[rpc] {path} закрыл handshake (client_id={client_id}): {msg}");
				return None;
			}
			OP_FRAME => return parse_ready_info(&body).map(|info| (pipe, info)),
			_ => return None,
		}
	}
	None
}

enum SendError {
	RateLimited,
	Rejected(Option<i64>, String),
	Disconnected(String),
}

fn read_command_response(pipe: &mut IpcPipe, expected_nonce: &str) -> Result<(), SendError> {
	for _ in 0..MAX_PENDING_FRAMES {
		let (opcode, body) = pipe
			.read_frame()
			.map_err(|e| SendError::Disconnected(e.to_string()))?;
		match opcode {
			OP_PING => {
				pipe.write_raw_frame(OP_PONG, &body)
					.map_err(|e| SendError::Disconnected(e.to_string()))?;
			}
			OP_PONG => continue,
			OP_CLOSE => {
				return Err(SendError::Disconnected(
					String::from_utf8_lossy(&body).into_owned(),
				));
			}
			OP_FRAME => {
				let val: Value = serde_json::from_slice(&body)
					.map_err(|e| SendError::Disconnected(e.to_string()))?;
				if val.get("nonce").and_then(|v| v.as_str()) != Some(expected_nonce) {
					continue;
				}
				if val.get("evt").and_then(|v| v.as_str()) == Some("ERROR") {
					let code = val.pointer("/data/code").and_then(|v| v.as_i64());
					let message = val
						.pointer("/data/message")
						.and_then(|v| v.as_str())
						.unwrap_or("")
						.to_string();
					if code == Some(5011) {
						return Err(SendError::RateLimited);
					}
					return Err(SendError::Rejected(code, message));
				}
				return Ok(());
			}
			other => {
				return Err(SendError::Disconnected(format!("unexpected opcode {other}")));
			}
		}
	}
	Err(SendError::Disconnected("too many unrelated frames".into()))
}

fn send_set_activity(pipe: &mut IpcPipe, activity: &Value) -> Result<(), SendError> {
	let nonce = Uuid::new_v4().to_string();
	let packet = json!({
		"cmd": "SET_ACTIVITY",
		"args": {
			"pid": std::process::id(),
			"activity": activity
		},
		"nonce": nonce
	});
	pipe.write_frame(OP_FRAME, &packet)
		.map_err(|e| SendError::Disconnected(e.to_string()))?;
	read_command_response(pipe, &nonce)
}

fn send_clear_activity(pipe: &mut IpcPipe) -> std::io::Result<()> {
	let packet = json!({
		"cmd": "SET_ACTIVITY",
		"args": {
			"pid": std::process::id(),
			"activity": Value::Null
		},
		"nonce": Uuid::new_v4().to_string()
	});
	pipe.write_frame(OP_FRAME, &packet)
}

fn send_close(pipe: &mut IpcPipe, code: u32, message: &str) -> std::io::Result<()> {
	let payload = json!({ "code": code, "message": message });
	pipe.write_frame(OP_CLOSE, &payload)
}