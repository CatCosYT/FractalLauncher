use std::io::{Read, Write};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

const RECONNECT_DELAY: Duration = Duration::from_secs(15);
const UPDATE_DEBOUNCE: Duration = Duration::from_millis(500);
const MAX_FRAME_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcButton {
	pub label: String,
	pub url: String,
}

#[derive(Debug, Clone, Default)]
pub struct RpcActivity {
	pub details: Option<String>,
	pub state: Option<String>,
	pub start_timestamp_ms: Option<i64>,
	pub large_image_key: Option<String>,
	pub large_image_text: Option<String>,
	pub small_image_key: Option<String>,
	pub small_image_text: Option<String>,
	pub buttons: Option<Vec<RpcButton>>,
}

impl RpcActivity {
	pub fn idle(start_ms: i64) -> Self {
		Self {
			details: None,
			state: Some("Выбирает сборку".into()),
			start_timestamp_ms: Some(start_ms),
			large_image_key: Some("app_logo".into()),
			large_image_text: Some("Fractal Launcher".into()),
			small_image_key: None,
			small_image_text: None,
			buttons: None,
		}
	}

	pub fn merge_json(&mut self, patch: &Value) {
		let Some(obj) = patch.as_object() else { return };

		fn opt_str(map: &Map<String, Value>, key: &str, max_len: usize, target: &mut Option<String>) {
			if let Some(val) = map.get(key) {
				*target = val.as_str().and_then(|s| clamp_str(s, max_len));
			}
		}

		opt_str(obj, "details", 128, &mut self.details);
		opt_str(obj, "state", 128, &mut self.state);
		opt_str(obj, "largeImageKey", 256, &mut self.large_image_key);
		opt_str(obj, "largeImageText", 128, &mut self.large_image_text);
		opt_str(obj, "smallImageKey", 256, &mut self.small_image_key);
		opt_str(obj, "smallImageText", 128, &mut self.small_image_text);

		if let Some(ts_val) = obj.get("startTimestamp") {
			self.start_timestamp_ms = ts_val.as_f64().filter(|n| n.is_finite()).map(|n| n as i64);
		}

		if let Some(btns_val) = obj.get("buttons") {
			self.buttons = btns_val.as_array().and_then(|arr| {
				let valid: Vec<RpcButton> = arr
					.iter()
					.take(2)
					.filter_map(|b| {
						let label = b.get("label")?.as_str().and_then(|s| clamp_str(s, 32))?;
						let url = b.get("url")?.as_str()?.trim();
						let lower = url.to_ascii_lowercase();
						if !lower.starts_with("http://") && !lower.starts_with("https://") {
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

	fn to_discord_json(&self) -> Value {
		let mut act = Map::new();
		if let Some(ref d) = self.details {
			act.insert("details".into(), Value::String(d.clone()));
		}
		if let Some(ref s) = self.state {
			act.insert("state".into(), Value::String(s.clone()));
		}
		if let Some(ts) = self.start_timestamp_ms {
			let secs = if ts > 1_000_000_000_000 { ts / 1000 } else { ts };
			act.insert("timestamps".into(), json!({ "start": secs }));
		}

		let mut assets = Map::new();
		let large_key = self
			.large_image_key
			.clone()
			.unwrap_or_else(|| "app_logo".into());
		assets.insert("large_image".into(), Value::String(large_key));
		if let Some(ref lt) = self.large_image_text {
			assets.insert("large_text".into(), Value::String(lt.clone()));
		}
		if let Some(ref sk) = self.small_image_key {
			assets.insert("small_image".into(), Value::String(sk.clone()));
		}
		if let Some(ref st) = self.small_image_text {
			assets.insert("small_text".into(), Value::String(st.clone()));
		}
		act.insert("assets".into(), Value::Object(assets));

		if let Some(ref btns) = self.buttons
			&& !btns.is_empty()
		{
			act.insert("buttons".into(), serde_json::to_value(btns).unwrap_or(Value::Null));
		}
		act.insert("instance".into(), Value::Bool(false));
		Value::Object(act)
	}
}

fn clamp_str(raw: &str, max_chars: usize) -> Option<String> {
	let trimmed = raw.trim();
	if trimmed.is_empty() {
		return None;
	}
	Some(trimmed.chars().take(max_chars).collect())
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

pub struct DiscordRpcService {
	tx: Option<Sender<RpcCmd>>,
	pub start_time_ms: i64,
}

impl DiscordRpcService {
	pub fn start(client_id: String) -> Self {
		let start_time_ms = now_millis();
		let trimmed = client_id.trim().to_string();
		if trimmed.is_empty() {
			return Self {
				tx: None,
				start_time_ms,
			};
		}

		let (tx, rx) = mpsc::channel::<RpcCmd>();
		let initial = RpcActivity::idle(start_time_ms);

		let _ = thread::Builder::new()
			.name("discord-rpc".into())
			.spawn(move || worker_loop(trimmed, rx, initial));

		Self {
			tx: Some(tx),
			start_time_ms,
		}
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

fn worker_loop(client_id: String, rx: mpsc::Receiver<RpcCmd>, mut current: RpcActivity) {
	let mut pipe: Option<IpcPipe> = None;
	let mut last_sent_json = String::new();
	let mut last_connect_attempt: Option<Instant> = None;
	let mut dirty = true;
	let mut flush_at: Option<Instant> = Some(Instant::now());

	loop {
		let wait = if let Some(deadline) = flush_at {
			deadline.saturating_duration_since(Instant::now())
		} else if pipe.is_none() {
			let next_retry = last_connect_attempt
				.map(|t| t + RECONNECT_DELAY)
				.unwrap_or_else(Instant::now);
			next_retry.saturating_duration_since(Instant::now())
		} else {
			Duration::from_secs(30)
		};

		match rx.recv_timeout(wait) {
			Ok(RpcCmd::Patch(patch)) => {
				current.merge_json(&patch);
				dirty = true;
				flush_at = Some(Instant::now() + UPDATE_DEBOUNCE);
				continue;
			}
			Ok(RpcCmd::Set(act)) => {
				current = act;
				dirty = true;
				flush_at = Some(Instant::now() + UPDATE_DEBOUNCE);
				continue;
			}
			Ok(RpcCmd::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
				if let Some(ref mut p) = pipe {
					let _ = send_clear_activity(p);
				}
				break;
			}
			Err(RecvTimeoutError::Timeout) => {}
		}

		if pipe.is_none() {
			let can_try = last_connect_attempt
				.map(|t| t.elapsed() >= RECONNECT_DELAY)
				.unwrap_or(true);
			if can_try {
				last_connect_attempt = Some(Instant::now());
				if let Some(p) = try_connect_and_handshake(&client_id) {
					pipe = Some(p);
					last_sent_json.clear();
					dirty = true;
					flush_at = Some(Instant::now());
				}
			}
		}

		if let Some(deadline) = flush_at
			&& Instant::now() >= deadline
		{
			flush_at = None;
			if dirty && let Some(ref mut p) = pipe {
				let act_json = current.to_discord_json();
				let serialized = serde_json::to_string(&act_json).unwrap_or_default();
				if serialized != last_sent_json {
					match send_set_activity(p, &act_json) {
						Ok(()) => {
							last_sent_json = serialized;
							dirty = false;
						}
						Err(_) => {
							pipe = None;
							last_sent_json.clear();
							last_connect_attempt = Some(Instant::now());
						}
					}
				} else {
					dirty = false;
				}
			}
		}
	}
}

#[cfg(windows)]
type RawPipe = std::fs::File;

#[cfg(unix)]
type RawPipe = std::os::unix::net::UnixStream;

struct IpcPipe(RawPipe);

impl IpcPipe {
	fn write_frame(&mut self, opcode: u32, payload: &Value) -> std::io::Result<()> {
		let bytes = serde_json::to_vec(payload)
			.map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
		let mut header = [0u8; 8];
		header[..4].copy_from_slice(&opcode.to_le_bytes());
		header[4..].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
		self.0.write_all(&header)?;
		self.0.write_all(&bytes)?;
		self.0.flush()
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
fn open_ipc_pipe() -> Option<IpcPipe> {
	use std::fs::OpenOptions;
	for i in 0..10 {
		let path = format!(r"\\.\pipe\discord-ipc-{i}");
		if let Ok(file) = OpenOptions::new().read(true).write(true).open(&path) {
			return Some(IpcPipe(file));
		}
	}
	None
}

#[cfg(unix)]
fn open_ipc_pipe() -> Option<IpcPipe> {
	use std::os::unix::net::UnixStream;
	let base = std::env::var("XDG_RUNTIME_DIR")
		.or_else(|_| std::env::var("TMPDIR"))
		.unwrap_or_else(|_| "/tmp".into());
	for i in 0..10 {
		let path = format!("{base}/discord-ipc-{i}");
		if let Ok(stream) = UnixStream::connect(&path) {
			let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
			let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
			return Some(IpcPipe(stream));
		}
	}
	None
}

fn try_connect_and_handshake(client_id: &str) -> Option<IpcPipe> {
	let mut pipe = open_ipc_pipe()?;
	let handshake = json!({ "v": 1, "client_id": client_id });
	pipe.write_frame(0, &handshake).ok()?;
	let _ = pipe.read_frame().ok()?;
	Some(pipe)
}

fn send_set_activity(pipe: &mut IpcPipe, activity: &Value) -> std::io::Result<()> {
	let packet = json!({
		"cmd": "SET_ACTIVITY",
		"args": {
			"pid": std::process::id(),
			"activity": activity
		},
		"nonce": Uuid::new_v4().to_string()
	});
	pipe.write_frame(1, &packet)?;
	let _ = pipe.read_frame()?;
	Ok(())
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
	pipe.write_frame(1, &packet)
}