use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sysinfo::System;
use tauri::{AppHandle, Manager};

use crate::discord_rpc::DiscordRpcService;
use crate::ely::ElyProxyManager;
use crate::utils::{CancelRegistry, atomic_write_string, build_http_client};

pub fn curseforge_api_key() -> String {
	if let Ok(v) = std::env::var("CURSEFORGE_API_KEY") {
		let trimmed = v.trim();
		if !trimmed.is_empty() {
			return trimmed.to_string();
		}
	}
	option_env!("CURSEFORGE_API_KEY")
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.unwrap_or("")
		.to_string()
}

pub fn msa_client_id() -> Option<String> {
	if let Ok(v) = std::env::var("MSA_CLIENT_ID") {
		let trimmed = v.trim();
		if !trimmed.is_empty() {
			return Some(trimmed.to_string());
		}
	}
	option_env!("MSA_CLIENT_ID")
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.map(str::to_string)
}

pub fn lolka_client_id() -> String {
	if let Ok(v) = std::env::var("LOLKA_CLIENT_ID") {
		let trimmed = v.trim();
		if !trimmed.is_empty() {
			return trimmed.to_string();
		}
	}
	option_env!("LOLKA_CLIENT_ID")
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.unwrap_or("")
		.to_string()
}

pub fn rpc_logo_url() -> Option<String> {
	for key in ["LOLKA_LOGO_URL", "RPC_LOGO_URL"] {
		if let Ok(v) = std::env::var(key) {
			let trimmed = v.trim();
			if !trimmed.is_empty() {
				return Some(trimmed.to_string());
			}
		}
	}
	option_env!("LOLKA_LOGO_URL")
		.or(option_env!("RPC_LOGO_URL"))
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.map(str::to_string)
}

fn default_true() -> bool {
	true
}

pub fn discord_client_id() -> String {
	if let Ok(v) = std::env::var("DISCORD_CLIENT_ID") {
		let trimmed = v.trim();
		if !trimmed.is_empty() {
			return trimmed.to_string();
		}
	}
	option_env!("DISCORD_CLIENT_ID")
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.unwrap_or("")
		.to_string()
}

pub fn github_repo() -> String {
	if let Ok(v) = std::env::var("GITHUB_REPOSITORY") {
		let trimmed = v.trim();
		if !trimmed.is_empty() {
			return trimmed.to_string();
		}
	}
	option_env!("GITHUB_REPOSITORY")
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.unwrap_or("FractalInteractive/FractalLauncher")
		.to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathsConfig {
	pub data_dir: String,
	pub instances_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherPaths {
	pub data_dir: String,
	pub instances_dir: String,
	pub config_dir: String,
	pub default_data_dir: String,
	pub default_instances_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageStats {
	pub data_dir: String,
	pub instances_dir: String,
	pub config_dir: String,
	pub default_data_dir: String,
	pub default_instances_dir: String,
	pub downloads_size_bytes: u64,
	pub instances_size_bytes: u64,
	pub runtime_size_bytes: u64,
	pub minecraft_size_bytes: u64,
	pub instances_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemHardwareInfo {
	pub total_ram_mb: u32,
	pub free_ram_mb: u32,
	pub min_ram_mb: u32,
	pub max_ram_mb: u32,
	pub recommended_ram_mb: u32,
	pub cpu_cores: u32,
	pub cpu_model: String,
	pub tier_label: String,
	pub recommended_concurrency: u32,
	pub recommended_jvm_args: String,
	pub recommended_animations_mode: String,
}

#[derive(Debug, Clone)]
struct StaticHardwareInfo {
	total_ram_mb: u32,
	min_ram_mb: u32,
	max_ram_mb: u32,
	recommended_ram_mb: u32,
	tier_label: String,
	recommended_concurrency: u32,
	recommended_jvm_args: String,
	recommended_animations_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserSettings {
	pub language: String,
	pub player_name: String,
	pub default_ram_mb: u32,
	pub default_jvm_args: String,
	pub auto_open_logs: bool,
	pub custom_resolution: bool,
	pub game_width: u32,
	pub game_height: u32,
	pub preferred_source: String,
	pub download_concurrency: u32,
	pub account_mode: String,
	pub use_ely_skins: bool,
	pub animations_mode: String,
	pub animation_speed: String,
	pub ambient_orbits: bool,
	pub eula_notice_accepted: bool,
	#[serde(default)]
	pub custom_java_paths: HashMap<String, String>,
	#[serde(default = "default_true")]
	pub minimize_to_tray: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserSettingsPatch {
	pub language: Option<String>,
	pub player_name: Option<String>,
	pub default_ram_mb: Option<u32>,
	pub default_jvm_args: Option<String>,
	pub auto_open_logs: Option<bool>,
	pub custom_resolution: Option<bool>,
	pub game_width: Option<u32>,
	pub game_height: Option<u32>,
	pub preferred_source: Option<String>,
	pub download_concurrency: Option<u32>,
	pub account_mode: Option<String>,
	pub use_ely_skins: Option<bool>,
	pub animations_mode: Option<String>,
	pub animation_speed: Option<String>,
	pub ambient_orbits: Option<bool>,
	pub eula_notice_accepted: Option<bool>,
	pub custom_java_paths: Option<HashMap<String, String>>,
	pub minimize_to_tray: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherSettingsResponse {
	pub system_info: SystemHardwareInfo,
	pub has_curse_forge_key: bool,
	pub has_msa_client_id: bool,
	pub data_dir: String,
	pub instances_dir: String,
	#[serde(flatten)]
	pub settings: UserSettings,
}

pub struct AppState {
	pub http: reqwest::Client,
	pub cancels: CancelRegistry,
	pub bootstrap_dir: PathBuf,
	pub default_data_dir: PathBuf,
	pub default_instances_dir: PathBuf,
	pub running_games: std::sync::Arc<Mutex<HashMap<String, tokio::sync::oneshot::Sender<()>>>>,
	pub sys: Mutex<System>,
	pub cpu_cores: u32,
	pub cpu_model: String,
	static_hw: StaticHardwareInfo,
	pub discord_rpc: DiscordRpcService,
	pub ely_proxy: ElyProxyManager,
	pub accounts_lock: Mutex<()>,
	pub languages_lock: Mutex<()>,
}

fn compute_static_hw(total_ram_mb: u32, cpu_cores: u32) -> StaticHardwareInfo {
	let min_ram_mb = 1024u32;

	let reserve_mb = if total_ram_mb <= 8192 {
		(total_ram_mb as f64 * 0.25).round().max(1536.0) as u32
	} else if total_ram_mb <= 16384 {
		3584
	} else if total_ram_mb <= 32768 {
		5120
	} else {
		((total_ram_mb as f64 * 0.14).round() as u32).clamp(6144, 10240)
	};
	let max_ram_mb = ((total_ram_mb.saturating_sub(reserve_mb) / 512) * 512).clamp(2048, 65536);

	let base_rec = if total_ram_mb >= 60000 {
		if cpu_cores >= 8 { 24576 } else { 20480 }
	} else if total_ram_mb >= 30000 {
		if cpu_cores >= 8 { 20480 } else { 16384 }
	} else if total_ram_mb >= 22000 {
		14336
	} else if total_ram_mb >= 14500 {
		if cpu_cores >= 6 { 10240 } else { 8192 }
	} else if total_ram_mb >= 10500 {
		6144
	} else if total_ram_mb >= 7000 {
		4096
	} else {
		2048
	};

	let recommended_ram_mb = ((base_rec / 512) * 512).clamp(min_ram_mb, max_ram_mb);

	let recommended_concurrency = if cpu_cores >= 12 {
		8
	} else if cpu_cores >= 6 {
		6
	} else if cpu_cores >= 4 {
		4
	} else {
		2
	};

	let recommended_jvm_args = if recommended_ram_mb < 4096 || cpu_cores < 4 {
		"-XX:+UseG1GC -XX:+DisableExplicitGC -XX:MaxGCPauseMillis=150 -XX:G1ReservePercent=15"
			.to_string()
	} else if recommended_ram_mb < 12288 {
		"-XX:+UseG1GC -XX:+ParallelRefProcEnabled -XX:MaxGCPauseMillis=200 -XX:+UnlockExperimentalVMOptions -XX:+DisableExplicitGC -XX:G1NewSizePercent=30 -XX:G1MaxNewSizePercent=40 -XX:G1HeapRegionSize=8M -XX:G1ReservePercent=20 -XX:G1HeapWastePercent=5 -XX:G1MixedGCCountTarget=4 -XX:InitiatingHeapOccupancyPercent=15 -XX:SurvivorRatio=32 -XX:+PerfDisableSharedMem -XX:MaxTenuringThreshold=1"
			.to_string()
	} else {
		let region = if recommended_ram_mb >= 24576 { "32M" } else { "16M" };
		let pre_touch = if total_ram_mb >= recommended_ram_mb + 6144 {
			" -XX:+AlwaysPreTouch"
		} else {
			""
		};
		format!(
			"-XX:+UseG1GC -XX:+ParallelRefProcEnabled -XX:MaxGCPauseMillis=200 -XX:+UnlockExperimentalVMOptions -XX:+DisableExplicitGC{pre_touch} -XX:G1NewSizePercent=40 -XX:G1MaxNewSizePercent=50 -XX:G1HeapRegionSize={region} -XX:G1ReservePercent=15 -XX:G1HeapWastePercent=5 -XX:G1MixedGCCountTarget=4 -XX:InitiatingHeapOccupancyPercent=20 -XX:SurvivorRatio=32 -XX:+PerfDisableSharedMem -XX:MaxTenuringThreshold=1"
		)
	};

	let recommended_animations_mode = if total_ram_mb >= 7000 && cpu_cores >= 4 {
		"full"
	} else {
		"minimal"
	}
	.to_string();

	let tier_label = if total_ram_mb >= 28000 && cpu_cores >= 8 {
		"Высокая производительность"
	} else if total_ram_mb >= 14500 && cpu_cores >= 6 {
		"Сбалансированный ПК"
	} else {
		"Экономный режим"
	}
	.to_string();

	StaticHardwareInfo {
		total_ram_mb,
		min_ram_mb,
		max_ram_mb,
		recommended_ram_mb,
		tier_label,
		recommended_concurrency,
		recommended_jvm_args,
		recommended_animations_mode,
	}
}

impl AppState {
	pub fn new(app: &AppHandle) -> Self {
		let base = dirs::config_dir()
			.or_else(|| app.path().app_data_dir().ok())
			.unwrap_or_else(|| PathBuf::from("."));

		let bootstrap_dir = base.join("fractal-launcher").join("FractalLauncher");
		let default_data_dir = bootstrap_dir.clone();
		let default_instances_dir = default_data_dir.join("instances");
		let _ = fs::create_dir_all(&bootstrap_dir);

		let mut sys = System::new();
		sys.refresh_memory();
		sys.refresh_cpu_all();
		let total_ram_mb = (sys.total_memory() / (1024 * 1024)).max(2048) as u32;
		let cpu_cores = sys.cpus().len().max(1) as u32;
		let cpu_model = sys
			.cpus()
			.first()
			.map(|c| {
				c.brand()
					.replace("(R)", "")
					.replace("(TM)", "")
					.replace("CPU", "")
					.replace('@', "")
					.split_whitespace()
					.collect::<Vec<_>>()
					.join(" ")
			})
			.unwrap_or_default();
		let static_hw = compute_static_hw(total_ram_mb, cpu_cores);

		let state = Self {
			http: build_http_client(),
			cancels: CancelRegistry::default(),
			bootstrap_dir,
			default_data_dir,
			default_instances_dir,
			running_games: std::sync::Arc::new(Mutex::new(HashMap::new())),
			discord_rpc: DiscordRpcService::start_with_lolka(
				discord_client_id(),
				lolka_client_id(),
				rpc_logo_url(),
			),
			sys: Mutex::new(sys),
			cpu_cores,
			cpu_model,
			static_hw,
			ely_proxy: ElyProxyManager::default(),
			accounts_lock: Mutex::new(()),
			languages_lock: Mutex::new(()),
		};

		let _ = fs::create_dir_all(state.data_dir());
		let _ = fs::create_dir_all(state.instances_dir());
		state
	}

	pub fn paths_file(&self) -> PathBuf {
		self.bootstrap_dir.join("paths.json")
	}

	pub fn settings_file(&self) -> PathBuf {
		self.bootstrap_dir.join("settings.json")
	}

	pub fn accounts_file(&self) -> PathBuf {
		self.bootstrap_dir.join("accounts.json")
	}

	pub fn read_paths(&self) -> PathsConfig {
		if let Ok(raw) = fs::read_to_string(self.paths_file())
			&& let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&raw)
		{
			let data_dir = parsed
				.get("dataDir")
				.and_then(|v| v.as_str())
				.map(str::trim)
				.filter(|s| !s.is_empty())
				.map(PathBuf::from)
				.unwrap_or_else(|| self.default_data_dir.clone());
			let instances_dir = parsed
				.get("instancesDir")
				.and_then(|v| v.as_str())
				.map(str::trim)
				.filter(|s| !s.is_empty())
				.map(PathBuf::from)
				.unwrap_or_else(|| self.default_instances_dir.clone());
			return PathsConfig {
				data_dir: data_dir.to_string_lossy().into_owned(),
				instances_dir: instances_dir.to_string_lossy().into_owned(),
			};
		}
		PathsConfig {
			data_dir: self.default_data_dir.to_string_lossy().into_owned(),
			instances_dir: self.default_instances_dir.to_string_lossy().into_owned(),
		}
	}

	pub fn save_paths(&self, cfg: &PathsConfig) -> Result<(), String> {
		let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
		atomic_write_string(&self.paths_file(), &json, true)
	}

	pub fn data_dir(&self) -> PathBuf {
		PathBuf::from(self.read_paths().data_dir)
	}

	pub fn instances_dir(&self) -> PathBuf {
		PathBuf::from(self.read_paths().instances_dir)
	}

	pub fn minecraft_dir(&self) -> PathBuf {
		self.data_dir().join("minecraft")
	}

	pub fn runtime_dir(&self) -> PathBuf {
		self.data_dir().join("runtime")
	}

	pub fn locales_dir(&self) -> PathBuf {
		self.data_dir().join("locales")
	}

	pub fn launcher_paths(&self) -> LauncherPaths {
		let cur = self.read_paths();
		LauncherPaths {
			data_dir: cur.data_dir,
			instances_dir: cur.instances_dir,
			config_dir: self.bootstrap_dir.to_string_lossy().into_owned(),
			default_data_dir: self.default_data_dir.to_string_lossy().into_owned(),
			default_instances_dir: self.default_instances_dir.to_string_lossy().into_owned(),
		}
	}

	pub fn running_instance_ids(&self) -> Vec<String> {
		self.running_games
			.lock()
			.map(|m| m.keys().cloned().collect())
			.unwrap_or_default()
	}

	pub fn system_info(&self) -> SystemHardwareInfo {
		let free_ram_mb = if let Ok(mut sys) = self.sys.lock() {
			sys.refresh_memory();
			(sys.available_memory() / (1024 * 1024)).max(512) as u32
		} else {
			4096
		};

		SystemHardwareInfo {
			total_ram_mb: self.static_hw.total_ram_mb,
			free_ram_mb,
			min_ram_mb: self.static_hw.min_ram_mb,
			max_ram_mb: self.static_hw.max_ram_mb,
			recommended_ram_mb: self.static_hw.recommended_ram_mb,
			cpu_cores: self.cpu_cores,
			cpu_model: self.cpu_model.clone(),
			tier_label: self.static_hw.tier_label.clone(),
			recommended_concurrency: self.static_hw.recommended_concurrency,
			recommended_jvm_args: self.static_hw.recommended_jvm_args.clone(),
			recommended_animations_mode: self.static_hw.recommended_animations_mode.clone(),
		}
	}

	pub fn read_settings(&self) -> UserSettings {
		let hw = &self.static_hw;
		let mut settings = UserSettings {
			player_name: "Player".into(),
			language: "ru".into(),
			custom_java_paths: HashMap::new(),
			default_ram_mb: hw.recommended_ram_mb,
			default_jvm_args: String::new(),
			auto_open_logs: false,
			custom_resolution: false,
			game_width: 1280,
			game_height: 720,
			preferred_source: "curseforge".into(),
			download_concurrency: hw.recommended_concurrency,
			account_mode: "offline".into(),
			use_ely_skins: true,
			animations_mode: "full".into(),
			animation_speed: "normal".into(),
			ambient_orbits: true,
			eula_notice_accepted: false,
			minimize_to_tray: true,
		};

		let raw_opt = fs::read_to_string(self.settings_file())
			.ok()
			.or_else(|| fs::read_to_string(self.settings_file().with_extension("bak")).ok());

		if let Some(raw) = raw_opt
			&& let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw)
		{
			if let Some(s) = v
				.get("playerName")
				.and_then(|x| x.as_str())
				.map(str::trim)
				.filter(|s| !s.is_empty())
			{
				settings.player_name = sanitize_player_name(s);
			}
			if let Some(s) = v.get("language").and_then(|x| x.as_str())
				&& let Some(id) = crate::i18n::normalize_language_id(s)
			{
				settings.language = id;
			}
			if let Some(obj) = v.get("customJavaPaths").and_then(|x| x.as_object()) {
				for (k, val) in obj {
					if let Some(p) = val.as_str().map(str::trim).filter(|s| !s.is_empty()) {
						settings.custom_java_paths.insert(k.clone(), p.to_string());
					}
				}
			}
			if let Some(n) = v.get("defaultRamMb").and_then(|x| x.as_u64()) {
				settings.default_ram_mb = (n as u32).clamp(hw.min_ram_mb, hw.max_ram_mb);
			}
			if let Some(s) = v.get("defaultJvmArgs").and_then(|x| x.as_str()) {
				settings.default_jvm_args = s.to_string();
			}
			if let Some(b) = v.get("autoOpenLogs").and_then(|x| x.as_bool()) {
				settings.auto_open_logs = b;
			}
			if let Some(b) = v.get("customResolution").and_then(|x| x.as_bool()) {
				settings.custom_resolution = b;
			}
			if let Some(n) = v.get("gameWidth").and_then(|x| x.as_u64()) {
				settings.game_width = (n as u32).clamp(640, 3840);
			}
			if let Some(n) = v.get("gameHeight").and_then(|x| x.as_u64()) {
				settings.game_height = (n as u32).clamp(480, 2160);
			}
			if let Some(s) = v.get("preferredSource").and_then(|x| x.as_str()) {
				settings.preferred_source = if s == "modrinth" {
					"modrinth"
				} else {
					"curseforge"
				}
				.into();
			}
			if let Some(n) = v.get("downloadConcurrency").and_then(|x| x.as_u64()) {
				settings.download_concurrency = (n as u32).clamp(2, 8);
			}
			if let Some(s) = v.get("accountMode").and_then(|x| x.as_str()) {
				settings.account_mode = match s {
					"ely" => "ely",
					"msa" => "msa",
					_ => "offline",
				}
				.into();
			}
			if let Some(b) = v.get("useElySkins").and_then(|x| x.as_bool()) {
				settings.use_ely_skins = b;
			}
			if let Some(s) = v.get("animationsMode").and_then(|x| x.as_str()) {
				settings.animations_mode = match s {
					"minimal" => "minimal",
					"off" => "off",
					_ => "full",
				}
				.into();
			}
			if let Some(s) = v.get("animationSpeed").and_then(|x| x.as_str()) {
				settings.animation_speed = match s {
					"slow" => "slow",
					"fast" => "fast",
					_ => "normal",
				}
				.into();
			}
			if let Some(b) = v.get("ambientOrbits").and_then(|x| x.as_bool()) {
				settings.ambient_orbits = b;
			}
			if let Some(b) = v.get("eulaNoticeAccepted").and_then(|x| x.as_bool()) {
				settings.eula_notice_accepted = b;
			}
			if let Some(b) = v.get("minimizeToTray").and_then(|x| x.as_bool()) {
				settings.minimize_to_tray = b;
			}
		}
		settings
	}

	pub fn update_settings(&self, patch: UserSettingsPatch) -> Result<UserSettings, String> {
		let hw = &self.static_hw;
		let mut cur = self.read_settings();

		if let Some(s) = patch.player_name {
			cur.player_name = sanitize_player_name(&s);
		}
		if let Some(s) = patch.language
			&& let Some(id) = crate::i18n::normalize_language_id(&s)
		{
			cur.language = id;
		}
		if let Some(paths) = patch.custom_java_paths {
			for (k, v) in paths {
				let trimmed = v.trim();
				if trimmed.is_empty() {
					cur.custom_java_paths.remove(&k);
				} else {
					cur.custom_java_paths.insert(k, trimmed.to_string());
				}
			}
		}
		if let Some(n) = patch.default_ram_mb {
			cur.default_ram_mb = n.clamp(hw.min_ram_mb, hw.max_ram_mb);
		}
		if let Some(s) = patch.default_jvm_args {
			cur.default_jvm_args = s.trim().to_string();
		}
		if let Some(b) = patch.auto_open_logs {
			cur.auto_open_logs = b;
		}
		if let Some(b) = patch.custom_resolution {
			cur.custom_resolution = b;
		}
		if let Some(n) = patch.game_width {
			cur.game_width = n.clamp(640, 3840);
		}
		if let Some(n) = patch.game_height {
			cur.game_height = n.clamp(480, 2160);
		}
		if let Some(s) = patch.preferred_source
			&& (s == "modrinth" || s == "curseforge")
		{
			cur.preferred_source = s;
		}
		if let Some(n) = patch.download_concurrency {
			cur.download_concurrency = n.clamp(2, 8);
		}
		if let Some(s) = patch.account_mode
			&& matches!(s.as_str(), "ely" | "msa" | "offline")
		{
			cur.account_mode = s;
		}
		if let Some(b) = patch.use_ely_skins {
			cur.use_ely_skins = b;
		}
		if let Some(s) = patch.animations_mode
			&& matches!(s.as_str(), "full" | "minimal" | "off")
		{
			cur.animations_mode = s;
		}
		if let Some(s) = patch.animation_speed
			&& matches!(s.as_str(), "slow" | "normal" | "fast")
		{
			cur.animation_speed = s;
		}
		if let Some(b) = patch.ambient_orbits {
			cur.ambient_orbits = b;
		}
		if let Some(b) = patch.eula_notice_accepted {
			cur.eula_notice_accepted = b;
		}
		if let Some(b) = patch.minimize_to_tray {
			cur.minimize_to_tray = b;
		}

		let json = serde_json::to_string_pretty(&cur).map_err(|e| e.to_string())?;
		atomic_write_string(&self.settings_file(), &json, true)?;
		Ok(cur)
	}

	pub fn settings_response(&self, settings: UserSettings) -> LauncherSettingsResponse {
		LauncherSettingsResponse {
			system_info: self.system_info(),
			has_curse_forge_key: !curseforge_api_key().trim().is_empty(),
			has_msa_client_id: msa_client_id().is_some(),
			data_dir: self.data_dir().to_string_lossy().into_owned(),
			instances_dir: self.instances_dir().to_string_lossy().into_owned(),
			settings,
		}
	}
}

pub fn sanitize_player_name(raw: &str) -> String {
	let cleaned: String = raw
		.chars()
		.filter(|c| c.is_ascii_alphanumeric() || *c == '_')
		.take(16)
		.collect();
	if cleaned.is_empty() {
		"Player".to_string()
	} else {
		cleaned
	}
}

pub fn resolve_absolute_path(raw: &str) -> PathBuf {
	let p = Path::new(raw.trim());
	if p.is_absolute() {
		p.to_path_buf()
	} else {
		std::env::current_dir().unwrap_or_default().join(p)
	}
}