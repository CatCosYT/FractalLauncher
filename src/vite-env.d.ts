/// <reference types="vite/client" />
import type { RpcActivityPayload } from "./types/rpc";

export type LoaderType = "vanilla" | "fabric" | "forge" | "neoforge";
export type ModrinthProjectType = "mod" | "modpack" | "resourcepack" | "shader";
export type AnimationsMode = "full" | "minimal" | "off";
export type AnimationSpeed = "slow" | "normal" | "fast";
export type AccountProvider = "offline" | "ely" | "msa";
export type AppLanguage = string;

export type ModUpdateOption = {
	provider: "curseforge" | "modrinth";
	versionId: string;
	fileId?: number;
	displayName: string;
	versionNumber?: string;
	fileName?: string;
	releaseType: "release" | "beta" | "alpha";
	fileDate?: string;
	downloadUrl?: string;
	changelog?: string;
};

export type ResolvedDependency = {
	provider: "curseforge" | "modrinth";
	projectId: string;
	modId?: number;
	versionId?: string;
	fileId?: number;
	title: string;
	fileName?: string;
	versionName?: string;
	logoUrl?: string;
	summary?: string;
	websiteUrl?: string;
	downloadUrl?: string;
	sha1?: string;
	sha512?: string;
	requiredBy?: string;
	required: boolean;
	dependencyType: "required" | "optional";
	downloadable: boolean;
	restricted: boolean;
	depth: number;
};

export type DependencyPlan = {
	items: ResolvedDependency[];
	requiredCount: number;
	optionalCount: number;
	alreadyInstalled: number;
	warnings: string[];
};

export type InstallDepsResult = {
	installed: string[];
	rescued: string[];
	failed: Array<[string, string]>;
};

export type ExportFolderInfo = {
	name: string;
	files: number;
	sizeBytes: number;
	recommended: boolean;
};

export type ExportPreview = {
	name: string;
	version: string;
	author: string;
	minecraftVersion: string;
	loaderType: string;
	loaderVersion: string;
	totalMods: number;
	modrinthMods: number;
	curseforgeMods: number;
	unindexedMods: number;
	overrideFolders: ExportFolderInfo[];
};

export type ExportModpackResult = {
	path: string;
	format: "mrpack" | "curseforge";
	indexedMods: number;
	bundledMods: number;
	skippedMods: number;
	overrideFiles: number;
	sizeBytes: number;
};

export type CrashIssue = {
	id: string;
	severity: "critical" | "warning" | "info";
	title: string;
	summary: string;
	recommendation: string;
	matchedLine?: string;
};

export type CrashAnalysis = {
	source: "crash-report" | "latest-log" | "none";
	fileName?: string;
	filePath?: string;
	timestamp?: string;
	exception?: string;
	minecraftVersion?: string;
	javaVersion?: string;
	issues: CrashIssue[];
	suspectedMods: string[];
	rawExcerpt: string;
	fullLength: number;
};

export type MpiModItem = {
	id: number;
	name: string;
	slug?: string;
	curseId?: number;
	modrinthId?: string;
	thumbnailUrl?: string;
};

export type MpiAuthorItem = {
	id: number;
	name: string;
	slug?: string;
	url?: string;
};

export type MpiTagItem = {
	id: string;
	name: string;
	slug?: string;
};

export type MpiModpackItem = {
	id: number;
	name: string;
	slug?: string;
	summary?: string;
	thumbnailUrl?: string;
	url?: string;
	authors: string[];
	mcVersions: string[];
	tags: string[];
	platforms: string[];
	downloads: number;
	modCount?: number;
	updatedAt?: string;
	curseId?: number;
	modrinthId?: string;
	modrinthSlug?: string;
};

export type MpiSearchArgs = {
	query?: string;
	includedMods?: number[];
	excludedMods?: number[];
	authorIds?: number[];
	authorQuery?: string;
	mcVersion?: string;
	tags?: string[];
	platform?: string;
	minMods?: number;
	maxMods?: number;
	sort?: string;
	sortOrder?: "asc" | "desc";
	limit?: number;
	page?: number;
};

export type MpiSearchResult = {
	total: number;
	page: number;
	limit: number;
	hasMore: boolean;
	finderUrl: string;
	items: MpiModpackItem[];
	cfProjects: any[];
	mrProjects: any[];
};

export type MpiModpackModEntry = {
	id: number;
	name: string;
	slug?: string;
	curseId?: number;
	modrinthId?: string;
	thumbnailUrl?: string;
	authors: string[];
	url?: string;
};

export type MpiPackModsResult = {
	modpackId: number;
	total: number;
	page: number;
	items: MpiModpackModEntry[];
};

export type CurseForgeHash = { value: string; algo: number };

export type StoredAccount = {
	id: string;
	provider: AccountProvider;
	username: string;
	uuid: string;
	updatedAt: string;
	ownsGame?: boolean;
	expiresAt?: number;
};

export type AccountsState = { activeId?: string; active?: StoredAccount; accounts: StoredAccount[] };
export type AccountActionResult = { ok: boolean; account?: StoredAccount; needsTwoFactor?: boolean; ownsGame?: boolean; error?: string };
export type AccountSkinHistoryItem = { id: string; url: string; dataUrl?: string; model: "classic" | "slim"; active: boolean };
export type AccountCapeItem = { id: string; alias: string; url: string; dataUrl?: string; active: boolean; provider: AccountProvider };
export type UnifiedSkinInfo = {
	provider: AccountProvider;
	username: string;
	skinDataUrl?: string;
	skinUrl?: string;
	capeDataUrl?: string;
	capeUrl?: string;
	model: "classic" | "slim";
	hasSkin: boolean;
	hasCape: boolean;
	canUpload: boolean;
	skinsHistory?: AccountSkinHistoryItem[];
	capes?: AccountCapeItem[];
};
export type UnifiedSkinActionResult = { ok: boolean; openWebRequired?: boolean; message: string };

export type ProfileModItem = {
	provider?: "curseforge" | "modrinth";
	modrinthProjectId?: string;
	modrinthVersionId?: string;
	sha1?: string;
	latestProvider?: "curseforge" | "modrinth";
	latestVersionId?: string;
	fileName: string;
	baseName: string;
	enabled: boolean;
	sizeBytes: number;
	modifiedAt: string;
	fingerprint?: number;
	modId?: number;
	fileId?: number;
	modName?: string;
	author?: string;
	summary?: string;
	logoUrl?: string;
	websiteUrl?: string;
	displayName?: string;
	fileDate?: string;
	updateAvailable?: boolean;
	latestFileId?: number;
	latestFileName?: string;
	latestDisplayName?: string;
	latestDownloadUrl?: string | null;
	availableUpdates?: ModUpdateOption[];
};

export type ProfileAssetItem = {
	name: string;
	fileName: string;
	enabled: boolean;
	isDirectory: boolean;
	sizeBytes: number;
	modifiedAt: string;
	iconDataUrl?: string | null;
};

export type RestrictedModFile = { projectID: number; fileID: number; fileName?: string; displayName?: string; projectName?: string; websiteUrl?: string; reason: string };
export type FailedModFile = { projectID: number; fileID: number; fileName?: string; reason: string };
export type ModrinthRescuedFile = { curseForgeProjectId: number; curseForgeFileId: number; modrinthProjectId: string; fileName: string; title: string };

export type InstalledInstanceMeta = {
	id: string; name: string; version: string; author: string; minecraftVersion: string;
	modLoaders: Array<{ id: string; primary?: boolean }>;
	source: "curseforge" | "modrinth" | "custom";
	modrinthProjectId?: string; modrinthVersionId?: string; modrinthRescuedFiles?: ModrinthRescuedFile[];
	projectId?: number; fileId?: number; fileName?: string; logoUrl?: string; iconFile?: string;
	websiteUrl?: string; summary?: string; description?: string; installedAt: string;
	status: "ready" | "partial"; modsTotal: number; modsInstalled: number; optionalSkipped: number;
	overridesExtracted: number; restrictedFiles: RestrictedModFile[]; failedFiles: FailedModFile[];
	ramMb?: number; jvmArgs?: string; playerName?: string; lastPlayedAt?: string;
	playTimeSeconds?: number; lastSessionSeconds?: number; launchCount?: number;
};

export type RuntimeStatus = { requiredJavaMajor: number; javaInstalled: boolean; loaderType: LoaderType; loaderVersion?: string; loaderInstalled: boolean };
export type InstalledInstance = { id: string; name: string; path: string; iconDataUrl?: string; meta: InstalledInstanceMeta; runtimeStatus: RuntimeStatus; running: boolean };
export type InstalledInstanceSummary = InstalledInstance;
export type JavaRuntimeInfo = { majorVersion: number; component: string; label: string; installed: boolean; versionName: string; javaPath: string; runtimeDir: string; source?: string; installedAt?: string };
export type InstalledLoaderInfo = { id: string; type: LoaderType; minecraftVersion: string; loaderVersion: string; javaMajorVersion: number; path: string; complete: boolean };
export type LoaderVersionOption = { version: string; recommended?: boolean; latest?: boolean; stable?: boolean };
export type RuntimeProgress = { target: "java" | "loader"; key: string; stage: string; message: string; completed?: number; total?: number };
export type InstallProgress = { taskId?: string; projectId: number; fileId: number; stage: string; message: string; completed?: number; total?: number };
export type InstallProgressPayload = InstallProgress;
export type DownloadResult = { path: string; fileName: string; provider?: "curseforge" | "modrinth"; projectTitle?: string };
export type InstallResult = { path: string; fileName: string; provider?: "curseforge" | "modrinth"; modId?: number; fileId?: number; displayName?: string; projectTitle?: string };
export type InstanceCreateResult = { id: string; path: string; meta: InstalledInstanceMeta };
export type InstanceUpdateResult = { meta: InstalledInstanceMeta; iconDataUrl?: string };
export type InstanceContentPayload = { instance: InstalledInstance; mods: ProfileModItem[]; resourcepacks: ProfileAssetItem[]; shaderpacks: ProfileAssetItem[] };
export type LauncherPaths = { dataDir: string; instancesDir: string; configDir: string; defaultDataDir: string; defaultInstancesDir: string };
export type StorageStats = LauncherPaths & { downloadsSizeBytes: number; instancesSizeBytes: number; runtimeSizeBytes: number; minecraftSizeBytes: number; instancesCount: number };
export type MsaState = { loggedIn: boolean; username?: string; uuid?: string; updatedAt?: string; expiresAt?: number };
export type MsaSkinInfo = { username: string; uuid: string; skinUrl?: string; skinVariant?: string; capeUrl?: string; hasSkin: boolean };
export type MsaLoginResult = { ok: boolean; account?: { username: string; uuid: string; updatedAt: string }; error?: string; ownsGame?: boolean };

export type SystemHardwareInfo = {
	totalRamMb: number; freeRamMb: number; minRamMb: number; maxRamMb: number; recommendedRamMb: number;
	cpuCores: number; cpuModel: string; tierLabel: string; recommendedConcurrency: number;
	recommendedJvmArgs: string; recommendedAnimationsMode: "full" | "minimal";
};

export type LauncherSettings = {
	accountMode: AccountProvider; language: AppLanguage; customJavaPaths?: Record<string, string>;
	systemInfo: SystemHardwareInfo; hasCurseForgeKey: boolean; hasMsaClientId: boolean;
	dataDir: string; instancesDir: string; playerName: string; defaultRamMb: number;
	defaultJvmArgs: string; autoOpenLogs: boolean; customResolution: boolean;
	gameWidth: number; gameHeight: number; preferredSource: "curseforge" | "modrinth";
	downloadConcurrency: number; useElySkins: boolean; animationsMode: AnimationsMode;
	animationSpeed: AnimationSpeed; ambientOrbits: boolean; eulaNoticeAccepted: boolean;
	minimizeToTray?: boolean;
};

export type ElyState = { loggedIn: boolean; username?: string; uuid?: string; updatedAt?: string };
export type ElySkinInfo = { username: string; skinDataUrl?: string; capeDataUrl?: string; model: "classic" | "slim"; hasSkin: boolean; hasCape: boolean; isDefault?: boolean };
export type AppUpdateInfo = {
	available: boolean; critical?: boolean; currentVersion: string; latestVersion: string;
	tagName: string; releaseName: string; body: string; publishedAt: string; htmlUrl: string;
	downloadUrl?: string | null; assetName?: string | null; assetSize?: number | null;
	assetSha256?: string | null;
};

export interface LauncherAPI {
	getAccountsState(): Promise<AccountsState>;
	setActiveAccount(id: string): Promise<AccountsState>;
	addOfflineAccount(username: string): Promise<AccountActionResult>;
	loginElyAccount(args: { username: string; password: string; totp?: string }): Promise<AccountActionResult>;
	loginMsaAccount(): Promise<AccountActionResult>;
	removeAccount(id: string): Promise<AccountsState>;
	getAccountSkin(args?: { accountId?: string; username?: string; model?: "classic" | "slim"; forceRefresh?: boolean }): Promise<UnifiedSkinInfo>;
	fetchSkinPng: (args: { url: string; fileName?: string }) => Promise<{ filePath: string; dataUrl: string; fileName: string }>;
	uploadAccountSkin: (args: { accountId?: string; filePath?: string; dataUrl?: string; model: "classic" | "slim" }) => Promise<UnifiedSkinActionResult>;
	equipAccountHistorySkin(args: { accountId?: string; url: string; model: "classic" | "slim" }): Promise<UnifiedSkinActionResult>;
	setAccountCape(args: { accountId?: string; capeId?: string | null }): Promise<UnifiedSkinActionResult>;
	resetAccountSkin(accountId?: string): Promise<UnifiedSkinActionResult>;

	mpiSearchMods(query: string, limit?: number): Promise<MpiModItem[]>;
	mpiSearchAuthors(query: string, limit?: number): Promise<MpiAuthorItem[]>;
	mpiGetTags(): Promise<MpiTagItem[]>;
	mpiSearchModpacks(args: MpiSearchArgs): Promise<MpiSearchResult>;
	mpiGetModpackMods(modpackId: number, limit?: number, page?: number): Promise<MpiPackModsResult>;

	checkAppUpdate(args: { currentVersion: string; includePrerelease?: boolean }): Promise<AppUpdateInfo>;
	installAppUpdate(args: { taskId?: string; downloadUrl: string; assetName: string; assetSize?: number; assetSha256?: string }): Promise<void>;
	onAppUpdateProgress(cb: (payload: { taskId?: string; stage: string; message: string; completed?: number; total?: number }) => void): () => void;

	onTrayNavigate(cb: (target: "instances" | "catalog" | "settings") => void): () => void;

	resolveDependencies(args: { instanceId: string; provider?: "curseforge" | "modrinth"; projectId?: string; versionId?: string; modId?: number; fileId?: number; includeOptional?: boolean;}): Promise<DependencyPlan>;
	installDependencies(args: { taskId?: string; instanceId: string; items: ResolvedDependency[] }): Promise<InstallDepsResult>;
	getExportPreview(instanceId: string): Promise<ExportPreview>;
	pickExportPath(args: { name: string; version: string; format: "mrpack" | "curseforge" }): Promise<string | null>;
	exportModpack(args: { instanceId: string; format: "mrpack" | "curseforge"; destPath: string; name: string; version: string; author: string; summary?: string; overrides: string[]; includeUnindexedMods: boolean; includeDisabledMods: boolean }): Promise<ExportModpackResult>;
	analyzeCrash(args: { instanceId: string; extraLog?: string }): Promise<CrashAnalysis>;
	uploadCrashMclogs(args: { instanceId: string; extraLog?: string }): Promise<string>;

	pickJavaExecutable(): Promise<string | null>;
	setCustomJavaPath(args: { majorVersion: number; javaPath?: string | null }): Promise<LauncherSettings>;
	listLanguages(): Promise<import("./locales").LanguageList>;
	getLanguage(id: string): Promise<import("./locales").LanguagePack>;
	saveLanguage(pack: import("./locales").LanguagePack): Promise<import("./locales").LanguageMeta>;
	createLanguage(args: { id: string; name: string; englishName?: string; badge?: string; direction?: string; copyFrom?: string; strings?: Record<string, string> }): Promise<import("./locales").LanguageMeta>;
	deleteLanguage(id: string): Promise<import("./locales").LanguageList>;
	resetLanguage(id: string): Promise<import("./locales").LanguagePack>;
	setActiveLanguage(id: string): Promise<import("./locales").LanguageList>;
	openLocalesFolder(): Promise<{ ok: boolean }>;
	importLanguage(replace?: boolean): Promise<import("./locales").LanguageMeta | null>;
	exportLanguage(id: string): Promise<string | null>;
	setAccountLabel(args: { id: string; label?: string | null }): Promise<AccountsState>;
	reorderAccounts(ids: string[]): Promise<AccountsState>;
	touchAccount(id: string): Promise<AccountsState>;

	msaGetState(): Promise<MsaState>;
	msaOpenBrowserAndWait(): Promise<MsaLoginResult>;
	msaLogout(): Promise<{ ok: boolean }>;
	msaGetSkin(): Promise<MsaSkinInfo>;
	msaUploadSkin(args: { filePath: string; variant: "SLIM" | "CLASSIC" }): Promise<{ ok: boolean }>;

	pickModrinthModpackMrpack(): Promise<{ filePath: string; fileName: string } | null>;
	importModrinthModpackMrpack(args: { taskId?: string; filePath: string }): Promise<{ path: string; meta: InstalledInstanceMeta }>;
	duplicateInstance(args: { sourceId: string; newName: string }): Promise<{ id: string; path: string; name: string }>;
	createInstanceShortcut(args: { instanceId: string; name: string }): Promise<{ path: string }>;
	takePendingLaunch(): Promise<string | null>;
	clearWebCache(): void;
	getResourceUsage(): { images: { count: number; size: number; liveSize: number }; [k: string]: any };

	getSettings(): Promise<LauncherSettings>;
	updateSettings(next: Partial<LauncherSettings>): Promise<LauncherSettings>;
	getPaths(): Promise<LauncherPaths>;
	setPaths(args: { dataDir?: string; instancesDir?: string; moveExisting?: boolean }): Promise<LauncherPaths>;
	resetPaths(): Promise<LauncherPaths>;
	getStorageStats(): Promise<StorageStats>;
	clearDownloadsCache(): Promise<{ freedBytes: number }>;
	openDataFolder(kind: "root" | "config" | "instances" | "downloads" | "minecraft" | "runtime"): Promise<{ ok: boolean }>;

	searchCurseForge(args: { query?: string; type?: string; classId?: number; gameVersion?: string; modLoader?: string; categoryIds?: number[]; sortField?: number; sortOrder?: "asc" | "desc"; pageSize?: number; index?: number }): Promise<any>;
	getCurseForgeDetails(modId: number): Promise<any>;
	getCurseForgeFiles(args: { modId: number; index?: number; pageSize?: number }): Promise<any>;
	getCurseForgeCategories(classId: number): Promise<any>;
	pickCurseForgeModpackZip(): Promise<{ filePath: string; fileName: string } | null>;
	importCurseForgeModpackZip(args: { taskId?: string; filePath: string }): Promise<{ path: string; meta: InstalledInstanceMeta }>;
	cancelDownload(taskId: string): Promise<{ ok: boolean; active?: boolean }>;
	downloadLatestCurseForgeFile(args: { taskId?: string; projectId: number; projectName: string; kind: string; gameVersion?: string }): Promise<DownloadResult>;
	downloadCurseForgeFile(item: { taskId?: string; url?: string; modId?: number; fileId?: number; fileName: string; projectName: string; kind: string }): Promise<DownloadResult>;
	installToInstance(args: { taskId?: string; url?: string; modId?: number; fileId?: number; fileName: string; instanceId: string; kind: "mods" | "resourcepacks" | "shaders"; modMeta?: any }): Promise<InstallResult>;
	installProjectToProfile(args: { taskId?: string; instanceId: string; projectId: number; kind: "mods" | "resourcepacks" | "shaders"; mcVersion?: string; modLoader?: string }): Promise<InstallResult>;
	installCurseForgeModpack(args: { taskId?: string; projectId: number; fileId: number; projectName: string; fileName?: string; downloadUrl?: string; logoUrl?: string; websiteUrl?: string; summary?: string; description?: string }): Promise<{ path: string; meta: InstalledInstanceMeta }>;
	onInstallProgress(cb: (payload: InstallProgress) => void): () => void;
	getCurseForgeFileChangelog(modId: number, fileId: number): Promise<string>;

	getModrinthCategories(projectType: ModrinthProjectType): Promise<any>;
	searchModrinth(args: { query?: string; projectType: ModrinthProjectType; gameVersion?: string; modLoader?: string; categories?: string[]; sort?: "relevance" | "downloads" | "follows" | "newest" | "updated"; limit?: number; offset?: number }): Promise<any>;
	getModrinthDetails(idOrSlug: string): Promise<any>;
	downloadModrinthVersion(args: { taskId?: string; url: string; fileName: string; projectName: string; kind: string; sha1?: string }): Promise<{ path: string; fileName: string }>;
	downloadLatestModrinth(args: { taskId?: string; projectId: string; projectName: string; projectType: ModrinthProjectType; gameVersion?: string; modLoader?: string }): Promise<{ path: string; fileName: string }>;
	installModrinthToProfile(args: { taskId?: string; instanceId: string; projectId: string; versionId?: string; kind: "mods" | "resourcepacks" | "shaders"; mcVersion?: string; modLoader?: string }): Promise<{ path: string; fileName: string; displayName: string }>;
	installModrinthModpack(args: { taskId?: string; projectId: string; versionId?: string }): Promise<{ path: string; meta: InstalledInstanceMeta }>;

	createInstance(args: { name: string; mcVersion: string; loader: LoaderType; loaderVersion?: string; ramMb?: number; playerName?: string; jvmArgs?: string; summary?: string; description?: string; logoUrl?: string; iconSourcePath?: string; installEnvironment?: boolean }): Promise<InstanceCreateResult>;
	updateInstance(args: { id: string; name?: string; version?: string; author?: string; minecraftVersion?: string; loaderType?: LoaderType; loaderVersion?: string; ramMb?: number | null; playerName?: string; jvmArgs?: string; summary?: string; description?: string; logoUrl?: string; clearIcon?: boolean }): Promise<InstanceUpdateResult>;
	chooseInstanceIcon(args?: { instanceId?: string }): Promise<{ iconFile: string; iconDataUrl?: string } | { sourcePath: string; iconDataUrl?: string } | null>;
	deleteInstance(id: string): Promise<{ ok: boolean }>;
	listInstances(): Promise<InstalledInstance[]>;
	getInstanceContent(instanceId: string): Promise<InstanceContentPayload>;
	identifyInstanceMods(instanceId: string): Promise<ProfileModItem[]>;
	checkInstanceModUpdates(instanceId: string): Promise<ProfileModItem[]>;
	updateInstanceMod(args: { taskId?: string; instanceId: string; fileName: string; provider?: "curseforge" | "modrinth"; modId?: number; newFileId?: number; newVersionId?: string }): Promise<ProfileModItem[]>;
	toggleInstanceAsset(args: { instanceId: string; folder: "mods" | "resourcepacks" | "shaderpacks"; fileName: string }): Promise<{ fileName: string; enabled: boolean }>;
	deleteInstanceAsset(args: { instanceId: string; folder: "mods" | "resourcepacks" | "shaderpacks"; fileName: string }): Promise<{ ok: boolean }>;
	importInstanceAsset(args: { instanceId: string; folder: "mods" | "resourcepacks" | "shaderpacks" }): Promise<{ imported: number }>;
	openInstanceFolder(args: { id: string; sub?: "mods" | "resourcepacks" | "shaderpacks" }): Promise<{ ok: boolean }>;

	launchGame(instanceId: string): Promise<any>;
	stopGame(instanceId: string): Promise<{ stopped: boolean }>;
	onGameLog(cb: (payload: { instanceId: string; line: string }) => void): () => void;
	onGameStatus(cb: (payload: { instanceId: string; state: string; [k: string]: any }) => void): () => void;

	listJavaRuntimes(): Promise<JavaRuntimeInfo[]>;
	installJavaRuntime(majorOrComponent: number | string): Promise<JavaRuntimeInfo>;
	getMinecraftVersions(): Promise<{ latest: { release: string; snapshot: string }; versions: Array<{ id: string; type: string; releaseTime: string }> }>;
	getLoaderVersions(args: { loader: LoaderType; mcVersion: string }): Promise<LoaderVersionOption[]>;
	listInstalledLoaders(): Promise<InstalledLoaderInfo[]>;
	installLoader(args: { loader: LoaderType; mcVersion: string; loaderVersion?: string }): Promise<InstalledLoaderInfo>;
	openRuntimeFolder(args: { kind: "runtime" | "minecraft" }): Promise<{ ok: boolean }>;
	onRuntimeProgress(cb: (payload: RuntimeProgress) => void): () => void;

	getElyState(): Promise<ElyState>;
	loginEly(args: { username: string; password: string; totp?: string }): Promise<{ ok: true; account: { username: string; uuid: string; updatedAt: string } } | { ok: false; needsTwoFactor: boolean; error: string }>;
	logoutEly(): Promise<{ ok: boolean }>;
	getElySkin(arg?: string | { username?: string; model?: "classic" | "slim" }): Promise<ElySkinInfo>;
	pickSkinFile(): Promise<{ filePath: string; dataUrl: string; fileName: string } | null>;
	uploadElySkin(args: { filePath: string; model: "classic" | "slim" }): Promise<{ ok: boolean; openWebRequired?: boolean; message: string }>;
	resetElySkin(): Promise<{ ok: boolean; openWebRequired?: boolean; message: string }>;
	openElySkinsPortal(url?: string): Promise<{ ok: boolean }>;

	chooseDirectory(): Promise<string | null>;
	importModpack(args: { taskId?: string; filePath: string }): Promise<{ path: string; meta: InstalledInstanceMeta }>;
	pickModpackFile(): Promise<{ filePath: string; fileName: string } | null>;
}

declare global {
	interface Window {
		launcher: LauncherAPI;
		discordRpc?: { updateActivity: (payload: RpcActivityPayload) => void };
	}
}

export {};