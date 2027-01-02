use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::UNIX_EPOCH;

use flate2::read::GzDecoder;
use regex::Regex;

use crate::l10n;

static ANSI_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[[0-9;]*m").unwrap());
static MOD_NOISE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)voice\s*chat").unwrap());
static LEVEL_PREP_RE: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r#"(?i)Preparing level "([^"]+)""#).unwrap());
static LEVEL_SAVE_RE: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"(?i)Saving chunks for level 'ServerLevel\[([^\]]+)\]'").unwrap());
static CONNECT_RE: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(r"Connecting to ([A-Za-z0-9.\-]+|\[[0-9A-Fa-f:]+\])[,:]\s*(\d{1,5})\s*$").unwrap()
});
static MP_DISCONNECT_RE: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(
		r"(?i)(Disconnected from|Disconnected:|Connection lost|Lost connection:|Server closed|Failed to (connect to the server|login)|Unable to connect to|Kicked by)",
	)
	.unwrap()
});
static STOPPING_SERVER_RE: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"(?i)Stopping (singleplayer )?server").unwrap());

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameActivity {
	Menu,
	LoadingWorld,
	Singleplayer { world: Option<String> },
	Multiplayer { server: String },
}

pub fn activity_to_rpc_state(activity: Option<&GameActivity>, show_server_address: bool) -> String {
	match activity {
		None => l10n::t("rpc.loading"),
		Some(GameActivity::Menu) => l10n::t("rpc.menu"),
		Some(GameActivity::LoadingWorld) => l10n::t("rpc.loadingWorld"),
		Some(GameActivity::Singleplayer { world: Some(w) }) => {
			l10n::f("rpc.singleplayerWorld", &[("world", w.clone())])
		}
		Some(GameActivity::Singleplayer { world: None }) => l10n::t("rpc.singleplayer"),
		Some(GameActivity::Multiplayer { server }) => {
			if show_server_address {
				l10n::f("rpc.multiplayerServer", &[("server", server.clone())])
			} else {
				l10n::t("rpc.multiplayer")
			}
		}
	}
}

pub struct GameActivityTracker {
	instance_dir: PathBuf,
	player_name: String,
	activity: Option<GameActivity>,
	world_hint: Option<String>,
}

impl GameActivityTracker {
	pub fn new(instance_dir: PathBuf, player_name: String) -> Self {
		Self {
			instance_dir,
			player_name,
			activity: None,
			world_hint: None,
		}
	}

	pub fn handle_line(&mut self, raw_line: &str) -> Option<GameActivity> {
		let cleaned = if raw_line.contains('\x1b') {
			ANSI_RE.replace_all(raw_line, "").into_owned()
		} else {
			raw_line.to_string()
		};
		let line = cleaned.trim();
		if line.is_empty() || line.starts_with("[FractalLauncher]") || line.contains("[CHAT]") {
			return None;
		}

		let lower = line.to_lowercase();
		if lower.contains("voice") && MOD_NOISE_RE.is_match(line) {
			return None;
		}

		if lower.contains("preparing level") || lower.contains("saving chunks") {
			let matched = LEVEL_PREP_RE
				.captures(line)
				.or_else(|| LEVEL_SAVE_RE.captures(line))
				.and_then(|c| c.get(1).map(|m| m.as_str().to_string()));
			if let Some(name) = matched {
				self.world_hint = Some(name.clone());
				if let Some(GameActivity::Singleplayer { world }) = &self.activity
					&& world.as_deref() != Some(name.as_str())
				{
					return self.set(GameActivity::Singleplayer { world: Some(name) });
				}
			}
		}

		if lower.contains("connecting to")
			&& !matches!(
				self.activity,
				Some(GameActivity::Singleplayer { .. } | GameActivity::LoadingWorld)
			)
			&& let Some(caps) = CONNECT_RE.captures(line)
			&& let (Some(host_m), Some(port_m)) = (caps.get(1), caps.get(2))
			&& let Ok(port) = port_m.as_str().parse::<u16>()
			&& port >= 1
		{
			let host = host_m.as_str();
			let server = if port != 25565 {
				format!("{host}:{port}")
			} else {
				host.to_string()
			};
			self.world_hint = None;
			return self.set(GameActivity::Multiplayer { server });
		}

		if lower.contains("starting integrated minecraft server version") {
			return self.set(GameActivity::LoadingWorld);
		}
		if lower.contains("preparing spawn area:")
			&& matches!(self.activity, None | Some(GameActivity::Menu))
		{
			return self.set(GameActivity::LoadingWorld);
		}

		if lower.contains("logged in with entity id") && lower.contains("[local:") {
			let world = self.world_hint.clone().or_else(|| self.newest_save_world());
			return self.set(GameActivity::Singleplayer { world });
		}
		if line.contains(&format!("{} joined the game", self.player_name)) {
			if matches!(self.activity, Some(GameActivity::LoadingWorld)) {
				let world = self.world_hint.clone().or_else(|| self.newest_save_world());
				return self.set(GameActivity::Singleplayer { world });
			}
			return None;
		}

		// Инициализация звука переводит в меню только при первом запуске (иначе F3+T / смена ресурспака сбрасывает статус)
		if self.activity.is_none()
			&& (lower.contains("sound engine started") || lower.contains("openal initialized"))
		{
			return self.set(GameActivity::Menu);
		}
		if lower.contains("stopping ") && STOPPING_SERVER_RE.is_match(line) {
			self.world_hint = None;
			return self.set(GameActivity::Menu);
		}
		if matches!(self.activity, Some(GameActivity::Singleplayer { .. }))
			&& lower.contains("lost connection: disconnected")
		{
			self.world_hint = None;
			return self.set(GameActivity::Menu);
		}
		if matches!(self.activity, Some(GameActivity::Multiplayer { .. }))
			&& !lower.contains("http://")
			&& !lower.contains("https://")
			&& MP_DISCONNECT_RE.is_match(line)
		{
			return self.set(GameActivity::Menu);
		}

		None
	}

	fn set(&mut self, next: GameActivity) -> Option<GameActivity> {
		if self.activity.as_ref() == Some(&next) {
			return None;
		}
		self.activity = Some(next.clone());
		Some(next)
	}

	fn newest_save_world(&self) -> Option<String> {
		let saves_dir = self.instance_dir.join("saves");
		let entries = fs::read_dir(&saves_dir).ok()?;
		let mut best_dir: Option<PathBuf> = None;
		let mut best_mtime = UNIX_EPOCH;

		for entry in entries.flatten() {
			let Ok(ft) = entry.file_type() else { continue };
			if !ft.is_dir() {
				continue;
			}
			let world_dir = entry.path();
			let mut mtime = UNIX_EPOCH;
			for marker in ["session.lock", "level.dat"] {
				if let Ok(meta) = fs::metadata(world_dir.join(marker))
					&& let Ok(m) = meta.modified()
					&& m > mtime
				{
					mtime = m;
				}
			}
			if mtime > best_mtime {
				best_mtime = mtime;
				best_dir = Some(world_dir);
			}
		}

		let dir = best_dir?;
		read_world_display_name(&dir)
			.or_else(|| dir.file_name().map(|s| s.to_string_lossy().into_owned()))
	}
}

fn read_world_display_name(world_dir: &Path) -> Option<String> {
	let bytes = fs::read(world_dir.join("level.dat")).ok()?;
	let mut decoder = GzDecoder::new(&bytes[..]);
	let mut nbt = Vec::new();
	decoder.read_to_end(&mut nbt).ok()?;

	const TAG: &[u8] = &[
		0x08, 0x00, 0x09, b'L', b'e', b'v', b'e', b'l', b'N', b'a', b'm', b'e',
	];
	let pos = nbt.windows(TAG.len()).position(|w| w == TAG)?;
	let len_offset = pos + TAG.len();
	if len_offset + 2 > nbt.len() {
		return None;
	}
	let len = u16::from_be_bytes([nbt[len_offset], nbt[len_offset + 1]]) as usize;
	if len == 0 || len > 512 || len_offset + 2 + len > nbt.len() {
		return None;
	}
	let name = std::str::from_utf8(&nbt[len_offset + 2..len_offset + 2 + len])
		.ok()?
		.trim()
		.to_string();
	if name.is_empty() { None } else { Some(name) }
}