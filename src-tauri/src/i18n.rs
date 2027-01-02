use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::config::{AppState, UserSettingsPatch};
use crate::utils::{atomic_write_string, resolve_safe_sub_path};

pub const BUILTIN_IDS: [&str; 2] = ["ru", "en"];
const MAX_KEYS: usize = 6000;
const MAX_KEY_LEN: usize = 200;
const MAX_VAL_LEN: usize = 20_000;
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

fn default_direction() -> String {
	"ltr".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguagePack {
	#[serde(default)]
	pub id: String,
	#[serde(default)]
	pub name: String,
	#[serde(default)]
	pub english_name: String,
	#[serde(default)]
	pub badge: String,
	#[serde(default = "default_direction")]
	pub direction: String,
	#[serde(default)]
	pub strings: BTreeMap<String, String>,
	#[serde(default)]
	pub version: u32,
	#[serde(default)]
	pub updated_at: String,
	#[serde(skip_deserializing)]
	pub builtin: bool,
	#[serde(skip_deserializing)]
	pub file_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageMeta {
	pub id: String,
	pub name: String,
	pub english_name: String,
	pub badge: String,
	pub direction: String,
	pub builtin: bool,
	pub file_name: String,
	pub keys: usize,
	pub reference_keys: usize,
	pub missing_keys: usize,
	pub coverage: u32,
	pub version: u32,
	pub updated_at: String,
	pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageList {
	pub dir: String,
	pub active_id: String,
	pub reference_id: String,
	pub languages: Vec<LanguageMeta>,
	pub broken: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageSeed {
	pub name: Option<String>,
	pub english_name: Option<String>,
	pub badge: Option<String>,
	pub direction: Option<String>,
	#[serde(default)]
	pub strings: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageCreateArgs {
	pub id: String,
	pub name: String,
	pub english_name: Option<String>,
	pub badge: Option<String>,
	pub direction: Option<String>,
	pub copy_from: Option<String>,
	#[serde(default)]
	pub strings: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncDefaultsResult {
	pub created: Vec<String>,
	pub updated: Vec<String>,
	pub added_keys: usize,
	pub languages: Vec<LanguageMeta>,
}

pub fn normalize_language_id(raw: &str) -> Option<String> {
	let s = raw.trim();
	if s.len() < 2 || s.len() > 20 {
		return None;
	}
	let mut parts = s.split('-');
	let base = parts.next().unwrap_or("");
	if !(2..=3).contains(&base.len()) || !base.chars().all(|c| c.is_ascii_lowercase()) {
		return None;
	}
	if !parts.all(|p| !p.is_empty() && p.len() <= 8 && p.chars().all(|c| c.is_ascii_alphanumeric()))
	{
		return None;
	}
	Some(s.to_string())
}

fn validate_strings(map: &BTreeMap<String, String>) -> Result<(), String> {
	if map.len() > MAX_KEYS {
		return Err(format!(
			"Слишком много ключей: {} (лимит {MAX_KEYS}).",
			map.len()
		));
	}
	for (k, v) in map {
		if k.trim().is_empty() || k.len() > MAX_KEY_LEN {
			return Err("Пустой или слишком длинный ключ перевода.".into());
		}
		if k.chars().any(|c| c.is_control()) || k.contains('\u{0}') {
			return Err(format!("Недопустимые символы в ключе «{k}»."));
		}
		if v.len() > MAX_VAL_LEN {
			return Err(format!("Значение ключа «{k}» слишком длинное."));
		}
	}
	Ok(())
}

fn lock(state: &AppState) -> std::sync::MutexGuard<'_, ()> {
	state.languages_lock.lock().unwrap_or_else(|e| e.into_inner())
}

fn defaults_dir(state: &AppState) -> PathBuf {
	state.locales_dir().join("defaults")
}

fn ensure_dirs(state: &AppState) -> Result<(), String> {
	fs::create_dir_all(state.locales_dir()).map_err(|e| e.to_string())?;
	fs::create_dir_all(defaults_dir(state)).map_err(|e| e.to_string())
}

fn pack_path(state: &AppState, id: &str) -> Result<PathBuf, String> {
	let id = normalize_language_id(id)
		.ok_or_else(|| "Некорректный код языка (пример: ru, en, uk, pt-BR).".to_string())?;
	resolve_safe_sub_path(&state.locales_dir(), &format!("{id}.json"))
}

fn default_path(state: &AppState, id: &str) -> Result<PathBuf, String> {
	let id = normalize_language_id(id).ok_or_else(|| "Некорректный код языка.".to_string())?;
	resolve_safe_sub_path(&defaults_dir(state), &format!("{id}.json"))
}

fn read_pack_at(path: &Path, id_hint: &str) -> Result<LanguagePack, String> {
	let meta = fs::metadata(path).map_err(|e| e.to_string())?;
	if meta.len() > MAX_FILE_BYTES {
		return Err(format!(
			"Файл языка больше {} МБ.",
			MAX_FILE_BYTES / 1024 / 1024
		));
	}
	let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
	let mut pack: LanguagePack = serde_json::from_str(&raw)
		.map_err(|e| format!("Не удалось разобрать {}: {e}", path.display()))?;
	pack.id = id_hint.to_string();
	pack.file_name = format!("{id_hint}.json");
	pack.builtin = BUILTIN_IDS.contains(&id_hint);
	if pack.name.trim().is_empty() {
		pack.name = pack.id.clone();
	}
	if pack.english_name.trim().is_empty() {
		pack.english_name = pack.name.clone();
	}
	if pack.badge.trim().is_empty() {
		pack.badge = pack.id.chars().take(2).collect::<String>().to_uppercase();
	}
	if pack.direction != "rtl" {
		pack.direction = "ltr".into();
	}
	Ok(pack)
}

fn write_pack_to(path: &Path, pack: &LanguagePack) -> Result<(), String> {
	let json = serde_json::to_string_pretty(pack).map_err(|e| e.to_string())?;
	atomic_write_string(path, &json, true)
}

fn write_pack(state: &AppState, pack: &LanguagePack) -> Result<(), String> {
	let path = pack_path(state, &pack.id)?;
	write_pack_to(&path, pack)
}

fn scan(state: &AppState) -> (Vec<LanguagePack>, Vec<String>) {
	let mut packs = Vec::new();
	let mut broken = Vec::new();
	let Ok(rd) = fs::read_dir(state.locales_dir()) else {
		return (packs, broken);
	};
	for entry in rd.flatten() {
		let path = entry.path();
		if !path.is_file() {
			continue;
		}
		if path
			.extension()
			.and_then(|s| s.to_str())
			.map(|s| s.eq_ignore_ascii_case("json"))
			!= Some(true)
		{
			continue;
		}
		let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
			continue;
		};
		let Some(id) = normalize_language_id(stem) else {
			broken.push(entry.file_name().to_string_lossy().into_owned());
			continue;
		};
		match read_pack_at(&path, &id) {
			Ok(p) => packs.push(p),
			Err(_) => broken.push(entry.file_name().to_string_lossy().into_owned()),
		}
	}
	packs.sort_by(|a, b| {
		let rank = |id: &str| BUILTIN_IDS.iter().position(|x| *x == id).unwrap_or(99);
		rank(&a.id)
			.cmp(&rank(&b.id))
			.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
	});
	(packs, broken)
}

fn reference_keys(state: &AppState, packs: &[LanguagePack]) -> (String, BTreeSet<String>) {
	if let Ok(p) = default_path(state, "en")
		&& let Ok(pack) = read_pack_at(&p, "en")
	{
		return ("en".into(), pack.strings.keys().cloned().collect());
	}
	for id in ["en", "ru"] {
		if let Some(p) = packs.iter().find(|p| p.id == id) {
			return (id.into(), p.strings.keys().cloned().collect());
		}
	}
	let mut all = BTreeSet::new();
	for p in packs {
		all.extend(p.strings.keys().cloned());
	}
	("en".into(), all)
}

fn meta_of(pack: &LanguagePack, reference: &BTreeSet<String>, active: &str) -> LanguageMeta {
	let missing = reference
		.iter()
		.filter(|k| !pack.strings.contains_key(*k))
		.count();
	let total = reference.len();
	let coverage = if total == 0 {
		100
	} else {
		(((total - missing) as f64 / total as f64) * 100.0).round() as u32
	};
	LanguageMeta {
		id: pack.id.clone(),
		name: pack.name.clone(),
		english_name: pack.english_name.clone(),
		badge: pack.badge.clone(),
		direction: pack.direction.clone(),
		builtin: pack.builtin,
		file_name: pack.file_name.clone(),
		keys: pack.strings.len(),
		reference_keys: total,
		missing_keys: missing,
		coverage,
		version: pack.version,
		updated_at: pack.updated_at.clone(),
		active: pack.id == active,
	}
}

pub fn is_installed(state: &AppState, id: &str) -> bool {
	pack_path(state, id).map(|p| p.is_file()).unwrap_or(false)
}

pub fn active_id(state: &AppState) -> String {
	let wanted = state.read_settings().language;
	if is_installed(state, &wanted) {
		return wanted;
	}
	for id in BUILTIN_IDS {
		if is_installed(state, id) {
			return id.into();
		}
	}
	scan(state)
		.0
		.first()
		.map(|p| p.id.clone())
		.unwrap_or_else(|| "ru".into())
}

pub fn list(state: &AppState) -> LanguageList {
	let _g = lock(state);
	let _ = ensure_dirs(state);
	let (packs, broken) = scan(state);
	let (reference_id, reference) = reference_keys(state, &packs);
	let active = active_id(state);
	LanguageList {
		dir: state.locales_dir().to_string_lossy().into_owned(),
		active_id: active.clone(),
		reference_id,
		languages: packs.iter().map(|p| meta_of(p, &reference, &active)).collect(),
		broken,
	}
}

pub fn get(state: &AppState, id: &str) -> Result<LanguagePack, String> {
	let _g = lock(state);
	let path = pack_path(state, id)?;
	if !path.is_file() {
		return Err(format!("Язык «{id}» не найден в папке локалей."));
	}
	let id = normalize_language_id(id).unwrap();
	read_pack_at(&path, &id)
}

pub fn missing_keys(state: &AppState, id: &str) -> Result<Vec<String>, String> {
	let _g = lock(state);
	let path = pack_path(state, id)?;
	if !path.is_file() {
		return Err(format!("Язык «{id}» не найден в папке локалей."));
	}
	let id = normalize_language_id(id).unwrap();
	let pack = read_pack_at(&path, &id)?;
	let (packs, _) = scan(state);
	let (_, reference) = reference_keys(state, &packs);
	Ok(reference
		.into_iter()
		.filter(|k| !pack.strings.contains_key(k))
		.collect())
}

pub fn save(state: &AppState, mut pack: LanguagePack) -> Result<LanguageMeta, String> {
	let _g = lock(state);
	ensure_dirs(state)?;
	let id = normalize_language_id(&pack.id).ok_or_else(|| "Некорректный код языка.".to_string())?;
	validate_strings(&pack.strings)?;
	pack.id = id.clone();
	if pack.name.trim().is_empty() {
		pack.name = id.clone();
	}
	if pack.english_name.trim().is_empty() {
		pack.english_name = pack.name.clone();
	}
	if pack.badge.trim().is_empty() {
		pack.badge = id.chars().take(2).collect::<String>().to_uppercase();
	}
	pack.direction = if pack.direction == "rtl" {
		"rtl".into()
	} else {
		"ltr".into()
	};
	pack.builtin = BUILTIN_IDS.contains(&id.as_str());
	pack.file_name = format!("{id}.json");
	let prev_version = pack_path(state, &id)
		.ok()
		.filter(|p| p.is_file())
		.and_then(|p| read_pack_at(&p, &id).ok())
		.map(|p| p.version)
		.unwrap_or(0);
	pack.version = prev_version + 1;
	pack.updated_at = Utc::now().to_rfc3339();
	write_pack(state, &pack)?;
	let (packs, _) = scan(state);
	let (_, reference) = reference_keys(state, &packs);
	let active = active_id(state);
	Ok(meta_of(&pack, &reference, &active))
}

pub fn create(state: &AppState, args: LanguageCreateArgs) -> Result<LanguageMeta, String> {
	let id = normalize_language_id(&args.id)
		.ok_or_else(|| "Некорректный код языка (пример: uk, de, pt-BR).".to_string())?;
	if is_installed(state, &id) {
		return Err(format!(
			"Язык «{id}» уже существует. Откройте его для редактирования."
		));
	}
	let strings = if let Some(map) = args.strings {
		map
	} else if let Some(src) = args.copy_from.as_deref() {
		get(state, src)?.strings
	} else {
		BTreeMap::new()
	};
	save(
		state,
		LanguagePack {
			id,
			name: args.name,
			english_name: args.english_name.unwrap_or_default(),
			badge: args.badge.unwrap_or_default(),
			direction: args.direction.unwrap_or_else(default_direction),
			strings,
			version: 0,
			updated_at: String::new(),
			builtin: false,
			file_name: String::new(),
		},
	)
}

pub fn delete(state: &AppState, id: &str) -> Result<LanguageList, String> {
	let id = normalize_language_id(id).ok_or_else(|| "Некорректный код языка.".to_string())?;
	if BUILTIN_IDS.contains(&id.as_str()) {
		return Err(
			"Встроенный язык нельзя удалить — его можно сбросить к исходному.".into(),
		);
	}
	{
		let _g = lock(state);
		let path = pack_path(state, &id)?;
		if path.is_file() {
			fs::remove_file(&path).map_err(|e| e.to_string())?;
			let _ = fs::remove_file(path.with_extension("bak"));
		}
	}
	if state.read_settings().language == id {
		let fallback = if is_installed(state, "ru") {
			"ru".to_string()
		} else {
			scan(state)
				.0
				.first()
				.map(|p| p.id.clone())
				.unwrap_or_else(|| "ru".into())
		};
		let _ = state.update_settings(UserSettingsPatch {
			language: Some(fallback),
			..Default::default()
		});
	}
	Ok(list(state))
}

pub fn reset(state: &AppState, id: &str) -> Result<LanguagePack, String> {
	let _g = lock(state);
	let id = normalize_language_id(id).ok_or_else(|| "Некорректный код языка.".to_string())?;
	let src = default_path(state, &id)?;
	if !src.is_file() {
		return Err("Исходная копия этого языка не найдена — сброс недоступен.".into());
	}
	let mut pack = read_pack_at(&src, &id)?;
	let dst = pack_path(state, &id)?;
	let prev = if dst.is_file() {
		read_pack_at(&dst, &id).map(|p| p.version).unwrap_or(0)
	} else {
		0
	};
	pack.version = prev + 1;
	pack.updated_at = Utc::now().to_rfc3339();
	write_pack(state, &pack)?;
	Ok(pack)
}

pub fn set_active(state: &AppState, id: &str) -> Result<LanguageList, String> {
	let id = normalize_language_id(id).ok_or_else(|| "Некорректный код языка.".to_string())?;
	if !is_installed(state, &id) {
		return Err(format!("Язык «{id}» не установлен."));
	}
	state.update_settings(UserSettingsPatch {
		language: Some(id),
		..Default::default()
	})?;
	Ok(list(state))
}

/// Раскладывает словари фронтенда по файлам:
/// - эталон в `defaults/{id}.json` всегда синхронизируется с актуальным seed;
/// - в рабочую копию `{id}.json` ДОБАВЛЯЮТСЯ только недостающие ключи,
///   никогда не перезаписывая пользовательские правки.
pub fn sync_defaults(
	state: &AppState,
	seeds: BTreeMap<String, LanguageSeed>,
) -> Result<SyncDefaultsResult, String> {
	let _g = lock(state);
	ensure_dirs(state)?;
	let mut created = Vec::new();
	let mut updated = Vec::new();
	let mut added_total = 0usize;

	for (raw_id, seed) in seeds {
		let Some(id) = normalize_language_id(&raw_id) else {
			continue;
		};
		validate_strings(&seed.strings)?;
		let name = seed.name.unwrap_or_else(|| id.clone());
		let english_name = seed.english_name.unwrap_or_else(|| name.clone());
		let badge = seed
			.badge
			.unwrap_or_else(|| id.chars().take(2).collect::<String>().to_uppercase());
		let direction: String = if seed.direction.as_deref() == Some("rtl") {
			"rtl".into()
		} else {
			"ltr".into()
		};

		// Эталон для сброса всегда обновляется при изменении встроенных переводов
		let dpath = default_path(state, &id)?;
		let existing_pristine = if dpath.is_file() {
			read_pack_at(&dpath, &id).ok()
		} else {
			None
		};
		let pristine_changed = match &existing_pristine {
			None => true,
			Some(p) => {
				p.strings != seed.strings
					|| p.name != name
					|| p.english_name != english_name
					|| p.badge != badge
					|| p.direction != direction
			}
		};
		if pristine_changed {
			let pristine = LanguagePack {
				id: id.clone(),
				name: name.clone(),
				english_name: english_name.clone(),
				badge: badge.clone(),
				direction: direction.clone(),
				strings: seed.strings.clone(),
				version: existing_pristine.map(|p| p.version + 1).unwrap_or(1),
				updated_at: Utc::now().to_rfc3339(),
				builtin: BUILTIN_IDS.contains(&id.as_str()),
				file_name: format!("{id}.json"),
			};
			write_pack_to(&dpath, &pristine)?;
		}

		// Рабочая копия: добавляем только отсутствующие ключи
		let path = pack_path(state, &id)?;
		if !path.is_file() {
			let pack = LanguagePack {
				id: id.clone(),
				name,
				english_name,
				badge,
				direction,
				strings: seed.strings.clone(),
				version: 1,
				updated_at: Utc::now().to_rfc3339(),
				builtin: BUILTIN_IDS.contains(&id.as_str()),
				file_name: format!("{id}.json"),
			};
			write_pack(state, &pack)?;
			created.push(id);
			continue;
		}
		let mut pack = read_pack_at(&path, &id)?;
		let mut added = 0usize;
		for (k, v) in &seed.strings {
			if !pack.strings.contains_key(k) {
				pack.strings.insert(k.clone(), v.clone());
				added += 1;
			}
		}
		if added > 0 {
			pack.version += 1;
			pack.updated_at = Utc::now().to_rfc3339();
			write_pack(state, &pack)?;
			updated.push(id);
			added_total += added;
		}
	}

	drop(_g);
	Ok(SyncDefaultsResult {
		created,
		updated,
		added_keys: added_total,
		languages: list(state).languages,
	})
}

pub fn import(state: &AppState, file_path: &str, replace: bool) -> Result<LanguageMeta, String> {
	let src = PathBuf::from(file_path.trim());
	if !src.is_file() {
		return Err("Файл языка не найден.".into());
	}
	let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("");
	let raw = fs::read_to_string(&src).map_err(|e| e.to_string())?;
	let probe: LanguagePack =
		serde_json::from_str(&raw).map_err(|e| format!("Некорректный JSON языка: {e}"))?;
	let id = normalize_language_id(if probe.id.trim().is_empty() {
		stem
	} else {
		&probe.id
	})
	.ok_or_else(|| "В файле нет корректного поля id.".to_string())?;
	if is_installed(state, &id) && !replace {
		return Err(format!(
			"Язык «{id}» уже установлен. Включите замену, чтобы перезаписать."
		));
	}
	save(state, LanguagePack { id, ..probe })
}

pub fn export(state: &AppState, id: &str, dest_dir: &str) -> Result<String, String> {
	let pack = get(state, id)?;
	let dir = PathBuf::from(dest_dir.trim());
	fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
	let dest = resolve_safe_sub_path(&dir, &format!("{}.json", pack.id))?;
	let json = serde_json::to_string_pretty(&pack).map_err(|e| e.to_string())?;
	fs::write(&dest, json).map_err(|e| e.to_string())?;
	Ok(dest.to_string_lossy().into_owned())
}