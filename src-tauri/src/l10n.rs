use std::sync::RwLock;

static LANG: RwLock<Option<String>> = RwLock::new(None);

pub fn init(lang: &str) {
	let v = if lang.trim().to_lowercase().starts_with("ru") {
		"ru"
	} else {
		"en"
	};
	if let Ok(mut g) = LANG.write() {
		*g = Some(v.to_string());
	}
}

pub fn is_ru() -> bool {
	current() == "ru"
}

fn current() -> String {
	LANG.read()
		.ok()
		.and_then(|g| g.clone())
		.unwrap_or_else(|| "ru".into())
}

fn pair(key: &str) -> Option<(&'static str, &'static str)> {
	Some(match key {
		// runtime: java
		"rt.java.slot8" => ("Java 8 (Minecraft ≤ 1.16.5)", "Java 8 (Minecraft ≤ 1.16.5)"),
		"rt.java.slot17" => ("Java 17 (Minecraft 1.17 – 1.20.4)", "Java 17 (Minecraft 1.17 – 1.20.4)"),
		"rt.java.slot21" => ("Java 21 (Minecraft 1.20.5 – 1.21.x)", "Java 21 (Minecraft 1.20.5 – 1.21.x)"),
		"rt.java.slot25" => ("Java 25 (Новые версии / Snapshots)", "Java 25 (New versions / Snapshots)"),
		"rt.java.runtimeLabel" => ("Java Runtime", "Java Runtime"),
		"rt.java.custom" => ("Пользовательская Java", "Custom Java"),
		"rt.java.adoptiumWin" => (
			"Автораспаковка Adoptium ZIP поддерживается только на Windows; используйте Mojang runtime.",
			"Adoptium ZIP auto-extraction is supported only on Windows; use the Mojang runtime instead.",
		),
		"rt.java.adoptium.download" => ("Загружаем Eclipse Temurin Java {n}...", "Downloading Eclipse Temurin Java {n}..."),
		"rt.java.extract" => ("Распаковываем Java {n}...", "Extracting Java {n}..."),
		"rt.java.done" => ("Java {n} установлена.", "Java {n} installed."),
		"rt.java.manifest" => ("Загружаем список сборок Java {n}...", "Fetching the Java {n} runtime list..."),
		"rt.java.noBinary" => ("После распаковки Java {n} не найден исполняемый файл.", "Java {n} executable not found after extraction."),
		"rt.java.filesStart" => ("Загружаем файлы Java {n} (0/{total})...", "Downloading Java {n} files (0/{total})..."),
		"rt.java.corrupt" => ("Повреждён файл Java при загрузке: {rel}", "Java file corrupted during download: {rel}"),
		"rt.java.filesProgress" => ("Загружаем файлы Java {n} ({done}/{total})...", "Downloading Java {n} files ({done}/{total})..."),
		"rt.java.noBinaryDir" => ("Исполняемый файл Java не найден в {dir}.", "Java executable not found in {dir}."),
		"rt.java.installed" => ("Java {n} ({version}) установлена.", "Java {n} ({version}) installed."),
		"rt.java.noBuild" => ("Для платформы {os} не найдена сборка Java {n}.", "No Java {n} build found for platform {os}."),
		"rt.java.badManifest" => ("Некорректный манифест файлов Mojang Java Runtime.", "Invalid Mojang Java Runtime file manifest."),
		// runtime: minecraft / libs / assets
		"rt.mc.manifest" => ("Загружаем метаданные Minecraft {ver}...", "Fetching Minecraft {ver} metadata..."),
		"rt.mc.notFound" => ("Версия Minecraft {ver} не найдена в манифесте Mojang.", "Minecraft version {ver} not found in the Mojang manifest."),
		"rt.mc.noManifestUrl" => ("Отсутствует URL манифеста версии.", "Version manifest URL is missing."),
		"rt.mc.client" => ("Загружаем Minecraft {ver} client.jar...", "Downloading Minecraft {ver} client.jar..."),
		"rt.mc.noClient" => ("Для Minecraft {ver} отсутствует client.jar.", "client.jar is missing for Minecraft {ver}."),
		"rt.lib.check" => ("Проверяем библиотеки ({total})...", "Checking libraries ({total})..."),
		"rt.lib.progress" => ("Загрузка библиотек: {done} из {total}", "Downloading libraries: {done} of {total}"),
		"rt.assets.check" => ("Проверяем ресурсы игры ({total})...", "Checking game assets ({total})..."),
		"rt.assets.progress" => ("Загрузка ресурсов игры: {done} из {total}", "Downloading game assets: {done} of {total}"),
		"rt.vanilla.done" => ("Vanilla {ver} готова.", "Vanilla {ver} is ready."),
		// runtime: loaders
		"rt.fabric.install" => ("Устанавливаем Fabric Loader {ver} для {mc}...", "Installing Fabric Loader {ver} for {mc}..."),
		"rt.fabric.badProfile" => ("Fabric Meta вернул некорректный профиль.", "Fabric Meta returned an invalid profile."),
		"rt.fabric.libs" => ("Загрузка библиотек Fabric: {done}/{total}", "Downloading Fabric libraries: {done}/{total}"),
		"rt.fabric.done" => ("Fabric {ver} для {mc} установлен.", "Fabric {ver} for {mc} installed."),
		"rt.loader.noCompat" => ("Не найдена совместимая версия {loader} для Minecraft {ver}.", "No compatible {loader} version found for Minecraft {ver}."),
		"rt.loader.done" => ("{label} {ver} для {mc} установлен.", "{label} {ver} for {mc} installed."),
		"rt.installer.download" => ("Скачиваем установщик {label} {ver}...", "Downloading the {label} {ver} installer..."),
		"rt.installer.run" => ("Запускаем установщик {label} {ver}...", "Running the {label} {ver} installer..."),
		"rt.installer.timeout" => ("Установка загрузчика превысила лимит времени (15 минут).", "Loader installation timed out (15 minutes)."),
		"rt.installer.failed" => ("Установщик завершился с кодом {code}. {tail}", "Installer exited with code {code}. {tail}"),
		"rt.installer.noProfile" => ("Установщик {label} завершился, но профиль для {ver} не найден.", "The {label} installer finished, but no profile for {ver} was found."),
		// runtime: archives / launch / game
		"rt.zip.java" => ("Не удалось открыть архив Java: {e}", "Failed to open the Java archive: {e}"),
		"rt.zip.natives" => ("Не удалось открыть native-архив {path}: {e}", "Failed to open natives archive {path}: {e}"),
		"rt.mainClass.missing" => ("В профиле {id} отсутствует mainClass.", "Profile {id} has no mainClass."),
		"rt.libs.backfill" => ("[FractalLauncher] Догружаем недостающие библиотеки ({n})...", "[FractalLauncher] Backfilling missing libraries ({n})..."),
		"rt.launch.preparing" => ("Проверяем Java, ядро и библиотеки...", "Checking Java, core and libraries..."),
		"rt.launch.log" => (
			"[FractalLauncher] Запуск {id} (Java {java}, RAM {ram} MB, игрок {player}, UUID {uuid})",
			"[FractalLauncher] Launching {id} (Java {java}, RAM {ram} MB, player {player}, UUID {uuid})",
		),
		"rt.launch.running" => ("Запущена ({id})", "Running ({id})"),
		"rt.game.stopped" => ("[FractalLauncher] Игра завершена (код {code}).", "[FractalLauncher] Game finished (code {code})."),
		"rt.game.stoppedLabel" => ("Игра завершена", "Game finished"),
		"rt.game.crashed" => ("[FractalLauncher] Игра завершилась с ошибкой (код {code}).", "[FractalLauncher] Game crashed (code {code})."),
		"rt.game.crashedLabel" => ("Процесс завершился с кодом {code}", "Process exited with code {code}"),
		"rt.game.already" => ("Эта сборка уже запущена или подготавливается к запуску.", "This profile is already running or preparing to launch."),
		// updater
		"up.github.connect" => ("Не удалось связаться с GitHub: {e}", "Could not reach GitHub: {e}"),
		"up.github.status" => ("Ошибка GitHub API ({repo}): {e}", "GitHub API error ({repo}): {e}"),
		"up.github.parse" => ("Некорректный ответ GitHub: {e}", "Invalid GitHub response: {e}"),
		"up.win.only" => ("Автообновление через установщик поддерживается только на Windows.", "Auto-update via the installer is supported only on Windows."),
		"up.download.pair" => ("Скачивание: {dl} / {total} МБ", "Downloading: {dl} / {total} MB"),
		"up.download.single" => ("Скачивание: {dl} МБ", "Downloading: {dl} MB"),
		"up.verify" => ("Проверяем установщик...", "Verifying the installer..."),
		"up.sizeMismatch" => ("Размер установщика не совпал: {a} байт вместо {b}.", "Installer size mismatch: {a} bytes instead of {b}."),
		"up.sha256Mismatch" => ("Контрольная сумма SHA-256 установщика не совпала.", "Installer SHA-256 checksum mismatch."),
		"up.notExe" => ("Загруженный файл не является установщиком Windows.", "The downloaded file is not a Windows installer."),
		"up.launching" => ("Запускаем установщик...", "Launching the installer..."),
		"up.spawnFailed" => ("Не удалось запустить установщик: {e}", "Failed to launch the installer: {e}"),
		// tray
		"tray.open" => ("Открыть Fractal", "Open Fractal"),
		"tray.profiles" => ("Сборки", "Profiles"),
		"tray.catalog" => ("Каталог", "Catalog"),
		"tray.settings" => ("Настройки", "Settings"),
		"tray.runningNone" => ("Нет запущенных сборок", "No running profiles"),
		"tray.runningCount" => ("Запущено сборок: {n}", "Running profiles: {n}"),
		"tray.stopAll" => ("Остановить все игры", "Stop all games"),
		"tray.quit" => ("Выход", "Quit"),
		// discord / lolka rpc
		"rpc.idle" => ("Выбирает сборку", "Browsing profiles"),
		"rpc.loading" => ("Загружается...", "Loading..."),
		"rpc.menu" => ("В главном меню", "In the main menu"),
		"rpc.loadingWorld" => ("Загружает мир...", "Loading world..."),
		"rpc.singleplayer" => ("Одиночная игра", "Singleplayer"),
		"rpc.singleplayerWorld" => ("Одиночная игра • «{world}»", "Singleplayer • “{world}”"),
		"rpc.multiplayer" => ("На сервере", "On a server"),
		"rpc.multiplayerServer" => ("На сервере {server}", "On server {server}"),
		"rpc.playing" => ("Играет в {name}", "Playing {name}"),
		"rpc.launching" => ("Запускает {name}", "Launching {name}"),
		"rpc.preparing" => ("Готовим Java, ядро и библиотеки...", "Preparing Java, loader and libraries..."),
		"rpc.packPage" => ("Страница сборки", "Modpack page"),
		"rpc.extraPacks" => ("ещё {n} {word}", "+{n} more {word}"),
		"rpc.pack.one" => ("сборка", "profile"),
		"rpc.pack.few" => ("сборки", "profiles"),
		"rpc.pack.many" => ("сборок", "profiles"),
		_ => return None,
	})
}

pub fn t(key: &str) -> String {
	match pair(key) {
		Some((ru, en)) => (if current() == "ru" { ru } else { en }).to_string(),
		None => key.to_string(),
	}
}

pub fn f(key: &str, args: &[(&str, String)]) -> String {
	let mut s = t(key);
	for (k, v) in args {
		s = s.replace(&format!("{{{k}}}"), v);
	}
	s
}