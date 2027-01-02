import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
	Activity, AlertTriangle, Boxes, Check, CheckCircle2, ChevronRight, Coffee, Compass, Copy,
	Cpu, Download, ExternalLink, FolderCog, FolderOpen, Gauge, HardDrive, Info, Languages,
	Layers, Monitor, Palette, RefreshCw, Rocket, RotateCcw, Save, Search, ShieldAlert, Sliders,
	Sparkles, Terminal, Trash2, Users, X, Zap
} from "lucide-react";
import { copyText } from "../utils/helpers";
import LanguagePickerModal from "./LanguagePickerModal";
import AccountsPanel from "./AccountsPanel";
import SkinsPanel from "./SkinsPanel";
import EulaGate from "./EulaGate";
import { useI18n } from "../i18n";
import { APP_VERSION, APP_VERSION_FULL } from "../version";
import type {
	AccountProvider, AccountsState, AnimationsMode, AnimationSpeed, AppLanguage,
	AppUpdateInfo, InstalledLoaderInfo, JavaRuntimeInfo, LoaderType, LoaderVersionOption,
	RuntimeProgress, StorageStats, SystemHardwareInfo, UnifiedSkinInfo
} from "../vite-env";
import "../styles/settings.css";

export type SettingsTabId = "general" | "accounts" | "skins" | "launch" | "runtime" | "storage" | "about";
type Provider = "curseforge" | "modrinth";

export type SettingsDraft = {
	defaultRamMb: number;
	defaultJvmArgs: string;
	autoOpenLogs: boolean;
	minimizeToTray: boolean;
	customResolution: boolean;
	gameWidth: number;
	gameHeight: number;
	preferredSource: Provider;
	downloadConcurrency: number;
	useElySkins: boolean;
	animationsMode: AnimationsMode;
	animationSpeed: AnimationSpeed;
	ambientOrbits: boolean;
};

type Props = {
	initialTab: SettingsTabId;
	autoOpenAuth?: boolean;
	onAutoOpenAuthConsumed?: () => void;
	onSnoozeUpdate: () => void;
	onSkipUpdate: () => void;
	onClose: () => void;
	customJavaPaths?: Record<string, string>;
	onCustomJavaChange?: (next: Record<string, string>) => void;
	values: SettingsDraft;
	systemInfo: SystemHardwareInfo | null;
	effectiveSys: SystemHardwareInfo;
	hasMsaClientId: boolean;
	eulaAccepted: boolean;
	accountsState: AccountsState;
	sidebarAccountName: string;
	sidebarAccountSub: string;
	activeProvider: AccountProvider;
	onSaveDraft: (next: SettingsDraft) => Promise<void>;
	onChangeLanguage: (lang: AppLanguage) => Promise<void>;
	onAcceptEula: () => Promise<void>;
	onToggleElySkins: (val: boolean) => Promise<void>;
	onAccountsStateChange: (next: AccountsState) => void;
	onSkinChange: (skin: UnifiedSkinInfo | null) => void;
	onNotify: (msg: string) => void;
	onError: (msg: string) => void;
	javaList: JavaRuntimeInfo[];
	installedLoaders: InstalledLoaderInfo[];
	mcVersions: string[];
	loaderTabs: Array<{ id: LoaderType; label: string; descKey: string }>;
	selLoader: LoaderType;
	setSelLoader: (l: LoaderType) => void;
	selMcVersion: string;
	setSelMcVersion: (v: string) => void;
	loaderVersionOpts: LoaderVersionOption[];
	selLoaderVersion: string;
	setSelLoaderVersion: (v: string) => void;
	loaderOptsLoading: boolean;
	runtimeProgress: RuntimeProgress | null;
	activeRuntimeTask?: { title: string };
	isKeyRunning: (key: string) => boolean;
	onInstallJava: (major: number) => void;
	onInstallLoader: (loader: LoaderType, mcVer: string, loaderVer?: string) => void;
	onRefreshRuntime: () => void;
	storageStats: StorageStats | null;
	instancesCount: number;
	pathDataDir: string;
	setPathDataDir: (v: string) => void;
	pathInstancesDir: string;
	setPathInstancesDir: (v: string) => void;
	defaultDataDir: string;
	defaultInstancesDir: string;
	moveExistingPaths: boolean;
	setMoveExistingPaths: (v: boolean) => void;
	pathsBusy: boolean;
	onApplyPaths: () => void;
	onResetPaths: () => void;
	onRefreshStorage: () => void;
	fmtSize: (bytes: number) => number | string;
	appUpdate: AppUpdateInfo | null;
	updatingApp: boolean;
	checkingUpdate: boolean;
	onCheckUpdate: () => void;
	onInstallUpdate: () => void;
};

const JVM_PRESETS: { id: string; labelKey: string; args: string }[] = [
	{
		id: "g1", labelKey: "settings.jvm.g1",
		args: "-XX:+UseG1GC -XX:+ParallelRefProcEnabled -XX:MaxGCPauseMillis=200 -XX:+UnlockExperimentalVMOptions -XX:+DisableExplicitGC"
	},
	{
		id: "aikar", labelKey: "settings.jvm.aikar",
		args: "-XX:+UseG1GC -XX:+ParallelRefProcEnabled -XX:MaxGCPauseMillis=200 -XX:+UnlockExperimentalVMOptions -XX:+DisableExplicitGC -XX:G1NewSizePercent=30 -XX:G1MaxNewSizePercent=40 -XX:G1HeapRegionSize=8M -XX:G1ReservePercent=20 -XX:G1HeapWastePercent=5 -XX:G1MixedGCCountTarget=4 -XX:InitiatingHeapOccupancyPercent=15 -XX:SurvivorRatio=32 -XX:+PerfDisableSharedMem -XX:MaxTenuringThreshold=1"
	},
	{ id: "low", labelKey: "settings.jvm.low", args: "-XX:+UseSerialGC -Xss1M -XX:+DisableExplicitGC -Dfml.ignorePatchDiscrepancies=true" },
	{ id: "debug", labelKey: "settings.jvm.debug", args: "-XX:+UseG1GC -Dfml.ignoreInvalidMinecraftCertificates=true -Dfml.ignorePatchDiscrepancies=true -Dlog4j2.formatMsgNoLookups=true" }
];

const RES_PRESETS = [
	{ w: 1280, h: 720, label: "HD" },
	{ w: 1600, h: 900, label: "HD+" },
	{ w: 1920, h: 1080, label: "FHD" },
	{ w: 2560, h: 1440, label: "QHD" }
];

function gcd(a: number, b: number): number { return b === 0 ? a : gcd(b, a % b); }

function Card({ id, icon: Icon, title, desc, right, children }: {
	id?: string; icon: any; title: string; desc?: string; right?: ReactNode; children?: ReactNode;
}) {
	return (
		<section className="fxs-card" id={id}>
			<div className="fxs-card-head">
				<div className="fxs-card-ico"><Icon size={16} /></div>
				<div className="fxs-card-title">{title}</div>
				{right && <div className="fxs-card-right">{right}</div>}
			</div>
			{desc && <p className="fxs-card-desc">{desc}</p>}
			{children}
		</section>
	);
}

function Field({ label, hint, changed, children }: { label: string; hint?: string; changed?: boolean; children: ReactNode }) {
	const { t } = useI18n();
	return (
		<div className="fxs-field">
			<span className="fxs-field-label">
				{label}
				{changed && <i className="fxs-dot" title={t("common.unsaved")} />}
				{hint && <small>{hint}</small>}
			</span>
			{children}
		</div>
	);
}

export default function SettingsModal(props: Props) {
	const { lang, t, languages, activeMeta } = useI18n();
	const [langPickerOpen, setLangPickerOpen] = useState(false);

	const [tab, setTab] = useState<SettingsTabId>(props.initialTab);
	const [draft, setDraft] = useState<SettingsDraft>(props.values);
	const [saving, setSaving] = useState(false);
	const [query, setQuery] = useState("");
	const [guard, setGuard] = useState(false);
	const [jump, setJump] = useState<string | null>(null);
	const [coreFilter, setCoreFilter] = useState("");
	const [authOpen, setAuthOpen] = useState(false);
	const [accDropdownOpen, setAccDropdownOpen] = useState(false);
	const [eulaReview, setEulaReview] = useState(false);
	const [updAuto, setUpdAuto] = useState(() => { try { return localStorage.getItem("fl_update_autocheck") !== "0"; } catch { return true; } });
	const [updSkip, setUpdSkip] = useState(() => { try { return localStorage.getItem("fl_update_skipped") || ""; } catch { return ""; } });
	const toggleUpdAuto = (val: boolean) => {
		setUpdAuto(val);
		try { localStorage.setItem("fl_update_autocheck", val ? "1" : "0"); } catch {}
	};
	const restoreUpdateReminders = () => {
		try { localStorage.removeItem("fl_update_skipped"); localStorage.removeItem("fl_update_snooze_until"); } catch {}
		setUpdSkip("");
	};

	const dialogRef = useRef<HTMLDivElement | null>(null);
	const scrollRef = useRef<HTMLDivElement | null>(null);
	const searchRef = useRef<HTMLInputElement | null>(null);
	const downOnSelf = useRef(false);

	const valuesKey = JSON.stringify(props.values);
	useEffect(() => { setDraft(JSON.parse(valuesKey) as SettingsDraft); }, [valuesKey]);
	useEffect(() => { setTab(props.initialTab); }, [props.initialTab]);
	useEffect(() => {
		if (tab === "runtime") props.onRefreshRuntime();
		if (tab === "storage") props.onRefreshStorage();
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [tab]);
	useEffect(() => {
		const prev = document.body.style.overflow;
		document.body.style.overflow = "hidden";
		dialogRef.current?.focus({ preventScroll: true });
		return () => { document.body.style.overflow = prev; };
	}, []);

	const fieldMeta: Record<keyof SettingsDraft, { labelKey: string; section: SettingsTabId }> = {
		preferredSource: { labelKey: "settings.dl.source", section: "general" },
		animationsMode: { labelKey: "settings.anim.title", section: "general" },
		animationSpeed: { labelKey: "settings.anim.speed", section: "general" },
		ambientOrbits: { labelKey: "settings.anim.orbits", section: "general" },
		defaultRamMb: { labelKey: "profile.field.ram", section: "launch" },
		defaultJvmArgs: { labelKey: "settings.game.jvm", section: "launch" },
		autoOpenLogs: { labelKey: "settings.game.autoLogs", section: "launch" },
		minimizeToTray: { labelKey: "settings.game.minimizeToTray", section: "launch" },
		customResolution: { labelKey: "settings.game.customRes", section: "launch" },
		gameWidth: { labelKey: "settings.game.width", section: "launch" },
		gameHeight: { labelKey: "settings.game.height", section: "launch" },
		downloadConcurrency: { labelKey: "settings.dl.concurrency", section: "launch" },
		useElySkins: { labelKey: "settings.game.elySkins", section: "launch" }
	};

	const dirtyKeys = useMemo(
		() => (Object.keys(fieldMeta) as Array<keyof SettingsDraft>).filter(k => draft[k] !== props.values[k]),
		// eslint-disable-next-line react-hooks/exhaustive-deps
		[draft, valuesKey]
	);
	const dirtyCount = dirtyKeys.length;
	const dirtyIn = (section: SettingsTabId) => dirtyKeys.filter(k => fieldMeta[k].section === section).length;
	const changed = (k: keyof SettingsDraft) => draft[k] !== props.values[k];

	const navGroups: Array<{ labelKey: string; items: Array<{ id: SettingsTabId; labelKey: string; icon: any }> }> = [
		{
			labelKey: "settings.group.interface",
			items: [
				{ id: "general", labelKey: "settings.tab.general", icon: Palette },
				{ id: "accounts", labelKey: "settings.tab.accounts", icon: Users },
				{ id: "skins", labelKey: "settings.tab.skins", icon: Sparkles }
			]
		},
		{
			labelKey: "settings.group.game",
			items: [
				{ id: "launch", labelKey: "settings.tab.launch", icon: Rocket },
				{ id: "runtime", labelKey: "settings.tab.runtime", icon: Coffee }
			]
		},
		{
			labelKey: "settings.group.system",
			items: [
				{ id: "storage", labelKey: "settings.tab.storage", icon: HardDrive },
				{ id: "about", labelKey: "settings.tab.about", icon: Info }
			]
		}
	];

	const meta: Record<SettingsTabId, { groupKey: string; titleKey: string; descKey: string; icon: any }> = {
		general: { groupKey: "settings.group.interface", titleKey: "settings.tab.general", descKey: "settings.tab.generalDesc", icon: Palette },
		accounts: { groupKey: "settings.group.interface", titleKey: "settings.tab.accounts", descKey: "settings.tab.accountsDesc", icon: Users },
		skins: { groupKey: "settings.group.interface", titleKey: "settings.tab.skins", descKey: "settings.tab.skinsDesc", icon: Sparkles },
		launch: { groupKey: "settings.group.game", titleKey: "settings.tab.launch", descKey: "settings.tab.launchDesc", icon: Rocket },
		runtime: { groupKey: "settings.group.game", titleKey: "settings.tab.runtime", descKey: "settings.tab.runtimeDesc", icon: Coffee },
		storage: { groupKey: "settings.group.system", titleKey: "settings.tab.storage", descKey: "settings.tab.storageDesc", icon: HardDrive },
		about: { groupKey: "settings.group.system", titleKey: "settings.tab.about", descKey: "settings.tab.aboutDesc", icon: Info }
	};

	const searchIndex: Array<{ id: string; tab: SettingsTabId; titleKey: string; keys: string }> = [
		{ id: "fxs-lang", tab: "general", titleKey: "settings.lang.title", keys: "language язык ru en russian english локализация locale" },
		{ id: "fxs-source", tab: "general", titleKey: "settings.dl.source", keys: "curseforge modrinth каталог catalog source" },
		{ id: "fxs-anim", tab: "general", titleKey: "settings.anim.title", keys: "animation анимации motion speed orbits" },
		{ id: "fxs-accounts", tab: "accounts", titleKey: "settings.tab.accounts", keys: "account microsoft ely offline аккаунт вход uuid login signin" },
		{ id: "fxs-skin", tab: "skins", titleKey: "settings.tab.skins", keys: "skin скин галерея 3d preview pose camera light studio" },
		{ id: "fxs-ram", tab: "launch", titleKey: "settings.game.ram", keys: "ram память memory heap gb xmx" },
		{ id: "fxs-jvm", tab: "launch", titleKey: "settings.game.jvm", keys: "jvm args gc g1gc aikar java" },
		{ id: "fxs-window", tab: "launch", titleKey: "settings.game.window", keys: "resolution разрешение окно window width height 1080 720" },
		{ id: "fxs-net", tab: "launch", titleKey: "settings.dl.concurrency", keys: "concurrency потоки threads download network" },
		{ id: "fxs-behavior", tab: "launch", titleKey: "settings.game.behaviour", keys: "logs логи ely skins behaviour tray трей minimize сворачивать" },
		{ id: "fxs-java", tab: "runtime", titleKey: "settings.rt.javaTitle", keys: "java jre jdk runtime 17 21 8" },
		{ id: "fxs-loader", tab: "runtime", titleKey: "settings.rt.loaderTitle", keys: "fabric forge neoforge vanilla loader загрузчик" },
		{ id: "fxs-cores", tab: "runtime", titleKey: "settings.rt.installedCores", keys: "cores ядра versions installed" },
		{ id: "fxs-paths", tab: "storage", titleKey: "settings.storage.pathsTitle", keys: "path путь folder directory instances data" },
		{ id: "fxs-disk", tab: "storage", titleKey: "settings.storage.diskTitle", keys: "disk диск size storage usage" },
		{ id: "fxs-cache", tab: "storage", titleKey: "settings.storage.clearCache", keys: "cache кэш clear downloads" },
		{ id: "fxs-about", tab: "about", titleKey: "settings.tab.about", keys: "version версия about license mit" },
		{ id: "fxs-diag", tab: "about", titleKey: "settings.about.diag", keys: "diagnostics cpu ram report отчёт hardware" },
		{ id: "fxs-eula", tab: "about", titleKey: "settings.about.eulaTitle", keys: "eula mojang microsoft license notice условия" },
		{ id: "fxs-update", tab: "about", titleKey: "update.cardTitle", keys: "update обновление version github release автообновление" }
	];

	const results = useMemo(() => {
		const q = query.trim().toLowerCase();
		if (!q) return [];
		return searchIndex.filter(e =>
			(t(e.titleKey) + " " + e.keys + " " + t(meta[e.tab].titleKey)).toLowerCase().includes(q)
		);
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [query, lang, t]);

	useEffect(() => {
		if (!jump) return;
		const id = jump;
		const timer = window.setTimeout(() => {
			const container = scrollRef.current;
			const el = container?.querySelector<HTMLElement>("#" + id);
			if (container && el) {
				const top = container.scrollTop + (el.getBoundingClientRect().top - container.getBoundingClientRect().top) - 12;
				container.scrollTo({ top: Math.max(0, top), behavior: "smooth" });
				el.classList.add("fxs-flash");
				window.setTimeout(() => el.classList.remove("fxs-flash"), 1400);
			}
			setJump(null);
		}, 70);
		return () => window.clearTimeout(timer);
	}, [jump, tab]);

	const goTo = (entry: { id: string; tab: SettingsTabId }) => {
		setQuery("");
		setTab(entry.tab);
		setJump(entry.id);
	};

	const save = async (closeAfter = false) => {
		if (saving || dirtyCount === 0) { if (closeAfter) props.onClose(); return; }
		setSaving(true);
		try {
			await props.onSaveDraft(draft);
			props.onNotify(t("settings.toast.saved"));
			setGuard(false);
			if (closeAfter) props.onClose();
		} catch (e: any) {
			props.onError(e?.message || t("common.error"));
		} finally { setSaving(false); }
	};

	const attemptClose = () => { if (dirtyCount > 0) setGuard(true); else props.onClose(); };

	const applyRecommended = async () => {
		const next: SettingsDraft = {
			...draft,
			defaultRamMb: props.effectiveSys.recommendedRamMb,
			defaultJvmArgs: props.effectiveSys.recommendedJvmArgs,
			downloadConcurrency: props.effectiveSys.recommendedConcurrency,
			animationsMode: props.effectiveSys.recommendedAnimationsMode
		};
		setDraft(next);
		setSaving(true);
		try {
			await props.onSaveDraft(next);
			props.onNotify(t("settings.toast.recApplied"));
		} catch (e: any) { props.onError(e?.message || t("common.error")); }
		finally { setSaving(false); }
	};

	const resetSection = () => {
		const keys = (Object.keys(fieldMeta) as Array<keyof SettingsDraft>).filter(k => fieldMeta[k].section === tab);
		if (!keys.length) return;
		setDraft(prev => {
			const next = { ...prev };
			keys.forEach(k => { (next as any)[k] = (props.values as any)[k]; });
			return next;
		});
	};

	useEffect(() => {
		const onKey = (e: KeyboardEvent) => {
			if (
				authOpen ||
				accDropdownOpen ||
				eulaReview ||
				langPickerOpen ||
				document.querySelector(".sls-edit-backdrop, .sls-studio-backdrop")
			) return;
			const mod = e.ctrlKey || e.metaKey;
			if (e.key === "Escape") {
				e.preventDefault(); e.stopPropagation();
				if (guard) setGuard(false); else attemptClose();
				return;
			}
			if (mod && e.key.toLowerCase() === "s") {
				e.preventDefault(); e.stopPropagation();
				void save();
				return;
			}
			if (mod && e.key.toLowerCase() === "k") {
				e.preventDefault(); e.stopPropagation();
				searchRef.current?.focus();
				searchRef.current?.select();
				return;
			}
			if (e.key === "Tab" && dialogRef.current) {
				const nodes = Array.from(dialogRef.current.querySelectorAll<HTMLElement>(
					'button:not([disabled]),input:not([disabled]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])'
				)).filter(el => el.offsetParent !== null);
				if (!nodes.length) return;
				const first = nodes[0], last = nodes[nodes.length - 1];
				if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
				else if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
			}
		};
		window.addEventListener("keydown", onKey, true);
		return () => window.removeEventListener("keydown", onKey, true);
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [guard, dirtyCount, draft, saving, authOpen, accDropdownOpen, eulaReview, langPickerOpen]);

	const ramMin = props.effectiveSys.minRamMb;
	const ramMax = props.effectiveSys.maxRamMb;
	const ramVal = Math.min(ramMax, Math.max(ramMin, draft.defaultRamMb));
	const ramPct = ((ramVal - ramMin) / Math.max(1, ramMax - ramMin)) * 100;
	const totalRam = props.systemInfo?.totalRamMb || Math.max(ramMax, ramVal);
	const freeRam = props.systemInfo?.freeRamMb || totalRam;
	const osUsed = Math.max(0, totalRam - freeRam);
	const segOs = (osUsed / totalRam) * 100;
	const segGame = (Math.min(ramVal, totalRam) / totalRam) * 100;
	const segFree = Math.max(0, 100 - segOs - segGame);
	const overAllocated = ramVal > freeRam;

	const jvmTokens = draft.defaultJvmArgs.trim() ? draft.defaultJvmArgs.trim().split(/\s+/) : [];
	const heapConflict = jvmTokens.some(x => /^-Xm[sx]/i.test(x));

	const gw = Math.max(320, Math.min(7680, draft.gameWidth || 1280));
	const gh = Math.max(240, Math.min(4320, draft.gameHeight || 720));
	const g = gcd(gw, gh);
	const previewScale = Math.min(250 / gw, 132 / gh);

	const stInst = props.storageStats?.instancesSizeBytes || 0;
	const stMc = props.storageStats?.minecraftSizeBytes || 0;
	const stRt = props.storageStats?.runtimeSizeBytes || 0;
	const stDl = props.storageStats?.downloadsSizeBytes || 0;
	const stTotal = stInst + stMc + stRt + stDl;
	const stDen = Math.max(1, stTotal);
	const pctOf = (v: number) => Math.round((v / stDen) * 100);

	const filteredCores = props.installedLoaders.filter(c =>
		!coreFilter.trim() || (c.id + " " + c.type + " " + c.minecraftVersion).toLowerCase().includes(coreFilter.trim().toLowerCase())
	);

	const speedScale = draft.animationSpeed === "slow" ? 1.45 : draft.animationSpeed === "fast" ? 0.6 : 1;
	const showSaveBar = dirtyCount > 0 || tab === "general" || tab === "launch";

	const diagnostics = () => JSON.stringify({
		app: "Fractal Launcher",
		version: APP_VERSION_FULL,
		language: lang,
		platform: "Tauri v2 · Rust · React",
		eulaAccepted: props.eulaAccepted,
		hardware: props.systemInfo,
		settings: draft,
		storage: props.storageStats,
		accounts: props.accountsState.accounts.map(a => ({ provider: a.provider, username: a.username })),
		java: props.javaList.map(j => ({ major: j.majorVersion, installed: j.installed, version: j.versionName })),
		cores: props.installedLoaders.map(c => ({ id: c.id, complete: c.complete }))
	}, null, 2);

	const doCopy = async (text: string, okMsg: string) => {
		const ok = await copyText(text);
		if (ok) props.onNotify(okMsg);
		else props.onError(t("common.copyFailed"));
	};

	return (
		<div
			className="fxs-backdrop"
			onMouseDown={e => { downOnSelf.current = e.target === e.currentTarget; }}
			onClick={e => { if (downOnSelf.current && e.target === e.currentTarget) attemptClose(); downOnSelf.current = false; }}
		>
			<div className="fxs-dialog" data-accent={tab} ref={dialogRef} tabIndex={-1} role="dialog" aria-modal="true" aria-label={t("settings.title")}>
				<aside className="fxs-rail">
					<div className="fxs-brand">
						<span className="fxs-brand-mark" aria-hidden="true">
							<svg viewBox="0 0 40 40" width="30" height="30">
								<defs>
									<linearGradient id="fxsHexA" x1="0%" y1="0%" x2="100%" y2="100%">
										<stop offset="0%" stopColor="#2e7cf6" /><stop offset="100%" stopColor="#241468" />
									</linearGradient>
									<linearGradient id="fxsHexB" x1="100%" y1="0%" x2="0%" y2="100%">
										<stop offset="0%" stopColor="#ff2e4e" /><stop offset="100%" stopColor="#4a1160" />
									</linearGradient>
								</defs>
								<path d="M20 2 36 11v18L20 38 4 29V11Z" fill="url(#fxsHexA)" />
								<path d="M20 8 31 14v12l-11 6-11-6V14Z" fill="url(#fxsHexB)" />
								<path d="M20 14 26 17v6l-6 3-6-3v-6Z" fill="#fff" />
							</svg>
						</span>
						<span className="fxs-brand-text">
							<b>{t("settings.title")}</b>
							<span>{t("settings.subtitle")}</span>
						</span>
					</div>

					<div className="fxs-search">
						<Search size={14} />
						<input
							ref={searchRef}
							className="fxs-search-input"
							value={query}
							onChange={e => setQuery(e.target.value)}
							placeholder={t("settings.search")}
							aria-label={t("settings.searchAria")}
						/>
						{query
							? <button type="button" className="fxs-search-clear" onClick={() => setQuery("")} title={t("common.clear")}><X size={13} /></button>
							: <span className="fxs-kbd">Ctrl K</span>}
					</div>

					<nav className="fxs-nav">
						{query.trim() ? (
							<div className="fxs-results">
								<div className="fxs-nav-label">{t("settings.matches", { n: results.length })}</div>
								{results.length ? results.map(r => {
									const Icon = meta[r.tab].icon;
									return (
										<button key={r.id} type="button" className="fxs-result" onClick={() => goTo(r)}>
											<span className="fxs-nav-ico" data-tab={r.tab}><Icon size={14} /></span>
											<span className="fxs-result-meta">
												<b>{t(r.titleKey)}</b>
												<small>{t(meta[r.tab].titleKey)}</small>
											</span>
										</button>
									);
								}) : (
									<div className="fxs-empty-res">
										<Search size={20} />
										<span>{t("settings.noMatches")}</span>
									</div>
								)}
							</div>
						) : navGroups.map(group => (
							<div className="fxs-nav-group" key={group.labelKey}>
								<div className="fxs-nav-label">{t(group.labelKey)}</div>
								{group.items.map(item => {
									const n = dirtyIn(item.id);
									return (
										<button
											key={item.id}
											type="button"
											className={`fxs-nav-btn ${tab === item.id ? "active" : ""}`}
											data-tab={item.id}
											onClick={() => { setTab(item.id); scrollRef.current?.scrollTo({ top: 0 }); }}
										>
											<span className="fxs-nav-ico" data-tab={item.id}><item.icon size={15} /></span>
											<span className="fxs-nav-txt">{t(item.labelKey)}</span>
											{n > 0 && <span className="fxs-nav-dot">{n}</span>}
										</button>
									);
								})}
							</div>
						))}
					</nav>

					<div className="fxs-rail-foot">
						<button
							type="button"
							className="fxs-lang-trigger-sm"
							onClick={() => setLangPickerOpen(true)}
							title={t("settings.lang.title")}
						>
							<Languages size={14} />
							<b>{activeMeta?.badge || lang.toUpperCase()}</b>
							<span>{activeMeta?.nativeName || lang}</span>
						</button>
						<span className="fxs-ver">{APP_VERSION_FULL}</span>
					</div>
				</aside>

				<section className="fxs-main">
					<header className="fxs-head">
						<div className="fxs-head-copy">
							<span className="fxs-eyebrow">{t(meta[tab].groupKey)}</span>
							<h2>{t(meta[tab].titleKey)}</h2>
							{tab !== "runtime" && <p>{t(meta[tab].descKey)}</p>}
						</div>
						<div className="fxs-head-actions">
							{dirtyCount > 0 && <span className="fxs-dirty-pill"><AlertTriangle size={12} />{dirtyCount}</span>}
							{tab === "launch" && (
								<button type="button" className="ghost-btn" onClick={() => void applyRecommended()} disabled={saving}>
									<Sparkles size={13} />{t("settings.game.applyRec")}
								</button>
							)}
							{(tab === "runtime" || tab === "storage") && (
								<button
									type="button" className="ghost-btn"
									onClick={() => { if (tab === "runtime") props.onRefreshRuntime(); else props.onRefreshStorage(); }}
								>
									<RefreshCw size={13} />{t("common.refresh")}
								</button>
							)}
							{dirtyIn(tab) > 0 && (
								<button type="button" className="ghost-btn" onClick={resetSection}>
									<RotateCcw size={13} />{t("settings.resetSection")}
								</button>
							)}
							<button type="button" className="icon-btn fxs-close" title={t("common.close")} onClick={attemptClose}>
								<X size={18} />
							</button>
						</div>
					</header>

					<div className="fxs-scroll" ref={scrollRef}>
						{tab === "general" && (
							<div className="fxs-pane" data-tab="general" key="p-general">
								<Card
									id="fxs-lang"
									icon={Languages}
									title={t("settings.lang.title")}
									right={
										<div className="fxs-head-inline">
											<button
												type="button"
												className="fxs-lang-inline-btn"
												onClick={() => setLangPickerOpen(true)}
											>
												<span className="fxs-lang-badge">{activeMeta?.badge || lang.toUpperCase()}</span>
												<b>{activeMeta?.nativeName || lang}</b>
												<span className="fxs-lang-picker-count">
													{languages.length}
													<ChevronRight size={14} />
												</span>
											</button>
											<button
												type="button"
												className="ghost-btn"
												onClick={() => void window.launcher.openLocalesFolder()}
											>
												<FolderOpen size={13} />
												{t("settings.lang.folder")}
											</button>
										</div>
									}
								/>

								<Card
									id="fxs-source"
									icon={Compass}
									title={t("settings.dl.source")}
									right={
										<div className="fxs-head-inline">
											{changed("preferredSource") && <i className="fxs-dot" />}
											<div className="fxs-source-inline">
												{(["curseforge", "modrinth"] as const).map(src => (
													<button
														key={src}
														type="button"
														className={`fxs-source-pill ${draft.preferredSource === src ? "active" : ""}`}
														data-src={src}
														onClick={() => setDraft(p => ({ ...p, preferredSource: src }))}
													>
														<span className="fxs-source-logo">{src === "curseforge" ? "CF" : "MR"}</span>
														<b>{src === "curseforge" ? "CurseForge" : "Modrinth"}</b>
														{draft.preferredSource === src && <Check size={14} className="fxs-source-check" />}
													</button>
												))}
											</div>
										</div>
									}
								/>

								<Card
									id="fxs-anim"
									icon={Activity}
									title={t("settings.anim.title")}
									right={changed("animationsMode") || changed("animationSpeed") || changed("ambientOrbits") ? <i className="fxs-dot" /> : undefined}
								>
									<div className="fxs-anim-grid">
										{([
											{ id: "full", title: t("settings.anim.full"), desc: t("settings.anim.fullDesc") },
											{ id: "minimal", title: t("settings.anim.minimal"), desc: t("settings.anim.minimalDesc") },
											{ id: "off", title: t("settings.anim.off"), desc: t("settings.anim.offDesc") }
										] as const).map(opt => (
											<button
												key={opt.id}
												type="button"
												className={`fxs-anim-card ${draft.animationsMode === opt.id ? "active" : ""}`}
												data-mode={opt.id}
												onClick={() => setDraft(p => ({ ...p, animationsMode: opt.id }))}
											>
												<b>{opt.title}</b>
												<span>{opt.desc}</span>
											</button>
										))}
									</div>

									<div className="fxs-grid2 fxs-anim-controls">
										<Field label={t("settings.anim.speed")} changed={changed("animationSpeed")}>
											<div className="fxs-seg3">
												{([
													["slow", t("settings.anim.speedSlow")],
													["normal", t("settings.anim.speedNormal")],
													["fast", t("settings.anim.speedFast")]
												] as const).map(([id, label]) => (
													<button
														key={id}
														type="button"
														className={draft.animationSpeed === id ? "active" : ""}
														disabled={draft.animationsMode === "off"}
														onClick={() => setDraft(p => ({ ...p, animationSpeed: id as AnimationSpeed }))}
													>
														{label}
													</button>
												))}
											</div>
										</Field>

										<div className="fxs-field fxs-field-bottom">
											<label className="fxs-check fxs-check-boxed">
												<input
													type="checkbox"
													disabled={draft.animationsMode !== "full"}
													checked={draft.ambientOrbits}
													onChange={e => setDraft(p => ({ ...p, ambientOrbits: e.target.checked }))}
												/>
												<span>{t("settings.anim.orbits")}</span>
												{changed("ambientOrbits") && <i className="fxs-dot" />}
											</label>
										</div>
									</div>
								</Card>
							</div>
						)}

						{tab === "accounts" && (
							<div className="fxs-pane" data-tab="accounts" key="p-accounts">
								<AccountsPanel
									accountsState={props.accountsState}
									hasMsaClientId={props.hasMsaClientId}
									eulaAccepted={props.eulaAccepted}
									useElySkins={draft.useElySkins}
									autoOpenAuth={props.autoOpenAuth}
									onAutoOpenAuthConsumed={props.onAutoOpenAuthConsumed}
									onOpenSkins={() => setTab("skins")}
									onAcceptEula={props.onAcceptEula}
									onToggleElySkins={async val => {
										setDraft(prev => ({ ...prev, useElySkins: val }));
										await props.onToggleElySkins(val);
									}}
									onStateChange={props.onAccountsStateChange}
									onSkinChange={props.onSkinChange}
									onNotify={props.onNotify}
									onError={props.onError}
									onAuthOpenChange={setAuthOpen}
									onDropdownOpenChange={setAccDropdownOpen}
								/>
							</div>
						)}

						{tab === "skins" && (
							<div className="fxs-pane" data-tab="skins" key="p-skins">
								<SkinsPanel
									accountsState={props.accountsState}
									onSkinChange={props.onSkinChange}
									onNotify={props.onNotify}
									onError={props.onError}
								/>
							</div>
						)}

						{tab === "launch" && (
							<div className="fxs-pane" data-tab="launch" key="p-launch">
								<Card id="fxs-ram" icon={Gauge} title={t("settings.game.ram")}
									right={<b className="fxs-big-val">{ramVal} MB · {(ramVal / 1024).toFixed(2)} GB</b>}>
									<div className="fxs-ram-presets">
										{[2048, 4096, 6144, 8192, 12288].filter(v => v >= ramMin && v <= ramMax).map(v => (
											<button key={v} type="button" className={`fxs-chip ${ramVal === v ? "active" : ""}`} onClick={() => setDraft(p => ({ ...p, defaultRamMb: v }))}>
												{(v / 1024).toFixed(0)} GB
											</button>
										))}
										<span className="fxs-stepper">
											<button type="button" onClick={() => setDraft(p => ({ ...p, defaultRamMb: Math.max(ramMin, ramVal - 256) }))} title="-256 MB">−</button>
											<button type="button" onClick={() => setDraft(p => ({ ...p, defaultRamMb: Math.min(ramMax, ramVal + 256) }))} title="+256 MB">+</button>
										</span>
										{changed("defaultRamMb") && <i className="fxs-dot" />}
									</div>
									<input
										className="fl-range" type="range" min={ramMin} max={ramMax} step={256} value={ramVal}
										style={{ ["--p" as any]: `${ramPct}%` }}
										onChange={e => setDraft(p => ({ ...p, defaultRamMb: Number(e.target.value) }))}
									/>
									<div className="fxs-membar" aria-hidden="true">
										<span className="fxs-memseg os" style={{ width: `${segOs}%` }} />
										<span className="fxs-memseg game" style={{ width: `${segGame}%` }} />
										<span className="fxs-memseg free" style={{ width: `${segFree}%` }} />
									</div>
									<div className="fxs-memlegend">
										<span><i className="os" />{t("settings.game.memSystem")} · {(osUsed / 1024).toFixed(1)} GB</span>
										<span><i className="game" />{t("settings.game.memGame")} · {(ramVal / 1024).toFixed(1)} GB</span>
										<span><i className="free" />{t("settings.game.memFree")} · {(Math.max(0, freeRam - ramVal) / 1024).toFixed(1)} GB</span>
									</div>
									{overAllocated && (
										<div className="fxs-note warn">
											<AlertTriangle size={14} />
											<span>{t("settings.game.overAllocated", { n: (freeRam / 1024).toFixed(1) })}</span>
										</div>
									)}
									<div className="fxs-recommend">
										<div className="fxs-specs">
											{props.systemInfo ? (
												<>
													<b>{props.systemInfo.tierLabel}</b>
													<span>{(props.systemInfo.totalRamMb / 1024).toFixed(1)} GB · {t("settings.game.ramFree")} {(props.systemInfo.freeRamMb / 1024).toFixed(1)} GB · {props.systemInfo.cpuCores} {t("settings.game.threads")}</span>
												</>
											) : <span>{t("settings.game.detecting")}</span>}
										</div>
										<button type="button" className="ghost-btn" onClick={() => void applyRecommended()} disabled={saving}>
											<Sparkles size={13} />{t("settings.game.applyRec")}
										</button>
									</div>
								</Card>

								<Card id="fxs-jvm" icon={Terminal} title={t("settings.game.jvm")}
									desc={t("settings.game.jvmDesc")}
									right={<button type="button" className="fxs-mini-btn" title={t("common.copy")} onClick={() => void doCopy(draft.defaultJvmArgs, t("toast.copiedArgs"))}><Copy size={13} /></button>}>
									<Field label={t("settings.game.jvmString")} changed={changed("defaultJvmArgs")}>
										<input
											className="key-input fxs-mono"
											value={draft.defaultJvmArgs}
											onChange={e => setDraft(p => ({ ...p, defaultJvmArgs: e.target.value }))}
											placeholder="-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions"
										/>
									</Field>
									<div className="fxs-jvm-presets">
										{JVM_PRESETS.map(pr => (
											<button
												key={pr.id} type="button"
												className={`fxs-chip ${draft.defaultJvmArgs.trim() === pr.args ? "active" : ""}`}
												onClick={() => setDraft(p => ({ ...p, defaultJvmArgs: pr.args }))}
											>
												<Zap size={11} />{t(pr.labelKey)}
											</button>
										))}
									</div>
									{jvmTokens.length > 0 && (
										<div className="fxs-tokens">
											{jvmTokens.map((tok, i) => <code key={`${tok}-${i}`}>{tok}</code>)}
										</div>
									)}
									{heapConflict && (
										<div className="fxs-note warn">
											<AlertTriangle size={14} />
											<span>{t("settings.game.jvmConflict")}</span>
										</div>
									)}
								</Card>

								<Card id="fxs-window" icon={Monitor} title={t("settings.game.window")}
									right={<label className="fxs-switch">
										<input type="checkbox" checked={draft.customResolution} onChange={e => setDraft(p => ({ ...p, customResolution: e.target.checked }))} />
										<i /><span>{t("settings.game.customRes")}</span>
									</label>}>
									{draft.customResolution ? (
										<>
											<div className="fxs-grid2">
												<Field label={t("settings.game.width")} changed={changed("gameWidth")}>
													<input className="key-input" type="number" min={640} max={3840} step={16} value={draft.gameWidth}
														onChange={e => setDraft(p => ({ ...p, gameWidth: Number(e.target.value) || 1280 }))} />
												</Field>
												<Field label={t("settings.game.height")} changed={changed("gameHeight")}>
													<input className="key-input" type="number" min={480} max={2160} step={16} value={draft.gameHeight}
														onChange={e => setDraft(p => ({ ...p, gameHeight: Number(e.target.value) || 720 }))} />
												</Field>
											</div>
											<div className="fxs-jvm-presets">
												{RES_PRESETS.map(r => (
													<button key={r.label} type="button"
														className={`fxs-chip ${gw === r.w && gh === r.h ? "active" : ""}`}
														onClick={() => setDraft(p => ({ ...p, gameWidth: r.w, gameHeight: r.h }))}>
														{r.label} · {r.w}×{r.h}
													</button>
												))}
											</div>
											<div className="fxs-res-preview">
												<div className="fxs-res-box" style={{ width: gw * previewScale, height: gh * previewScale }}>
													<span>{gw} × {gh}</span>
												</div>
												<div className="fxs-res-meta">
													<b>{gw / g}:{gh / g}</b>
													<span>{t("settings.game.aspect")}</span>
													<span>{((gw * gh) / 1e6).toFixed(2)} MP</span>
												</div>
											</div>
										</>
									) : (
										<div className="fxs-note info">
											<Info size={14} />
											<span>{t("settings.game.windowDefault")}</span>
										</div>
									)}
								</Card>

								<Card id="fxs-net" icon={Download} title={t("settings.dl.concurrency")}
									desc={t("settings.dl.netDesc")}
									right={<b className="fxs-big-val">{draft.downloadConcurrency}×</b>}>
									<input
										className="fl-range" type="range" min={2} max={8} step={1} value={draft.downloadConcurrency}
										style={{ ["--p" as any]: `${((draft.downloadConcurrency - 2) / 6) * 100}%` }}
										onChange={e => setDraft(p => ({ ...p, downloadConcurrency: Number(e.target.value) }))}
									/>
									<div className={`fxs-threads ${draft.animationsMode === "off" ? "static" : ""}`} style={{ ["--fxs-speed" as any]: speedScale }} aria-hidden="true">
										{Array.from({ length: draft.downloadConcurrency }, (_, i) => (
											<span className="fxs-thread" key={i}><i style={{ animationDelay: `${i * 0.14}s` }} /></span>
										))}
									</div>
									<div className="fxs-recommend">
										<div className="fxs-specs">
											<span>{t("settings.dl.netRec") + " "}<b>{props.effectiveSys.recommendedConcurrency}</b></span>
										</div>
										<button type="button" className="ghost-btn" onClick={() => setDraft(p => ({ ...p, downloadConcurrency: props.effectiveSys.recommendedConcurrency }))}>
											<Sparkles size={13} />{t("common.apply")}
										</button>
									</div>
								</Card>

								<Card id="fxs-behavior" icon={Sliders} title={t("settings.game.behaviour")}>
									<label className="fxs-check">
										<input type="checkbox" checked={draft.useElySkins} onChange={e => setDraft(p => ({ ...p, useElySkins: e.target.checked }))} />
										<span>{t("settings.game.elySkins")}</span>
										{changed("useElySkins") && <i className="fxs-dot" />}
									</label>
									<label className="fxs-check">
										<input type="checkbox" checked={draft.autoOpenLogs} onChange={e => setDraft(p => ({ ...p, autoOpenLogs: e.target.checked }))} />
										<span>{t("settings.game.autoLogs")}</span>
										{changed("autoOpenLogs") && <i className="fxs-dot" />}
									</label>
									<label className="fxs-check">
										<input type="checkbox" checked={draft.minimizeToTray} onChange={e => setDraft(p => ({ ...p, minimizeToTray: e.target.checked }))} />
										<span>{t("settings.game.minimizeToTray")}</span>
										{changed("minimizeToTray") && <i className="fxs-dot" />}
									</label>
								</Card>
							</div>
						)}

						{tab === "runtime" && (
							<div className="fxs-pane" data-tab="runtime" key="p-runtime">
								{props.activeRuntimeTask && props.runtimeProgress && (
									<div className="install-banner fxs-progress">
										<div className="spinner" />
										<div className="install-banner-copy">
											<b>{props.activeRuntimeTask.title}</b>
											<span>{props.runtimeProgress.message}</span>
											<div className="progress-track">
												<div
													className={`progress-fill ${typeof props.runtimeProgress.total === "number" && props.runtimeProgress.total > 0 ? "" : "indeterminate"}`}
													style={{
														width: typeof props.runtimeProgress.total === "number" && props.runtimeProgress.total > 0
															? `${Math.min(100, Math.round(((props.runtimeProgress.completed || 0) / props.runtimeProgress.total) * 100))}%`
															: "40%"
													}}
												/>
											</div>
										</div>
									</div>
								)}

								<Card id="fxs-java" icon={Coffee} title={t("settings.rt.javaTitle")}>
									<div className="fxs-java-grid">
										{[8, 21, 17, 25]
											.map(ver => props.javaList.find(j => j.majorVersion === ver))
											.filter((j): j is JavaRuntimeInfo => Boolean(j))
											.map(j => {
												const busy = props.isKeyRunning(`java:${j.majorVersion}`);
												const customPath = props.customJavaPaths?.[String(j.majorVersion)]?.trim() || "";
												const activePath = customPath || (j.installed ? j.javaPath : "");
												const isReady = Boolean(customPath || j.installed);

												const handlePickCustom = async () => {
													try {
														const picked = await window.launcher.pickJavaExecutable();
														if (!picked) return;
														const updated = await window.launcher.setCustomJavaPath({
															majorVersion: j.majorVersion,
															javaPath: picked
														});
														props.onCustomJavaChange?.(updated.customJavaPaths || {});
														props.onRefreshRuntime();
														props.onNotify(t("settings.rt.javaPathUpdated", { n: j.majorVersion }));
													} catch (e: any) {
														props.onError(e?.message || t("common.error"));
													}
												};

												const handleClearCustom = async () => {
													try {
														const updated = await window.launcher.setCustomJavaPath({
															majorVersion: j.majorVersion,
															javaPath: null
														});
														props.onCustomJavaChange?.(updated.customJavaPaths || {});
														props.onRefreshRuntime();
														props.onNotify(t("settings.rt.javaPathReset", { n: j.majorVersion }));
													} catch (e: any) {
														props.onError(e?.message || t("common.error"));
													}
												};

												return (
													<div className={`fxs-java-tile ${isReady ? "installed" : ""}`} key={j.component}>
														<div className="fxs-java-meta">
															<div className="fxs-java-title-row">
																<b>Java {j.majorVersion}</b>
																{customPath && <span className="fxs-badge fxs-badge-msa">{t("settings.rt.javaCustom")}</span>}
															</div>
															<small className="fxs-mono" title={activePath}>
																{activePath || t("common.notInstalled")}
															</small>
														</div>
														<div className="fxs-java-actions">
															<button
																type="button"
																className="fxs-mini-btn"
																title={t("settings.rt.javaPickExe")}
																onClick={() => void handlePickCustom()}
															>
																<FolderCog size={14} />
															</button>
															{customPath && (
																<button
																	type="button"
																	className="fxs-mini-btn danger"
																	title={t("settings.rt.javaResetPath")}
																	onClick={() => void handleClearCustom()}
																>
																	<RotateCcw size={13} />
																</button>
															)}
															<button
																type="button"
																className="fxs-mini-btn"
																disabled={busy}
																title={j.installed ? t("common.reinstall") : t("common.install")}
																onClick={() => props.onInstallJava(j.majorVersion)}
															>
																{busy ? <div className="spinner-sm" /> : <Download size={14} />}
															</button>
															<button
																type="button"
																className="fxs-mini-btn"
																title={t("common.folder")}
																onClick={() => window.launcher.openRuntimeFolder({ kind: "runtime" })}
															>
																<FolderOpen size={14} />
															</button>
														</div>
													</div>
												);
											})}
									</div>
								</Card>

								<Card
									id="fxs-loader"
									icon={Boxes}
									title={t("settings.rt.loaderTitle")}
									right={
										<div className="fxs-head-inline">
											<div className="fxs-loader-pills">
												{props.loaderTabs.map(lt => (
													<button
														key={lt.id}
														type="button"
														className={`fxs-loader-pill ${props.selLoader === lt.id ? "active" : ""}`}
														data-loader={lt.id}
														onClick={() => props.setSelLoader(lt.id)}
													>
														{lt.label}
													</button>
												))}
											</div>
											<button
												type="button"
												className="ghost-btn"
												onClick={() => window.launcher.openRuntimeFolder({ kind: "minecraft" })}
											>
												<FolderOpen size={13} />
												{t("common.folder")}
											</button>
										</div>
									}
								>
									<div className="fxs-grid2">
										<Field label={t("settings.rt.mcVersion")}>
											<select className="fxs-select" value={props.selMcVersion} onChange={e => props.setSelMcVersion(e.target.value)}>
												{props.mcVersions.map(v => <option key={v} value={v}>{v}</option>)}
											</select>
										</Field>
										<Field label={t("settings.rt.loaderVersion")}>
											<select
												className="fxs-select"
												value={props.selLoaderVersion}
												onChange={e => props.setSelLoaderVersion(e.target.value)}
												disabled={props.selLoader === "vanilla" || props.loaderOptsLoading || props.loaderVersionOpts.length === 0}
											>
												{props.selLoader === "vanilla" ? (
													<option value={props.selMcVersion}>{props.selMcVersion} ({t("settings.rt.officialRelease")})</option>
												) : props.loaderOptsLoading ? (
													<option value="">{t("settings.rt.loadingList")}</option>
												) : props.loaderVersionOpts.length === 0 ? (
													<option value="">{t("settings.rt.noBuilds")}</option>
												) : props.loaderVersionOpts.map(opt => (
													<option key={opt.version} value={opt.version}>
														{opt.version}{opt.recommended ? " ★" : opt.latest ? " (Latest)" : ""}
													</option>
												))}
											</select>
										</Field>
									</div>
									<button
										type="button"
										className="primary fxs-full-btn"
										disabled={props.isKeyRunning(`loader:${props.selLoader}:${props.selMcVersion}`) || (props.selLoader !== "vanilla" && (!props.selLoaderVersion || props.loaderOptsLoading))}
										onClick={() => props.onInstallLoader(props.selLoader, props.selMcVersion, props.selLoaderVersion)}
									>
										<Download size={15} />
										{props.isKeyRunning(`loader:${props.selLoader}:${props.selMcVersion}`)
											? t("common.installing")
											: `${t("common.install")} ${props.loaderTabs.find(x => x.id === props.selLoader)?.label} (${props.selMcVersion})`}
									</button>
								</Card>

								<Card id="fxs-cores" icon={Layers} title={t("settings.rt.installedCores")} desc={t("settings.rt.installedCoresDesc")}
									right={<span className="fxs-count">{props.installedLoaders.length}</span>}>
									{props.installedLoaders.length > 3 && (
										<div className="fxs-inline-search">
											<Search size={13} />
											<input value={coreFilter} onChange={e => setCoreFilter(e.target.value)} placeholder={t("settings.rt.coreFilter")} />
										</div>
									)}
									{filteredCores.length ? (
										<div className="fxs-rt-list">
											{filteredCores.map(item => (
												<div className="fxs-rt-row" key={item.id}>
													<div className="fxs-rt-info">
														<div className="fxs-rt-title">
															<b>{item.id}</b>
															<span className={`fxs-badge fxs-loader-${item.type}`}>{item.type.toUpperCase()}</span>
															<span className={`fxs-badge ${item.complete ? "fxs-badge-ok" : "fxs-badge-warn"}`}>
																{item.complete ? t("common.ready") : t("common.noVanilla")}
															</span>
														</div>
														<small>Minecraft {item.minecraftVersion} · Loader {item.loaderVersion} · Java {item.javaMajorVersion}</small>
													</div>
												</div>
											))}
										</div>
									) : (
										<div className="empty compact"><span>{coreFilter ? t("settings.noMatches") : t("settings.rt.noCores")}</span></div>
									)}
								</Card>
							</div>
						)}

						{tab === "storage" && (
							<div className="fxs-pane" data-tab="storage" key="p-storage">
								<Card id="fxs-paths" icon={FolderCog} title={t("settings.storage.pathsTitle")} desc={t("settings.storage.pathsDesc")}>
									<Field label={t("settings.storage.dataDir")}>
										<div className="fxs-path-input">
											<input className="key-input fxs-mono" value={props.pathDataDir} onChange={e => props.setPathDataDir(e.target.value)} placeholder={props.defaultDataDir} />
											<button type="button" className="ghost-btn" onClick={async () => { const p = await window.launcher.chooseDirectory(); if (p) props.setPathDataDir(p); }}>
												<FolderOpen size={13} />{t("common.browse")}
											</button>
											<button type="button" className="fxs-mini-btn" title={t("common.copy")} onClick={() => void doCopy(props.pathDataDir, t("toast.copiedPath"))}><Copy size={13} /></button>
										</div>
									</Field>
									<Field label={t("settings.storage.instDir")}>
										<div className="fxs-path-input">
											<input className="key-input fxs-mono" value={props.pathInstancesDir} onChange={e => props.setPathInstancesDir(e.target.value)} placeholder={props.defaultInstancesDir} />
											<button type="button" className="ghost-btn" onClick={async () => { const p = await window.launcher.chooseDirectory(); if (p) props.setPathInstancesDir(p); }}>
												<FolderOpen size={13} />{t("common.browse")}
											</button>
											<button type="button" className="fxs-mini-btn" title={t("common.copy")} onClick={() => void doCopy(props.pathInstancesDir, t("toast.copiedPath"))}><Copy size={13} /></button>
										</div>
									</Field>
									<label className="fxs-check">
										<input type="checkbox" checked={props.moveExistingPaths} onChange={e => props.setMoveExistingPaths(e.target.checked)} />
										<span>{t("settings.storage.moveExisting")}</span>
									</label>
									<div className="fxs-grid2">
										<button type="button" className="primary fxs-full-btn" disabled={props.pathsBusy} onClick={props.onApplyPaths}>
											{props.pathsBusy ? <div className="spinner-sm" /> : <Save size={14} />}
											{props.pathsBusy ? t("settings.storage.applying") : t("settings.storage.applyPaths")}
										</button>
										<button type="button" className="ghost-btn fxs-full-btn" disabled={props.pathsBusy} onClick={props.onResetPaths}>
											<RotateCcw size={13} />{t("common.reset")}
										</button>
									</div>
								</Card>

								<Card id="fxs-disk" icon={HardDrive} title={t("settings.storage.diskTitle")}
									right={<b className="fxs-big-val">{props.fmtSize(stTotal)}</b>}>
									<div className="fxs-disk-bar" aria-hidden="true">
										<span className="seg-inst" style={{ width: `${(stInst / stDen) * 100}%` }} />
										<span className="seg-mc" style={{ width: `${(stMc / stDen) * 100}%` }} />
										<span className="seg-rt" style={{ width: `${(stRt / stDen) * 100}%` }} />
										<span className="seg-dl" style={{ width: `${(stDl / stDen) * 100}%` }} />
									</div>
									<div className="fxs-stat-grid">
										<div className="fxs-stat"><span><i className="seg-inst" />{t("settings.storage.profiles")} ({props.storageStats?.instancesCount ?? props.instancesCount})</span><b>{props.fmtSize(stInst)}</b><small>{pctOf(stInst)}%</small></div>
										<div className="fxs-stat"><span><i className="seg-mc" />{t("settings.storage.minecraft")}</span><b>{props.fmtSize(stMc)}</b><small>{pctOf(stMc)}%</small></div>
										<div className="fxs-stat"><span><i className="seg-rt" />{t("settings.storage.java")}</span><b>{props.fmtSize(stRt)}</b><small>{pctOf(stRt)}%</small></div>
										<div className="fxs-stat"><span><i className="seg-dl" />{t("settings.storage.cache")}</span><b>{props.fmtSize(stDl)}</b><small>{pctOf(stDl)}%</small></div>
									</div>
									<div className="fxs-folder-btns">
										<button type="button" className="ghost-btn" onClick={() => window.launcher.openDataFolder("root")}><FolderOpen size={13} />{t("settings.storage.openData")}</button>
										<button type="button" className="ghost-btn" onClick={() => window.launcher.openDataFolder("instances")}><Layers size={13} />{t("settings.storage.profiles")}</button>
										<button type="button" className="ghost-btn" onClick={() => window.launcher.openDataFolder("minecraft")}><Boxes size={13} />Minecraft</button>
										<button type="button" className="ghost-btn" onClick={() => window.launcher.openDataFolder("runtime")}><Coffee size={13} />Java</button>
										<button type="button" className="ghost-btn" onClick={() => window.launcher.openDataFolder("downloads")}><Download size={13} />{t("topbar.downloads")}</button>
										<button type="button" className="ghost-btn" onClick={() => window.launcher.openDataFolder("config")}><FolderCog size={13} />{t("settings.storage.openConfig")}</button>
									</div>
								</Card>

								<Card id="fxs-cache" icon={Trash2} title={t("settings.storage.clearCache")}
									desc={t("settings.storage.cacheDesc")}>
									<button
										type="button" className="danger-btn fxs-full-btn"
										onClick={async () => {
											if (!window.confirm(t("settings.storage.confirmCache"))) return;
											try {
												const r = await window.launcher.clearDownloadsCache();
												props.onRefreshStorage();
												props.onNotify(t("toast.cacheCleared", { n: (r.freedBytes / 1024 / 1024).toFixed(1) }));
											} catch (e: any) { props.onError(e?.message || t("toast.cacheError")); }
										}}
									>
										<Trash2 size={14} />{t("settings.storage.clearCache")} · {props.fmtSize(stDl)}
									</button>
								</Card>
							</div>
						)}

						{tab === "about" && (
							<div className="fxs-pane" data-tab="about" key="p-about">
								<Card id="fxs-about" icon={Info} title="Fractal Launcher">
									<div className="fxs-about-hero">
										<div>
											<b>Fractal Launcher</b>
											<p>{t("settings.about.app")}</p>
										</div>
										<span className="fxs-badge fxs-badge-msa">{APP_VERSION_FULL}</span>
									</div>
									<div className="fxs-kv">
										<div><span>{t("settings.about.version")}</span><b>{APP_VERSION_FULL}</b></div>
										<div><span>{t("settings.about.lang")}</span><b>{languages.find(x => x.code === lang)?.nativeName || lang}</b></div>
										<div><span>{t("settings.about.license")}</span><b>MIT</b></div>
										<div><span>{t("settings.about.platform")}</span><b>Tauri v2 · Rust · React</b></div>
									</div>
								</Card>
								<Card
									id="fxs-update"
									icon={RefreshCw}
									title={t("update.cardTitle")}
									desc={t("update.cardDesc")}
									right={props.appUpdate?.available
										? props.appUpdate.critical
											? <span className="fxs-badge fxs-badge-danger">{t("update.important")} · v{props.appUpdate.latestVersion}</span>
											: <span className="fxs-badge fxs-badge-warn">v{props.appUpdate.latestVersion}</span>
										: <span className="fxs-badge fxs-badge-ok">{APP_VERSION_FULL}</span>}
								>
									<div className="fxs-kv">
										<div><span>{t("update.current")}</span><b>{APP_VERSION_FULL}</b></div>
										<div><span>{t("update.latest")}</span><b>{props.appUpdate?.latestVersion || APP_VERSION}</b></div>
										{props.appUpdate?.publishedAt && (
											<div><span>{t("update.published")}</span><b>{new Date(props.appUpdate.publishedAt).toLocaleDateString(lang)}</b></div>
										)}
									</div>

									{props.appUpdate?.available && (
										props.appUpdate.critical ? (
											<div className="fxs-note danger">
												<ShieldAlert size={14} />
												<span>{t("update.criticalNote")}</span>
											</div>
										) : (
											<div className="fxs-note info">
												<Sparkles size={14} />
												<span>{t("update.optionalNote")}</span>
											</div>
										)
									)}

									{props.appUpdate?.available && props.appUpdate.body?.trim() && (
										<p className="fxs-update-notes">{props.appUpdate.body.trim()}</p>
									)}

									<label className="fxs-check">
										<input type="checkbox" checked={updAuto} onChange={e => toggleUpdAuto(e.target.checked)} />
										<span>{t("update.autoCheck")}</span>
									</label>

									{updSkip && (
										<div className="fxs-note warn">
											<Info size={14} />
											<span>{t("update.skipped", { version: updSkip })}</span>
											<button type="button" className="ghost-btn" onClick={restoreUpdateReminders}>
												{t("update.restore")}
											</button>
										</div>
									)}

									<div className="fxs-folder-btns">
										<button type="button" className="ghost-btn" disabled={props.checkingUpdate} onClick={props.onCheckUpdate}>
											{props.checkingUpdate ? <div className="spinner-sm" /> : <RefreshCw size={13} />}
											{props.checkingUpdate ? t("update.checking") : t("update.check")}
										</button>

										{props.appUpdate?.available && (props.appUpdate.downloadUrl ? (
											<button type="button" className="primary" disabled={props.updatingApp} onClick={props.onInstallUpdate}>
												{props.updatingApp ? <div className="spinner-sm" /> : <Download size={14} />}
												{props.updatingApp ? t("update.downloading") : t("update.installTo", { version: props.appUpdate.latestVersion })}
											</button>
										) : (
											<a className="primary" href={props.appUpdate.htmlUrl} target="_blank" rel="noreferrer">
												<Download size={14} />{t("update.downloadGitHub")}
											</a>
										))}

										{props.appUpdate?.available && !props.appUpdate.critical && (
											<>
												<button type="button" className="ghost-btn" onClick={props.onSnoozeUpdate}>
													{t("update.later")}
												</button>
												<button
													type="button"
													className="ghost-btn"
													onClick={() => { const v = props.appUpdate?.latestVersion; props.onSkipUpdate(); if (v) setUpdSkip(v); }}
												>
													{t("update.skip", { version: props.appUpdate.latestVersion })}
												</button>
											</>
										)}

										{props.appUpdate?.available && (
											<a className="ghost-btn" href={props.appUpdate.htmlUrl} target="_blank" rel="noreferrer">
												<ExternalLink size={13} />{t("update.openGitHub")}
											</a>
										)}
									</div>
								</Card>

								<Card id="fxs-diag" icon={Cpu} title={t("settings.about.diag")}
									desc={t("settings.about.diagDesc")}
									right={<button type="button" className="ghost-btn" onClick={() => void doCopy(diagnostics(), t("toast.copiedReport"))}><Copy size={13} />{t("settings.about.copyReport")}</button>}>
									<div className="fxs-kv">
										<div><span>CPU</span><b>{props.systemInfo?.cpuModel || "—"}</b></div>
										<div><span>{t("settings.game.threads")}</span><b>{props.systemInfo?.cpuCores ?? "—"}</b></div>
										<div><span>RAM</span><b>{props.systemInfo ? `${(props.systemInfo.totalRamMb / 1024).toFixed(1)} GB` : "—"}</b></div>
										<div><span>{t("settings.about.tier")}</span><b>{props.systemInfo?.tierLabel || "—"}</b></div>
										<div><span>{t("settings.storage.profiles")}</span><b>{props.instancesCount}</b></div>
										<div><span>{t("settings.about.cores")}</span><b>{props.installedLoaders.length}</b></div>
									</div>
								</Card>

								<div className={`fxs-eula ${props.eulaAccepted ? "accepted" : ""}`} id="fxs-eula">
									<div className="fxs-eula-head">
										<ShieldAlert size={17} />
										<b>{t("settings.about.eulaTitle")}</b>
										{props.eulaAccepted && <span className="fxs-eula-ok"><CheckCircle2 size={12} />{t("settings.about.eulaAccepted")}</span>}
									</div>
									<p>NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.</p>
									<small className="fxs-eula-note">{t("settings.about.eulaNote")}</small>
									<div className="fxs-eula-links">
										<button type="button" className="ghost-btn" onClick={() => setEulaReview(true)}>
											<ShieldAlert size={13} />{t("settings.about.openDoc")}
										</button>
										<a href="https://www.minecraft.net/en-us/eula" target="_blank" rel="noreferrer">Minecraft EULA <ExternalLink size={11} /></a>
										<a href="https://www.minecraft.net/en-us/usage-guidelines" target="_blank" rel="noreferrer">Usage Guidelines <ExternalLink size={11} /></a>
										<a href="https://www.microsoft.com/en-us/servicesagreement" target="_blank" rel="noreferrer">Microsoft Services Agreement <ExternalLink size={11} /></a>
										{!props.eulaAccepted && (
											<button type="button" className="download-btn fxs-eula-btn" onClick={() => void props.onAcceptEula()}>
												<Check size={14} />{t("settings.about.eulaAccept")}
											</button>
										)}
									</div>
								</div>
							</div>
						)}
					</div>

					{showSaveBar && (
						<footer className={`fxs-savebar ${dirtyCount > 0 ? "dirty" : ""}`}>
							{dirtyCount > 0 ? (
								<>
									<div className="fxs-save-info">
										<AlertTriangle size={15} />
										<div>
											<b>{t("common.unsaved")}: {dirtyCount}</b>
											<span>{dirtyKeys.map(k => t(fieldMeta[k].labelKey)).join(" · ")}</span>
										</div>
									</div>
									<div className="fxs-save-actions">
										<span className="fxs-kbd">Ctrl S</span>
										<button type="button" className="ghost-btn" disabled={saving} onClick={() => setDraft(props.values)}>
											<RotateCcw size={13} />{t("common.cancel")}
										</button>
										<button type="button" className="primary" disabled={saving} onClick={() => void save()}>
											{saving ? <div className="spinner-sm" /> : <Save size={14} />}
											{saving ? t("common.saving") : t("common.save")}
										</button>
									</div>
								</>
							) : (
								<div className="fxs-save-info clean">
									<CheckCircle2 size={15} /><span>{t("common.savedAll")}</span>
								</div>
							)}
						</footer>
					)}
				</section>

				{guard && (
					<div className="fxs-guard" onClick={e => { if (e.target === e.currentTarget) setGuard(false); }}>
						<div className="fxs-guard-card">
							<div className="fxs-guard-ico"><AlertTriangle size={20} /></div>
							<b>{t("settings.guard.title")}</b>
							<p>{t("settings.guard.text", { n: dirtyCount })}</p>
							<div className="fxs-guard-list">{dirtyKeys.map(k => t(fieldMeta[k].labelKey)).join(" · ")}</div>
							<div className="fxs-guard-actions">
								<button type="button" className="ghost-btn" onClick={() => setGuard(false)}>{t("settings.guard.keep")}</button>
								<button type="button" className="danger-btn" onClick={() => { setGuard(false); props.onClose(); }}>{t("settings.guard.discard")}</button>
								<button type="button" className="primary" disabled={saving} onClick={() => void save(true)}>
									{saving ? <div className="spinner-sm" /> : <Save size={14} />}{t("settings.guard.save")}
								</button>
							</div>
						</div>
					</div>
				)}

				{eulaReview && (
					<EulaGate
						mode="review"
						onAccept={async () => { setEulaReview(false); }}
						onClose={() => setEulaReview(false)}
						onLanguageChange={props.onChangeLanguage}
					/>
				)}
				<LanguagePickerModal
					open={langPickerOpen}
					onClose={() => setLangPickerOpen(false)}
					onSelect={props.onChangeLanguage}
				/>
			</div>
		</div>
	);
}