import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { LauncherAPI } from "./vite-env";
import type { RpcActivityPayload } from "./types/rpc";

function makeListener<T>(eventName: string, cb: (payload: T) => void): () => void {
	let cancelled = false;
	let unlisten: (() => void) | null = null;
	listen<T>(eventName, event => {
		if (!cancelled) cb(event.payload);
	})
		.then(fn => {
			if (cancelled) fn();
			else unlisten = fn;
		})
		.catch(err => {
			console.error(`[tauriBridge] listen("${eventName}") failed:`, err);
		});
	return () => {
		cancelled = true;
		unlisten?.();
	};
}

const api: LauncherAPI = {
	getAccountsState: () => invoke("accounts_get_state"),
	setActiveAccount: id => invoke("accounts_set_active", { id }),
	addOfflineAccount: username => invoke("accounts_add_offline", { username }),
	loginElyAccount: args => invoke("accounts_login_ely", { args }),
	loginMsaAccount: () => invoke("accounts_login_msa"),
	removeAccount: id => invoke("accounts_remove", { id }),
	getAccountSkin: args => invoke("accounts_get_skin", { args }),
	uploadAccountSkin: args => invoke("accounts_upload_skin", { args }),
	equipAccountHistorySkin: args => invoke("accounts_equip_history_skin", { args }),
	setAccountCape: args => invoke("accounts_set_cape", { args }),
	resetAccountSkin: accountId => invoke("accounts_reset_skin", { accountId }),
	setAccountLabel: args => invoke("accounts_set_label", { args }),
	reorderAccounts: ids => invoke("accounts_reorder", { args: { ids } }),
	touchAccount: id => invoke("accounts_touch", { id }),

	mpiSearchMods: (query, limit = 10) => invoke("mpi_search_mods", { query, limit }),
	mpiSearchAuthors: (query, limit = 8) => invoke("mpi_search_authors", { query, limit }),
	mpiGetTags: () => invoke("mpi_get_tags"),
	mpiSearchModpacks: args => invoke("mpi_search_modpacks", { args }),
	mpiGetModpackMods: (modpackId, limit = 100, page = 1) => invoke("mpi_get_modpack_mods", { modpackId, limit, page }),

	resolveDependencies: args => invoke("deps_resolve", { args }),
	installDependencies: args => invoke("deps_install", { args }),
	getExportPreview: instanceId => invoke("instances_export_preview", { instanceId }),
	pickExportPath: args => invoke("instances_pick_export_path", { args }),
	exportModpack: args => invoke("instances_export_modpack", { args }),
	analyzeCrash: args => invoke("crash_analyze", { args }),
	uploadCrashMclogs: args => invoke("crash_upload_mclogs", { args }),

	pickJavaExecutable: () => invoke("runtime_pick_java_exe"),
	setCustomJavaPath: args => invoke("runtime_set_custom_java", { args }),
	checkAppUpdate: args => invoke("app_check_update", { args }),
	installAppUpdate: args => invoke("app_install_update", { args }),
	onAppUpdateProgress: cb => makeListener("app:updateProgress", cb),
	listLanguages: () => invoke("i18n_list"),
	getLanguage: id => invoke("i18n_get", { id }),
	saveLanguage: pack => invoke("i18n_save", { pack }),
	createLanguage: args => invoke("i18n_create", { args }),
	deleteLanguage: id => invoke("i18n_delete", { id }),
	resetLanguage: id => invoke("i18n_reset", { id }),
	setActiveLanguage: id => invoke("i18n_set_active", { id }),
	openLocalesFolder: () => invoke("i18n_open_folder"),
	importLanguage: (replace = false) => invoke("i18n_import", { args: { replace } }),
	exportLanguage: id => invoke("i18n_export", { id }),

	getSettings: () => invoke("settings_get"),
	updateSettings: next => invoke("settings_update", { next }),
	getPaths: () => invoke("settings_get_paths"),
	setPaths: args => invoke("settings_set_paths", { args }),
	resetPaths: () => invoke("settings_reset_paths"),

	onTrayNavigate: cb => makeListener("tray:navigate", cb),

	msaGetState: () => invoke("msa_get_state"),
	msaOpenBrowserAndWait: () => invoke("msa_open_browser_and_wait"),
	msaLogout: () => invoke("msa_logout"),
	msaGetSkin: () => invoke("msa_get_skin"),
	msaUploadSkin: args => invoke("msa_upload_skin", { args }),

	getStorageStats: () => invoke("settings_get_storage_stats"),
	clearDownloadsCache: () => invoke("settings_clear_downloads_cache"),
	openDataFolder: kind => invoke("settings_open_data_folder", { kind }),
	clearWebCache: () => {},
	getResourceUsage: () => ({ images: { count: 0, size: 0, liveSize: 0 } }),

	duplicateInstance: args => invoke("instances_duplicate", { args }),
	createInstanceShortcut: args => invoke("instances_create_shortcut", { args }),
	takePendingLaunch: () => invoke("instances_take_pending_launch"),

	searchCurseForge: args => invoke("curseforge_search", { args }),
	getCurseForgeDetails: modId => invoke("curseforge_details", { modId }),
	getCurseForgeFiles: args => invoke("curseforge_files", { args }),
	getCurseForgeCategories: classId => invoke("curseforge_categories", { classId }),
	pickCurseForgeModpackZip: () => invoke("curseforge_pick_modpack_zip"),
	importCurseForgeModpackZip: args => invoke("curseforge_import_modpack_zip", { args }),
	cancelDownload: taskId => invoke("downloads_cancel", { taskId }),
	downloadLatestCurseForgeFile: args => invoke("curseforge_download_latest", { args }),
	downloadCurseForgeFile: item => invoke("curseforge_download", { item }),
	installToInstance: args => invoke("curseforge_install_to_instance", { args }),
	installProjectToProfile: args => invoke("curseforge_install_project_to_profile", { args }),
	installCurseForgeModpack: args => invoke("curseforge_install_modpack", { args }),
	onInstallProgress: cb => makeListener("curseforge:installProgress", cb),
	importModpack: args => invoke("instances_import_modpack", { args }),
	pickModpackFile: () => invoke("instances_pick_modpack_file"),
	getCurseForgeFileChangelog: (modId, fileId) => invoke("curseforge_file_changelog", { modId, fileId }),

	getModrinthCategories: projectType => invoke("modrinth_categories", { projectType }),
	searchModrinth: args => invoke("modrinth_search", { args }),
	getModrinthDetails: idOrSlug => invoke("modrinth_details", { idOrSlug }),
	downloadModrinthVersion: args => invoke("modrinth_download_version", { args }),
	downloadLatestModrinth: args => invoke("modrinth_download_latest", { args }),
	installModrinthToProfile: args => invoke("modrinth_install_to_profile", { args }),
	installModrinthModpack: args => invoke("modrinth_install_modpack", { args }),
	pickModrinthModpackMrpack: () => invoke("modrinth_pick_modpack_mrpack"),
	importModrinthModpackMrpack: args => invoke("modrinth_import_modpack_mrpack", { args }),

	createInstance: args => invoke("instances_create", { args }),
	updateInstance: args => invoke("instances_update", { args }),
	chooseInstanceIcon: args => invoke("instances_choose_icon", { args }),
	deleteInstance: id => invoke("instances_delete", { id }),
	listInstances: () => invoke("instances_list"),
	getInstanceContent: instanceId => invoke("instances_get_content", { instanceId }),
	identifyInstanceMods: instanceId => invoke("instances_identify_mods", { instanceId }),
	checkInstanceModUpdates: instanceId => invoke("instances_check_mod_updates", { instanceId }),
	updateInstanceMod: args => invoke("instances_update_mod", { args }),
	toggleInstanceAsset: args => invoke("instances_toggle_asset", { args }),
	deleteInstanceAsset: args => invoke("instances_delete_asset", { args }),
	importInstanceAsset: args => invoke("instances_import_asset", { args }),
	openInstanceFolder: args => invoke("instances_open_folder", { args }),

	launchGame: instanceId => invoke("game_launch", { instanceId }),
	stopGame: instanceId => invoke("game_stop", { instanceId }),
	onGameLog: cb => makeListener("game:log", cb),
	onGameStatus: cb => makeListener("game:status", cb),

	listJavaRuntimes: () => invoke("runtime_list_java"),
	installJavaRuntime: majorOrComponent => invoke("runtime_install_java", { majorOrComponent }),
	getMinecraftVersions: () => invoke("runtime_get_mc_versions"),
	getLoaderVersions: args => invoke("runtime_get_loader_versions", { args }),
	listInstalledLoaders: () => invoke("runtime_list_loaders"),
	installLoader: args => invoke("runtime_install_loader", { args }),
	openRuntimeFolder: args => invoke("runtime_open_folder", { args }),
	onRuntimeProgress: cb => makeListener("runtime:progress", cb),

	getElyState: () => invoke("ely_get_state"),
	loginEly: args => invoke("ely_login", { args }),
	logoutEly: () => invoke("ely_logout"),
	getElySkin: arg => invoke("ely_get_skin", { arg }),
	pickSkinFile: () => invoke("ely_pick_skin_file"),
	fetchSkinPng: args => invoke("ely_fetch_skin_png", { args }),
	uploadElySkin: args => invoke("ely_upload_skin", { args }),
	resetElySkin: () => invoke("ely_reset_skin"),
	openElySkinsPortal: url => invoke("ely_open_skins_portal", { url }),

	chooseDirectory: () => invoke("dialog_choose_directory")
};

if (!window.launcher) {
	window.launcher = api;
}

if (!window.discordRpc) {
	window.discordRpc = {
		updateActivity: (payload: RpcActivityPayload) => {
			void invoke("discord_rpc_update", { payload }).catch(() => {});
		}
	};
}
