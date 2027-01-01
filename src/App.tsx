import { Fragment, memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useToast } from "./Toasts";
import { APP_VERSION, APP_VERSION_FULL, APP_CHANNEL } from "./version";
import { useI18n } from "./i18n";
import SettingsModal, { type SettingsTabId } from "./components/SettingsModal";
import EulaGate from "./components/EulaGate";
import ModpackIndexFilters, {
	EMPTY_MPI_FILTERS, buildMpiFinderUrl, hasActiveMpiOnlyFilters, type MpiFilterState
} from "./components/ModpackIndexFilters";
import {
	UpdateModsModal, VersionPickerModal,
	type PickerVersionItem, type VersionPickerTarget
} from "./components/ModVersionModals";
import "./styles/modpackindex.css";
import {
	Search, Download, Settings, Package, Blocks, Image, Layers, Gamepad2, FolderOpen,
	ChevronRight, ChevronLeft, X, RefreshCw, ExternalLink, Sparkles, Images,
	CalendarDays, Tag, Globe, ChevronDown, AlertTriangle, CheckCircle2, FolderCog,
	Play, Square, Plus, Trash2, Sliders, User, LayoutGrid, List,
	ArrowLeft, Power, Upload, Sun, Eye, Filter, Lock, Unlock, Check, Star, ChevronUp,
	RotateCcw, Compass, Table, Pencil, ZoomIn, ZoomOut, ArrowUp, ArrowDown,
	MoreVertical, Copy, ImagePlus, PanelLeftOpen, PanelLeftClose, Bold, Italic,
	Strikethrough, ListOrdered, Link2, Quote, Code, Minus, Maximize2, Minimize2, Columns2, Save,
	LogOut
} from "lucide-react";
import DOMPurify from "dompurify";
import type {
	AccountProvider, AccountsState, AnimationsMode, AnimationSpeed, InstalledInstance,
	InstalledInstanceMeta, InstalledLoaderInfo, InstallProgress, JavaRuntimeInfo, LoaderType,
	LoaderVersionOption, ProfileAssetItem, ProfileModItem, RuntimeProgress,
	StorageStats, SystemHardwareInfo, UnifiedSkinInfo, AppLanguage, AppUpdateInfo,
	MpiModpackItem, MpiModpackModEntry
} from "./vite-env";

type Kind = "modpacks" | "mods" | "resourcepacks" | "shaders";
type Page = "home" | "catalog" | "instances" | "profile";
type ProfileTab = "description" | "mods" | "resourcepacks" | "shaderpacks" | "settings" | "logs";
type Provider = "curseforge" | "modrinth";
type EntryProvider = Provider | "modpackindex";
type CatalogSourceFilter = "all" | Provider | "modpackindex";
type CatalogView = "tiles" | "table" | "list";

type UnifiedCategory = { key: string; name: string; cfIds: number[]; mrIds: string[] };

type CatalogEntry = {
	uid: string;
	provider: EntryProvider;
	id: string | number;
	title: string;
	author: string;
	logoUrl?: string;
	logoFallbackUrl?: string;
	summary?: string;
	downloads: number;
	dateModified?: string;
	isFeatured?: boolean;
	categories: string[];
	sizeLabel: string;
	raw: any;
	providers?: EntryProvider[];
	altEntry?: CatalogEntry;
	mpiId?: number;
	cfRestricted?: boolean;
};

type Item = {
	id: number;
	classId?: number;
	isFeatured?: boolean;
	name: string;
	summary?: string;
	logo?: { url: string };
	authors?: { name: string }[];
	categories?: Array<{ id?: number; name: string }>;
	downloadCount?: number;
	dateModified?: string;
	latestFiles?: any[];
};

type DownloadTask = {
	id: string;
	itemKey?: string;
	title: string;
	subtitle: string;
	kind: "modpack" | "content" | "runtime" | "file";
	status: "running" | "done" | "error" | "cancelled";
	stage: string;
	message: string;
	completed?: number;
	total?: number;
	startedAt: number;
	finishedAt?: number;
	error?: string;
	instanceId?: string;
};

const tabs: { id: Kind; labelKey: string; icon: any; cfClassId: number }[] = [
	{ id: "modpacks", labelKey: "kind.modpacks", icon: Package, cfClassId: 4471 },
	{ id: "mods", labelKey: "kind.mods", icon: Blocks, cfClassId: 6 },
	{ id: "resourcepacks", labelKey: "kind.resourcepacks", icon: Image, cfClassId: 12 },
	{ id: "shaders", labelKey: "kind.shaders", icon: Sun, cfClassId: 6552 }
];

const loaderTabs: { id: LoaderType; label: string; descKey: string }[] = [
	{ id: "vanilla", label: "Vanilla", descKey: "loader.vanilla.desc" },
	{ id: "fabric", label: "Fabric", descKey: "loader.fabric.desc" },
	{ id: "forge", label: "Forge", descKey: "loader.forge.desc" },
	{ id: "neoforge", label: "NeoForge", descKey: "loader.neoforge.desc" }
];

const acSortOptions: Array<{ id: number; labelKey: string }> = [
	{ id: 1, labelKey: "sort.featured" },
	{ id: 13, labelKey: "sort.relevancy" },
	{ id: 2, labelKey: "sort.popularity" },
	{ id: 3, labelKey: "sort.updated" },
	{ id: 11, labelKey: "sort.released" },
	{ id: 6, labelKey: "sort.downloads" },
	{ id: 7, labelKey: "sort.category" },
	{ id: 8, labelKey: "sort.gameVersion" },
	{ id: 4, labelKey: "sort.name" },
	{ id: 5, labelKey: "sort.author" }
];

type ProfileSortKey = "createdAt" | "lastPlayedAt" | "playTimeSeconds" | "launchCount" | "modsInstalled" | "name" | "author";

const PROFILE_SORT_OPTIONS: Array<{ id: ProfileSortKey; labelKey: string; defaultDir: "asc" | "desc" }> = [
	{ id: "createdAt", labelKey: "sort.createdAt", defaultDir: "desc" },
	{ id: "lastPlayedAt", labelKey: "sort.lastPlayedAt", defaultDir: "desc" },
	{ id: "playTimeSeconds", labelKey: "sort.playTimeSeconds", defaultDir: "desc" },
	{ id: "launchCount", labelKey: "sort.launchCount", defaultDir: "desc" },
	{ id: "modsInstalled", labelKey: "sort.modsInstalled", defaultDir: "desc" },
	{ id: "name", labelKey: "sort.name", defaultDir: "asc" },
	{ id: "author", labelKey: "sort.author", defaultDir: "asc" }
];

const QUICK_MC_VERSIONS = ["1.21.4", "1.21.1", "1.20.4", "1.20.1", "1.19.2", "1.18.2", "1.16.5"];
const PROVIDER_LABEL_KEY: Record<AccountProvider, string> = {
	msa: "provider.msa", ely: "provider.ely", offline: "provider.offline"
};

const GENERIC_DEDUPE_TITLES = new Set([
	"magic", "tools", "armor", "food", "core", "api", "lib", "library",
	"survival", "skyblock", "adventure", "vanilla", "plus", "vanillaplus",
	"modpack", "optimized", "performance", "shaders", "resourcepack"
]);

function normalizeDedupeTitle(raw: string): string {
	return raw
		.toLowerCase()
		.replace(/[\[(][^\]\)]*(fabric|forge|neoforge|quilt|mc|\d+\.\d+)[^\]\)]*[\])]/gi, " ")
		.replace(/\b(fabric|forge|neoforge|quilt|edition|remastered|reforged|unofficial|reborn)\b/gi, " ")
		.replace(/\b1\.\d+(\.\d+)?\b/g, " ")
		.replace(/&/g, "and")
		.replace(/[^a-zа-яё0-9]+/gi, "");
}

function normalizeDedupeAuthor(raw: string): string {
	return raw.toLowerCase().replace(/[^a-z0-9]+/g, "");
}

function areSameCatalogProject(a: CatalogEntry, b: CatalogEntry): boolean {
	if (a.provider === b.provider) return false;
	const ta = normalizeDedupeTitle(a.title);
	const tb = normalizeDedupeTitle(b.title);
	if (!ta || ta !== tb) return false;
	const aa = normalizeDedupeAuthor(a.author);
	const ab = normalizeDedupeAuthor(b.author);
	if (aa && ab && (aa === ab || (Math.min(aa.length, ab.length) >= 5 && (aa.includes(ab) || ab.includes(aa))))) {
		return true;
	}
	return ta.length >= 9 && !GENERIC_DEDUPE_TITLES.has(ta);
}

const PROVIDER_ORDER: EntryProvider[] = ["curseforge", "modrinth", "modpackindex"];

function mergeTwoCatalogEntries(a: CatalogEntry, b: CatalogEntry, preferred: Provider): CatalogEntry {
	const primary = a.provider === preferred ? a : b.provider === preferred ? b : a.downloads >= b.downloads ? a : b;
	const secondary = primary === a ? b : a;
	const provSet = new Set<EntryProvider>([
		...(primary.providers || [primary.provider]),
		...(secondary.providers || [secondary.provider])
	]);
	const orderedProviders = PROVIDER_ORDER.filter(p => provSet.has(p));
	return {
		...primary,
		logoUrl: primary.logoUrl || secondary.logoUrl,
		summary: primary.summary || secondary.summary,
		downloads: Math.max(primary.downloads, secondary.downloads),
		dateModified:
			primary.dateModified && secondary.dateModified
				? (Date.parse(primary.dateModified) >= Date.parse(secondary.dateModified) ? primary.dateModified : secondary.dateModified)
				: primary.dateModified || secondary.dateModified,
		isFeatured: Boolean(primary.isFeatured || secondary.isFeatured),
		providers: orderedProviders,
		mpiId: primary.mpiId ?? secondary.mpiId,
		altEntry: primary.altEntry || (secondary.provider !== "modpackindex" ? secondary : undefined)
	};
}

function dedupeCatalogEntries(entries: CatalogEntry[], preferred: Provider, crossProvider = true): CatalogEntry[] {
	const seenUids = new Set<string>();
	const uniq: CatalogEntry[] = [];
	for (const e of entries) { if (seenUids.has(e.uid)) continue; seenUids.add(e.uid); uniq.push(e); }
	if (!crossProvider) return uniq;
	const out: CatalogEntry[] = [];
	const byTitle = new Map<string, number[]>();
	for (const entry of uniq) {
		const nt = normalizeDedupeTitle(entry.title);
		const candidates = nt ? byTitle.get(nt) : undefined;
		let merged = false;
		if (candidates) {
			for (const idx of candidates) {
				const existing = out[idx];
				const exProvs = existing.providers || [existing.provider];
				if (!exProvs.includes(entry.provider) && areSameCatalogProject(existing, entry)) {
					out[idx] = mergeTwoCatalogEntries(existing, entry, preferred);
					merged = true;
					break;
				}
			}
		}
		if (!merged) {
			const idx = out.length;
			out.push(entry);
			if (nt) { const list = byTitle.get(nt); if (list) list.push(idx); else byTitle.set(nt, [idx]); }
		}
	}
	return out;
}


function mapSortToModrinth(sortId: number): "relevance" | "downloads" | "follows" | "newest" | "updated" {
	if (sortId === 2) return "follows";
	if (sortId === 3) return "updated";
	if (sortId === 11) return "newest";
	if (sortId === 6) return "downloads";
	return "relevance";
}

function mapSortToMpi(sortId: number): { sort: string; sortOrder: "asc" | "desc" } {
	if (sortId === 3 || sortId === 11) return { sort: "updated", sortOrder: "desc" };
	if (sortId === 4) return { sort: "name", sortOrder: "asc" };
	if (sortId === 5) return { sort: "author", sortOrder: "asc" };
	return { sort: "downloads", sortOrder: "desc" };
}

function kindToMrType(k: Kind | "mods" | "resourcepacks" | "shaders"): "mod" | "modpack" | "resourcepack" | "shader" {
	if (k === "modpacks") return "modpack";
	if (k === "resourcepacks") return "resourcepack";
	if (k === "shaders") return "shader";
	return "mod";
}

function createTaskId(): string { return `task-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`; }

function hexVertices(cx: number, cy: number, r: number, angleOffsetDeg = -90): Array<[number, number]> {
	const pts: Array<[number, number]> = [];
	for (let i = 0; i < 6; i++) {
		const rad = ((angleOffsetDeg + i * 60) * Math.PI) / 180;
		pts.push([cx + r * Math.cos(rad), cy + r * Math.sin(rad)]);
	}
	return pts;
}

function roundedHexPath(cx: number, cy: number, r: number, cr: number, angleOffsetDeg = -90): string {
	const pts = hexVertices(cx, cy, r, angleOffsetDeg);
	const parts: string[] = [];
	for (let i = 0; i < 6; i++) {
		const prev = pts[(i + 5) % 6], curr = pts[i], next = pts[(i + 1) % 6];
		const dx1 = prev[0] - curr[0], dy1 = prev[1] - curr[1], len1 = Math.hypot(dx1, dy1) || 1;
		const dx2 = next[0] - curr[0], dy2 = next[1] - curr[1], len2 = Math.hypot(dx2, dy2) || 1;
		parts.push(i === 0 ? `M ${(curr[0] + (dx1 / len1) * cr).toFixed(2)} ${(curr[1] + (dy1 / len1) * cr).toFixed(2)}` : `L ${(curr[0] + (dx1 / len1) * cr).toFixed(2)} ${(curr[1] + (dy1 / len1) * cr).toFixed(2)}`);
		parts.push(`Q ${curr[0].toFixed(2)} ${curr[1].toFixed(2)} ${(curr[0] + (dx2 / len2) * cr).toFixed(2)} ${(curr[1] + (dy2 / len2) * cr).toFixed(2)}`);
	}
	return parts.join(" ") + " Z";
}

function kochSnowflakePath(cx: number, cy: number, r: number, depth: number): string {
	const pts: Array<[number, number]> = [];
	const vertices = hexVertices(cx, cy, r, -90);
	const cos60 = 0.5, sin60 = Math.sqrt(3) / 2;
	const recurse = (p1: [number, number], p2: [number, number], d: number) => {
		if (d === 0) { pts.push(p1); return; }
		const dx = p2[0] - p1[0], dy = p2[1] - p1[1];
		const a: [number, number] = [p1[0] + dx / 3, p1[1] + dy / 3];
		const b: [number, number] = [p1[0] + (2 * dx) / 3, p1[1] + (2 * dy) / 3];
		const vx = dx / 3, vy = dy / 3;
		const peak: [number, number] = [a[0] + vx * cos60 - vy * sin60, a[1] + vx * sin60 + vy * cos60];
		recurse(p1, a, d - 1); recurse(a, peak, d - 1); recurse(peak, b, d - 1); recurse(b, p2, d - 1);
	};
	for (let i = 0; i < 6; i++) recurse(vertices[i], vertices[(i + 1) % 6], depth);
	return pts.map((p, i) => `${i === 0 ? "M" : "L"} ${p[0].toFixed(2)} ${p[1].toFixed(2)}`).join(" ") + " Z";
}

function sierpinskiHexCompoundPath(cx: number, cy: number, r: number, depth: number): string {
	const paths: string[] = [];
	const recurse = (x: number, y: number, radius: number, d: number) => {
		if (d === 0) {
			const pts = hexVertices(x, y, radius * 0.96, -90);
			paths.push("M " + pts.map(p => `${p[0].toFixed(2)} ${p[1].toFixed(2)}`).join(" L ") + " Z");
			return;
		}
		const subR = radius / 3;
		for (let i = 0; i < 6; i++) {
			const angle = ((-90 + i * 60) * Math.PI) / 180;
			recurse(x + 2 * subR * Math.cos(angle), y + 2 * subR * Math.sin(angle), subR, d - 1);
		}
	};
	recurse(cx, cy, r, depth);
	return paths.join(" ");
}

function buildFractalSpiral(cx: number, cy: number, count: number) {
	return Array.from({ length: count }, (_, i) => {
		const scale = Math.pow(0.82, i);
		return { path: roundedHexPath(cx, cy, 58 * scale, 4 * scale, -90 + i * 14), isWarm: i >= count / 2 };
	});
}

const LOGO_OUTER_HEX = roundedHexPath(60, 60, 55, 8);
const LOGO_INNER_HEX = roundedHexPath(60, 60, 39, 5);
const LOGO_HOLE_HEX = roundedHexPath(60, 60, 25, 3.2);
const FRACTAL_KOCH_OUTER = kochSnowflakePath(210, 210, 152, 5);
const FRACTAL_SIERPINSKI = sierpinskiHexCompoundPath(210, 210, 140, 3);
const FRACTAL_SPIRAL = buildFractalSpiral(210, 210, 14);

const FractalLogo = memo(function FractalLogo() {
	return (
		<svg viewBox="0 0 120 120" width="38" height="38" aria-hidden="true">
			<defs>
				<linearGradient id="flLogoBlue" x1="12%" y1="10%" x2="88%" y2="90%"><stop offset="0%" stopColor="#0068ff" /><stop offset="55%" stopColor="#1b2ca6" /><stop offset="100%" stopColor="#1f115c" /></linearGradient>
				<linearGradient id="flLogoRed" x1="84%" y1="16%" x2="16%" y2="86%"><stop offset="0%" stopColor="#ff283c" /><stop offset="55%" stopColor="#9d1347" /><stop offset="100%" stopColor="#430648" /></linearGradient>
				<filter id="flLogoDepth" x="-10%" y="-10%" width="120%" height="120%"><feDropShadow dx="0" dy="1" stdDeviation="2" floodColor="#04050c" floodOpacity="0.45" /></filter>
			</defs>
			<path d={LOGO_OUTER_HEX} fill="url(#flLogoBlue)" />
			<path d={LOGO_INNER_HEX} fill="url(#flLogoRed)" filter="url(#flLogoDepth)" />
			<path d={LOGO_HOLE_HEX} fill="#ffffff" />
		</svg>
	);
});

const FractalHeroArt = memo(function FractalHeroArt() {
	return (
		<div className="hero-art" aria-hidden="true">
			<div className="fractal-glow" />
			<svg className="fractal-svg" viewBox="0 0 420 420">
				<defs>
					<linearGradient id="kochGrad" x1="0%" y1="0%" x2="100%" y2="100%"><stop offset="0%" stopColor="#2e7cf6" stopOpacity="0.85" /><stop offset="50%" stopColor="#6b3ce8" stopOpacity="0.65" /><stop offset="100%" stopColor="#ff2e4e" stopOpacity="0.85" /></linearGradient>
					<radialGradient id="sierpinskiFill" cx="50%" cy="50%" r="50%"><stop offset="0%" stopColor="#ff2e4e" stopOpacity="0.22" /><stop offset="55%" stopColor="#6b3ce8" stopOpacity="0.14" /><stop offset="100%" stopColor="#2e7cf6" stopOpacity="0.05" /></radialGradient>
					<linearGradient id="spiralBlue" x1="0%" y1="0%" x2="100%" y2="100%"><stop offset="0%" stopColor="#4f95ff" /><stop offset="100%" stopColor="#2f1c8f" /></linearGradient>
					<linearGradient id="spiralRed" x1="100%" y1="0%" x2="0%" y2="100%"><stop offset="0%" stopColor="#ff3b58" /><stop offset="100%" stopColor="#631066" /></linearGradient>
					<filter id="fractalSoftGlow" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="1.4" result="blur" /><feMerge><feMergeNode in="blur" /><feMergeNode in="SourceGraphic" /></feMerge></filter>
					<filter id="fractalCoreGlow" x="-100%" y="-100%" width="300%" height="300%"><feGaussianBlur stdDeviation="3" result="blur" /><feMerge><feMergeNode in="blur" /><feMergeNode in="SourceGraphic" /></feMerge></filter>
				</defs>
				<g className="fractal-spin-cw" opacity="0.22">
					{Array.from({ length: 12 }, (_, i) => {
						const angle = ((i * 30 - 90) * Math.PI) / 180;
						return <line key={`rl-${i}`} x1={210 + 40 * Math.cos(angle)} y1={210 + 40 * Math.sin(angle)} x2={210 + 195 * Math.cos(angle)} y2={210 + 195 * Math.sin(angle)} stroke={i % 2 === 0 ? "#2e7cf6" : "#ff2e4e"} strokeWidth="0.4" strokeDasharray="2 6" />;
					})}
					<circle cx="210" cy="210" r="198" fill="none" stroke="#2e7cf633" strokeWidth="0.6" strokeDasharray="2 10" />
					<circle cx="210" cy="210" r="100" fill="none" stroke="#ff2e4e22" strokeWidth="0.5" strokeDasharray="1 8" />
				</g>
				<g className="fractal-spin-cw"><path d={FRACTAL_KOCH_OUTER} fill="none" stroke="url(#kochGrad)" strokeWidth="1.3" strokeLinejoin="round" filter="url(#fractalSoftGlow)" /></g>
				<g className="fractal-spin-ccw"><path d={FRACTAL_SIERPINSKI} fill="url(#sierpinskiFill)" stroke="#ff526d55" strokeWidth="0.4" /></g>
				<g className="fractal-pulse">
					{FRACTAL_SPIRAL.map((item, idx) => (
						<path key={`sp-${idx}`} d={item.path} fill={idx === FRACTAL_SPIRAL.length - 1 ? "#ffffff1a" : "none"} stroke={item.isWarm ? "url(#spiralRed)" : "url(#spiralBlue)"} strokeWidth={idx === 0 ? "1.8" : "1.3"} opacity={0.95 - idx * 0.05} />
					))}
					<circle cx="210" cy="210" r="5" fill="#ffffff" opacity="0.95" filter="url(#fractalCoreGlow)" />
					<circle cx="210" cy="210" r="2.2" fill="#ff2e4e" opacity="1" />
				</g>
			</svg>
		</div>
	);
});

const SkinCanvas = memo(function SkinCanvas({ skinUrl, model = "classic", headOnly = false, size = 1 }: { skinUrl?: string; model?: "classic" | "slim"; headOnly?: boolean; size?: number }) {
	const canvasRef = useRef<HTMLCanvasElement | null>(null);
	useEffect(() => {
		const canvas = canvasRef.current;
		if (!canvas) return;
		const ctx = canvas.getContext("2d");
		if (!ctx) return;
		const w = headOnly ? 8 : 16, h = headOnly ? 8 : 32;
		canvas.width = w; canvas.height = h; ctx.clearRect(0, 0, w, h); ctx.imageSmoothingEnabled = false;
		if (!skinUrl) return;
		let cancelled = false;
		const img = new window.Image();
		img.onload = () => {
			if (cancelled) return;
			const s = Math.max(1, img.width / 64), isModern = img.height >= img.width, armW = model === "slim" ? 3 : 4;
			const outScale = Math.min(4, Math.max(1, Math.round(s)));
			canvas.width = w * outScale; canvas.height = h * outScale; ctx.clearRect(0, 0, canvas.width, canvas.height); ctx.imageSmoothingEnabled = false;
			const d = (sx: number, sy: number, sw: number, sh: number, dx: number, dy: number, dw: number, dh: number) =>
				ctx.drawImage(img, sx * s, sy * s, sw * s, sh * s, dx * outScale, dy * outScale, dw * outScale, dh * outScale);
			if (headOnly) { d(8, 8, 8, 8, 0, 0, 8, 8); d(40, 8, 8, 8, 0, 0, 8, 8); return; }
			d(8, 8, 8, 8, 4, 0, 8, 8); d(40, 8, 8, 8, 4, 0, 8, 8);
			d(20, 20, 8, 12, 4, 8, 8, 12); if (isModern) d(20, 36, 8, 12, 4, 8, 8, 12);
			d(44, 20, armW, 12, 4 - armW, 8, armW, 12); if (isModern) d(44, 36, armW, 12, 4 - armW, 8, armW, 12);
			if (isModern) { d(36, 52, armW, 12, 12, 8, armW, 12); d(52, 52, armW, 12, 12, 8, armW, 12); } else { d(44, 20, 4, 12, 12, 8, 4, 12); }
			d(4, 20, 4, 12, 4, 20, 4, 12);
			if (isModern) { d(4, 36, 4, 12, 4, 20, 4, 12); d(20, 52, 4, 12, 8, 20, 4, 12); d(4, 52, 4, 12, 8, 20, 4, 12); } else { d(4, 20, 4, 12, 8, 20, 4, 12); }
		};
		img.src = skinUrl;
		return () => { cancelled = true; };
	}, [skinUrl, model, headOnly]);
	return <canvas ref={canvasRef} className="skin-pixel-canvas" style={{ width: (headOnly ? 32 : 96) * size, height: (headOnly ? 32 : 192) * size }} />;
});

type LightboxSlide = { url: string; title?: string };

function ImageLightbox({ images, initialIndex, onClose }: { images: LightboxSlide[]; initialIndex: number; onClose: () => void }) {
	const { t: tr } = useI18n();
	const [index, setIndex] = useState(() => Math.max(0, Math.min(images.length - 1, initialIndex)));
	const [zoom, setZoom] = useState(1);
	const [pan, setPan] = useState({ x: 0, y: 0 });
	const [dragging, setDragging] = useState(false);
	const dragRef = useRef<{ startX: number; startY: number; origX: number; origY: number; moved: boolean } | null>(null);
	const suppressClickRef = useRef(false);
	const count = images.length, current = images[index] || images[0];
	const applyZoom = (next: number) => { const c = Math.max(1, Math.min(5, Number(next.toFixed(2)))); setZoom(c); if (c <= 1) setPan({ x: 0, y: 0 }); };
	const resetView = () => { setZoom(1); setPan({ x: 0, y: 0 }); };
	const goPrev = () => { if (count <= 1) return; setIndex(i => (i - 1 + count) % count); resetView(); };
	const goNext = () => { if (count <= 1) return; setIndex(i => (i + 1) % count); resetView(); };
	useEffect(() => {
		const onKey = (e: KeyboardEvent) => {
			if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); onClose(); }
			else if (e.key === "ArrowLeft") { e.preventDefault(); e.stopPropagation(); goPrev(); }
			else if (e.key === "ArrowRight") { e.preventDefault(); e.stopPropagation(); goNext(); }
			else if (e.key === "+" || e.key === "=") { e.preventDefault(); applyZoom(zoom * 1.25); }
			else if (e.key === "-") { e.preventDefault(); applyZoom(zoom / 1.25); }
			else if (e.key === "0") { e.preventDefault(); resetView(); }
		};
		window.addEventListener("keydown", onKey, true);
		return () => window.removeEventListener("keydown", onKey, true);
	}, [count, zoom]);
	if (!current) return null;
	return (
		<div className="lightbox" onClick={e => { if (suppressClickRef.current) { suppressClickRef.current = false; return; } if (e.target === e.currentTarget) onClose(); }}>
			<div className="lightbox-topbar" onClick={e => e.stopPropagation()}>
				<div className="lightbox-title-wrap">{count > 1 && <span className="lightbox-counter">{index + 1} / {count}</span>}<span className="lightbox-title">{current.title || tr("lightbox.image")}</span></div>
				<div className="lightbox-controls">
					<button type="button" className="icon-btn" title={tr("lightbox.zoomOut")} disabled={zoom <= 1} onClick={() => applyZoom(zoom / 1.25)}><ZoomOut size={16} /></button>
					<button type="button" className="lightbox-zoom-badge" title={tr("lightbox.zoomReset")} onClick={resetView}>{Math.round(zoom * 100)}%</button>
					<button type="button" className="icon-btn" title={tr("lightbox.zoomIn")} disabled={zoom >= 5} onClick={() => applyZoom(zoom * 1.25)}><ZoomIn size={16} /></button>
					{zoom > 1 && <button type="button" className="icon-btn" title={tr("lightbox.resetAll")} onClick={resetView}><RotateCcw size={15} /></button>}
					<button type="button" className="icon-btn" title={tr("lightbox.close")} onClick={onClose}><X size={18} /></button>
				</div>
			</div>
			{count > 1 && <button type="button" className="lightbox-nav prev" title={tr("lightbox.prev")} onClick={e => { e.stopPropagation(); goPrev(); }}><ChevronLeft size={26} /></button>}
			<div className="lightbox-stage" onWheel={e => { e.preventDefault(); applyZoom(zoom * (e.deltaY < 0 ? 1.18 : 1 / 1.18)); }} onPointerDown={e => { if (e.button !== 0 || zoom <= 1) return; dragRef.current = { startX: e.clientX, startY: e.clientY, origX: pan.x, origY: pan.y, moved: false }; setDragging(true); try { e.currentTarget.setPointerCapture(e.pointerId); } catch {} }} onPointerMove={e => { if (!dragRef.current) return; const dx = e.clientX - dragRef.current.startX, dy = e.clientY - dragRef.current.startY; if (Math.hypot(dx, dy) > 3) dragRef.current.moved = true; setPan({ x: dragRef.current.origX + dx, y: dragRef.current.origY + dy }); }} onPointerUp={e => { if (dragRef.current?.moved) suppressClickRef.current = true; dragRef.current = null; setDragging(false); try { e.currentTarget.releasePointerCapture(e.pointerId); } catch {} }} onPointerCancel={() => { dragRef.current = null; setDragging(false); }} onClick={e => { if (suppressClickRef.current) { suppressClickRef.current = false; return; } if (e.target === e.currentTarget) onClose(); }}>
				<img src={current.url} alt={current.title || tr("lightbox.projectShot")} draggable={false} className={`lightbox-img ${dragging ? "dragging" : ""}`} style={{ transform: `translate3d(${pan.x}px, ${pan.y}px, 0) scale(${zoom})`, cursor: zoom > 1 ? (dragging ? "grabbing" : "grab") : "zoom-in" }} onDoubleClick={e => { e.stopPropagation(); if (zoom > 1) resetView(); else applyZoom(2.5); }} onClick={e => { e.stopPropagation(); if (suppressClickRef.current) { suppressClickRef.current = false; return; } if (zoom === 1) applyZoom(2); }} />
			</div>
			{count > 1 && <button type="button" className="lightbox-nav next" title={tr("lightbox.next")} onClick={e => { e.stopPropagation(); goNext(); }}><ChevronRight size={26} /></button>}
			<div className="lightbox-bottom" onClick={e => e.stopPropagation()}><span>{tr("lightbox.hint")}</span></div>
		</div>
	);
}

function ModalBackdrop({ className = "modal-backdrop", onClose, children }: { className?: string; onClose: () => void; children: React.ReactNode }) {
	const downOnSelfRef = useRef(false);
	return <div className={className} onMouseDown={e => { downOnSelfRef.current = e.target === e.currentTarget; }} onClick={e => { if (downOnSelfRef.current && e.target === e.currentTarget) onClose(); downOnSelfRef.current = false; }}>{children}</div>;
}

function escapeHtml(str: string): string { return str.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;"); }
const HL_INLINE_RE = /<!--[\s\S]*?-->|<https?:\/\/[^>\s]+>|<\/?[a-zA-Z][^<>]*>|&[a-zA-Z][a-zA-Z0-9]*;|&#\d+;|`[^`\n]+`|!?\[[^\]\n]*\]\([^)\n]*\)|!?\[[^\]\n]*\]\[[^\]\n]*\]|\*\*[^*\n]+\*\*|__[^_\n]+__|~~[^~\n]+~~|\*[^*\n]+\*|(?<![\w*])_[^_\n]+_(?![\w_])|https?:\/\/[^\s<>"')\]]+|\|/g;

function hlTag(tag: string): string {
	const m = tag.match(/^<(\/?)([a-zA-Z][\w:-]*)/);
	if (!m) return escapeHtml(tag);
	let out = `<span class="tk-p">&lt;${m[1]}</span><span class="tk-tag">${escapeHtml(m[2])}</span>`;
	let rest = tag.slice(m[0].length);
	const endM = rest.match(/\/?>$/), end = endM ? endM[0] : "";
	if (end) rest = rest.slice(0, rest.length - end.length);
	const attrRe = /([\w:-]+)(\s*=\s*)("[^"]*"|'[^']*'|[^\s"'>]+)?|\s+/g;
	let last = 0, am: RegExpExecArray | null;
	while ((am = attrRe.exec(rest))) {
		if (am.index > last) out += escapeHtml(rest.slice(last, am.index));
		if (am[1]) { out += `<span class="tk-attr">${escapeHtml(am[1])}</span>`; if (am[2]) out += `<span class="tk-p">${escapeHtml(am[2])}</span>`; if (am[3]) out += `<span class="tk-str">${escapeHtml(am[3])}</span>`; } else out += escapeHtml(am[0]);
		last = attrRe.lastIndex;
	}
	if (last < rest.length) out += escapeHtml(rest.slice(last));
	if (end) out += `<span class="tk-p">${escapeHtml(end)}</span>`;
	return out;
}

function hlLink(t: string): string {
	const m = t.match(/^(!?)\[([^\]]*)\]\(([^)]*)\)$/);
	if (m) return `<span class="tk-p">${m[1]}[</span><span class="tk-ltxt">${escapeHtml(m[2])}</span><span class="tk-p">](</span><span class="tk-url">${escapeHtml(m[3])}</span><span class="tk-p">)</span>`;
	const r = t.match(/^(!?)\[([^\]]*)\]\[([^\]]*)\]$/);
	if (r) return `<span class="tk-p">${r[1]}[</span><span class="tk-ltxt">${escapeHtml(r[2])}</span><span class="tk-p">][</span><span class="tk-attr">${escapeHtml(r[3])}</span><span class="tk-p">]</span>`;
	return escapeHtml(t);
}

const hlWrapMd = (t: string, n: number, cls: string) => `<span class="tk-p">${escapeHtml(t.slice(0, n))}</span><span class="${cls}">${escapeHtml(t.slice(n, -n))}</span><span class="tk-p">${escapeHtml(t.slice(-n))}</span>`;

function hlInline(src: string): string {
	let out = "", last = 0, m: RegExpExecArray | null;
	HL_INLINE_RE.lastIndex = 0;
	while ((m = HL_INLINE_RE.exec(src))) {
		out += escapeHtml(src.slice(last, m.index));
		const t = m[0];
		if (t.startsWith("<!--")) out += `<span class="tk-com">${escapeHtml(t)}</span>`;
		else if (t.startsWith("<http")) out += `<span class="tk-url">${escapeHtml(t)}</span>`;
		else if (t.startsWith("<")) out += hlTag(t);
		else if (t.startsWith("&")) out += `<span class="tk-ent">${escapeHtml(t)}</span>`;
		else if (t.startsWith("`")) out += `<span class="tk-code">${escapeHtml(t)}</span>`;
		else if (t.startsWith("![") || t.startsWith("[")) out += hlLink(t);
		else if (t.startsWith("**") || t.startsWith("__")) out += hlWrapMd(t, 2, "tk-b");
		else if (t.startsWith("~~")) out += hlWrapMd(t, 2, "tk-s");
		else if (t.startsWith("*") || t.startsWith("_")) out += hlWrapMd(t, 1, "tk-i");
		else if (t.startsWith("http")) out += `<span class="tk-url">${escapeHtml(t)}</span>`;
		else out += `<span class="tk-p">${escapeHtml(t)}</span>`;
		last = m.index + t.length;
	}
	return out + escapeHtml(src.slice(last));
}

function highlightMarkup(src: string): string {
	const lines = src.split("\n"), out: string[] = [];
	let inFence = false;
	for (const line of lines) {
		if (/^\s*(```|~~~)/.test(line)) { inFence = !inFence; out.push(`<span class="tk-fence">${escapeHtml(line)}</span>`); continue; }
		if (inFence) { out.push(`<span class="tk-code">${escapeHtml(line)}</span>`); continue; }
		const h = line.match(/^(#{1,6})(\s+)(.*)$/);
		if (h) { out.push(`<span class="tk-p">${h[1]}</span>${h[2]}<span class="tk-h">${hlInline(h[3])}</span>`); continue; }
		if (/^\s*([-*_])(?:\s*\1){2,}\s*$/.test(line) || /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)+\|?\s*$/.test(line)) { out.push(`<span class="tk-p">${escapeHtml(line)}</span>`); continue; }
		const q = line.match(/^(\s*>+\s?)(.*)$/);
		if (q) { out.push(`<span class="tk-quote-m">${escapeHtml(q[1])}</span><span class="tk-quote">${hlInline(q[2])}</span>`); continue; }
		const li = line.match(/^(\s*)([-*+]|\d+[.)])(\s+)(.*)$/);
		if (li) { out.push(`${li[1]}<span class="tk-li">${escapeHtml(li[2])}</span>${li[3]}${hlInline(li[4])}`); continue; }
		const ref = line.match(/^(\s*\[[^\]]+\]:\s*)(\S+)(.*)$/);
		if (ref) { out.push(`<span class="tk-p">${escapeHtml(ref[1])}</span><span class="tk-url">${escapeHtml(ref[2])}</span>${escapeHtml(ref[3])}`); continue; }
		out.push(hlInline(line));
	}
	return out.join("\n");
}

function markdownToHtml(raw: string): string {
	const refLinks = new Map<string, { url: string; title?: string }>(), linesWithoutRefs: string[] = [];
	for (const line of raw.replace(/\r\n/g, "\n").split("\n")) {
		const rm = line.match(/^[ ]{0,3}\[([^\]]+)\]:\s*<?([^\s>]+)>?(?:\s+(?:"([^"]*)"|'([^']*)'|\(([^)]*)\)))?\s*$/);
		if (rm) refLinks.set(rm[1].trim().toLowerCase(), { url: rm[2].trim(), title: rm[3] || rm[4] || rm[5] });
		else linesWithoutRefs.push(line);
	}
	const codeBlocks: string[] = [];
	const text = linesWithoutRefs.join("\n").replace(/(^|\n)(```|~~~)[^\n]*\n([\s\S]*?)\n\2(?=\n|$)/g, (_m, lead, _f, code) => { const idx = codeBlocks.length; codeBlocks.push(`<pre><code>${escapeHtml(code)}</code></pre>`); return `${lead}@@CODE_BLOCK_${idx}@@`; });
	const renderInline = (src: string): string => {
		const tokens: string[] = [], stash = (html: string) => { const idx = tokens.length; tokens.push(html); return `@@TOK_${idx}@@`; };
		let s = src
			.replace(/`([^`\n]+)`/g, (_m, code) => stash(`<code>${escapeHtml(code)}</code>`))
			.replace(/\[!\[([^\]]*)\]\(([^)\s]+)(?:\s+"([^"]*)")?\)\]\(([^)\s]+)(?:\s+"([^"]*)")?\)/g, (_m, alt, img, _it, link, lt) => stash(`<a href="${escapeHtml(link)}" target="_blank" rel="noreferrer"${lt ? ` title="${escapeHtml(lt)}"` : ""}><img src="${escapeHtml(img)}" alt="${escapeHtml(alt)}" /></a>`))
			.replace(/\[!\[([^\]]*)\]\(([^)\s]+)(?:\s+"([^"]*)")?\)\]\[([^\]]*)\]/g, (_m, alt, img, _it, refId) => { const ref = refLinks.get((refId || alt).trim().toLowerCase()); const imgTag = `<img src="${escapeHtml(img)}" alt="${escapeHtml(alt)}" />`; return ref ? stash(`<a href="${escapeHtml(ref.url)}" target="_blank" rel="noreferrer">${imgTag}</a>`) : stash(imgTag); })
			.replace(/!\[([^\]]*)\]\(([^)\s]+)(?:\s+"([^"]*)")?\)/g, (_m, alt, img, title) => stash(`<img src="${escapeHtml(img)}" alt="${escapeHtml(alt)}"${title ? ` title="${escapeHtml(title)}"` : ""} />`))
			.replace(/!\[([^\]]*)\]\[([^\]]*)\]/g, (_m, alt, refId) => { const ref = refLinks.get((refId || alt).trim().toLowerCase()); return ref ? stash(`<img src="${escapeHtml(ref.url)}" alt="${escapeHtml(alt)}" />`) : escapeHtml(alt); })
			.replace(/<\/?[a-zA-Z][^>\n]*>/g, tag => stash(tag))
			.replace(/\[([^\]]+)\]\(([^)\s]+)(?:\s+"([^"]*)")?\)/g, (_m, label, url, title) => stash(`<a href="${escapeHtml(url)}" target="_blank" rel="noreferrer"${title ? ` title="${escapeHtml(title)}"` : ""}>${renderInline(label)}</a>`))
			.replace(/\[([^\]]+)\]\[([^\]]*)\]/g, (full, label, refId) => { const ref = refLinks.get((refId || label).trim().toLowerCase()); return ref ? stash(`<a href="${escapeHtml(ref.url)}" target="_blank" rel="noreferrer"${ref.title ? ` title="${escapeHtml(ref.title)}"` : ""}>${renderInline(label)}</a>`) : full; })
			.replace(/\[([^\]\n]+)\]/g, (full, label) => { const ref = refLinks.get(label.trim().toLowerCase()); return ref ? stash(`<a href="${escapeHtml(ref.url)}" target="_blank" rel="noreferrer"${ref.title ? ` title="${escapeHtml(ref.title)}"` : ""}>${renderInline(label)}</a>`) : full; })
			.replace(/&lt;(https?:\/\/[^>\s]+)&gt;/g, (_m, url) => stash(`<a href="${escapeHtml(url)}" target="_blank" rel="noreferrer">${escapeHtml(url)}</a>`));
		s = s.replace(/\*\*([^\n]+?)\*\*/g, "<strong>$1</strong>").replace(/__([^\n]+?)__/g, "<strong>$1</strong>").replace(/~~([^\n]+?)~~/g, "<del>$1</del>").replace(/(^|[\s(>])\*([^*\n]+?)\*(?=$|[\s.,!?;:)<])/g, "$1<em>$2</em>").replace(/(^|[\s(>])_([^_\n]+?)_(?=$|[\s.,!?;:)<])/g, "$1<em>$2</em>");
		return s.replace(/@@TOK_(\d+)@@/g, (_m, i) => tokens[Number(i)] ?? "");
	};
	const renderBlocks = (blockText: string): string => {
		const lines = blockText.split("\n"), out: string[] = [];
		let i = 0;
		const isBound = (line: string) => !line.trim() || /^@@CODE_BLOCK_\d+@@$/.test(line.trim()) || /^#{1,6}\s+/.test(line) || /^\s*>\s?/.test(line) || /^\s*([-*_])(?:\s*\1){2,}\s*$/.test(line) || /^\s*[-*+]\s+/.test(line) || /^\s*\d+[.)]\s+/.test(line) || /^<(p|div|h[1-6]|table|ul|ol|blockquote|details|summary|hr|br|center)\b/i.test(line.trim());
		while (i < lines.length) {
			const line = lines[i];
			if (!line.trim()) { i++; continue; }
			const cm = line.trim().match(/^@@CODE_BLOCK_(\d+)@@$/);
			if (cm) { out.push(codeBlocks[Number(cm[1])] || ""); i++; continue; }
			if (/^\s*([-*_])(?:\s*\1){2,}\s*$/.test(line)) { out.push("<hr />"); i++; continue; }
			const hm = line.match(/^(#{1,6})\s+(.+)$/);
			if (hm) { out.push(`<h${hm[1].length}>${renderInline(hm[2].trim())}</h${hm[1].length}>`); i++; continue; }
			if (/^\s*>\s?/.test(line)) {
				const ql: string[] = [];
				while (i < lines.length && (/^\s*>\s?/.test(lines[i]) || (lines[i].trim() && ql.length > 0 && !isBound(lines[i])))) { ql.push(lines[i].replace(/^\s*>\s?/, "")); i++; }
				out.push(`<blockquote>${renderBlocks(ql.join("\n"))}</blockquote>`); continue;
			}
			if (line.includes("|") && i + 1 < lines.length && /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)+\|?\s*$/.test(lines[i + 1])) {
				const sp = (r: string) => r.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map(c => c.trim());
				const headers = sp(line); i += 2; const rows: string[][] = [];
				while (i < lines.length && lines[i].includes("|") && lines[i].trim()) { rows.push(sp(lines[i])); i++; }
				out.push(`<table><thead><tr>${headers.map(h => `<th>${renderInline(h)}</th>`).join("")}</tr></thead><tbody>${rows.map(r => `<tr>${r.map(c => `<td>${renderInline(c)}</td>`).join("")}</tr>`).join("")}</tbody></table>`); continue;
			}
			if (/^\s*[-*+]\s+/.test(line) || /^\s*\d+[.)]\s+/.test(line)) {
				const ord = /^\s*\d+[.)]\s+/.test(line), items: string[] = [];
				while (i < lines.length && (ord ? /^\s*\d+[.)]\s+/ : /^\s*[-*+]\s+/).test(lines[i])) { items.push(`<li>${renderInline(lines[i].replace(/^\s*(?:[-*+]|\d+[.)])\s+/, ""))}</li>`); i++; }
				out.push(ord ? `<ol>${items.join("")}</ol>` : `<ul>${items.join("")}</ul>`); continue;
			}
			if (/^<\/?(?:p|div|h[1-6]|table|thead|tbody|tr|td|th|ul|ol|li|blockquote|details|summary|hr|br|center|img|a)\b/i.test(line.trim())) {
				const hl: string[] = [];
				while (i < lines.length && lines[i].trim()) { hl.push(renderInline(lines[i])); i++; }
				out.push(hl.join("\n")); continue;
			}
			const pl: string[] = [];
			while (i < lines.length && !isBound(lines[i])) { pl.push(lines[i]); i++; }
			out.push(`<p>${pl.map(renderInline).join("<br />")}</p>`);
		}
		return out.join("\n");
	};
	return renderBlocks(text);
}

const RichDescription = memo(function RichDescription({ desc, summary, emptyFallback }: { desc?: string; summary?: string; emptyFallback?: string }) {
	const { t: tr } = useI18n();
	const html = useMemo(() => {
		const text = (desc || "").trim();
		if (!text) return null;
		const hasMd = /(^|\n)\s*(?:#{1,6}\s|>\s|[-*+]\s|\d+[.)]\s|```|~~~)|\[[^\]]+\]\([^)]+\)|\[[^\]]+\]\[[^\]]*\]|\*\*[^*\n]+\*\*/m.test(text);
		const rawHtml = !hasMd && /<[a-z][\s\S]*>/i.test(text) ? text : markdownToHtml(text);
		return DOMPurify.sanitize(rawHtml, { USE_PROFILES: { html: true }, ADD_ATTR: ["target"] });
	}, [desc]);
	if (!html) return <p>{summary || emptyFallback || tr("editor.descEmpty")}</p>;
	return <div className="cf-description" dangerouslySetInnerHTML={{ __html: html }} />;
});

type DescEditorMode = "write" | "split" | "preview";
function DeToolBtn({ icon: Icon, label, title, disabled, onClick }: { icon?: any; label?: string; title: string; disabled?: boolean; onClick: () => void }) {
	return <button type="button" className="de-tool-btn" title={title} aria-label={title} disabled={disabled} onMouseDown={e => e.preventDefault()} onClick={onClick}>{Icon ? <Icon size={14} /> : <span>{label}</span>}</button>;
}

const DescriptionEditor = memo(function DescriptionEditor({ value, onChange, placeholder, summary, onPreviewClick, compact = false }: {
	value: string; onChange: (v: string) => void; placeholder?: string; summary?: string; onPreviewClick?: (e: React.MouseEvent<HTMLElement>) => void; compact?: boolean;
}) {
	const { t: tr, locale } = useI18n();
	const taRef = useRef<HTMLTextAreaElement | null>(null), hlRef = useRef<HTMLPreElement | null>(null);
	const [mode, setMode] = useState<DescEditorMode>(() => { try { const s = localStorage.getItem("fl_desc_editor_mode"); return s === "split" || s === "preview" ? s : "write"; } catch { return "write"; } });
	const [expanded, setExpanded] = useState(false), [composing, setComposing] = useState(false);
	const [hlEnabled, setHlEnabled] = useState<boolean>(() => { try { return localStorage.getItem("fl_desc_editor_hl") !== "0"; } catch { return true; } });
	const hlActive = hlEnabled && value.length <= 120000;
	const highlighted = useMemo(() => (hlActive ? highlightMarkup(value) + "\n" : ""), [value, hlActive]);
	const [previewText, setPreviewText] = useState(value);
	useEffect(() => { if (mode === "write") return; const tmo = window.setTimeout(() => setPreviewText(value), 160); return () => window.clearTimeout(tmo); }, [value, mode]);
	const syncHlScroll = () => { const ta = taRef.current, hl = hlRef.current; if (ta && hl) { hl.scrollTop = ta.scrollTop; hl.scrollLeft = ta.scrollLeft; } };
	const toggleHl = () => setHlEnabled(v => { const next = !v; try { localStorage.setItem("fl_desc_editor_hl", next ? "1" : "0"); } catch {} return next; });
	const changeMode = (m: DescEditorMode) => { setMode(m); try { localStorage.setItem("fl_desc_editor_mode", m); } catch {} if (m !== "write") setPreviewText(value); else requestAnimationFrame(() => taRef.current?.focus({ preventScroll: true })); };
	const applyEdit = (next: string, s: number, e: number) => { onChange(next); requestAnimationFrame(() => { const ta = taRef.current; if (!ta) return; ta.focus({ preventScroll: true }); ta.setSelectionRange(s, e); }); };
	const wrapSelection = (before: string, after: string, fallback: string) => {
		const ta = taRef.current; if (!ta) return;
		const { selectionStart: s, selectionEnd: e, value: v } = ta, sel = v.slice(s, e) || fallback;
		if (v.slice(Math.max(0, s - before.length), s) === before && v.slice(e, e + after.length) === after) { applyEdit(v.slice(0, s - before.length) + sel + v.slice(e + after.length), s - before.length, s - before.length + sel.length); return; }
		applyEdit(v.slice(0, s) + before + sel + after + v.slice(e), s + before.length, s + before.length + sel.length);
	};
	const editLines = (fn: (lines: string[]) => string[]) => {
		const ta = taRef.current; if (!ta) return;
		const { selectionStart: s, selectionEnd: e, value: v } = ta, ls = v.lastIndexOf("\n", s - 1) + 1;
		let le = v.indexOf("\n", e); if (le === -1) le = v.length;
		const nextBlock = fn(v.slice(ls, le).split("\n")).join("\n");
		applyEdit(v.slice(0, ls) + nextBlock + v.slice(le), ls, ls + nextBlock.length);
	};
	const togglePrefix = (re: RegExp, make: (i: number) => string) => (lines: string[]) => { const ne = lines.filter(l => l.trim()), off = ne.length > 0 && ne.every(l => re.test(l)); return lines.map((l, i) => (!l.trim() ? l : off ? l.replace(re, "") : make(i) + l.replace(re, ""))); };
	const setHeading = (level: number) => { const prefix = "#".repeat(level) + " "; editLines(lines => { const ne = lines.filter(l => l.trim()), same = ne.length > 0 && ne.every(l => l.startsWith(prefix)); return lines.map(l => (!l.trim() ? l : same ? l.replace(/^#{1,6}\s+/, "") : prefix + l.replace(/^#{1,6}\s+/, ""))); }); };
	const insertBlock = (text: string) => { const ta = taRef.current; if (!ta) return; const { selectionStart: s, selectionEnd: e, value: v } = ta, before = v.slice(0, s), after = v.slice(e); const nlB = before && !before.endsWith("\n\n") ? (before.endsWith("\n") ? "\n" : "\n\n") : "", nlA = after && !after.startsWith("\n") ? "\n" : "", ins = nlB + text + nlA; applyEdit(before + ins + after, s + ins.length, s + ins.length); };
	const insertLink = (image = false) => { const ta = taRef.current; if (!ta) return; const { selectionStart: s, selectionEnd: e, value: v } = ta, sel = v.slice(s, e), isUrl = /^https?:\/\/\S+$/i.test(sel), label = image ? (sel && !isUrl ? sel : tr("editor.imageAlt")) : sel && !isUrl ? sel : tr("editor.linkText"), url = isUrl ? sel : "https://", md = `${image ? "!" : ""}[${label}](${url})`, us = s + (image ? 2 : 1) + label.length + 2; applyEdit(v.slice(0, s) + md + v.slice(e), us, us + url.length); };
	const onKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
		if ((e.ctrlKey || e.metaKey) && !e.altKey) {
			const k = e.key.toLowerCase();
			if (k === "b") { e.preventDefault(); wrapSelection("**", "**", tr("editor.boldText")); }
			else if (k === "i") { e.preventDefault(); wrapSelection("*", "*", tr("editor.italicText")); }
			else if (k === "k") { e.preventDefault(); insertLink(false); }
			else if (k === "e") { e.preventDefault(); wrapSelection("`", "`", tr("editor.codeText")); }
		} else if (e.key === "Tab" && !e.shiftKey) { e.preventDefault(); const { selectionStart: s, selectionEnd: en, value: v } = e.currentTarget; applyEdit(v.slice(0, s) + "  " + v.slice(en), s + 2, s + 2); }
	};
	const words = (value.match(/\S+/g) || []).length, toolsDisabled = mode === "preview";
	return (
		<div className={`desc-editor ${compact ? "compact" : ""} ${expanded ? "expanded" : ""}`}>
			<div className="de-toolbar" role="toolbar" aria-label={tr("editor.toolbar")}>
				<div className="de-tools">
					<div className="de-group">{[1, 2, 3].map(l => <DeToolBtn key={l} label={`H${l}`} title={tr("editor.heading", { n: l })} disabled={toolsDisabled} onClick={() => setHeading(l)} />)}</div>
					<div className="de-group"><DeToolBtn icon={Bold} title={tr("editor.bold")} disabled={toolsDisabled} onClick={() => wrapSelection("**", "**", tr("editor.boldText"))} /><DeToolBtn icon={Italic} title={tr("editor.italic")} disabled={toolsDisabled} onClick={() => wrapSelection("*", "*", tr("editor.italicText"))} /><DeToolBtn icon={Strikethrough} title={tr("editor.strike")} disabled={toolsDisabled} onClick={() => wrapSelection("~~", "~~", tr("editor.strikeText"))} /></div>
					<div className="de-group"><DeToolBtn icon={Quote} title={tr("editor.quote")} disabled={toolsDisabled} onClick={() => editLines(togglePrefix(/^>\s?/, () => "> "))} /><DeToolBtn icon={Code} title={tr("editor.code")} disabled={toolsDisabled} onClick={() => wrapSelection("`", "`", tr("editor.codeText"))} /><DeToolBtn label="</>" title={tr("editor.codeBlock")} disabled={toolsDisabled} onClick={() => wrapSelection("```\n", "\n```", tr("editor.codeText"))} /></div>
					<div className="de-group"><DeToolBtn icon={List} title={tr("editor.ul")} disabled={toolsDisabled} onClick={() => editLines(togglePrefix(/^[-*+]\s+/, () => "- "))} /><DeToolBtn icon={ListOrdered} title={tr("editor.ol")} disabled={toolsDisabled} onClick={() => editLines(togglePrefix(/^\d+[.)]\s+/, i => `${i + 1}. `))} /></div>
					<div className="de-group"><DeToolBtn icon={Link2} title={tr("editor.link")} disabled={toolsDisabled} onClick={() => insertLink(false)} /><DeToolBtn icon={Image} title={tr("editor.image")} disabled={toolsDisabled} onClick={() => insertLink(true)} /><DeToolBtn icon={Table} title={tr("editor.table")} disabled={toolsDisabled} onClick={() => insertBlock(tr("editor.tableHead"))} /><DeToolBtn icon={Minus} title={tr("editor.hr")} disabled={toolsDisabled} onClick={() => insertBlock("---")} /></div>
				</div>
				<div className="de-right">
					<div className="view-toggle de-mode-toggle">
						<button type="button" className={mode === "write" ? "active" : ""} onClick={() => changeMode("write")} title={tr("editor.writeTitle")}><Pencil size={12} /><span>{tr("editor.write")}</span></button>
						<button type="button" className={mode === "split" ? "active" : ""} onClick={() => changeMode("split")} title={tr("editor.splitTitle")}><Columns2 size={12} /><span>{tr("editor.split")}</span></button>
						<button type="button" className={mode === "preview" ? "active" : ""} onClick={() => changeMode("preview")} title={tr("editor.previewTitle")}><Eye size={12} /><span>{tr("editor.preview")}</span></button>
					</div>
					<button type="button" className={`icon-btn de-expand-btn ${hlEnabled ? "active" : ""}`} title={hlEnabled ? tr("editor.hlOff") : tr("editor.hlOn")} onClick={toggleHl}><Code size={15} /></button>
					<button type="button" className="icon-btn de-expand-btn" title={expanded ? tr("editor.collapse") : tr("editor.expand")} onClick={() => setExpanded(v => !v)}>{expanded ? <Minimize2 size={15} /> : <Maximize2 size={15} />}</button>
				</div>
			</div>
			<div className={`de-body ${mode}`}>
				{mode !== "preview" && (
					<div className="de-editor-pane">
						{hlActive && <pre ref={hlRef} className="de-highlight" aria-hidden="true" style={composing ? { visibility: "hidden" } : undefined} dangerouslySetInnerHTML={{ __html: highlighted }} />}
						<textarea ref={taRef} className={`de-textarea ${hlActive && !composing ? "hl-on" : ""}`} value={value} onChange={e => onChange(e.target.value)} onKeyDown={onKeyDown} onScroll={syncHlScroll} onCompositionStart={() => setComposing(true)} onCompositionEnd={() => { setComposing(false); requestAnimationFrame(syncHlScroll); }} placeholder={placeholder || tr("editor.placeholder")} spellCheck={false} aria-label={tr("editor.aria")} />
					</div>
				)}
				{mode !== "write" && <div className="de-preview cf-overview-article" onClick={onPreviewClick}>{summary && <div className="cf-summary-box">{summary}</div>}<RichDescription desc={previewText} summary={summary} emptyFallback={tr("editor.previewEmpty")} /></div>}
			</div>
			<div className="de-statusbar"><span>{tr("editor.stats", { chars: value.length.toLocaleString(locale), words: words.toLocaleString(locale) })}</span><span className="de-hints">{tr("editor.hints")}</span></div>
		</div>
	);
});

type InstMenuAction = "folder" | "duplicate" | "shortcut" | "settings" | "delete";

function InstanceActionsMenu({ inst, anchorRect, animMode, duplicating, onClose, onAction, onPickIcon, onResetIcon }: {
	inst: InstalledInstance; anchorRect: DOMRect; animMode: AnimationsMode; duplicating: boolean;
	onClose: () => void; onAction: (a: InstMenuAction) => void; onPickIcon: () => void; onResetIcon: () => void;
}) {
	const { t: tr } = useI18n();
	const menuRef = useRef<HTMLDivElement | null>(null), subRef = useRef<HTMLDivElement | null>(null), iconItemRef = useRef<HTMLButtonElement | null>(null), hoverTimer = useRef<number | null>(null);
	const [pos, setPos] = useState<{ left: number; top: number; origin: string } | null>(null);
	const [subPos, setSubPos] = useState<{ left: number; top: number } | null>(null);
	const [subOpen, setSubOpen] = useState(false), [zone, setZone] = useState<"main" | "sub">("main"), [activeIdx, setActiveIdx] = useState(0), [subIdx, setSubIdx] = useState(0);
	const canResetIcon = Boolean(inst.meta?.iconFile);
	const items: Array<{ key: string; label: string; icon: any; action?: InstMenuAction; submenu?: boolean; danger?: boolean; disabled?: boolean; busy?: boolean }> = [
		{ key: "folder", label: tr("menu.folder"), icon: FolderOpen, action: "folder" },
		{ key: "icon", label: tr("menu.icon"), icon: ImagePlus, submenu: true },
		{ key: "duplicate", label: duplicating ? tr("menu.duplicating") : tr("menu.duplicate"), icon: Copy, action: "duplicate", disabled: duplicating, busy: duplicating },
		{ key: "shortcut", label: tr("menu.shortcut"), icon: ExternalLink, action: "shortcut" },
		{ key: "settings", label: tr("menu.settings"), icon: Settings, action: "settings" },
		{ key: "delete", label: tr("menu.delete"), icon: Trash2, action: "delete", danger: true, disabled: Boolean(inst.running) }
	];
	const subItems: Array<{ key: "pick" | "reset"; label: string; icon: any; disabled?: boolean }> = [
		{ key: "pick", label: tr("menu.pickImage"), icon: Upload },
		{ key: "reset", label: tr("menu.resetIcon"), icon: RotateCcw, disabled: !canResetIcon }
	];
	useLayoutEffect(() => {
		const m = menuRef.current; if (!m) return;
		const mw = m.offsetWidth || 250, mh = m.offsetHeight || 300, pad = 8, gap = 6;
		const left = Math.max(pad, Math.min(anchorRect.right - mw, window.innerWidth - mw - pad));
		let top = anchorRect.bottom + gap, origin = "top right";
		if (top + mh > window.innerHeight - pad) { const above = anchorRect.top - gap - mh; if (above >= pad) { top = above; origin = "bottom right"; } else top = Math.max(pad, window.innerHeight - mh - pad); }
		setPos({ left, top, origin }); m.focus({ preventScroll: true });
	}, [anchorRect]);
	useLayoutEffect(() => {
		if (!subOpen) { setSubPos(null); return; }
		const s = subRef.current, it = iconItemRef.current; if (!s || !it) return;
		const r = it.getBoundingClientRect(), pad = 8;
		let left = r.right + 6; if (left + s.offsetWidth > window.innerWidth - pad) left = Math.max(pad, r.left - s.offsetWidth - 6);
		let top = r.top - 6; if (top + s.offsetHeight > window.innerHeight - pad) top = Math.max(pad, window.innerHeight - s.offsetHeight - pad);
		setSubPos({ left, top });
	}, [subOpen]);
	useEffect(() => {
		const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); onClose(); } };
		const onScroll = (e: Event) => { if (menuRef.current && e.target instanceof Node && menuRef.current.contains(e.target)) return; onClose(); };
		const onResize = () => onClose();
		window.addEventListener("keydown", onKey, true); window.addEventListener("scroll", onScroll, true); window.addEventListener("resize", onResize);
		return () => { window.removeEventListener("keydown", onKey, true); window.removeEventListener("scroll", onScroll, true); window.removeEventListener("resize", onResize); };
	}, [onClose]);
	const clearHoverTimer = () => { if (hoverTimer.current !== null) { window.clearTimeout(hoverTimer.current); hoverTimer.current = null; } };
	const scheduleSub = (open: boolean, delay: number) => { clearHoverTimer(); hoverTimer.current = window.setTimeout(() => { hoverTimer.current = null; setSubOpen(open); if (!open) setZone(z => (z === "sub" ? "main" : z)); }, delay); };
	useEffect(() => () => clearHoverTimer(), []);
	const activate = (it: (typeof items)[number] | undefined) => { if (!it || it.disabled) return; if (it.submenu) { setSubOpen(true); setZone("sub"); setSubIdx(0); return; } onClose(); if (it.action) onAction(it.action); };
	const activateSub = (it: (typeof subItems)[number] | undefined) => { if (!it || it.disabled) return; onClose(); if (it.key === "pick") onPickIcon(); else onResetIcon(); };
	const onKeyDown = (e: React.KeyboardEvent) => {
		const enabledMain = items.map((it, i) => (it.disabled ? -1 : i)).filter(i => i !== -1);
		const enabledSub = subItems.map((it, i) => (it.disabled ? -1 : i)).filter(i => i !== -1);
		const cycle = (list: number[], cur: number, dir: 1 | -1) => list[(list.indexOf(cur) + dir + list.length) % list.length];
		if (zone === "sub") {
			if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); setSubIdx(cycle(enabledSub, subIdx, e.key === "ArrowDown" ? 1 : -1)); }
			else if (e.key === "ArrowLeft") { e.preventDefault(); setZone("main"); setSubOpen(false); }
			else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); activateSub(subItems[subIdx]); }
			else if (e.key === "Tab") { e.preventDefault(); onClose(); }
			return;
		}
		if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); const next = cycle(enabledMain, activeIdx, e.key === "ArrowDown" ? 1 : -1); setActiveIdx(next); if (!items[next].submenu) setSubOpen(false); }
		else if (e.key === "Home" || e.key === "End") { e.preventDefault(); setActiveIdx(e.key === "Home" ? enabledMain[0] : enabledMain[enabledMain.length - 1]); }
		else if (e.key === "ArrowRight" && items[activeIdx]?.submenu) { e.preventDefault(); setSubOpen(true); setZone("sub"); setSubIdx(0); }
		else if (e.key === "ArrowLeft" && subOpen) { e.preventDefault(); setSubOpen(false); }
		else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); activate(items[activeIdx]); }
		else if (e.key === "Tab") { e.preventDefault(); onClose(); }
	};
	return createPortal(
		<div className="inst-menu-layer" data-anim={animMode}>
			<div className="inst-menu-scrim" onClick={onClose} onWheel={onClose} onContextMenu={e => { e.preventDefault(); onClose(); }} />
			<div ref={menuRef} className="inst-menu" role="menu" aria-label={tr("menu.actions", { name: inst.meta?.name || inst.name })} tabIndex={-1} style={{ left: pos?.left ?? Math.max(8, anchorRect.right - 250), top: pos?.top ?? anchorRect.bottom + 6, transformOrigin: pos?.origin ?? "top right", visibility: pos ? "visible" : "hidden" }} onKeyDown={onKeyDown} onPointerEnter={clearHoverTimer} onPointerLeave={() => scheduleSub(false, 200)}>
				{items.map((it, i) => (
					<Fragment key={it.key}>
						{it.danger && <div className="inst-menu-divider" role="separator" />}
						<button type="button" ref={it.key === "icon" ? iconItemRef : undefined} role="menuitem" tabIndex={-1} className={`inst-menu-item ${it.danger ? "danger" : ""} ${zone === "main" && activeIdx === i ? "kbd-active" : ""} ${it.submenu && subOpen ? "open" : ""}`} disabled={it.disabled} aria-haspopup={it.submenu ? "menu" : undefined} aria-expanded={it.submenu ? subOpen : undefined} onPointerEnter={() => { if (it.disabled) return; setZone("main"); setActiveIdx(i); if (it.submenu) scheduleSub(true, 90); else scheduleSub(false, 150); }} onClick={() => activate(it)}>
							{it.busy ? <div className="spinner-sm" /> : <it.icon size={16} />}<span>{it.label}</span>{it.submenu && <ChevronRight size={14} className="inst-menu-chev" />}
						</button>
					</Fragment>
				))}
			</div>
			{subOpen && (
				<div ref={subRef} className="inst-menu inst-submenu" role="menu" aria-label={tr("menu.icon")} style={{ left: subPos?.left ?? -9999, top: subPos?.top ?? -9999, visibility: subPos ? "visible" : "hidden" }} onPointerEnter={() => { clearHoverTimer(); setZone("sub"); }} onPointerLeave={() => scheduleSub(false, 160)}>
					{subItems.map((it, i) => (
						<button key={it.key} type="button" role="menuitem" tabIndex={-1} className={`inst-menu-item ${zone === "sub" && subIdx === i ? "kbd-active" : ""}`} disabled={it.disabled} onPointerEnter={() => { if (!it.disabled) setSubIdx(i); }} onClick={() => activateSub(it)}>
							<it.icon size={15} /><span>{it.label}</span>
						</button>
					))}
				</div>
			)}
		</div>,
		document.body
	);
}

const UPD_AUTO_KEY = "fl_update_autocheck";
const UPD_SKIP_KEY = "fl_update_skipped";
const UPD_SNOOZE_KEY = "fl_update_snooze_until";
const updAutoCheck = () => { try { return localStorage.getItem(UPD_AUTO_KEY) !== "0"; } catch { return true; } };
const updSkipped = () => { try { return localStorage.getItem(UPD_SKIP_KEY) || ""; } catch { return ""; } };
const updSnoozed = () => { try { return Number(localStorage.getItem(UPD_SNOOZE_KEY)) > Date.now(); } catch { return false; } };

function providerBadgeMeta(p: EntryProvider): { cls: string; label: string; short: string } {
	if (p === "modrinth") return { cls: "tag-mr", label: "MODRINTH", short: "MR" };
	if (p === "modpackindex") return { cls: "tag-mpi", label: "MPI", short: "MPI" };
	return { cls: "tag-cf", label: "CURSEFORGE", short: "CF" };
}

function renderSourceBadges(entry: CatalogEntry, compact = false) {
	const list = entry.providers && entry.providers.length > 0 ? entry.providers : [entry.provider];
	if (compact) {
		return (
			<div className="cat-tile-srcs">
				{list.map(p => {
					const m = providerBadgeMeta(p);
					return <span key={p} className={m.cls}>{list.length > 1 ? m.short : m.label}</span>;
				})}
			</div>
		);
	}
	return (
		<>
			{list.map(p => {
				const m = providerBadgeMeta(p);
				return <span key={p} className={m.cls}>{list.length > 1 ? m.short : m.label}</span>;
			})}
		</>
	);
}

export default function App() {
	const toast = useToast();
	const [tasks, setTasks] = useState<DownloadTask[]>([]);
	const [dlDrawerOpen, setDlDrawerOpen] = useState(false);
	const { setLang, t: tr, languages, locale, lang } = useI18n();
	const isRu = lang.startsWith("ru");
	const [settingsTab, setSettingsTab] = useState<SettingsTabId>("general");
	const [autoOpenAuth, setAutoOpenAuth] = useState(false);

	const [catalogSource, setCatalogSource] = useState<CatalogSourceFilter>("all");
	const [catalogEntries, setCatalogEntries] = useState<CatalogEntry[]>([]);
	const [catCategories, setCatCategories] = useState<UnifiedCategory[]>([]);
	const [catSelectedCatKeys, setCatSelectedCatKeys] = useState<string[]>([]);
	const [catPaging, setCatPaging] = useState({ cfOffset: 0, mrOffset: 0, cfTotal: 0, mrTotal: 0, cfLoaded: 0, mrLoaded: 0, mpiPage: 1, mpiHasMore: false });
	const [mpiFilters, setMpiFilters] = useState<MpiFilterState>(EMPTY_MPI_FILTERS);
	const [mpiFinderUrl, setMpiFinderUrl] = useState("");
	const [mpiModsModal, setMpiModsModal] = useState<{ title: string; id: number; loading: boolean; total: number; items: MpiModpackModEntry[]; error?: string } | null>(null);
	const mpiInitRef = useRef(false);

	const [selectedMr, setSelectedMr] = useState<any | null>(null);
	const [mrDetails, setMrDetails] = useState<{ project: any; versions: any[] } | null>(null);
	const [mrLoading, setMrLoading] = useState(false);
	const [mrDetailTab, setMrDetailTab] = useState<"description" | "gallery" | "versions">("description");
	const [mrVersionsLimit, setMrVersionsLimit] = useState(40);

	const [accountsState, setAccountsState] = useState<AccountsState>({ accounts: [] });
	const [activeSkin, setActiveSkin] = useState<UnifiedSkinInfo | null>(null);
	const [hasMsaClientId, setHasMsaClientId] = useState(false);
	const [eulaAccepted, setEulaAccepted] = useState(false);
	const [bootChecked, setBootChecked] = useState(false);

	const [catView, setCatView] = useState<CatalogView>(() => { try { const s = localStorage.getItem("fl_cat_view"); return s === "table" || s === "list" ? s : "tiles"; } catch { return "tiles"; } });
	const [catTileSize, setCatTileSize] = useState<number>(() => { try { const n = Number(localStorage.getItem("fl_cat_tile_size")); return Number.isFinite(n) && n >= 145 && n <= 260 ? n : 192; } catch { return 192; } });
	const [catSortField, setCatSortField] = useState<number>(1);
	const [catFiltersOpen, setCatFiltersOpen] = useState(false);
	const [catTypeMenuOpen, setCatTypeMenuOpen] = useState(false);
	const [catSortMenuOpen, setCatSortMenuOpen] = useState(false);
	const [catTileSizeMenuOpen, setCatTileSizeMenuOpen] = useState(false);
	const [catViewMenuOpen, setCatViewMenuOpen] = useState(false);
	const [catLoader, setCatLoader] = useState<string>("");
	const [catLoaderOpen, setCatLoaderOpen] = useState(true);
	const [catVersionInput, setCatVersionInput] = useState("");
	const [catCategoriesOpen, setCatCategoriesOpen] = useState(true);
	const [catHideInstalled, setCatHideInstalled] = useState(false);
	const [catOnlyFavorites, setCatOnlyFavorites] = useState(false);
	const [catTotalCount, setCatTotalCount] = useState(0);
	const [catLoadingMore, setCatLoadingMore] = useState(false);
	const [targetInstalledMods, setTargetInstalledMods] = useState<{ cf: Set<number>; mr: Set<string> }>({ cf: new Set(), mr: new Set() });

	const [addContentOpen, setAddContentOpen] = useState(false);
	const [acSource, setAcSource] = useState<CatalogSourceFilter>("all");
	const [acKind, setAcKind] = useState<"mods" | "resourcepacks" | "shaders">("mods");
	const [acQuery, setAcQuery] = useState("");
	const [acSortField, setAcSortField] = useState<number>(1);
	const [acTypeMenuOpen, setAcTypeMenuOpen] = useState(false);
	const [acSortMenuOpen, setAcSortMenuOpen] = useState(false);
	const [acTileSizeMenuOpen, setAcTileSizeMenuOpen] = useState(false);
	const [acViewMenuOpen, setAcViewMenuOpen] = useState(false);
	const [acFiltersOpen, setAcFiltersOpen] = useState(false);

	const [versionPicker, setVersionPicker] = useState<VersionPickerTarget | null>(null);
	const [updateModalOpen, setUpdateModalOpen] = useState(false);
	const [updateModalFocusFile, setUpdateModalFocusFile] = useState<string | null>(null);

	function openEntryVersionPicker(entry: CatalogEntry, targetKind: Kind, mode: "install" | "download", forProfile?: InstalledInstance | null) {
		if (entry.provider === "modpackindex") return;
		const targetInst = forProfile ?? (targetKind !== "modpacks" ? instances.find(x => x.id === targetInstanceId) : null);
		const alt = entry.altEntry && entry.altEntry.provider !== "modpackindex" ? {
			provider: entry.altEntry.provider,
			projectId: entry.altEntry.id,
			projectLogo: entry.altEntry.logoUrl,
			websiteUrl: entry.altEntry.raw?.links?.websiteUrl,
			cfRestricted: entry.altEntry.cfRestricted,
			rawProject: entry.altEntry.raw
		} : undefined;
		setVersionPicker({
			provider: entry.provider,
			kind: targetKind,
			mode,
			projectId: entry.id,
			projectTitle: entry.title,
			projectLogo: entry.logoUrl,
			websiteUrl: entry.raw?.links?.websiteUrl,
			cfRestricted: entry.cfRestricted,
			targetProfileName: mode === "install" && targetKind !== "modpacks" ? (targetInst?.meta?.name || targetInst?.name) : undefined,
			filterMcVersion: forProfile ? forProfile.meta?.minecraftVersion : (targetInst?.meta?.minecraftVersion || version || undefined),
			filterLoader: forProfile ? forProfile.runtimeStatus?.loaderType : (targetInst?.runtimeStatus?.loaderType || catLoader || undefined),
			rawProject: entry.raw,
			alt
		});
	}

	async function handleVersionPickerConfirm(
		picked: PickerVersionItem,
		mode: "install" | "download",
		rawProject: any,
		provider: "curseforge" | "modrinth",
		projectId: string | number
	) {
		if (!versionPicker) return;
		const vp = versionPicker;
		setVersionPicker(null);

		const activeTargetId = addContentOpen && profileInstance ? profileInstance.id : targetInstanceId;
		const activeKind: "mods" | "resourcepacks" | "shaders" =
			vp.kind === "resourcepacks" ? "resourcepacks" : vp.kind === "shaders" ? "shaders" : "mods";

		if (provider === "curseforge") {
			const modId = Number(projectId);
			const file = picked.raw;

			if (mode === "download") {
				const itemKey = `cf-dl:${modId}:${file.id}`;
				if (isKeyRunning(itemKey)) return;
				const taskId = createTaskId();
				addTask({
					id: taskId,
					itemKey,
					title: vp.projectTitle,
					subtitle: picked.displayName,
					kind: "file",
					status: "running",
					stage: "download",
					message: tr("detail.downloading")
				});
				try {
					const r = await window.launcher.downloadCurseForgeFile({
						taskId,
						url: file.downloadUrl || undefined,
						modId,
						fileId: file.id,
						fileName: file.fileName,
						projectName: vp.projectTitle,
						kind: vp.kind
					});
					patchTask(taskId, {
						status: "done",
						stage: "done",
						message: tr("detail.savedNamed", { name: r.fileName }),
						finishedAt: Date.now()
					});
					triggerNotice(
						r.provider === "modrinth"
							? tr("detail.savedRescued", { path: r.path })
							: tr("detail.savedFile", { path: r.path })
					);
				} catch (e: any) {
					if (isCancelErr(e)) {
						patchTask(taskId, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() });
						return;
					}
					const msg = e?.message || tr("downloads.downloadError");
					patchTask(taskId, { status: "error", stage: "error", message: msg, error: msg, finishedAt: Date.now() });
					triggerError(msg);
				}
				return;
			}

			if (vp.kind === "modpacks") {
				await startCurseForgeModpackBackground(
					{
						id: modId,
						name: rawProject?.name || vp.projectTitle,
						logoUrl: rawProject?.logo?.thumbnailUrl || rawProject?.logo?.url || vp.projectLogo,
						websiteUrl: rawProject?.links?.websiteUrl,
						summary: rawProject?.summary,
						description: rawProject?.description
					},
					file
				);
				return;
			}

			if (!activeTargetId) return;
			const itemKey = `cf-inst:${activeTargetId}:${modId}:${file.id}`;
			if (isKeyRunning(itemKey)) return;
			const targetInst = instances.find(x => x.id === activeTargetId);
			const taskId = createTaskId();
			addTask({
				id: taskId,
				itemKey,
				title: vp.projectTitle,
				subtitle: tr("detail.subtitleIn", { name: targetInst?.meta?.name || activeTargetId }),
				kind: "content",
				status: "running",
				stage: "download",
				message: tr("detail.installing2")
			});
			try {
				const r = await window.launcher.installToInstance({
					taskId,
					url: file.downloadUrl || undefined,
					modId,
					fileId: file.id,
					fileName: file.fileName,
					instanceId: activeTargetId,
					kind: activeKind,
					modMeta:
						activeKind === "mods"
							? {
									modId,
									fileId: file.id,
									modName: rawProject?.name || vp.projectTitle,
									author: rawProject?.authors?.[0]?.name,
									summary: rawProject?.summary,
									logoUrl: rawProject?.logo?.url || vp.projectLogo,
									websiteUrl: rawProject?.links?.websiteUrl,
									displayName: picked.displayName,
									fileDate: picked.date
								}
							: undefined
				});
				await refreshInstances();
				if (activeProfileIdRef.current === activeTargetId) {
					await loadProfileContent(activeTargetId, true);
				}
				patchTask(taskId, {
					status: "done",
					stage: "done",
					message: tr("detail.installedTo", { name: r.fileName }),
					finishedAt: Date.now(),
					instanceId: activeTargetId
				});
				triggerNotice(
					r.provider === "modrinth"
						? tr("detail.installedRescued", { name: r.fileName })
						: tr("detail.installedTo", { name: r.fileName })
				);
			} catch (e: any) {
				if (isCancelErr(e)) {
					patchTask(taskId, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() });
					return;
				}
				const msg = e?.message || tr("detail.installFailed");
				patchTask(taskId, { status: "error", stage: "error", message: msg, error: msg, finishedAt: Date.now() });
				triggerError(msg);
			}
			return;
		}

		// --- Modrinth ---
		const mrProjId = String(projectId);

		if (mode === "download") {
			if (!picked.downloadUrl) {
				triggerError(tr("downloads.downloadError"));
				return;
			}
			const itemKey = `mr-ver-dl:${mrProjId}:${picked.id}`;
			if (isKeyRunning(itemKey)) return;
			const taskId = createTaskId();
			addTask({
				id: taskId,
				itemKey,
				title: vp.projectTitle,
				subtitle: picked.fileName,
				kind: "file",
				status: "running",
				stage: "download",
				message: tr("detail.downloading")
			});
			try {
				const r = await window.launcher.downloadModrinthVersion({
					taskId,
					url: picked.downloadUrl,
					fileName: picked.fileName,
					projectName: vp.projectTitle,
					kind: kindToMrType(vp.kind)
				});
				patchTask(taskId, {
					status: "done",
					stage: "done",
					message: tr("detail.savedNamed", { name: r.fileName }),
					finishedAt: Date.now()
				});
				triggerNotice(tr("detail.savedFile", { path: r.path }));
			} catch (e: any) {
				if (isCancelErr(e)) {
					patchTask(taskId, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() });
					return;
				}
				const msg = e?.message || tr("detail.downloadFailed");
				patchTask(taskId, { status: "error", stage: "error", message: msg, error: msg, finishedAt: Date.now() });
				triggerError(msg);
			}
			return;
		}

		if (vp.kind === "modpacks") {
			await startModrinthModpackBackground(mrProjId, vp.projectTitle, picked.id);
			return;
		}

		if (!activeTargetId) return;
		const itemKey = `mr-ver-inst:${mrProjId}:${picked.id}`;
		if (isKeyRunning(itemKey)) return;
		const targetInst = instances.find(x => x.id === activeTargetId);
		const taskId = createTaskId();
		addTask({
			id: taskId,
			itemKey,
			title: vp.projectTitle,
			subtitle: tr("detail.subtitleIn", { name: targetInst?.meta?.name || activeTargetId }),
			kind: "content",
			status: "running",
			stage: "download",
			message: tr("detail.downloadingMr")
		});
		try {
			const r = await window.launcher.installModrinthToProfile({
				taskId,
				instanceId: activeTargetId,
				projectId: mrProjId,
				versionId: picked.id,
				kind: activeKind
			});
			await refreshInstances();
			if (activeProfileIdRef.current === activeTargetId) {
				await loadProfileContent(activeTargetId, true);
			}
			patchTask(taskId, {
				status: "done",
				stage: "done",
				message: tr("detail.installedTo", { name: r.fileName }),
				finishedAt: Date.now(),
				instanceId: activeTargetId
			});
			triggerNotice(tr("detail.installedTo", { name: r.fileName }));
		} catch (e: any) {
			if (isCancelErr(e)) {
				patchTask(taskId, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() });
				return;
			}
			const msg = e?.message || tr("detail.installFailed");
			patchTask(taskId, { status: "error", stage: "error", message: msg, error: msg, finishedAt: Date.now() });
			triggerError(msg);
		}
	}

	const [sidebarCollapsed, setSidebarCollapsed] = useState<boolean>(() => { try { return localStorage.getItem("fl_sidebar_collapsed") === "1"; } catch { return false; } });
	const toggleSidebar = () => setSidebarCollapsed(prev => { const next = !prev; try { localStorage.setItem("fl_sidebar_collapsed", next ? "1" : "0"); } catch {} return next; });
	useEffect(() => {
		const onKey = (e: KeyboardEvent) => { if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && (e.key.toLowerCase() === "b" || e.key.toLowerCase() === "и")) { e.preventDefault(); toggleSidebar(); } };
		window.addEventListener("keydown", onKey); return () => window.removeEventListener("keydown", onKey);
	}, []);

	const [sidebarAccOpen, setSidebarAccOpen] = useState(false);
	const [sidebarAccSkins, setSidebarAccSkins] = useState<Record<string, UnifiedSkinInfo | null>>({});
	const [sidebarAccConfirmOut, setSidebarAccConfirmOut] = useState(false);
	const [sidebarAccPos, setSidebarAccPos] = useState<{ left: number; bottom: number; width?: number } | null>(null);
	const sidebarAccRef = useRef<HTMLDivElement | null>(null), sidebarAccMenuRef = useRef<HTMLDivElement | null>(null);

	useLayoutEffect(() => {
		if (!sidebarAccOpen || !sidebarAccRef.current) { setSidebarAccPos(null); return; }
		const update = () => {
			const r = sidebarAccRef.current?.getBoundingClientRect(); if (!r) return;
			if (sidebarCollapsed) setSidebarAccPos({ left: r.right + 12, bottom: Math.max(12, window.innerHeight - r.bottom) });
			else setSidebarAccPos({ left: r.left, bottom: Math.max(12, window.innerHeight - r.top + 8), width: Math.max(225, r.width) });
		};
		update(); window.addEventListener("resize", update); return () => window.removeEventListener("resize", update);
	}, [sidebarAccOpen, sidebarCollapsed]);

	useEffect(() => {
		if (!sidebarAccOpen) { setSidebarAccConfirmOut(false); return; }
		let cancelled = false;
		const missing = accountsState.accounts.filter(a => !(a.id in sidebarAccSkins));
		if (missing.length) {
			void Promise.all(missing.map(async acc => {
				try { const info = await window.launcher.getAccountSkin({ accountId: acc.id }); if (!cancelled) setSidebarAccSkins(prev => ({ ...prev, [acc.id]: info })); }
				catch { if (!cancelled) setSidebarAccSkins(prev => ({ ...prev, [acc.id]: null })); }
			}));
		}
		const onDown = (e: MouseEvent) => { const t = e.target as Node; if (sidebarAccRef.current?.contains(t) || sidebarAccMenuRef.current?.contains(t)) return; setSidebarAccOpen(false); };
		const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); setSidebarAccOpen(false); } };
		window.addEventListener("mousedown", onDown); window.addEventListener("keydown", onKey, true);
		return () => { cancelled = true; window.removeEventListener("mousedown", onDown); window.removeEventListener("keydown", onKey, true); };
	}, [sidebarAccOpen, accountsState.accounts, sidebarAccSkins]);

	const [acView, setAcView] = useState<CatalogView>(() => { try { const s = localStorage.getItem("fl_ac_view"); return s === "table" || s === "list" ? s : "tiles"; } catch { return "tiles"; } });
	const [acTileSize, setAcTileSize] = useState<number>(() => { try { const n = Number(localStorage.getItem("fl_ac_tile_size")); return Number.isFinite(n) && n >= 145 && n <= 260 ? n : 192; } catch { return 192; } });
	const [acHideInstalled, setAcHideInstalled] = useState(false);
	const [acOnlyFavorites, setAcOnlyFavorites] = useState(false);
	const [acFavorites, setAcFavorites] = useState<string[]>(() => { try { return JSON.parse(localStorage.getItem("fl_cf_favorites") || "[]"); } catch { return []; } });

	const [systemInfo, setSystemInfo] = useState<SystemHardwareInfo | null>(null);
	const effectiveSys: SystemHardwareInfo = systemInfo || {
		totalRamMb: 0, freeRamMb: 0, minRamMb: 1024, maxRamMb: 16384, recommendedRamMb: 4096,
		cpuCores: 0, cpuModel: "", tierLabel: tr("settings.game.detecting"), recommendedConcurrency: 4,
		recommendedJvmArgs: "-XX:+UseG1GC -XX:+ParallelRefProcEnabled -XX:MaxGCPauseMillis=200 -XX:+UnlockExperimentalVMOptions -XX:+DisableExplicitGC",
		recommendedAnimationsMode: "full"
	};
	const [defaultJvmArgs, setDefaultJvmArgs] = useState(""), [autoOpenLogs, setAutoOpenLogs] = useState(false), [customResolution, setCustomResolution] = useState(false);
	const [gameWidth, setGameWidth] = useState(1280), [gameHeight, setGameHeight] = useState(720);
	const [preferredSource, setPreferredSource] = useState<Provider>("curseforge");
	const [downloadConcurrency, setDownloadConcurrency] = useState(4);
	const [accountMode, setAccountMode] = useState<AccountProvider>("offline");
	const [useElySkins, setUseElySkins] = useState(true);
	const [animationsMode, setAnimationsMode] = useState<AnimationsMode>("full");
	const [animationSpeed, setAnimationSpeed] = useState<AnimationSpeed>("normal");
	const [ambientOrbits, setAmbientOrbits] = useState(true);

	useEffect(() => {
		const root = document.documentElement;
		root.style.setProperty("--anim-scale", animationSpeed === "slow" ? "1.45" : animationSpeed === "fast" ? "0.6" : "1");
		root.setAttribute("data-anim", animationsMode);
	}, [animationsMode, animationSpeed]);

	const [storageStats, setStorageStats] = useState<StorageStats | null>(null);
	const [pathDataDir, setPathDataDir] = useState(""), [pathInstancesDir, setPathInstancesDir] = useState("");
	const [defaultDataDir, setDefaultDataDir] = useState(""), [defaultInstancesDir, setDefaultInstancesDir] = useState("");
	const [moveExistingPaths, setMoveExistingPaths] = useState(true), [pathsBusy, setPathsBusy] = useState(false);

	const [acUseLoader, setAcUseLoader] = useState(true), [acLoaderLocked, setAcLoaderLocked] = useState(true);
	const [acUseVersion, setAcUseVersion] = useState(true), [acVersionLocked, setAcVersionLocked] = useState(true);
	const [acCategoriesOpen, setAcCategoriesOpen] = useState(true);
	const [acCategories, setAcCategories] = useState<UnifiedCategory[]>([]), [acSelectedCatKeys, setAcSelectedCatKeys] = useState<string[]>([]);
	const [acEntries, setAcEntries] = useState<CatalogEntry[]>([]), [acTotalCount, setAcTotalCount] = useState(0);
	const [acPaging, setAcPaging] = useState({ cfOffset: 0, mrOffset: 0, cfTotal: 0, mrTotal: 0, cfLoaded: 0, mrLoaded: 0 });
	const [acLoading, setAcLoading] = useState(false), [acLoadingMore, setAcLoadingMore] = useState(false);

	const [page, setPage] = useState<Page>("home"), [kind, setKind] = useState<Kind>("modpacks");
	const [query, setQuery] = useState(""), [version, setVersion] = useState(""), [loading, setLoading] = useState(false), [hasKey, setHasKey] = useState(false);
	const [playerName, setPlayerName] = useState("Player"), [defaultRamMb, setDefaultRamMb] = useState(4096), [customJavaPaths, setCustomJavaPaths] = useState<Record<string, string>>({});
	const [settingsOpen, setSettingsOpen] = useState(false), [selected, setSelected] = useState<Item | null>(null), [files, setFiles] = useState<any[]>([]), [details, setDetails] = useState<any | null>(null);
	const [detailLoading, setDetailLoading] = useState(false), [detailTab, setDetailTab] = useState<"description" | "gallery" | "versions">("description");
	const [lightbox, setLightbox] = useState<{ images: LightboxSlide[]; index: number } | null>(null);
	const [filesIndex, setFilesIndex] = useState(0), [filesHasMore, setFilesHasMore] = useState(false), [filesLoading, setFilesLoading] = useState(false);
	const [installResult, setInstallResult] = useState<{ path: string; meta: InstalledInstanceMeta } | null>(null);
	const [targetInstanceId, setTargetInstanceId] = useState(""), [instances, setInstances] = useState<InstalledInstance[]>([]);

	const triggerError = (msg: string) => { if (msg) toast.error(tr("common.error"), msg); };
	const triggerNotice = (msg: string) => { if (msg) toast.success(tr("common.success"), msg); };

	const [instancesView, setInstancesView] = useState<CatalogView>(() => { try { const s = localStorage.getItem("fl_instances_view"); return s === "table" || s === "list" ? s : "tiles"; } catch { return "tiles"; } });
	const [instancesTileSize, setInstancesTileSize] = useState<number>(() => { try { const n = Number(localStorage.getItem("fl_instances_tile_size")); return Number.isFinite(n) && n >= 200 && n <= 360 ? n : 268; } catch { return 268; } });
	const [instTileSizeMenuOpen, setInstTileSizeMenuOpen] = useState(false), [instViewMenuOpen, setInstViewMenuOpen] = useState(false);
	const [instSortBy, setInstSortBy] = useState<ProfileSortKey>(() => { try { const s = localStorage.getItem("fl_instances_sort_by") as ProfileSortKey | null; return PROFILE_SORT_OPTIONS.some(o => o.id === s) ? s! : "createdAt"; } catch { return "createdAt"; } });
	const [instSortDir, setInstSortDir] = useState<"asc" | "desc">(() => { try { return localStorage.getItem("fl_instances_sort_dir") === "asc" ? "asc" : "desc"; } catch { return "desc"; } });
	const [instSortMenuOpen, setInstSortMenuOpen] = useState(false);

	const [activeProfileId, setActiveProfileId] = useState<string | null>(null);
	const activeProfileIdRef = useRef<string | null>(null), catSearchSeqRef = useRef(0), acSearchSeqRef = useRef(0);
	const catSentinelRef = useRef<HTMLDivElement | null>(null), acSentinelRef = useRef<HTMLDivElement | null>(null), filesSentinelRef = useRef<HTMLDivElement | null>(null);
	const catAutoLoadLockRef = useRef(false), acAutoLoadLockRef = useRef(false), filesAutoLoadLockRef = useRef(false);
	const [profileTab, setProfileTab] = useState<ProfileTab>("mods"), [profileInstance, setProfileInstance] = useState<InstalledInstance | null>(null);
	const [profileMods, setProfileMods] = useState<ProfileModItem[]>([]), [profileResourcepacks, setProfileResourcepacks] = useState<ProfileAssetItem[]>([]), [profileShaderpacks, setProfileShaderpacks] = useState<ProfileAssetItem[]>([]);
	const [profileLoading, setProfileLoading] = useState(false), [checkingUpdates, setCheckingUpdates] = useState(false), [updatingModFile, setUpdatingModFile] = useState<string | null>(null);
	const [modSearchFilter, setModSearchFilter] = useState(""), [assetSearchFilter, setAssetSearchFilter] = useState(""), [instSearchFilter, setInstSearchFilter] = useState(""), [logSearchFilter, setLogSearchFilter] = useState("");
	const instSearchRef = useRef<HTMLInputElement | null>(null), modSearchRef = useRef<HTMLInputElement | null>(null), assetSearchRef = useRef<HTMLInputElement | null>(null), logSearchRef = useRef<HTMLInputElement | null>(null), logPreRef = useRef<HTMLPreElement | null>(null), catSearchRef = useRef<HTMLInputElement | null>(null), acSearchRef = useRef<HTMLInputElement | null>(null);
	const [instMenu, setInstMenu] = useState<{ inst: InstalledInstance; rect: DOMRect } | null>(null), instMenuAnchorRef = useRef<HTMLButtonElement | null>(null), [duplicatingIds, setDuplicatingIds] = useState<string[]>([]);

	const closeInstMenu = (refocus = false) => { setInstMenu(null); if (refocus) instMenuAnchorRef.current?.focus({ preventScroll: true }); };
	const toggleInstMenu = (inst: InstalledInstance, el: HTMLButtonElement) => { if (instMenu?.inst.id === inst.id) { closeInstMenu(true); return; } instMenuAnchorRef.current = el; setInstMenu({ inst, rect: el.getBoundingClientRect() }); };

	async function refreshAccounts() {
		try {
			const st = await window.launcher.getAccountsState(); setAccountsState(st);
			if (st.active) { setAccountMode(st.active.provider); if (st.active.provider === "offline") setPlayerName(st.active.username); }
			setActiveSkin(await window.launcher.getAccountSkin({ accountId: st.activeId }));
		} catch {}
	}

	async function openMpiModsModal(mpiId: number, title: string) {
		setMpiModsModal({ title, id: mpiId, loading: true, total: 0, items: [] });
		try {
			const res = await window.launcher.mpiGetModpackMods(mpiId, 100, 1);
			setMpiModsModal({ title, id: mpiId, loading: false, total: res.total, items: res.items });
		} catch (e: any) {
			setMpiModsModal({ title, id: mpiId, loading: false, total: 0, items: [], error: e?.message || tr("catalog.loadFailed") });
		}
	}

	async function handlePickInstanceIcon(inst: InstalledInstance) {
		try { const res = await window.launcher.chooseInstanceIcon({ instanceId: inst.id }); if (res) { await refreshInstances(); if (activeProfileIdRef.current === inst.id) await loadProfileContent(inst.id, true); triggerNotice(tr("profiles.iconUpdated", { name: inst.meta?.name || inst.name })); } }
		catch (e: any) { triggerError(e.message || tr("profiles.iconPickFailed")); }
	}

	async function handleResetInstanceIcon(inst: InstalledInstance) {
		if (!inst.meta?.iconFile) return;
		try {
			await window.launcher.updateInstance({ id: inst.id, name: inst.meta?.name || inst.name, version: inst.meta?.version || "1.0.0", author: inst.meta?.author || playerName, minecraftVersion: inst.meta?.minecraftVersion || "1.20.1", loaderType: inst.runtimeStatus?.loaderType || "vanilla", loaderVersion: inst.runtimeStatus?.loaderVersion || "", ramMb: typeof inst.meta?.ramMb === "number" && inst.meta.ramMb > 0 ? inst.meta.ramMb : null, playerName: inst.meta?.playerName || "", jvmArgs: inst.meta?.jvmArgs || "", summary: inst.meta?.summary || "", description: inst.meta?.description || "", logoUrl: inst.meta?.logoUrl || "", clearIcon: true });
			await refreshInstances(); if (activeProfileIdRef.current === inst.id) await loadProfileContent(inst.id, true); triggerNotice(tr("profiles.iconReset"));
		} catch (e: any) { triggerError(e.message || tr("profiles.iconResetFailed")); }
	}

	async function handleDuplicateInstance(inst: InstalledInstance) {
		if (duplicatingIds.includes(inst.id)) return;
		const baseName = inst.meta?.name || inst.name;
		setDuplicatingIds(prev => [...prev, inst.id]); triggerNotice(tr("profiles.duplicating", { name: baseName }));
		try {
			const res = await window.launcher.duplicateInstance({ sourceId: inst.id, newName: tr("profiles.copySuffix", { name: baseName }) });
			await refreshInstances(); const list = await window.launcher.listInstances(), copy = list.find(x => x.id === res.id);
			triggerNotice(tr("profiles.duplicated", { name: res.name })); if (copy) await openProfilePage(copy, "description");
		} catch (e: any) { triggerError(e.message || tr("profiles.duplicateFailed")); }
		finally { setDuplicatingIds(prev => prev.filter(id => id !== inst.id)); }
	}

	async function handleCreateShortcut(inst: InstalledInstance) {
		try { const res = await window.launcher.createInstanceShortcut({ instanceId: inst.id, name: inst.meta?.name || inst.name }); triggerNotice(tr("profiles.shortcutCreated", { path: res.path })); }
		catch (e: any) { triggerError(e.message || tr("profiles.shortcutFailed")); }
	}

	const [editName, setEditName] = useState(""), [editVersion, setEditVersion] = useState(""), [editAuthor, setEditAuthor] = useState("");
	const [editMcVersion, setEditMcVersion] = useState("1.20.1"), [editLoader, setEditLoader] = useState<LoaderType>("vanilla"), [editLoaderVersion, setEditLoaderVersion] = useState("");
	const [editRamMb, setEditRamMb] = useState(4096), [editUseDefaultRam, setEditUseDefaultRam] = useState(true), [editPlayerName, setEditPlayerName] = useState("");
	const [editJvmArgs, setEditJvmArgs] = useState(""), [editSummary, setEditSummary] = useState(""), [editDescription, setEditDescription] = useState(""), [editLogoUrl, setEditLogoUrl] = useState("");
	const [profileSettingsSection, setProfileSettingsSection] = useState<"general" | "launch" | "about">("general"), [profileSaving, setProfileSaving] = useState(false);

	const profileFormSnapshot = useMemo(() => {
		const inst = profileInstance; if (!inst) return null;
		const hasCustomRam = typeof inst.meta?.ramMb === "number" && inst.meta.ramMb > 0;
		return { name: inst.meta?.name || inst.name, version: inst.meta?.version || "1.0.0", author: inst.meta?.author || playerName, mcVersion: inst.meta?.minecraftVersion || "1.20.1", loader: inst.runtimeStatus?.loaderType || "vanilla", loaderVersion: inst.runtimeStatus?.loaderVersion || "", useDefaultRam: !hasCustomRam, ramMb: hasCustomRam ? inst.meta!.ramMb! : defaultRamMb, playerName: inst.meta?.playerName || "", jvmArgs: inst.meta?.jvmArgs || "", summary: inst.meta?.summary || "", description: inst.meta?.description || "", logoUrl: inst.meta?.logoUrl || "" };
	}, [profileInstance, playerName, defaultRamMb]);

	const profileDirtyFields = useMemo(() => {
		const s = profileFormSnapshot, list: Array<{ label: string; section: "general" | "launch" | "about" }> = []; if (!s) return list;
		const push = (label: string, section: "general" | "launch" | "about", ch: boolean) => { if (ch) list.push({ label, section }); };
		push(tr("profile.field.name"), "general", editName !== s.name); push(tr("profile.field.version"), "general", editVersion !== s.version); push(tr("profile.field.author"), "general", editAuthor !== s.author); push(tr("profile.field.logo"), "general", editLogoUrl !== s.logoUrl); push(tr("profile.field.summary"), "general", editSummary !== s.summary);
		push(tr("profile.field.mc"), "launch", editMcVersion !== s.mcVersion); push(tr("profile.field.loader"), "launch", editLoader !== s.loader); push(tr("profile.field.loaderVersion"), "launch", editLoaderVersion !== s.loaderVersion); push(tr("profile.field.ram"), "launch", editUseDefaultRam !== s.useDefaultRam || (!editUseDefaultRam && editRamMb !== s.ramMb)); push(tr("profile.field.nickname"), "launch", editPlayerName !== s.playerName); push(tr("profile.field.jvm"), "launch", editJvmArgs !== s.jvmArgs);
		push(tr("profile.field.description"), "about", editDescription !== s.description);
		return list;
	}, [profileFormSnapshot, editName, editVersion, editAuthor, editLogoUrl, editSummary, editMcVersion, editLoader, editLoaderVersion, editUseDefaultRam, editRamMb, editPlayerName, editJvmArgs, editDescription, tr]);

	const profileDirtyCount = profileDirtyFields.length;
	const profileDirtyLabels = useMemo(() => profileDirtyFields.map(f => f.label), [profileDirtyFields]);
	const profileDirtySections = useMemo(() => ({ general: profileDirtyFields.some(f => f.section === "general"), launch: profileDirtyFields.some(f => f.section === "launch"), about: profileDirtyFields.some(f => f.section === "about") }), [profileDirtyFields]);
	const profileDirtyRef = useRef(0); useEffect(() => { profileDirtyRef.current = profileDirtyFields.length; }, [profileDirtyFields]);
	const discardProfileEdits = () => { if (profileInstance) syncProfileForm(profileInstance); };
	const handleProfileDescPreviewClick = useCallback((e: React.MouseEvent<HTMLElement>) => handleDescriptionImageClick(e, editName || tr("profiles.table.name")), [editName, tr]);

	const [editLoaderOpts, setEditLoaderOpts] = useState<LoaderVersionOption[]>([]), [editLoaderOptsLoading, setEditLoaderOptsLoading] = useState(false), [editLoaderOptsError, setEditLoaderOptsError] = useState(false), [editLoaderOptsTick, setEditLoaderOptsTick] = useState(0), [editLoaderVerMenuOpen, setEditLoaderVerMenuOpen] = useState(false), [editLoaderManual, setEditLoaderManual] = useState(false);
	const editLoaderSeqRef = useRef(0);
	useEffect(() => {
		if (page !== "profile" || profileTab !== "settings" || profileSettingsSection !== "launch" || editLoader === "vanilla") return;
		const seq = ++editLoaderSeqRef.current; setEditLoaderOptsLoading(true); setEditLoaderOptsError(false); setEditLoaderOpts([]);
		window.launcher.getLoaderVersions({ loader: editLoader, mcVersion: editMcVersion })
			.then(list => { if (seq === editLoaderSeqRef.current) setEditLoaderOpts(list); })
			.catch(() => { if (seq === editLoaderSeqRef.current) { setEditLoaderOpts([]); setEditLoaderOptsError(true); } })
			.finally(() => { if (seq === editLoaderSeqRef.current) setEditLoaderOptsLoading(false); });
	}, [page, profileTab, profileSettingsSection, editLoader, editMcVersion, editLoaderOptsTick]);
	const editLoaderSelOpt = useMemo(() => editLoaderOpts.find(o => o.version === editLoaderVersion) || null, [editLoaderOpts, editLoaderVersion]);
	const editLoaderRecVer = useMemo(() => editLoaderOpts.find(o => o.recommended)?.version || "", [editLoaderOpts]);
	const editLoaderVersionIsCustom = useMemo(() => { const v = editLoaderVersion.trim(); if (!v || editLoader === "vanilla" || editLoaderOptsLoading || editLoaderOpts.length === 0) return false; return !editLoaderOpts.some(o => o.version === v); }, [editLoaderVersion, editLoader, editLoaderOpts, editLoaderOptsLoading]);

	const [javaList, setJavaList] = useState<JavaRuntimeInfo[]>([]), [installedLoaders, setInstalledLoaders] = useState<InstalledLoaderInfo[]>([]), [mcVersions, setMcVersions] = useState<string[]>(QUICK_MC_VERSIONS);
	const [selLoader, setSelLoader] = useState<LoaderType>("neoforge"), [selMcVersion, setSelMcVersion] = useState("1.21.1"), [loaderVersionOpts, setLoaderVersionOpts] = useState<LoaderVersionOption[]>([]), [selLoaderVersion, setSelLoaderVersion] = useState(""), [loaderOptsLoading, setLoaderOptsLoading] = useState(false), [runtimeProgress, setRuntimeProgress] = useState<RuntimeProgress | null>(null);

	const [createOpen, setCreateOpen] = useState(false), [newName, setNewName] = useState(""), [newMcVersion, setNewMcVersion] = useState("1.20.1"), [newLoader, setNewLoader] = useState<LoaderType>("fabric"), [newLoaderOpts, setNewLoaderOpts] = useState<LoaderVersionOption[]>([]), [newLoaderVersion, setNewLoaderVersion] = useState(""), [newLoaderLoading, setNewLoaderLoading] = useState(false), [newRamMb, setNewRamMb] = useState(4096), [newPlayerName, setNewPlayerName] = useState(""), [newSummary, setNewSummary] = useState(""), [newDescription, setNewDescription] = useState(""), [newLogoUrl, setNewLogoUrl] = useState(""), [newIconSourcePath, setNewIconSourcePath] = useState(""), [newIconPreview, setNewIconPreview] = useState(""), [newInstallEnv, setNewInstallEnv] = useState(true), [creatingProfile, setCreatingProfile] = useState(false), [importingZip, setImportingZip] = useState(false);
	const [launchingIds, setLaunchingIds] = useState<string[]>([]), [gameLogs, setGameLogs] = useState<Record<string, string[]>>({});
	const [appUpdate, setAppUpdate] = useState<AppUpdateInfo | null>(null), [updatingApp, setUpdatingApp] = useState(false), [checkingUpdate, setCheckingUpdate] = useState(false);

	async function handleCheckUpdate(manual = false) {
		if (checkingUpdate || (!manual && !updAutoCheck())) return;
		setCheckingUpdate(true);
		try {
			const current = APP_CHANNEL ? `${APP_VERSION}-${APP_CHANNEL.toLowerCase()}` : APP_VERSION;
			const info = await window.launcher.checkAppUpdate({ currentVersion: current, includePrerelease: Boolean(APP_CHANNEL) });
			if (info?.available) {
				const suppressed = !info.critical && !manual && (updSkipped() === info.latestVersion || updSnoozed());
				if (!suppressed) setAppUpdate(info);
				if (manual) toast.info(tr("update.available", { version: info.latestVersion }), info.releaseName || info.tagName);
			} else { setAppUpdate(null); if (manual) triggerNotice(tr("update.upToDate")); }
		} catch (e: any) { if (manual) triggerError(e?.message || tr("update.checkFailed")); }
		finally { setCheckingUpdate(false); }
	}
	const snoozeUpdate = () => { try { localStorage.setItem(UPD_SNOOZE_KEY, String(Date.now() + 24 * 3600 * 1000)); } catch {} setAppUpdate(null); };
	const skipUpdateVersion = () => { if (appUpdate?.latestVersion) { try { localStorage.setItem(UPD_SKIP_KEY, appUpdate.latestVersion); } catch {} } setAppUpdate(null); };
	useEffect(() => { const timer = window.setTimeout(() => { void handleCheckUpdate(false); }, 2000); return () => window.clearTimeout(timer); }, []);

	async function handleInstallAppUpdate() {
		if (!appUpdate?.downloadUrl || !appUpdate?.assetName || updatingApp) return;
		const itemKey = `app-update:${appUpdate.latestVersion}`; if (isKeyRunning(itemKey)) return;
		setUpdatingApp(true); const taskId = createTaskId();
		addTask({ id: taskId, itemKey, title: tr("update.taskTitle", { version: appUpdate.latestVersion }), subtitle: tr("update.taskSubtitle"), kind: "file", status: "running", stage: "download", message: tr("update.taskStart") });
		try { await window.launcher.installAppUpdate({ taskId, downloadUrl: appUpdate.downloadUrl, assetName: appUpdate.assetName, assetSize: appUpdate.assetSize ?? undefined }); }
		catch (e: any) {
			setUpdatingApp(false);
			if (isCancelErr(e)) { patchTask(taskId, { status: "cancelled", stage: "cancelled", message: tr("update.cancelled"), finishedAt: Date.now() }); return; }
			patchTask(taskId, { status: "error", stage: "error", message: e?.message || tr("update.downloadFailed"), error: e?.message, finishedAt: Date.now() });
			triggerError(e?.message || tr("update.downloadFailed"));
		}
	}

	const closeCfModal = () => { setSelected(null); setDetails(null); setFiles([]); setInstallResult(null); setLightbox(null); };
	const closeMrModal = () => { setSelectedMr(null); setMrDetails(null); setLightbox(null); };
	const closeAddContent = (refreshProfile = false) => { setAddContentOpen(false); setAcEntries([]); setAcCategories([]); setAcSelectedCatKeys([]); setAcTotalCount(0); closeCatMenus(); if (refreshProfile && activeProfileIdRef.current) loadProfileContent(activeProfileIdRef.current, true); };

	useEffect(() => {
		(async () => {
			try {
				if (typeof window.launcher.takePendingLaunch !== "function") return;
				const id = await window.launcher.takePendingLaunch(); if (!id) return;
				const list = await window.launcher.listInstances(), inst = list.find(x => x.id === id);
				if (inst) { setInstances(list); await handleLaunchGame(inst); }
			} catch {}
		})();
	}, []);
	useEffect(() => { activeProfileIdRef.current = activeProfileId; }, [activeProfileId]);

	const closeCatMenus = () => { setEditLoaderVerMenuOpen(false); setCatTypeMenuOpen(false); setCatSortMenuOpen(false); setCatTileSizeMenuOpen(false); setCatViewMenuOpen(false); setAcTypeMenuOpen(false); setAcSortMenuOpen(false); setAcTileSizeMenuOpen(false); setAcViewMenuOpen(false); setInstTileSizeMenuOpen(false); setInstViewMenuOpen(false); setInstSortMenuOpen(false); };

	function handleDescriptionImageClick(e: React.MouseEvent<HTMLElement>, fallbackTitle: string) {
		const target = e.target as HTMLElement | null; if (!target || target.tagName !== "IMG") return;
		const img = target as HTMLImageElement, src = img.currentSrc || img.getAttribute("src") || ""; if (!src) return;
		const anchor = img.closest("a");
		if (anchor) {
			const href = anchor.getAttribute("href") || "";
			const isDirect = /\.(png|jpe?g|webp|gif|bmp|avif)(\?.*)?$/i.test(href) || href.includes("media.forgecdn.net/attachments") || href.includes("cdn.modrinth.com/data");
			const isBadge = src.includes("shields.io") || src.includes("badgen.net") || src.includes("forthebadge.com") || (img.naturalWidth > 0 && img.naturalHeight > 0 && img.naturalHeight <= 42 && img.naturalWidth <= 260);
			if (!isDirect || isBadge) return;
			e.preventDefault();
		}
		e.stopPropagation();
		const allImgs = Array.from(e.currentTarget.querySelectorAll("img")).filter(el => {
			const s = el.currentSrc || el.getAttribute("src") || "";
			if (!s || s.includes("shields.io") || s.includes("badgen.net") || s.includes("forthebadge.com")) return false;
			if (el.closest("a") && el.naturalHeight > 0 && el.naturalHeight <= 42 && el.naturalWidth <= 260) return false;
			return true;
		});
		const slides: LightboxSlide[] = allImgs.map((el, idx) => { const href = el.closest("a")?.getAttribute("href") || ""; const hi = /\.(png|jpe?g|webp|gif|bmp|avif)(\?.*)?$/i.test(href) || href.includes("media.forgecdn.net/attachments") || href.includes("cdn.modrinth.com/data"); return { url: hi ? href : el.currentSrc || el.getAttribute("src") || "", title: el.getAttribute("alt") || el.getAttribute("title") || `${fallbackTitle} (${idx + 1})` }; });
		const ci = allImgs.indexOf(img);
		setLightbox(slides.length > 0 ? { images: slides, index: ci >= 0 ? ci : 0 } : { images: [{ url: src, title: img.getAttribute("alt") || fallbackTitle }], index: 0 });
	}

	useEffect(() => { const onDoc = (e: MouseEvent) => { if (!(e.target as HTMLElement | null)?.closest(".cat-menu-anchor")) closeCatMenus(); }; window.addEventListener("mousedown", onDoc); return () => window.removeEventListener("mousedown", onDoc); }, []);

	const addTask = (task: Omit<DownloadTask, "startedAt">) => setTasks(prev => [{ ...task, startedAt: Date.now() }, ...prev].slice(0, 12));
	const patchTask = (id: string, patch: Partial<DownloadTask>) => setTasks(prev => prev.map(t => (t.id === id ? { ...t, ...patch } : t)));
	const isKeyRunning = (itemKey: string) => tasks.some(t => t.status === "running" && t.itemKey === itemKey);
	const isCancelErr = (e: any) => e?.name === "CancelledError" || String(e?.message || "").includes("отменена пользователем");
	const handleCancelTask = async (task: DownloadTask) => { try { await window.launcher.cancelDownload(task.id); } catch {} patchTask(task.id, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() }); };

	const openCreateModal = () => { setNewRamMb(defaultRamMb); setCreateOpen(true); };
	const closeSettingsModal = () => {
		setSettingsOpen(false);
		window.launcher.getSettings().then(s => {
			if (s.systemInfo) setSystemInfo(s.systemInfo); if (s.language) void setLang(s.language);
			setCustomJavaPaths(s.customJavaPaths || {}); setHasMsaClientId(Boolean(s.hasMsaClientId)); setEulaAccepted(Boolean(s.eulaNoticeAccepted));
			setPlayerName(s.playerName || "Player"); setDefaultRamMb(s.defaultRamMb || 4096); setDefaultJvmArgs(s.defaultJvmArgs || "");
			setAutoOpenLogs(Boolean(s.autoOpenLogs)); setCustomResolution(Boolean(s.customResolution)); setGameWidth(s.gameWidth || 1280); setGameHeight(s.gameHeight || 720);
			setPreferredSource(s.preferredSource || "curseforge"); setDownloadConcurrency(s.downloadConcurrency || 4); setAccountMode(s.accountMode || "offline");
			setUseElySkins(s.useElySkins !== false); setAnimationsMode(s.animationsMode || "full"); setAnimationSpeed(s.animationSpeed || "normal"); setAmbientOrbits(s.ambientOrbits !== false);
		}).catch(() => {});
		void refreshAccounts();
	};

	const runningTasks = useMemo(() => tasks.filter(t => t.status === "running"), [tasks]);
	const activeRuntimeTask = useMemo(() => runningTasks.find(t => t.kind === "runtime"), [runningTasks]);
	const avgTaskProgress = useMemo(() => runningTasks.length ? Math.round(runningTasks.reduce((a, t) => a + (typeof t.total === "number" && t.total > 0 ? Math.min(100, ((t.completed || 0) / t.total) * 100) : 25), 0) / runningTasks.length) : 0, [runningTasks]);

	const filteredMods = useMemo(() => { const q = modSearchFilter.trim().toLowerCase(); return !q ? profileMods : profileMods.filter(m => (m.modName || "").toLowerCase().includes(q) || m.baseName.toLowerCase().includes(q) || (m.author || "").toLowerCase().includes(q)); }, [profileMods, modSearchFilter]);

	const sortedInstances = useMemo(() => {
		if (page !== "instances") return instances;
		const q = instSearchFilter.trim().toLowerCase();
		const base = !q ? instances : instances.filter(x => (x.meta?.name || x.name || "").toLowerCase().includes(q) || (x.meta?.author || "").toLowerCase().includes(q) || (x.meta?.minecraftVersion || x.meta?.version || "").toLowerCase().includes(q) || (x.meta?.modLoaders || []).map(l => l.id).join(" ").toLowerCase().includes(q));
		const dir = instSortDir === "asc" ? 1 : -1;
		return [...base].sort((a, b) => {
			const na = (a.meta?.name || a.name || "").trim(), nb = (b.meta?.name || b.name || "").trim();
			if (instSortBy === "name") return na.localeCompare(nb, locale, { sensitivity: "base" }) * dir;
			if (instSortBy === "author") { const cmp = (a.meta?.author || "").trim().localeCompare((b.meta?.author || "").trim(), locale, { sensitivity: "base" }); return (cmp !== 0 ? cmp : na.localeCompare(nb, locale, { sensitivity: "base" })) * dir; }
			if (instSortBy === "lastPlayedAt") { const ta = a.meta?.lastPlayedAt ? Date.parse(a.meta.lastPlayedAt) || 0 : 0, tb = b.meta?.lastPlayedAt ? Date.parse(b.meta.lastPlayedAt) || 0 : 0; if (ta === 0 && tb === 0) return na.localeCompare(nb, locale, { sensitivity: "base" }); if (ta === 0) return 1; if (tb === 0) return -1; return (ta - tb) * dir; }
			if (instSortBy === "playTimeSeconds") return ((a.meta?.playTimeSeconds || 0) - (b.meta?.playTimeSeconds || 0)) * dir || na.localeCompare(nb, locale, { sensitivity: "base" });
			if (instSortBy === "launchCount") return ((a.meta?.launchCount || 0) - (b.meta?.launchCount || 0)) * dir || na.localeCompare(nb, locale, { sensitivity: "base" });
			if (instSortBy === "modsInstalled") return ((a.meta?.modsInstalled || 0) - (b.meta?.modsInstalled || 0)) * dir || na.localeCompare(nb, locale, { sensitivity: "base" });
			return ((a.meta?.installedAt ? Date.parse(a.meta.installedAt) || 0 : 0) - (b.meta?.installedAt ? Date.parse(b.meta.installedAt) || 0 : 0)) * dir || na.localeCompare(nb, locale, { sensitivity: "base" });
		});
	}, [page, instances, instSortBy, instSortDir, locale, instSearchFilter]);

	useEffect(() => {
		const goBackAC = () => { setAddContentOpen(false); closeCatMenus(); if (activeProfileIdRef.current) loadProfileContent(activeProfileIdRef.current, true); };
		const onKeyDown = (e: KeyboardEvent) => {
			if (lightbox) return;
			const mod = e.ctrlKey || e.metaKey;
			if (mod && !e.altKey && e.key.toLowerCase() === "k") {
				if (settingsOpen) return;
				let el: HTMLInputElement | null = null;
				if (page === "instances" && !createOpen && !selected && !selectedMr) el = instSearchRef.current;
				else if (page === "profile" && addContentOpen) el = acSearchRef.current;
				else if (page === "profile" && !addContentOpen) { if (profileTab === "mods") el = modSearchRef.current; else if (profileTab === "resourcepacks" || profileTab === "shaderpacks") el = assetSearchRef.current; else if (profileTab === "logs") el = logSearchRef.current; }
				else if (page === "catalog" && !selected && !selectedMr) el = catSearchRef.current;
				if (el) { e.preventDefault(); e.stopPropagation(); el.focus(); el.select(); return; }
			}
			if (mod && !e.altKey && e.key.toLowerCase() === "s") { if (settingsOpen) return; if (page === "profile" && profileTab === "settings" && profileDirtyCount > 0) { e.preventDefault(); e.stopPropagation(); void saveProfileSettings(false); return; } }
			if (e.key === "Escape") {
				if (mpiModsModal) { setMpiModsModal(null); return; }
				if (catTypeMenuOpen || catSortMenuOpen || catTileSizeMenuOpen || catViewMenuOpen || acTypeMenuOpen || acSortMenuOpen || acTileSizeMenuOpen || acViewMenuOpen || instTileSizeMenuOpen || instViewMenuOpen || instSortMenuOpen || editLoaderVerMenuOpen) { closeCatMenus(); return; }
				if (dlDrawerOpen) { setDlDrawerOpen(false); return; }
				if (selected) { setSelected(null); return; }
				if (selectedMr) { setSelectedMr(null); return; }
				if (settingsOpen) { closeSettingsModal(); return; }
				if (createOpen && !creatingProfile) { setCreateOpen(false); return; }
			}
			if (!e.altKey || e.key !== "ArrowLeft") return;
			if (selected) { e.preventDefault(); setSelected(null); return; }
			if (selectedMr) { e.preventDefault(); setSelectedMr(null); return; }
			if (page === "profile" && addContentOpen) { e.preventDefault(); goBackAC(); return; }
			if (page === "profile" && !addContentOpen) { e.preventDefault(); navigateSidebar("instances"); refreshInstances(); }
		};
		const onMouseUp = (e: MouseEvent) => { if (e.button === 3 && page === "profile" && addContentOpen) { e.preventDefault(); goBackAC(); } };
		window.addEventListener("keydown", onKeyDown); window.addEventListener("mouseup", onMouseUp);
		return () => { window.removeEventListener("keydown", onKeyDown); window.removeEventListener("mouseup", onMouseUp); };
	}, [page, addContentOpen, selected, selectedMr, lightbox, dlDrawerOpen, settingsOpen, createOpen, creatingProfile, mpiModsModal, catTypeMenuOpen, catSortMenuOpen, catTileSizeMenuOpen, catViewMenuOpen, acTypeMenuOpen, acSortMenuOpen, acTileSizeMenuOpen, acViewMenuOpen, instTileSizeMenuOpen, instViewMenuOpen, instSortMenuOpen, editLoaderVerMenuOpen, profileTab, profileDirtyCount]);

	useEffect(() => {
		window.launcher.getSettings().then(s => {
			setCustomJavaPaths(s.customJavaPaths || {}); setHasKey(s.hasCurseForgeKey); setHasMsaClientId(Boolean(s.hasMsaClientId)); setEulaAccepted(Boolean(s.eulaNoticeAccepted));
			if (s.systemInfo) setSystemInfo(s.systemInfo); setPlayerName(s.playerName || "Player"); setDefaultRamMb(s.defaultRamMb || 4096); setNewRamMb(s.defaultRamMb || 4096);
			setDefaultJvmArgs(s.defaultJvmArgs || ""); setAutoOpenLogs(Boolean(s.autoOpenLogs)); setCustomResolution(Boolean(s.customResolution)); setGameWidth(s.gameWidth || 1280); setGameHeight(s.gameHeight || 720);
			setPreferredSource(s.preferredSource || "curseforge"); setDownloadConcurrency(s.downloadConcurrency || 4); setAccountMode(s.accountMode || "offline");
			setUseElySkins(s.useElySkins !== false); setAnimationsMode(s.animationsMode || "full"); setAnimationSpeed(s.animationSpeed || "normal"); setAmbientOrbits(s.ambientOrbits !== false);
		}).catch(() => {}).finally(() => setBootChecked(true));
		void refreshAccounts(); void refreshStorageStats(); void refreshInstances(); void refreshRuntimeData(); void loadMcVersions();

		const unsubModpack = window.launcher.onInstallProgress((progress: InstallProgress) => {
			setTasks(prev => {
				const idx = progress.taskId ? prev.findIndex(t => t.id === progress.taskId) : prev.findIndex(t => t.status === "running" && t.kind === "modpack");
				if (idx === -1) return prev; const cur = prev[idx];
				if (cur.stage === progress.stage && cur.message === progress.message && cur.completed === progress.completed && cur.total === progress.total) return prev;
				const next = [...prev]; next[idx] = { ...cur, stage: progress.stage, message: progress.message, completed: progress.completed, total: progress.total }; return next;
			});
		});
		const unsubUpdate = window.launcher.onAppUpdateProgress(progress => {
			setTasks(prev => {
				const idx = progress.taskId ? prev.findIndex(t => t.id === progress.taskId) : -1;
				if (idx === -1) return prev; const next = [...prev]; next[idx] = { ...next[idx], stage: progress.stage, message: progress.message, completed: progress.completed, total: progress.total }; return next;
			});
		});
		const unsubRuntime = window.launcher.onRuntimeProgress((progress: RuntimeProgress) => {
			setRuntimeProgress(progress);
			setTasks(prev => {
				const targetKey = `${progress.target}:${progress.key}`;
				let idx = prev.findIndex(t => t.status === "running" && t.kind === "runtime" && (t.itemKey === targetKey || t.itemKey === progress.key));
				if (idx === -1) { const r = prev.map((t, i) => (t.status === "running" && t.kind === "runtime" ? i : -1)).filter(i => i !== -1); if (r.length === 1) idx = r[0]; }
				if (idx === -1) return prev; const cur = prev[idx];
				if (cur.stage === progress.stage && cur.message === progress.message && cur.completed === progress.completed && cur.total === progress.total) return prev;
				const next = [...prev]; next[idx] = { ...cur, stage: progress.stage, message: progress.message, completed: progress.completed, total: progress.total }; return next;
			});
		});
		const unsubLog = window.launcher.onGameLog(({ instanceId, line }) => {
			if (!line) return; const lines = line.includes("\n") ? line.split("\n") : [line];
			setGameLogs(prev => { const combined = prev[instanceId] ? prev[instanceId].concat(lines) : lines; return { ...prev, [instanceId]: combined.length > 8000 ? combined.slice(-8000) : combined }; });
		});
		const unsubStatus = window.launcher.onGameStatus(st => {
			if (st.state === "running" || st.state === "stopped" || st.state === "crashed") {
				setLaunchingIds(prev => prev.filter(id => id !== st.instanceId)); refreshInstances(); refreshRuntimeData();
				if (activeProfileIdRef.current === st.instanceId) loadProfileContent(st.instanceId, true);
				if (st.state === "crashed") triggerError(tr("profiles.crashed", { reason: st.message || tr("profiles.crashedCode", { code: st.exitCode }) }));
			}
		});
		const unsubTray = window.launcher.onTrayNavigate(target => {
			trayNavigateRef.current(target);
		});
		return () => { unsubModpack(); unsubUpdate(); unsubRuntime(); unsubLog(); unsubStatus(); unsubTray(); };
	}, []);

	useEffect(() => { const el = logPreRef.current; if (!el) return; if (el.scrollHeight - el.scrollTop - el.clientHeight < 80) el.scrollTop = el.scrollHeight; }, [gameLogs, profileTab, activeProfileId]);
	useEffect(() => { fetchLoaderVersions(selLoader, selMcVersion, setLoaderVersionOpts, setSelLoaderVersion, setLoaderOptsLoading); }, [selLoader, selMcVersion]);
	useEffect(() => { if (settingsOpen) window.launcher.getSettings().then(s => { if (s.systemInfo) setSystemInfo(s.systemInfo); setHasMsaClientId(Boolean(s.hasMsaClientId)); setEulaAccepted(Boolean(s.eulaNoticeAccepted)); }).catch(() => {}); }, [settingsOpen]);
	useEffect(() => { if (createOpen) fetchLoaderVersions(newLoader, newMcVersion, setNewLoaderOpts, setNewLoaderVersion, setNewLoaderLoading); }, [createOpen, newLoader, newMcVersion]);
	useEffect(() => { if (addContentOpen) loadAddContentCategories(acKind, acSource); }, [addContentOpen, acKind, acSource]);
	useEffect(() => { if (addContentOpen) runAddContentSearch(false); }, [addContentOpen, acSource, acKind, acSortField, acUseLoader, acUseVersion, acSelectedCatKeys]);
	useEffect(() => { if (page === "catalog" && catalogSource !== "modpackindex") loadCatalogCategories(kind, catalogSource); }, [page, kind, catalogSource]);

	// Автопоиск при изменении MPI-фильтров на странице каталога сборок
	useEffect(() => {
		if (!mpiInitRef.current) { mpiInitRef.current = true; return; }
		if (page !== "catalog" || kind !== "modpacks") return;
		void searchCatalog({ append: false, mpiFiltersOverride: mpiFilters });
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [mpiFilters]);

	useEffect(() => {
		if (page !== "catalog" || !catHideInstalled || kind !== "mods" || !targetInstanceId) { setTargetInstalledMods({ cf: new Set(), mr: new Set() }); return; }
		let cancelled = false;
		window.launcher.getInstanceContent(targetInstanceId)
			.then(res => { if (!cancelled) setTargetInstalledMods({ cf: new Set(res.mods.map(m => m.modId).filter((id): id is number => typeof id === "number")), mr: new Set(res.mods.map(m => m.modrinthProjectId).filter((id): id is string => typeof id === "string")) }); })
			.catch(() => {});
		return () => { cancelled = true; };
	}, [page, catHideInstalled, targetInstanceId, kind]);

	function toggleFavorite(id: string | number) { const k = String(id); setAcFavorites(prev => { const next = prev.includes(k) ? prev.filter(x => x !== k) : [...prev, k]; try { localStorage.setItem("fl_cf_favorites", JSON.stringify(next)); } catch {} return next; }); }
	function changeCatView(m: CatalogView) { setCatView(m); setCatViewMenuOpen(false); try { localStorage.setItem("fl_cat_view", m); } catch {} }
	function changeCatTileSize(px: number) { const c = Math.max(145, Math.min(260, Math.round(px))); setCatTileSize(c); try { localStorage.setItem("fl_cat_tile_size", String(c)); } catch {} }
	function changeAcView(m: CatalogView) { setAcView(m); setAcViewMenuOpen(false); try { localStorage.setItem("fl_ac_view", m); } catch {} }
	function changeAcTileSize(px: number) { const c = Math.max(145, Math.min(260, Math.round(px))); setAcTileSize(c); try { localStorage.setItem("fl_ac_tile_size", String(c)); } catch {} }

	function openAddContentBrowser(initialKind: "mods" | "resourcepacks" | "shaders" = "mods", initialSource: CatalogSourceFilter = "all", initialQuery = "") {
		if (!profileInstance) return;
		closeCatMenus(); setAcSource(initialSource === "modpackindex" ? "all" : initialSource); setAcKind(initialKind); setAcQuery(initialQuery); setAcSortField(1);
		setAcSelectedCatKeys([]); setAcUseLoader(true); setAcLoaderLocked(true); setAcUseVersion(true); setAcVersionLocked(true); setAddContentOpen(true);
	}

	async function fetchUnifiedCategories(targetKind: Kind, source: CatalogSourceFilter): Promise<UnifiedCategory[]> {
		const classId = tabs.find(t => t.id === targetKind)?.cfClassId || 6, mrType = kindToMrType(targetKind);
		const [cfRes, mrRes] = await Promise.allSettled([
			source !== "modrinth" && source !== "modpackindex" ? window.launcher.getCurseForgeCategories(classId) : Promise.resolve([]),
			source !== "curseforge" && source !== "modpackindex" ? window.launcher.getModrinthCategories(mrType) : Promise.resolve([])
		]);
		const cfList: Array<{ id: number; name: string }> = cfRes.status === "fulfilled" && Array.isArray(cfRes.value) ? cfRes.value : [];
		const mrList: Array<{ id: string; name: string }> = mrRes.status === "fulfilled" && Array.isArray(mrRes.value) ? mrRes.value : [];
		const norm = (s: string) => s.toLowerCase().replace(/&/g, "and").replace(/[^a-zа-яё0-9]+/gi, " ").trim();
		const ALIAS: Record<string, string> = { technology: "tech", "adventure and rpg": "adventure", "world gen": "worldgen", "world generation": "worldgen", "utility and qol": "utility", "api and library": "library", "armor weapons and tools": "equipment", farming: "food", "server utility": "social" };
		const grouped = new Map<string, UnifiedCategory>(), ck = (raw: string) => ALIAS[norm(raw)] || norm(raw);
		for (const c of cfList) { const k = ck(c.name); if (!k) continue; const ex = grouped.get(k); if (ex) { if (!ex.cfIds.includes(c.id)) ex.cfIds.push(c.id); } else grouped.set(k, { key: k, name: c.name, cfIds: [c.id], mrIds: [] }); }
		for (const m of mrList) { const k = ck(m.name); if (!k) continue; const ex = grouped.get(k); if (ex) { if (!ex.mrIds.includes(m.id)) ex.mrIds.push(m.id); } else grouped.set(k, { key: k, name: m.name, cfIds: [], mrIds: [m.id] }); }
		return Array.from(grouped.values()).sort((a, b) => a.name.localeCompare(b.name));
	}

	async function loadCatalogCategories(targetKind: Kind, source: CatalogSourceFilter) { setCatCategories(await fetchUnifiedCategories(targetKind, source)); }
	async function loadAddContentCategories(targetKind: "mods" | "resourcepacks" | "shaders", source: CatalogSourceFilter) { setAcCategories(await fetchUnifiedCategories(targetKind, source)); }
	async function refreshStorageStats() { try { const s = await window.launcher.getStorageStats(); setStorageStats(s); setPathDataDir(s.dataDir); setPathInstancesDir(s.instancesDir); setDefaultDataDir(s.defaultDataDir); setDefaultInstancesDir(s.defaultInstancesDir); } catch {} }

	async function runAddContentSearch(append = false, queryOverride?: string) {
		if (!profileInstance || !addContentOpen) return;
		const seq = ++acSearchSeqRef.current, effectiveQuery = queryOverride !== undefined ? queryOverride : acQuery;
		const loaderName = profileInstance.runtimeStatus?.loaderType || "vanilla", mcVer = profileInstance.meta?.minecraftVersion || "";
		const step = acSource === "all" ? 16 : 24, selectedCats = acCategories.filter(c => acSelectedCatKeys.includes(c.key));
		const cfCatIds = selectedCats.flatMap(c => c.cfIds), mrCatIds = selectedCats.flatMap(c => c.mrIds);
		const nextCfOffset = append ? acPaging.cfOffset + step : 0, nextMrOffset = append ? acPaging.mrOffset + step : 0;
		const wantCf = acSource !== "modrinth" && acSource !== "modpackindex" && hasKey && (acSelectedCatKeys.length === 0 || cfCatIds.length > 0) && (!append || acPaging.cfLoaded < acPaging.cfTotal);
		const wantMr = acSource !== "curseforge" && acSource !== "modpackindex" && (acSelectedCatKeys.length === 0 || mrCatIds.length > 0) && (!append || acPaging.mrLoaded < acPaging.mrTotal);
		if (append) setAcLoadingMore(true); else { setAcLoading(true); setAcEntries([]); }
		const classId = acKind === "resourcepacks" ? 12 : acKind === "shaders" ? 6552 : 6;
		try {
			const [cfRes, mrRes] = await Promise.allSettled([
				wantCf ? window.launcher.searchCurseForge({ query: effectiveQuery, classId, gameVersion: acUseVersion ? mcVer : undefined, modLoader: acUseLoader && acKind === "mods" ? loaderName : undefined, categoryIds: cfCatIds, sortField: acSortField, pageSize: step, index: nextCfOffset }) : Promise.resolve(null),
				wantMr ? window.launcher.searchModrinth({ query: effectiveQuery, projectType: kindToMrType(acKind), gameVersion: acUseVersion ? mcVer : undefined, modLoader: acUseLoader && acKind === "mods" ? loaderName : undefined, categories: mrCatIds, sort: mapSortToModrinth(acSortField), limit: step, offset: nextMrOffset }) : Promise.resolve(null)
			]);
			if (seq !== acSearchSeqRef.current) return;
			const cfOk = cfRes.status === "fulfilled" && cfRes.value, mrOk = mrRes.status === "fulfilled" && mrRes.value;
			if (!cfOk && !mrOk && (wantCf || wantMr)) throw new Error((cfRes.status === "rejected" && cfRes.reason?.message) || (mrRes.status === "rejected" && mrRes.reason?.message) || tr("catalog.loadFailed"));
			const newCf = cfOk && Array.isArray(cfRes.value.data) ? cfRes.value.data.map(normalizeCfEntry) : [];
			const newMr = mrOk && Array.isArray(mrRes.value.hits) ? mrRes.value.hits.map(normalizeMrEntry) : [];
			const mergedBatch = mergeCatalogEntries(newCf, newMr, acSortField, effectiveQuery);
			const cfLoaded = (append ? acPaging.cfLoaded : 0) + newCf.length, mrLoaded = (append ? acPaging.mrLoaded : 0) + newMr.length;
			let cfTotal = cfOk ? Number(cfRes.value?.pagination?.totalCount || newCf.length) : append ? acPaging.cfTotal : 0;
			let mrTotal = mrOk ? Number(mrRes.value?.total_hits || newMr.length) : append ? acPaging.mrTotal : 0;
			if (wantCf && cfOk && newCf.length === 0) cfTotal = cfLoaded;
			if (wantMr && mrOk && newMr.length === 0) mrTotal = mrLoaded;
			setAcPaging({ cfOffset: nextCfOffset, mrOffset: nextMrOffset, cfTotal, mrTotal, cfLoaded, mrLoaded });
			setAcTotalCount(cfTotal + mrTotal);
			setAcEntries(prev => dedupeCatalogEntries(append ? [...prev, ...mergedBatch] : mergedBatch, preferredSource, acSource === "all"));
		} catch (e: any) { if (seq === acSearchSeqRef.current) triggerError(e.message || tr("catalog.loadFailed")); }
		finally { if (seq === acSearchSeqRef.current) { setAcLoading(false); setAcLoadingMore(false); } }
	}

	async function handleQuickInstallFromBrowser(entry: CatalogEntry) {
		if (!profileInstance || entry.provider === "modpackindex") return;
		const itemKey = `ac:${entry.provider}:${profileInstance.id}:${entry.id}`; if (isKeyRunning(itemKey)) return;
		const taskId = createTaskId(), profName = profileInstance.meta?.name || profileInstance.name;
		addTask({ id: taskId, itemKey, title: entry.title, subtitle: tr("detail.subtitleIn", { name: profName }), kind: "content", status: "running", stage: "download", message: tr("detail.compatVersion") });
		try {
			if (entry.provider === "modrinth") {
				const res = await window.launcher.installModrinthToProfile({ taskId, instanceId: profileInstance.id, projectId: String(entry.id), kind: acKind, mcVersion: acUseVersion ? profileInstance.meta?.minecraftVersion : undefined, modLoader: acUseLoader ? profileInstance.runtimeStatus?.loaderType : undefined });
				patchTask(taskId, { status: "done", stage: "done", message: tr("detail.installedTo", { name: res.displayName }), finishedAt: Date.now(), instanceId: profileInstance.id });
				triggerNotice(tr("detail.installedMrNamed", { profile: profName, name: res.displayName }));
			} else {
				const res = await window.launcher.installProjectToProfile({ taskId, instanceId: profileInstance.id, projectId: Number(entry.id), kind: acKind, mcVersion: acUseVersion ? profileInstance.meta?.minecraftVersion : undefined, modLoader: acUseLoader ? profileInstance.runtimeStatus?.loaderType : undefined });
				patchTask(taskId, { status: "done", stage: "done", message: tr("detail.installedTo", { name: res.displayName || res.fileName }), finishedAt: Date.now(), instanceId: profileInstance.id });
				triggerNotice(res.provider === "modrinth" ? tr("detail.installedRescuedNamed", { profile: profName, name: res.displayName || res.fileName }) : tr("detail.installedToNamed", { profile: profName, name: res.displayName || res.fileName }));
			}
			if (activeProfileIdRef.current === profileInstance.id) await loadProfileContent(profileInstance.id, true);
			await refreshInstances();
		} catch (e: any) {
			if (isCancelErr(e)) { patchTask(taskId, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() }); return; }
			patchTask(taskId, { status: "error", stage: "error", message: e.message || tr("detail.installContentFailed"), error: e.message || tr("detail.installContentFailed"), finishedAt: Date.now() });
			triggerError(e.message || tr("detail.installContentFailed"));
		}
	}

	function changeInstancesView(m: CatalogView) { setInstancesView(m); setInstViewMenuOpen(false); try { localStorage.setItem("fl_instances_view", m); } catch {} }
	function changeInstancesTileSize(px: number) { const c = Math.max(200, Math.min(360, Math.round(px))); setInstancesTileSize(c); try { localStorage.setItem("fl_instances_tile_size", String(c)); } catch {} }
	function changeInstancesSort(k: ProfileSortKey) { const d = PROFILE_SORT_OPTIONS.find(o => o.id === k)?.defaultDir || "desc"; setInstSortBy(k); setInstSortDir(d); setInstSortMenuOpen(false); try { localStorage.setItem("fl_instances_sort_by", k); localStorage.setItem("fl_instances_sort_dir", d); } catch {} }
	function toggleInstancesSortDir() { const n = instSortDir === "asc" ? "desc" : "asc"; setInstSortDir(n); try { localStorage.setItem("fl_instances_sort_dir", n); } catch {} }
	function handleTableSort(k: ProfileSortKey) { if (instSortBy === k) toggleInstancesSortDir(); else changeInstancesSort(k); }

	const renderSortThBtn = (key: ProfileSortKey, labelKey: string) => {
		const active = instSortBy === key, label = tr(labelKey);
		return <button type="button" className={`cat-th-sort ${active ? "active" : ""}`} onClick={() => handleTableSort(key)} title={tr("sort.by", { label })}><span>{label}</span>{active && (instSortDir === "asc" ? <ArrowUp size={13} /> : <ArrowDown size={13} />)}</button>;
	};
	const fmtPlayTime = (sec?: number) => { if (!sec || sec <= 0) return tr("units.zero"); if (sec < 60) return tr("units.sec", { n: sec }); const m = Math.floor(sec / 60), h = Math.floor(m / 60); return h > 0 ? tr("units.hour", { h, m: m % 60 }) : tr("units.min", { n: m }); };
	const fmtLastPlayed = (iso?: string) => { if (!iso) return tr("common.never"); const d = new Date(iso); if (Number.isNaN(d.getTime())) return tr("common.never"); const now = new Date(), ts = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime(), ds = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime(), hm = d.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" }); if (ds === ts) return tr("units.today", { time: hm }); if (ds === ts - 86_400_000) return tr("units.yesterday", { time: hm }); return `${d.toLocaleDateString(locale)}, ${hm}`; };

	async function refreshInstances() {
		try {
			const list = await window.launcher.listInstances();
			setInstances(list);
			setTargetInstanceId(prev => (prev && list.some(x => x.id === prev) ? prev : list[0]?.id || ""));
			if (activeProfileIdRef.current) {
				const cur = list.find(x => x.id === activeProfileIdRef.current);
				if (cur) {
					setProfileInstance(prev =>
						prev && prev.id === cur.id && prev.running !== cur.running
							? { ...prev, running: cur.running }
							: prev
					);
				}
			}
		} catch {}
	}
	async function refreshRuntimeData() { try { const [javas, loaders] = await Promise.all([window.launcher.listJavaRuntimes(), window.launcher.listInstalledLoaders()]); setJavaList(javas); setInstalledLoaders(loaders); } catch {} }
	async function loadMcVersions() { try { const res = await window.launcher.getMinecraftVersions(); if (res?.versions?.length) setMcVersions(res.versions.map(v => v.id)); } catch {} }
	async function fetchLoaderVersions(loader: LoaderType, mcVer: string, setOpts: (v: LoaderVersionOption[]) => void, setSel: (v: string) => void, setBusy: (b: boolean) => void) { setBusy(true); setOpts([]); setSel(""); try { const list = await window.launcher.getLoaderVersions({ loader, mcVersion: mcVer }); setOpts(list); setSel((list.find(x => x.recommended) || list[0])?.version || ""); } catch { setOpts([]); } finally { setBusy(false); } }

	function syncProfileForm(inst: InstalledInstance) {
		setEditMcVersion(inst.meta?.minecraftVersion || "1.20.1"); setEditLoader(inst.runtimeStatus?.loaderType || "vanilla"); setEditLoaderVersion(inst.runtimeStatus?.loaderVersion || "");
		setEditName(inst.meta?.name || inst.name); setEditVersion(inst.meta?.version || "1.0.0"); setEditAuthor(inst.meta?.author || playerName);
		const hasCustomRam = typeof inst.meta?.ramMb === "number" && inst.meta.ramMb > 0;
		setEditUseDefaultRam(!hasCustomRam); setEditRamMb(hasCustomRam ? inst.meta!.ramMb! : defaultRamMb);
		setEditPlayerName(inst.meta?.playerName || ""); setEditJvmArgs(inst.meta?.jvmArgs || ""); setEditSummary(inst.meta?.summary || ""); setEditDescription(inst.meta?.description || ""); setEditLogoUrl(inst.meta?.logoUrl || "");
	}

	async function openProfilePage(inst: InstalledInstance, initialTab: ProfileTab = "description") {
		setSelected(null); setSelectedMr(null); setLightbox(null); setSettingsOpen(false); setCreateOpen(false); setAddContentOpen(false); closeCatMenus();
		setActiveProfileId(inst.id); activeProfileIdRef.current = inst.id; setProfileInstance(inst); setProfileTab(initialTab); setProfileSettingsSection("general"); setModSearchFilter(""); setAssetSearchFilter(""); setLogSearchFilter(""); setPage("profile"); window.scrollTo(0, 0); syncProfileForm(inst);
		await loadProfileContent(inst.id, false);
	}

	async function loadProfileContent(instanceId: string, silent = false) {
		if (!silent) setProfileLoading(true);
		try { const res = await window.launcher.getInstanceContent(instanceId); setProfileInstance(res.instance); setProfileMods(res.mods); setProfileResourcepacks(res.resourcepacks); setProfileShaderpacks(res.shaderpacks); if (!silent || profileDirtyRef.current === 0) syncProfileForm(res.instance); }
		catch (e: any) { triggerError(e.message || tr("profile.loadFailed")); }
		finally { if (!silent) setProfileLoading(false); }
	}

	async function handleCheckModUpdates() {
		if (!activeProfileId || checkingUpdates) return;
		setCheckingUpdates(true);
		try {
			const u = await window.launcher.checkInstanceModUpdates(activeProfileId);
			setProfileMods(u);
			const n = u.filter(m => m.updateAvailable).length;
			triggerNotice(n > 0 ? tr("profile.mods.updatesFound", { n }) : tr("profile.mods.upToDate"));
			if (n > 0) {
				setUpdateModalFocusFile(null);
				setUpdateModalOpen(true);
			}
		} catch (e: any) {
			triggerError(e.message || tr("profile.mods.checkFailed"));
		} finally {
			setCheckingUpdates(false);
		}
	}
	async function handleUpdateMod(mod: ProfileModItem) {
		if (!activeProfileId || updatingModFile) return; if (mod.latestProvider === "modrinth" ? !mod.latestVersionId : !mod.modId || !mod.latestFileId) return;
		setUpdatingModFile(mod.fileName);
		try {
			const updated = await window.launcher.updateInstanceMod({ instanceId: activeProfileId, fileName: mod.fileName, provider: mod.latestProvider || mod.provider, modId: mod.modId, newFileId: mod.latestFileId, newVersionId: mod.latestVersionId });
			const prev = new Map(profileMods.filter(m => m.fileName !== mod.fileName && m.updateAvailable).map(m => [m.baseName, m]));
			setProfileMods(updated.map(item => { const old = prev.get(item.baseName); if (!old || (item.fileId && item.fileId !== old.fileId) || (item.modrinthVersionId && item.modrinthVersionId !== old.modrinthVersionId)) return item; return { ...item, updateAvailable: true, latestProvider: old.latestProvider, latestVersionId: old.latestVersionId, latestFileId: old.latestFileId, latestFileName: old.latestFileName, latestDisplayName: old.latestDisplayName, latestDownloadUrl: old.latestDownloadUrl }; }));
			await refreshInstances(); triggerNotice(tr("profile.mods.updated", { name: mod.modName || mod.baseName }));
		} catch (e: any) { triggerError(e.message || tr("profile.mods.updateFailed")); } finally { setUpdatingModFile(null); }
	}
	async function handleToggleAsset(folder: "mods" | "resourcepacks" | "shaderpacks", fileName: string) { if (!activeProfileId) return; try { await window.launcher.toggleInstanceAsset({ instanceId: activeProfileId, folder, fileName }); await loadProfileContent(activeProfileId, true); await refreshInstances(); } catch (e: any) { triggerError(e.message || tr("profile.asset.toggleFailed")); } }
	async function handleDeleteAsset(folder: "mods" | "resourcepacks" | "shaderpacks", fileName: string) { if (!activeProfileId || !window.confirm(tr("profile.asset.confirmDelete", { name: fileName }))) return; try { await window.launcher.deleteInstanceAsset({ instanceId: activeProfileId, folder, fileName }); await loadProfileContent(activeProfileId, true); await refreshInstances(); } catch (e: any) { triggerError(e.message || tr("profile.asset.deleteFailed")); } }
	async function handleImportAsset(folder: "mods" | "resourcepacks" | "shaderpacks") { if (!activeProfileId) return; try { const r = await window.launcher.importInstanceAsset({ instanceId: activeProfileId, folder }); if (r.imported > 0) { await loadProfileContent(activeProfileId, true); await refreshInstances(); triggerNotice(tr("profile.asset.added", { n: r.imported })); } } catch (e: any) { triggerError(e.message || tr("profile.asset.addFailed")); } }
	async function handlePickProfileIcon() { if (!activeProfileId) return; try { const r = await window.launcher.chooseInstanceIcon({ instanceId: activeProfileId }); if (r) { await loadProfileContent(activeProfileId, true); await refreshInstances(); triggerNotice(tr("profile.set.iconUpdated")); } } catch (e: any) { triggerError(e.message || tr("profiles.iconPickFailed")); } }
	async function handlePickCreateIcon() { try { const r = await window.launcher.chooseInstanceIcon(); if (r && "sourcePath" in r) { setNewIconSourcePath(r.sourcePath); setNewIconPreview(r.iconDataUrl || ""); } } catch (e: any) { triggerError(e.message || tr("profiles.iconPickFailed")); } }

	async function saveProfileSettings(clearIcon = false) {
		if (!activeProfileId || profileSaving) return; setProfileSaving(true);
		try {
			await window.launcher.updateInstance({ id: activeProfileId, name: editName, version: editVersion, author: editAuthor, minecraftVersion: editMcVersion, loaderType: editLoader, loaderVersion: editLoaderVersion, ramMb: editUseDefaultRam ? null : editRamMb, playerName: editPlayerName, jvmArgs: editJvmArgs, summary: editSummary, description: editDescription, logoUrl: editLogoUrl, clearIcon });
			await loadProfileContent(activeProfileId, true); await refreshInstances(); triggerNotice(tr("profile.set.saved"));
		} catch (e: any) { triggerError(e.message || tr("profile.set.saveFailed")); } finally { setProfileSaving(false); }
	}

	async function handleInstallJava(majorVersion: number) {
		const itemKey = `java:${majorVersion}`; if (isKeyRunning(itemKey)) return; const taskId = createTaskId();
		addTask({ id: taskId, itemKey, title: tr("downloads.javaTitle", { n: majorVersion }), subtitle: tr("downloads.javaSubtitle"), kind: "runtime", status: "running", stage: "start", message: tr("downloads.javaPreparing", { n: majorVersion }) });
		setRuntimeProgress({ target: "java", key: String(majorVersion), stage: "start", message: tr("downloads.javaPreparing", { n: majorVersion }) });
		try { const res = await window.launcher.installJavaRuntime(majorVersion); await refreshRuntimeData(); await refreshInstances(); patchTask(taskId, { status: "done", stage: "done", message: tr("downloads.javaDone", { major: res.majorVersion, version: res.versionName }), finishedAt: Date.now() }); triggerNotice(tr("downloads.javaNotice", { major: res.majorVersion, version: res.versionName })); }
		catch (e: any) { patchTask(taskId, { status: "error", stage: "error", message: e.message || tr("downloads.javaError"), error: e.message, finishedAt: Date.now() }); triggerError(e.message || tr("downloads.javaFailed", { n: majorVersion })); }
		finally { setRuntimeProgress(null); }
	}

	async function handleInstallLoader(loader: LoaderType, mcVer: string, loaderVer?: string) {
		const itemKey = `loader:${loader}:${mcVer}`; if (isKeyRunning(itemKey)) return; const taskId = createTaskId();
		addTask({ id: taskId, itemKey, title: `${loader.toUpperCase()} ${mcVer}`, subtitle: loaderVer ? tr("downloads.loaderSubtitle", { version: loaderVer }) : tr("downloads.loaderRecommended"), kind: "runtime", status: "running", stage: "start", message: tr("downloads.loaderPreparing", { loader: loader.toUpperCase(), version: mcVer }) });
		setRuntimeProgress({ target: "loader", key: `${loader}:${mcVer}`, stage: "start", message: tr("downloads.loaderPreparing", { loader: loader.toUpperCase(), version: mcVer }) });
		try { const res = await window.launcher.installLoader({ loader, mcVersion: mcVer, loaderVersion: loaderVer || undefined }); await refreshRuntimeData(); await refreshInstances(); if (activeProfileId) await loadProfileContent(activeProfileId, true); patchTask(taskId, { status: "done", stage: "done", message: tr("downloads.loaderDone", { id: res.id, java: res.javaMajorVersion }), finishedAt: Date.now() }); triggerNotice(tr("downloads.loaderNotice", { id: res.id, java: res.javaMajorVersion })); }
		catch (e: any) { patchTask(taskId, { status: "error", stage: "error", message: e.message || tr("downloads.loaderError"), error: e.message, finishedAt: Date.now() }); triggerError(e.message || tr("downloads.loaderFailed", { loader })); }
		finally { setRuntimeProgress(null); }
	}

	async function handleCreateInstance() {
		if (!newName.trim() || creatingProfile) return; setCreatingProfile(true);
		try {
			const res = await window.launcher.createInstance({ name: newName.trim(), mcVersion: newMcVersion, loader: newLoader, loaderVersion: newLoaderVersion || undefined, ramMb: newRamMb, playerName: newPlayerName.trim() || undefined, summary: newSummary.trim() || undefined, description: newDescription.trim() || undefined, logoUrl: newLogoUrl.trim() || undefined, iconSourcePath: newIconSourcePath || undefined, installEnvironment: newInstallEnv });
			setCreateOpen(false); setNewName(""); setNewPlayerName(""); setNewSummary(""); setNewDescription(""); setNewLogoUrl(""); setNewIconSourcePath(""); setNewIconPreview("");
			await refreshInstances(); await refreshRuntimeData(); triggerNotice(tr("profiles.created", { name: res.meta.name }));
			const createdInst = (await window.launcher.listInstances()).find(x => x.id === res.id);
			if (createdInst) await openProfilePage(createdInst, "description"); else setPage("instances");
		} catch (e: any) { triggerError(e.message || tr("profiles.createFailed")); }
		finally { setCreatingProfile(false); setRuntimeProgress(null); }
	}

	async function handleDeleteInstance(inst: InstalledInstance) {
		if (!window.confirm(tr("profiles.confirmDelete", { name: inst.meta?.name || inst.name }))) return;
		try { await window.launcher.deleteInstance(inst.id); if (activeProfileId === inst.id) { setActiveProfileId(null); setProfileInstance(null); setAddContentOpen(false); setPage("instances"); } await refreshInstances(); triggerNotice(tr("profiles.deleted", { name: inst.meta?.name || inst.name })); }
		catch (e: any) { triggerError(e.message || tr("profiles.deleteFailed")); }
	}

	async function handleLaunchGame(inst: InstalledInstance) {
		if (launchingIds.includes(inst.id)) return;
		setLaunchingIds(prev => (prev.includes(inst.id) ? prev : [...prev, inst.id]));
		setGameLogs(prev => ({ ...prev, [inst.id]: [] }));
		try {
			await window.launcher.launchGame(inst.id);
			if (autoOpenLogs && activeProfileIdRef.current === inst.id) setProfileTab("logs");
		} catch (e: any) {
			triggerError(e.message || tr("profiles.launchFailed"));
		} finally {
			setLaunchingIds(prev => prev.filter(id => id !== inst.id));
			await refreshInstances();
			await refreshRuntimeData();
			if (activeProfileIdRef.current === inst.id) await loadProfileContent(inst.id, true);
			if (!activeRuntimeTask) setRuntimeProgress(null);
		}
	}

	async function handleStopGame(inst: InstalledInstance) {
		try {
			await window.launcher.stopGame(inst.id);
		} catch (e: any) {
			triggerError(e.message || tr("profiles.stopFailed"));
		} finally {
			setLaunchingIds(prev => prev.filter(id => id !== inst.id));
			await refreshInstances();
			if (activeProfileIdRef.current === inst.id) await loadProfileContent(inst.id, true);
		}
	}

	const hasRunningInstance = useMemo(
		() => instances.some(x => x.running) || Boolean(profileInstance?.running),
		[instances, profileInstance?.running]
	);
	useEffect(() => {
		if (!hasRunningInstance) return;
		const timer = window.setInterval(() => {
			void refreshInstances();
		}, 3000);
		return () => window.clearInterval(timer);
	}, [hasRunningInstance]);

	function handleCatalogImgError(
		e: React.SyntheticEvent<HTMLImageElement>,
		fallbackUrl?: string
	) {
		const el = e.currentTarget;
		if (el.dataset.failed === "2") return;
	
		if (fallbackUrl && el.dataset.failed !== "1" && el.getAttribute("src") !== fallbackUrl) {
			el.dataset.failed = "1";
			el.src = fallbackUrl;
			return;
		}
	
		el.dataset.failed = "2";
		el.style.display = "none";
	}

	function improveModrinthIconUrl(url?: string | null): string | undefined {
		if (!url || typeof url !== "string") return undefined;
		const trimmed = url.trim();
		return trimmed || undefined;
	}

	function normalizeCfEntry(it: any): CatalogEntry {
		const lf = it.latestFiles?.[0];
		const cfRestricted =
			it.allowModDistribution === false ||
			(Array.isArray(it.latestFiles) &&
				it.latestFiles.length > 0 &&
				it.latestFiles.every((f: any) => f.isAvailable === false || !f.downloadUrl));
		return {
			uid: `cf:${it.id}`, provider: "curseforge", id: it.id, title: it.name || tr("common.unknown"), author: it.authors?.[0]?.name || "CurseForge",
			logoUrl: it.logo?.thumbnailUrl || it.logo?.url, summary: it.summary, downloads: Number(it.downloadCount || 0), dateModified: it.dateModified,
			isFeatured: Boolean(it.isFeatured), categories: (it.categories || []).slice(0, 4).map((c: any) => c.name),
			sizeLabel: lf?.fileLength ? `${(lf.fileLength / 1024 / 1024).toFixed(1)} MB` : "CurseForge",
			cfRestricted: cfRestricted,
			raw: { id: it.id, classId: it.classId, name: it.name, summary: it.summary, logo: it.logo?.thumbnailUrl || it.logo?.url ? { url: it.logo?.thumbnailUrl || it.logo?.url } : undefined, authors: it.authors?.[0]?.name ? [{ name: it.authors[0].name }] : undefined, downloadCount: it.downloadCount }
		};
	}

	function normalizeMrEntry(mr: any): CatalogEntry {
		const pid = mr.project_id || mr.id;
		const apiIcon = (mr.raw_icon_url || mr.icon_url || mr.iconUrl || "") as string;
		const full = improveModrinthIconUrl((mr.icon_url || mr.iconUrl || mr.raw_icon_url || "") as string);
		const thumbRaw = (mr.raw_icon_url || apiIcon || "").trim();
		return {
			uid: `mr:${pid}`, provider: "modrinth", id: pid, title: mr.title || mr.slug || pid, author: mr.author || "Modrinth",
			logoUrl: full, logoFallbackUrl: thumbRaw && full && thumbRaw !== full ? thumbRaw : undefined, summary: mr.description,
			downloads: Number(mr.downloads || 0), dateModified: mr.date_modified || mr.updated, isFeatured: Number(mr.downloads || 0) > 250000,
			categories: (mr.categories || []).slice(0, 4), sizeLabel: "Modrinth",
			raw: { project_id: pid, slug: mr.slug, title: mr.title, author: mr.author, description: mr.description, icon_url: mr.icon_url, downloads: mr.downloads, categories: mr.categories, project_type: mr.project_type }
		};
	}

	function normalizeMpiEntry(item: MpiModpackItem, cfMap: Map<number, any>, mrMap: Map<string, any>): CatalogEntry {
		const hasCf = Boolean(item.curseId && cfMap.has(item.curseId));
		const mrKey = item.modrinthId || item.modrinthSlug;
		const hasMr = Boolean(mrKey && mrMap.has(mrKey));
		const hasCfHint = Boolean(item.curseId || item.platforms?.includes("curseforge"));
		const hasMrHint = Boolean(mrKey || item.platforms?.includes("modrinth"));

		const provs: EntryProvider[] = [];
		if (hasCfHint) provs.push("curseforge");
		if (hasMrHint) provs.push("modrinth");
		provs.push("modpackindex");

		const preferMr = preferredSource === "modrinth" && hasMr;
		if (hasCf && !preferMr) {
			const e = normalizeCfEntry(cfMap.get(item.curseId!));
			const altEntry = hasMr ? normalizeMrEntry(mrMap.get(mrKey!)) : undefined;
			return { ...e, mpiId: item.id, providers: provs, altEntry, sizeLabel: item.modCount ? `${item.modCount} mods` : e.sizeLabel };
		}
		if (hasMr) {
			const e = normalizeMrEntry(mrMap.get(mrKey!));
			const altEntry = hasCf ? normalizeCfEntry(cfMap.get(item.curseId!)) : undefined;
			return { ...e, mpiId: item.id, providers: provs, altEntry, sizeLabel: item.modCount ? `${item.modCount} mods` : e.sizeLabel };
		}
		return {
			uid: `mpi:${item.id}`, provider: "modpackindex", id: item.id, mpiId: item.id,
			title: item.name, author: item.authors?.[0] || "ModpackIndex", logoUrl: item.thumbnailUrl,
			summary: item.summary, downloads: Number(item.downloads || 0), dateModified: item.updatedAt,
			isFeatured: Number(item.downloads || 0) > 250000, categories: (item.tags || []).slice(0, 4),
			sizeLabel: item.modCount ? `${item.modCount} mods` : "ModpackIndex", providers: provs, raw: item
		};
	}

	function mergeCatalogEntries(cfEntries: CatalogEntry[], mrEntries: CatalogEntry[], sortField: number, queryText: string): CatalogEntry[] {
		if (cfEntries.length === 0) return mrEntries;
		if (mrEntries.length === 0) return cfEntries;
		if (sortField === 6 || sortField === 2) return [...cfEntries, ...mrEntries].sort((a, b) => b.downloads - a.downloads);
		if (sortField === 3 || sortField === 11) return [...cfEntries, ...mrEntries].sort((a, b) => (b.dateModified ? Date.parse(b.dateModified) : 0) - (a.dateModified ? Date.parse(a.dateModified) : 0));
		if (sortField === 4) return [...cfEntries, ...mrEntries].sort((a, b) => a.title.localeCompare(b.title));
		if (sortField === 5) return [...cfEntries, ...mrEntries].sort((a, b) => a.author.localeCompare(b.author));
		const q = queryText.trim().toLowerCase(), rank = (t: string) => (!q ? 0 : t.toLowerCase() === q ? 3 : t.toLowerCase().startsWith(q) ? 2 : t.toLowerCase().includes(q) ? 1 : 0);
		const out: CatalogEntry[] = [], maxLen = Math.max(cfEntries.length, mrEntries.length);
		for (let i = 0; i < maxLen; i++) { if (i < cfEntries.length) out.push(cfEntries[i]); if (i < mrEntries.length) out.push(mrEntries[i]); }
		return !q ? out : out.map((entry, idx) => ({ entry, idx, r: rank(entry.title) })).sort((a, b) => b.r - a.r || a.idx - b.idx).map(x => x.entry);
	}

	const isUsingMpi = kind === "modpacks" && (catalogSource === "modpackindex" || hasActiveMpiOnlyFilters(mpiFilters));

	useEffect(() => {
		if (page !== "catalog") return; const el = catSentinelRef.current; if (!el) return;
		const hasMore = isUsingMpi ? catPaging.mpiHasMore : (catalogSource !== "modrinth" && catPaging.cfLoaded < catPaging.cfTotal) || (catalogSource !== "curseforge" && catPaging.mrLoaded < catPaging.mrTotal);
		if (!hasMore) return;
		const obs = new IntersectionObserver(entries => {
			if (!entries.some(e => e.isIntersecting) || catAutoLoadLockRef.current || catLoadingMore || loading) return;
			catAutoLoadLockRef.current = true;
			Promise.resolve(searchCatalog({ append: true })).finally(() => { window.setTimeout(() => { catAutoLoadLockRef.current = false; }, 350); });
		}, { root: null, rootMargin: "320px 0px", threshold: 0 });
		obs.observe(el); return () => obs.disconnect();
	}, [page, catalogSource, isUsingMpi, catalogEntries.length, catPaging, catLoadingMore, loading]);

	useEffect(() => {
		if (!addContentOpen) return; const el = acSentinelRef.current; if (!el) return;
		const hasMore = (acSource !== "modrinth" && acPaging.cfLoaded < acPaging.cfTotal) || (acSource !== "curseforge" && acPaging.mrLoaded < acPaging.mrTotal);
		if (!hasMore) return;
		const obs = new IntersectionObserver(entries => {
			if (!entries.some(e => e.isIntersecting) || acAutoLoadLockRef.current || acLoadingMore || acLoading) return;
			acAutoLoadLockRef.current = true;
			Promise.resolve(runAddContentSearch(true)).finally(() => { window.setTimeout(() => { acAutoLoadLockRef.current = false; }, 350); });
		}, { root: null, rootMargin: "320px 0px", threshold: 0 });
		obs.observe(el); return () => obs.disconnect();
	}, [addContentOpen, acSource, acEntries.length, acPaging, acLoadingMore, acLoading]);

	useEffect(() => {
		if (!selected || detailTab !== "versions") return; const el = filesSentinelRef.current; if (!el || !filesHasMore) return;
		const obs = new IntersectionObserver(entries => {
			if (!entries.some(e => e.isIntersecting) || filesAutoLoadLockRef.current || filesLoading) return;
			filesAutoLoadLockRef.current = true;
			Promise.resolve(loadMoreFiles()).finally(() => { window.setTimeout(() => { filesAutoLoadLockRef.current = false; }, 350); });
		}, { root: el.closest(".detail-modal"), rootMargin: "200px 0px", threshold: 0 });
		obs.observe(el); return () => obs.disconnect();
	}, [selected, detailTab, filesHasMore, filesLoading, files.length]);

	async function searchCatalog(opts?: { kind?: Kind; query?: string; version?: string; loader?: string; source?: CatalogSourceFilter; sortField?: number; categoryKeys?: string[]; append?: boolean; mpiFiltersOverride?: MpiFilterState }) {
		const seq = ++catSearchSeqRef.current;
		const k = opts?.kind ?? kind, q = opts?.query ?? query, v = opts?.version ?? version, ld = opts?.loader ?? catLoader;
		const src = opts?.source ?? catalogSource, sf = opts?.sortField ?? catSortField, catKeys = opts?.categoryKeys ?? catSelectedCatKeys;
		const append = Boolean(opts?.append), mf = opts?.mpiFiltersOverride ?? mpiFilters;
		const useMpi = k === "modpacks" && (src === "modpackindex" || hasActiveMpiOnlyFilters(mf));

		if (append) setCatLoadingMore(true); else { setLoading(true); setCatalogEntries([]); }

		if (useMpi) {
			const nextPage = append ? catPaging.mpiPage + 1 : 1;
			const { sort, sortOrder } = mapSortToMpi(sf);
			const minM = Number(mf.minMods), maxM = Number(mf.maxMods);
			const platformParam = mf.platform !== "all" ? mf.platform : (src === "curseforge" || src === "modrinth" ? src : undefined);
			try {
				const res = await window.launcher.mpiSearchModpacks({
					query: q.trim() || undefined,
					includedMods: mf.includedMods.length ? mf.includedMods.map(m => m.id) : undefined,
					excludedMods: mf.excludedMods.length ? mf.excludedMods.map(m => m.id) : undefined,
					authorIds: mf.selectedAuthors.length ? mf.selectedAuthors.map(a => a.id) : undefined,
					authorQuery: mf.authorQuery.trim() || undefined,
					mcVersion: v.trim() || undefined,
					tags: mf.tags.length ? mf.tags : undefined,
					platform: platformParam,
					minMods: mf.minMods.trim() && Number.isFinite(minM) ? Math.max(0, Math.floor(minM)) : undefined,
					maxMods: mf.maxMods.trim() && Number.isFinite(maxM) ? Math.max(0, Math.floor(maxM)) : undefined,
					sort, sortOrder, limit: 24, page: nextPage
				});
				if (seq !== catSearchSeqRef.current) return;
				const cfMap = new Map<number, any>();
				for (const p of res.cfProjects || []) if (p?.id) cfMap.set(Number(p.id), p);
				const mrMap = new Map<string, any>();
				for (const p of res.mrProjects || []) { if (p?.id) mrMap.set(String(p.id), p); if (p?.slug) mrMap.set(String(p.slug), p); }
				const batch = (res.items || []).map(item => normalizeMpiEntry(item, cfMap, mrMap));
				setMpiFinderUrl(res.finderUrl || buildMpiFinderUrl(mf, q, v));
				setCatPaging({ cfOffset: 0, mrOffset: 0, cfTotal: 0, mrTotal: 0, cfLoaded: 0, mrLoaded: 0, mpiPage: nextPage, mpiHasMore: Boolean(res.hasMore) });
				setCatTotalCount(Number(res.total || batch.length));
				setCatalogEntries(prev => dedupeCatalogEntries(append ? [...prev, ...batch] : batch, preferredSource, true));
			} catch (e: any) {
				if (seq === catSearchSeqRef.current) triggerError(e.message || tr("catalog.searchFailed"));
			} finally {
				if (seq === catSearchSeqRef.current) { setLoading(false); setCatLoadingMore(false); }
			}
			return;
		}

		const step = src === "all" ? 16 : 24, selectedCats = catCategories.filter(c => catKeys.includes(c.key));
		const cfCatIds = selectedCats.flatMap(c => c.cfIds), mrCatIds = selectedCats.flatMap(c => c.mrIds);
		const nextCfOffset = append ? catPaging.cfOffset + step : 0, nextMrOffset = append ? catPaging.mrOffset + step : 0;
		const wantCf = src !== "modrinth" && src !== "modpackindex" && hasKey && (catKeys.length === 0 || cfCatIds.length > 0) && (!append || catPaging.cfLoaded < catPaging.cfTotal);
		const wantMr = src !== "curseforge" && src !== "modpackindex" && (catKeys.length === 0 || mrCatIds.length > 0) && (!append || catPaging.mrLoaded < catPaging.mrTotal);
		const classId = tabs.find(t => t.id === k)?.cfClassId || 6;
		const effQuery = [q.trim(), mf.authorQuery.trim()].filter(Boolean).join(" ").trim() || q;
		try {
			const [cfRes, mrRes] = await Promise.allSettled([
				wantCf ? window.launcher.searchCurseForge({ query: effQuery, classId, gameVersion: v.trim() || undefined, modLoader: (k === "mods" || k === "modpacks") && ld ? ld : undefined, categoryIds: cfCatIds, sortField: sf, pageSize: step, index: nextCfOffset }) : Promise.resolve(null),
				wantMr ? window.launcher.searchModrinth({ query: effQuery, projectType: kindToMrType(k), gameVersion: v.trim() || undefined, modLoader: (k === "mods" || k === "modpacks") && ld ? ld : undefined, categories: mrCatIds, sort: mapSortToModrinth(sf), limit: step, offset: nextMrOffset }) : Promise.resolve(null)
			]);
			if (seq !== catSearchSeqRef.current) return;
			const cfOk = cfRes.status === "fulfilled" && cfRes.value, mrOk = mrRes.status === "fulfilled" && mrRes.value;
			if (!cfOk && !mrOk && (wantCf || wantMr)) throw new Error((cfRes.status === "rejected" && cfRes.reason?.message) || (mrRes.status === "rejected" && mrRes.reason?.message) || tr("catalog.searchFailed"));
			const newCf = cfOk && Array.isArray(cfRes.value.data) ? cfRes.value.data.map(normalizeCfEntry) : [];
			const newMr = mrOk && Array.isArray(mrRes.value.hits) ? mrRes.value.hits.map(normalizeMrEntry) : [];
			const mergedBatch = mergeCatalogEntries(newCf, newMr, sf, q);
			const cfLoaded = (append ? catPaging.cfLoaded : 0) + newCf.length, mrLoaded = (append ? catPaging.mrLoaded : 0) + newMr.length;
			let cfTotal = cfOk ? Number(cfRes.value?.pagination?.totalCount || newCf.length) : append ? catPaging.cfTotal : 0;
			let mrTotal = mrOk ? Number(mrRes.value?.total_hits || newMr.length) : append ? catPaging.mrTotal : 0;
			if (wantCf && cfOk && newCf.length === 0) cfTotal = cfLoaded;
			if (wantMr && mrOk && newMr.length === 0) mrTotal = mrLoaded;
			setCatPaging({ cfOffset: nextCfOffset, mrOffset: nextMrOffset, cfTotal, mrTotal, cfLoaded, mrLoaded, mpiPage: 1, mpiHasMore: false });
			setCatTotalCount(cfTotal + mrTotal);
			setCatalogEntries(prev => dedupeCatalogEntries(append ? [...prev, ...mergedBatch] : mergedBatch, preferredSource, src === "all"));
		} catch (e: any) { if (seq === catSearchSeqRef.current) triggerError(e.message || tr("catalog.searchFailed")); }
		finally { if (seq === catSearchSeqRef.current) { setLoading(false); setCatLoadingMore(false); } }
	}

	async function openModrinthProject(mrItem: any) {
		const idOrSlug = typeof mrItem === "string" ? mrItem : mrItem.project_id || mrItem.slug || mrItem.id;
		setSelectedMr(typeof mrItem === "string" ? { project_id: mrItem, title: mrItem } : mrItem);
		setMrDetails(null); setInstallResult(null); setMrDetailTab("description"); setMrVersionsLimit(40); setMrLoading(true);
		try { setMrDetails(await window.launcher.getModrinthDetails(idOrSlug)); }
		catch (e: any) { triggerError(e.message || tr("catalog.loadFailed")); }
		finally { setMrLoading(false); }
	}

	async function openFiles(item: Item) {
		setSelected(item); setFiles([]); setDetails(null); setInstallResult(null); setDetailTab("description");
		setDetailLoading(true); setFilesLoading(true); setFilesIndex(0); setFilesHasMore(false);
		const [detailResult, fileResult] = await Promise.allSettled([window.launcher.getCurseForgeDetails(item.id), window.launcher.getCurseForgeFiles({ modId: item.id, index: 0, pageSize: 50 })]);
		if (detailResult.status === "fulfilled") setDetails(detailResult.value.data || null); else triggerError(detailResult.reason?.message || tr("catalog.loadFailed"));
		if (fileResult.status === "fulfilled") { setFiles(fileResult.value.data || []); setFilesHasMore((fileResult.value.data || []).length === 50); } else triggerError(fileResult.reason?.message || tr("catalog.loadFailed"));
		setDetailLoading(false); setFilesLoading(false);
	}

	async function loadMoreFiles() {
		if (!selected || filesLoading || !filesHasMore) return; const next = filesIndex + 50; setFilesLoading(true);
		try { const nf = (await window.launcher.getCurseForgeFiles({ modId: selected.id, index: next, pageSize: 50 })).data || []; setFiles(old => [...old, ...nf]); setFilesIndex(next); setFilesHasMore(nf.length === 50); }
		catch (e: any) { triggerError(e.message || tr("catalog.loadFailed")); } finally { setFilesLoading(false); }
	}

	const resolvedCfClassId = details?.classId ?? selected?.classId;
	const resolvedCfKind: Kind = resolvedCfClassId === 4471 ? "modpacks" : resolvedCfClassId === 12 ? "resourcepacks" : resolvedCfClassId === 6552 ? "shaders" : resolvedCfClassId === 6 ? "mods" : addContentOpen ? acKind : page === "catalog" ? kind : "mods";
	const isModpackProject = resolvedCfKind === "modpacks";

	async function download(file: any) {
		if (!selected) return; const itemKey = `cf-dl:${selected.id}:${file.id}`; if (isKeyRunning(itemKey)) return; const taskId = createTaskId();
		addTask({ id: taskId, itemKey, title: selected.name, subtitle: file.displayName || file.fileName, kind: "file", status: "running", stage: "download", message: tr("detail.downloading") });
		try { const r = await window.launcher.downloadCurseForgeFile({ taskId, url: file.downloadUrl || undefined, modId: selected.id, fileId: file.id, fileName: file.fileName, projectName: selected.name, kind: resolvedCfKind }); patchTask(taskId, { status: "done", stage: "done", message: tr("detail.savedNamed", { name: r.fileName }), finishedAt: Date.now() }); triggerNotice(r.provider === "modrinth" ? tr("detail.savedRescued", { path: r.path }) : tr("detail.savedFile", { path: r.path })); }
		catch (e: any) { if (isCancelErr(e)) { patchTask(taskId, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() }); return; } patchTask(taskId, { status: "error", stage: "error", message: e.message || tr("downloads.downloadError"), error: e.message, finishedAt: Date.now() }); triggerError(e.message || tr("downloads.downloadError")); }
	}

	async function installFileIntoInstance(file: any) {
		const activeTargetId = addContentOpen && profileInstance ? profileInstance.id : targetInstanceId;
		const activeKind: "mods" | "resourcepacks" | "shaders" = resolvedCfKind === "resourcepacks" ? "resourcepacks" : resolvedCfKind === "shaders" ? "shaders" : "mods";
		if (!activeTargetId || !selected) return; const itemKey = `cf-inst:${activeTargetId}:${selected.id}:${file.id}`; if (isKeyRunning(itemKey)) return;
		const targetInst = instances.find(x => x.id === activeTargetId), taskId = createTaskId();
		addTask({ id: taskId, itemKey, title: details?.name || selected.name, subtitle: tr("detail.subtitleIn", { name: targetInst?.meta?.name || activeTargetId }), kind: "content", status: "running", stage: "download", message: tr("detail.installing2") });
		try {
			const r = await window.launcher.installToInstance({ taskId, url: file.downloadUrl || undefined, modId: selected.id, fileId: file.id, fileName: file.fileName, instanceId: activeTargetId, kind: activeKind, modMeta: activeKind === "mods" ? { modId: selected.id, fileId: file.id, modName: details?.name || selected.name, author: details?.authors?.[0]?.name || selected.authors?.[0]?.name, summary: details?.summary || selected.summary, logoUrl: details?.logo?.url || selected.logo?.url, websiteUrl: details?.links?.websiteUrl, displayName: file.displayName || file.fileName, fileDate: file.fileDate } : undefined });
			await refreshInstances(); if (activeProfileIdRef.current === activeTargetId) await loadProfileContent(activeTargetId, true);
			patchTask(taskId, { status: "done", stage: "done", message: tr("detail.installedTo", { name: r.fileName }), finishedAt: Date.now(), instanceId: activeTargetId });
			triggerNotice(r.provider === "modrinth" ? tr("detail.installedRescued", { name: r.fileName }) : tr("detail.installedTo", { name: r.fileName }));
		} catch (e: any) { if (isCancelErr(e)) { patchTask(taskId, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() }); return; } patchTask(taskId, { status: "error", stage: "error", message: e.message || tr("detail.installFailed"), error: e.message, finishedAt: Date.now() }); triggerError(e.message || tr("detail.installFailed")); }
	}

	async function handleCardDownload(item: Item, targetKind: string, gameVer?: string) {
		const itemKey = `card-cf-dl:${item.id}`; if (isKeyRunning(itemKey)) return; const taskId = createTaskId();
		addTask({ id: taskId, itemKey, title: item.name, subtitle: tr("detail.downloadingLatest"), kind: "file", status: "running", stage: "download", message: tr("detail.downloading") });
		try { const r = await window.launcher.downloadLatestCurseForgeFile({ taskId, projectId: item.id, projectName: item.name, kind: targetKind, gameVersion: gameVer || undefined }); patchTask(taskId, { status: "done", stage: "done", message: tr("detail.savedNamed", { name: r.fileName }), finishedAt: Date.now() }); triggerNotice(r.provider === "modrinth" ? tr("detail.savedRescued", { path: r.path }) : tr("detail.savedFile", { path: r.path })); }
		catch (e: any) { if (isCancelErr(e)) { patchTask(taskId, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() }); return; } patchTask(taskId, { status: "error", stage: "error", message: e.message || tr("detail.downloadFailed"), error: e.message, finishedAt: Date.now() }); triggerError(e.message || tr("detail.downloadFailed")); }
	}

	async function handleMrCardDownload(mrItem: any, targetKind: Kind | "mods" | "resourcepacks" | "shaders", gameVer?: string) {
		const pid = mrItem.project_id || mrItem.id, itemKey = `card-mr-dl:${pid}`; if (isKeyRunning(itemKey)) return; const taskId = createTaskId();
		addTask({ id: taskId, itemKey, title: mrItem.title || mrItem.slug || pid, subtitle: tr("detail.downloadingMr2"), kind: "file", status: "running", stage: "download", message: tr("detail.downloading") });
		try { const r = await window.launcher.downloadLatestModrinth({ taskId, projectId: pid, projectName: mrItem.title || mrItem.slug || pid, projectType: kindToMrType(targetKind), gameVersion: gameVer || undefined }); patchTask(taskId, { status: "done", stage: "done", message: tr("detail.savedNamed", { name: r.fileName }), finishedAt: Date.now() }); triggerNotice(tr("detail.savedMr", { path: r.path })); }
		catch (e: any) { if (isCancelErr(e)) { patchTask(taskId, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() }); return; } patchTask(taskId, { status: "error", stage: "error", message: e.message || tr("detail.downloadMrFailed"), error: e.message, finishedAt: Date.now() }); triggerError(e.message || tr("detail.downloadMrFailed")); }
	}

	async function handleCardInstallToSelectedProfile(item: Item, targetKind: "mods" | "resourcepacks" | "shaders") {
		if (!targetInstanceId) return; const itemKey = `card-cf-inst:${targetInstanceId}:${item.id}`; if (isKeyRunning(itemKey)) return;
		const targetInst = instances.find(x => x.id === targetInstanceId), profName = targetInst?.meta?.name || targetInst?.name || targetInstanceId, taskId = createTaskId();
		addTask({ id: taskId, itemKey, title: item.name, subtitle: tr("detail.subtitleIn", { name: profName }), kind: "content", status: "running", stage: "download", message: tr("detail.installingProfile") });
		try { const r = await window.launcher.installProjectToProfile({ taskId, instanceId: targetInstanceId, projectId: item.id, kind: targetKind, mcVersion: targetInst?.meta?.minecraftVersion, modLoader: targetInst?.runtimeStatus?.loaderType }); await refreshInstances(); if (activeProfileIdRef.current === targetInstanceId) await loadProfileContent(targetInstanceId, true); patchTask(taskId, { status: "done", stage: "done", message: tr("detail.installedTo", { name: r.displayName || r.fileName }), finishedAt: Date.now(), instanceId: targetInstanceId }); triggerNotice(r.provider === "modrinth" ? tr("detail.installedMrNamed", { profile: profName, name: r.displayName || r.fileName }) : tr("detail.installedToNamed", { profile: profName, name: r.displayName || r.fileName })); }
		catch (e: any) { if (isCancelErr(e)) { patchTask(taskId, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() }); return; } patchTask(taskId, { status: "error", stage: "error", message: e.message || tr("detail.installFailed"), error: e.message, finishedAt: Date.now() }); triggerError(e.message || tr("detail.installFailed")); }
	}

	async function handleMrCardInstallToSelectedProfile(mrItem: any, targetKind: "mods" | "resourcepacks" | "shaders") {
		const pid = mrItem.project_id || mrItem.id; if (!targetInstanceId) return; const itemKey = `card-mr-inst:${targetInstanceId}:${pid}`; if (isKeyRunning(itemKey)) return;
		const targetInst = instances.find(x => x.id === targetInstanceId), profName = targetInst?.meta?.name || targetInst?.name || targetInstanceId, taskId = createTaskId();
		addTask({ id: taskId, itemKey, title: mrItem.title || pid, subtitle: tr("detail.installingMrProfile", { name: profName }), kind: "content", status: "running", stage: "download", message: tr("detail.installingProfile") });
		try { const r = await window.launcher.installModrinthToProfile({ taskId, instanceId: targetInstanceId, projectId: pid, kind: targetKind, mcVersion: targetInst?.meta?.minecraftVersion, modLoader: targetInst?.runtimeStatus?.loaderType }); await refreshInstances(); if (activeProfileIdRef.current === targetInstanceId) await loadProfileContent(targetInstanceId, true); patchTask(taskId, { status: "done", stage: "done", message: tr("detail.installedTo", { name: r.displayName }), finishedAt: Date.now(), instanceId: targetInstanceId }); triggerNotice(tr("detail.installedMrNamed", { profile: profName, name: r.displayName })); }
		catch (e: any) { if (isCancelErr(e)) { patchTask(taskId, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() }); return; } patchTask(taskId, { status: "error", stage: "error", message: e.message || tr("detail.installMrFailed"), error: e.message, finishedAt: Date.now() }); triggerError(e.message || tr("detail.installMrFailed")); }
	}

	async function handleImportModpack() {
		if (importingZip) return; setImportingZip(true); let picked: { filePath: string; fileName: string } | null = null;
		try { picked = await window.launcher.pickModpackFile(); } catch (e: any) { triggerError(e.message || tr("detail.importPickFailed")); } finally { setImportingZip(false); }
		if (!picked) return; const itemKey = `modpack:${picked.filePath}`; if (isKeyRunning(itemKey)) return;
		const taskId = createTaskId(), isMrpack = picked.fileName.toLowerCase().endsWith(".mrpack");
		addTask({ id: taskId, itemKey, title: picked.fileName.replace(/\.(zip|mrpack)$/i, ""), subtitle: isMrpack ? tr("downloads.importMr") : tr("downloads.importCf"), kind: "modpack", status: "running", stage: "manifest", message: isMrpack ? tr("downloads.manifestMr") : tr("downloads.manifestCf") });
		triggerNotice(tr("detail.importStarted", { name: picked.fileName }));
		try {
			const res = await window.launcher.importModpack({ taskId, filePath: picked.filePath });
			patchTask(taskId, { status: "done", stage: "done", message: tr("detail.taskDone", { a: res.meta.modsInstalled, b: res.meta.modsTotal }), completed: res.meta.modsTotal, total: res.meta.modsTotal, finishedAt: Date.now(), instanceId: res.meta.id });
			await refreshInstances(); const rescued = res.meta.modrinthRescuedFiles?.length ? tr("detail.rescuedNote", { n: res.meta.modrinthRescuedFiles.length }) : "";
			if (res.meta.status === "partial") toast.warning(tr("detail.importPartialTitle"), tr("detail.importPartial", { name: res.meta.name, a: res.meta.modsInstalled, b: res.meta.modsTotal, rescued }));
			else triggerNotice(tr("detail.importDone", { name: res.meta.name, n: res.meta.modsInstalled, rescued }));
		} catch (e: any) { if (isCancelErr(e)) { patchTask(taskId, { status: "cancelled", stage: "cancelled", message: tr("detail.importCancelled"), finishedAt: Date.now() }); return; } patchTask(taskId, { status: "error", stage: "error", message: e.message || tr("detail.importFailed"), error: e.message, finishedAt: Date.now() }); triggerError(e.message || tr("detail.importFailed")); }
	}

	async function startCurseForgeModpackBackground(project: { id: number; name: string; logoUrl?: string; websiteUrl?: string; summary?: string; description?: string }, file: any) {
		const itemKey = `cf-pack:${project.id}:${file.id}`; if (isKeyRunning(itemKey)) return; const taskId = createTaskId();
		addTask({ id: taskId, itemKey, title: project.name, subtitle: tr("downloads.packSubtitle", { name: file.displayName || file.fileName }), kind: "modpack", status: "running", stage: "start", message: tr("detail.preparing") });
		setInstallResult(null); triggerNotice(tr("detail.packStarted", { name: project.name }));
		try {
			const res = await window.launcher.installCurseForgeModpack({ taskId, projectId: project.id, fileId: file.id, projectName: project.name, fileName: file.fileName, downloadUrl: file.downloadUrl || undefined, logoUrl: project.logoUrl, websiteUrl: project.websiteUrl, summary: project.summary, description: project.description });
			patchTask(taskId, { status: "done", stage: "done", message: tr("detail.taskDone", { a: res.meta.modsInstalled, b: res.meta.modsTotal }), completed: res.meta.modsTotal, total: res.meta.modsTotal, finishedAt: Date.now(), instanceId: res.meta.id });
			setInstallResult(res); await refreshInstances(); const rescued = res.meta.modrinthRescuedFiles?.length ? tr("detail.rescuedNote", { n: res.meta.modrinthRescuedFiles.length }) : "";
			triggerNotice(res.meta.restrictedFiles.length > 0 || res.meta.failedFiles.length > 0 ? tr("detail.packPartial", { name: res.meta.name, a: res.meta.modsInstalled, b: res.meta.modsTotal, rescued }) : tr("detail.packReady", { name: res.meta.name, n: res.meta.modsInstalled, rescued }));
		} catch (e: any) { if (isCancelErr(e)) { patchTask(taskId, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() }); return; } patchTask(taskId, { status: "error", stage: "error", message: e.message || tr("detail.packFailed"), error: e.message, finishedAt: Date.now() }); triggerError(e.message || tr("detail.packFailed")); }
	}

	async function startModrinthModpackBackground(projectId: string, title: string, versionId?: string) {
		const itemKey = `mr-pack:${projectId}:${versionId || "latest"}`; if (isKeyRunning(itemKey)) return; const taskId = createTaskId();
		addTask({ id: taskId, itemKey, title, subtitle: tr("downloads.packMrSubtitle"), kind: "modpack", status: "running", stage: "start", message: tr("detail.fetchingMr") });
		triggerNotice(tr("detail.packStarted", { name: title }));
		try {
			const res = await window.launcher.installModrinthModpack({ taskId, projectId, versionId });
			patchTask(taskId, { status: "done", stage: "done", message: tr("detail.taskDoneMr", { n: res.meta.modsInstalled }), completed: res.meta.modsTotal, total: res.meta.modsTotal, finishedAt: Date.now(), instanceId: res.meta.id });
			await refreshInstances(); triggerNotice(tr("detail.packMrReady", { name: res.meta.name, n: res.meta.modsInstalled }));
		} catch (e: any) { if (isCancelErr(e)) { patchTask(taskId, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() }); return; } patchTask(taskId, { status: "error", stage: "error", message: e.message || tr("detail.packMrFailed"), error: e.message, finishedAt: Date.now() }); triggerError(e.message || tr("detail.packMrFailed")); }
	}

	async function handleCardInstallModpack(item: Item) {
		if (isKeyRunning(`cf-pack-prep:${item.id}`) || tasks.some(t => t.status === "running" && t.itemKey?.startsWith(`cf-pack:${item.id}:`))) return;
		try {
			const [detailRes, filesRes] = await Promise.allSettled([window.launcher.getCurseForgeDetails(item.id), window.launcher.getCurseForgeFiles({ modId: item.id, index: 0, pageSize: 15 })]);
			const fullDet = detailRes.status === "fulfilled" ? detailRes.value?.data : null, list: any[] = filesRes.status === "fulfilled" ? filesRes.value?.data || [] : [];
			const matching = (version && list.find(f => Array.isArray(f.gameVersions) && f.gameVersions.includes(version))) || list[0];
			if (!matching) throw new Error(tr("detail.noPackFile"));
			await startCurseForgeModpackBackground({ id: item.id, name: fullDet?.name || item.name, logoUrl: fullDet?.logo?.url || item.logo?.url, websiteUrl: fullDet?.links?.websiteUrl, summary: fullDet?.summary || item.summary, description: fullDet?.description }, matching);
		} catch (e: any) { triggerError(e.message || tr("detail.packStartFailed")); }
	}
	async function handleMrCardInstallModpack(mrItem: any) { const pid = mrItem.project_id || mrItem.id; await startModrinthModpackBackground(pid, mrItem.title || mrItem.slug || pid); }
	async function installModpack(file: any) { if (!selected) return; await startCurseForgeModpackBackground({ id: selected.id, name: details?.name || selected.name, logoUrl: details?.logo?.thumbnailUrl || details?.logo?.url || selected.logo?.url, websiteUrl: details?.links?.websiteUrl, summary: details?.summary || selected.summary, description: details?.description || undefined }, file); }
	async function openFolder(id: string, sub?: "mods" | "resourcepacks" | "shaderpacks") { try { await window.launcher.openInstanceFolder({ id, sub }); } catch (e: any) { triggerError(e.message || tr("profiles.openFolderFailed")); } }

	async function applyLauncherPaths() { if (!pathDataDir.trim() || !pathInstancesDir.trim() || pathsBusy) return; setPathsBusy(true); try { await window.launcher.setPaths({ dataDir: pathDataDir.trim(), instancesDir: pathInstancesDir.trim(), moveExisting: moveExistingPaths }); await Promise.all([refreshStorageStats(), refreshInstances(), refreshRuntimeData()]); triggerNotice(tr("toast.pathsUpdated")); } catch (e: any) { triggerError(e.message || tr("toast.pathsFailed")); } finally { setPathsBusy(false); } }
	async function handleResetPaths() { if (pathsBusy) return; setPathsBusy(true); try { await window.launcher.resetPaths(); await Promise.all([refreshStorageStats(), refreshInstances(), refreshRuntimeData()]); triggerNotice(tr("toast.pathsReset")); } catch (e: any) { triggerError(e.message || tr("toast.pathsResetFailed")); } finally { setPathsBusy(false); } }

	function navigateSidebar(target: Page) { setInstMenu(null); closeAddContent(false); closeCfModal(); closeMrModal(); if (target !== "catalog") { setCatalogEntries([]); setCatTotalCount(0); } if (target !== "profile") { setActiveProfileId(null); setProfileInstance(null); setProfileMods([]); setProfileResourcepacks([]); setProfileShaderpacks([]); } setPage(target); }
	function openCatalog(targetKind: Kind = kind) {
		const nextSrc = targetKind !== "modpacks" && catalogSource === "modpackindex" ? "all" : catalogSource;
		setAddContentOpen(false); closeCatMenus(); setKind(targetKind); if (nextSrc !== catalogSource) setCatalogSource(nextSrc);
		setPage("catalog"); setSelected(null); setSelectedMr(null); setCatSelectedCatKeys([]);
		void searchCatalog({ kind: targetKind, source: nextSrc, categoryKeys: [], append: false });
	}

	const trayNavigateRef = useRef<(target: "instances" | "catalog" | "settings") => void>(() => {});
	trayNavigateRef.current = target => {
		setDlDrawerOpen(false);
		setLightbox(null);
		setMpiModsModal(null);
		setCreateOpen(false);
		if (target === "settings") {
			closeCfModal();
			closeMrModal();
			setSettingsTab("general");
			setSettingsOpen(true);
			void refreshRuntimeData();
		} else if (target === "instances") {
			setSettingsOpen(false);
			navigateSidebar("instances");
			void refreshInstances();
		} else if (target === "catalog") {
			setSettingsOpen(false);
			openCatalog(kind);
		}
	};

	const fmt = (n: number) => n >= 1e6 ? tr("units.million", { n: (n / 1e6).toFixed(1) }) : n >= 1e3 ? tr("units.thousand", { n: (n / 1e3).toFixed(1) }) : String(n || 0);
	const fmtSize = (b: number) => (b >= 1024 * 1024 * 1024 ? `${(b / 1024 / 1024 / 1024).toFixed(2)} GB` : b >= 1024 * 1024 ? `${(b / 1024 / 1024).toFixed(1)} MB` : `${Math.max(1, Math.round(b / 1024))} KB`);
	const activeKindTab = tabs.find(t => t.id === kind) || tabs[0], tileSizeLabel = catTileSize < 174 ? "S" : catTileSize > 218 ? "L" : "M";
	const activeAccount = accountsState.active, sidebarAccountName = activeAccount?.username || playerName;
	const sidebarAccountSub = activeAccount ? tr(PROVIDER_LABEL_KEY[activeAccount.provider]) : tr(PROVIDER_LABEL_KEY[accountMode]);
	const sidebarSkinUrl = activeSkin?.skinDataUrl || activeSkin?.skinUrl, sidebarSkinModel = activeSkin?.model || "classic";
	const activeModalPackTask = selected ? tasks.find(t => t.status === "running" && t.itemKey?.startsWith(`cf-pack:${selected.id}:`)) : selectedMr ? tasks.find(t => t.status === "running" && t.itemKey?.startsWith(`mr-pack:${selectedMr.project_id || selectedMr.id}:`)) : undefined;
	const mpiFilterBadgeCount = (kind === "modpacks" ? mpiFilters.includedMods.length + mpiFilters.excludedMods.length + mpiFilters.selectedAuthors.length + mpiFilters.tags.length + (mpiFilters.platform !== "all" ? 1 : 0) + (mpiFilters.minMods.trim() ? 1 : 0) + (mpiFilters.maxMods.trim() ? 1 : 0) + (mpiFilters.authorQuery.trim() ? 1 : 0) : 0);

	const catSourceOptions: CatalogSourceFilter[] = kind === "modpacks" ? ["all", "curseforge", "modrinth", "modpackindex"] : ["all", "curseforge", "modrinth"];

	return (
		<div className="app-shell" data-anim={animationsMode} data-sidebar={sidebarCollapsed ? "collapsed" : "expanded"} data-ambient={animationsMode === "full" && ambientOrbits ? "on" : "off"} style={{ ["--anim-scale" as any]: animationSpeed === "slow" ? 1.45 : animationSpeed === "fast" ? 0.6 : 1 }}>
			<aside className="sidebar" id="app-sidebar">
				<div className="brand">
					<div className="brand-mark"><FractalLogo /></div>
					<div className="brand-text"><b>FRACTAL</b><span>INTERACTIVE</span></div>
					<button type="button" className="sidebar-collapse-btn" aria-label={sidebarCollapsed ? tr("nav.expand") : tr("nav.collapse")} aria-expanded={!sidebarCollapsed} aria-controls="app-sidebar" data-tip={sidebarCollapsed ? tr("nav.expandHint") : tr("nav.collapseHint")} title={sidebarCollapsed ? undefined : tr("nav.collapseHint")} onClick={toggleSidebar}>
						{sidebarCollapsed ? <PanelLeftOpen size={16} /> : <PanelLeftClose size={16} />}
					</button>
				</div>
				<button className={`nav-item ${page === "home" ? "active" : ""}`} aria-label={tr("nav.home")} data-tip={tr("nav.home")} onClick={() => navigateSidebar("home")}><Gamepad2 /><span className="nav-label">{tr("nav.home")}</span></button>
				<button className={`nav-item ${page === "instances" || page === "profile" ? "active" : ""}`} aria-label={tr("nav.profiles")} data-tip={tr("nav.profiles")} onClick={() => { navigateSidebar("instances"); refreshInstances(); }}><Layers /><span className="nav-label">{tr("nav.profiles")}</span></button>
				<button className={`nav-item ${page === "catalog" ? "active" : ""}`} aria-label={tr("nav.catalog")} data-tip={tr("nav.catalog")} onClick={() => openCatalog(kind)}><Compass /><span className="nav-label">{tr("nav.catalog")}</span></button>
				<div className="sidebar-bottom">
					<div ref={sidebarAccRef} className={`status-card clickable ${sidebarAccOpen ? "menu-open" : ""}`} role="button" tabIndex={0} aria-label={tr("nav.accounts")} aria-haspopup="menu" aria-expanded={sidebarAccOpen} data-tip={`${sidebarAccountName} · ${sidebarAccountSub}`} title={sidebarCollapsed ? undefined : tr("nav.accounts")} onClick={() => setSidebarAccOpen(v => !v)} onKeyDown={e => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); setSidebarAccOpen(v => !v); } }}>
						<SkinCanvas skinUrl={sidebarSkinUrl} model={sidebarSkinModel} headOnly size={0.95} />
						<div className="status-card-text"><b>{sidebarAccountName}</b><span>{sidebarAccountSub}{accountsState.accounts.length > 1 ? ` · +${accountsState.accounts.length - 1}` : ""}</span></div>
						{sidebarAccOpen ? <ChevronDown size={15} className="status-card-chev open" /> : <ChevronUp size={15} className="status-card-chev" />}
					</div>
					<button className="nav-item" aria-label={tr("nav.settings")} data-tip={tr("nav.settings")} onClick={() => { setSettingsTab("general"); setSettingsOpen(true); refreshRuntimeData(); }}><Settings /><span className="nav-label">{tr("nav.settings")}</span></button>
					<div className="version" data-tip={tr("nav.version", { version: APP_VERSION_FULL })}><span className="version-full">{APP_VERSION_FULL}</span></div>
				</div>
			</aside>

			<main className="main">
				<header className="topbar">
					<div className="top-actions">
						{appUpdate?.available && (
							<div className={`update-pill ${appUpdate.critical ? "critical" : ""}`}>
								<Sparkles size={14} />{appUpdate.critical && <span className="update-pill-badge">{tr("update.important")}</span>}
								<span>{tr("update.available", { version: appUpdate.latestVersion })}</span>
								{appUpdate.downloadUrl ? <button type="button" className="primary" disabled={updatingApp} onClick={() => void handleInstallAppUpdate()}>{updatingApp ? tr("update.downloading") : tr("update.install")}</button> : <a href={appUpdate.htmlUrl} target="_blank" rel="noreferrer" className="primary">{tr("update.downloadGitHub")}</a>}
								{!appUpdate.critical && <button type="button" className="icon-btn" onClick={snoozeUpdate} title={tr("update.laterHint")}><X size={13} /></button>}
							</div>
						)}
						<button className={`dl-trigger ${runningTasks.length > 0 ? "active" : ""} ${tasks.some(t => t.status === "error") ? "has-errors" : ""}`} onClick={() => setDlDrawerOpen(v => !v)} title={tr("downloads.triggerTitle")}>
							{runningTasks.length > 0 ? <div className="spinner-sm" /> : <Download size={15} />}
							<span>{runningTasks.length > 0 ? tr("downloads.triggerActive", { n: runningTasks.length }) : tr("downloads.trigger")}</span>
							{tasks.length > 0 && <span className="dl-badge">{runningTasks.length > 0 ? `${avgTaskProgress}%` : tasks.length}</span>}
							{runningTasks.length > 0 && <div className="dl-mini-bar"><div className="dl-mini-fill" style={{ width: `${avgTaskProgress}%` }} /></div>}
						</button>
						{dlDrawerOpen && (
							<div className="dl-drawer" onClick={e => e.stopPropagation()}>
								<div className="dl-drawer-head"><b>{tr("downloads.center", { n: runningTasks.length })}</b><div className="dl-drawer-actions">{tasks.some(t => t.status !== "running") && <button className="text-btn" onClick={() => setTasks(prev => prev.filter(t => t.status === "running"))}>{tr("downloads.clearDone")}</button>}<button className="icon-btn" style={{ width: 28, height: 28 }} title={tr("common.close")} onClick={() => setDlDrawerOpen(false)}><X size={14} /></button></div></div>
								<div className="dl-drawer-list">
									{tasks.length === 0 ? <div className="dl-empty"><Download size={22} /><span>{tr("downloads.empty")}</span></div> : tasks.map(t => {
										const pct = typeof t.total === "number" && t.total > 0 ? Math.min(100, Math.round(((t.completed || 0) / t.total) * 100)) : undefined;
										return (
											<div className={`dl-item ${t.status}`} key={t.id}>
												<div className="dl-item-top">
													<div className="dl-item-title">{t.status === "running" ? <div className="spinner-sm" /> : t.status === "done" ? <CheckCircle2 size={14} className="ok-icon" /> : t.status === "cancelled" ? <X size={14} className="muted-icon" /> : <AlertTriangle size={14} className="warn-icon" />}<span>{t.title}</span></div>
													{t.status === "running" && t.kind !== "runtime" ? <button className="ac-lock-btn" title={tr("downloads.cancel")} onClick={() => handleCancelTask(t)}><X size={13} /></button> : t.status !== "running" ? <button className="ac-lock-btn" title={tr("downloads.dismiss")} onClick={() => setTasks(prev => prev.filter(x => x.id !== t.id))}><X size={13} /></button> : null}
												</div>
												<div className="dl-item-sub">{t.subtitle}</div>
												<div className="dl-item-msg"><span>{t.message}</span>{pct !== undefined && t.status === "running" && <b>{pct}%</b>}</div>
												{t.status === "running" && <div className="progress-track" style={{ marginTop: 2 }}><div className={`progress-fill ${pct !== undefined ? "" : "indeterminate"}`} style={{ width: pct !== undefined ? `${pct}%` : "40%" }} /></div>}
												{t.status === "done" && t.instanceId && <div className="dl-item-foot"><button className="text-btn" onClick={() => { const found = instances.find(x => x.id === t.instanceId); setDlDrawerOpen(false); if (found) openProfilePage(found); else { navigateSidebar("instances"); refreshInstances(); } }}>{tr("profiles.open")} <ChevronRight size={12} /></button></div>}
											</div>
										);
									})}
								</div>
							</div>
						)}
					</div>
				</header>

				<div className={`content ${page === "profile" || page === "catalog" ? "content-full" : ""}`}>
					{page === "home" && (
						<div className="page-anim" key="page-home">
							<section className="hero">
								<div className="hero-copy">
									<h1>{tr("home.title1")}<br /><em>{tr("home.title2")}</em></h1>
									<p>{tr("home.lead")}</p>
									<div className="hero-buttons">
										<button className="primary" onClick={() => { navigateSidebar("instances"); refreshInstances(); }}>{tr("home.openProfiles")} <ChevronRight size={17} /></button>
										<button className="ghost-btn hero-ghost" onClick={openCreateModal}><Plus size={16} />{tr("home.createProfile")}</button>
										<button className="ghost-btn hero-ghost" onClick={() => openCatalog("modpacks")}>{tr("home.openCatalog")}</button>
									</div>
								</div>
								<FractalHeroArt />
							</section>
							<div className="section-head"><button className="text-btn" onClick={() => openCatalog("modpacks")}>{tr("home.openCatalog")} <ChevronRight size={16} /></button></div>
							<div className="quick-grid">
								{tabs.slice(0, 3).map((t, i) => (
									<button className="quick-card" key={t.id} onClick={() => openCatalog(t.id)}><div className="quick-icon"><t.icon size={22} /></div><div><b>{tr(t.labelKey)}</b><span>{tr(["home.quick.modpacks", "home.quick.mods", "home.quick.resourcepacks"][i])}</span></div><ChevronRight className="quick-arrow" /></button>
								))}
							</div>
						</div>
					)}

					{page === "instances" && (() => {
						const instTileLabel = instancesTileSize < 240 ? "S" : instancesTileSize > 300 ? "L" : "M";
						const activeSortLabel = tr(PROFILE_SORT_OPTIONS.find(o => o.id === instSortBy)?.labelKey || "sort.createdAt");
						return (
							<div className="page-anim" key="page-instances">
								<div className="page-heading page-heading-row">
									<div><h1>{tr("profiles.title")}</h1><p>{tr("profiles.lead")}</p></div>
									<div className="heading-actions">
										<div className="searchbox compact-search inst-search"><Search size={15} /><input ref={instSearchRef} value={instSearchFilter} onChange={e => setInstSearchFilter(e.target.value)} placeholder={tr("profiles.search")} aria-label={tr("profiles.search")} />{instSearchFilter ? <button type="button" className="search-clear" onClick={() => setInstSearchFilter("")} title={tr("common.clear")}><X size={13} /></button> : <span className="search-kbd">Ctrl K</span>}</div>
										<div className="inst-sort-group">
											<div className="cat-menu-anchor">
												<button type="button" className={`cat-tool-btn ${instSortMenuOpen ? "active" : ""}`} onClick={() => { const n = !instSortMenuOpen; closeCatMenus(); setInstSortMenuOpen(n); }}><span>{tr("sort.label")} <b>{activeSortLabel}</b></span><ChevronDown size={14} /></button>
												{instSortMenuOpen && <div className="cat-menu cat-sort-menu">{PROFILE_SORT_OPTIONS.map(opt => <button key={opt.id} type="button" className={instSortBy === opt.id ? "active" : ""} onClick={() => changeInstancesSort(opt.id)}><span>{tr(opt.labelKey)}</span>{instSortBy === opt.id && <Check size={14} />}</button>)}</div>}
											</div>
											<button type="button" className="cat-icon-tool-btn" title={instSortDir === "asc" ? tr("sort.asc") : tr("sort.desc")} onClick={toggleInstancesSortDir}>{instSortDir === "asc" ? <ArrowUp size={15} /> : <ArrowDown size={15} />}</button>
										</div>
										<div className="inst-view-tools">
											{instancesView === "tiles" && (
												<div className="cat-menu-anchor">
													<button type="button" className={`cat-size-badge-btn ${instTileSizeMenuOpen ? "active" : ""}`} title={tr("view.cardSize")} onClick={() => { const n = !instTileSizeMenuOpen; closeCatMenus(); setInstTileSizeMenuOpen(n); }}><span>{instTileLabel}</span></button>
													{instTileSizeMenuOpen && <div className="cat-menu cat-size-popover"><div className="cat-size-popover-head"><span>{tr("view.cardSize")}</span><b>{instTileLabel}</b></div><input className="cat-size-slider" type="range" min={200} max={360} step={4} value={instancesTileSize} onChange={e => changeInstancesTileSize(Number(e.target.value))} /><div className="cat-size-marks"><button type="button" onClick={() => changeInstancesTileSize(216)}>S</button><button type="button" onClick={() => changeInstancesTileSize(268)}>M</button><button type="button" onClick={() => changeInstancesTileSize(330)}>L</button></div></div>}
												</div>
											)}
											<div className="cat-menu-anchor">
												<button type="button" className={`cat-icon-tool-btn ${instViewMenuOpen ? "active" : ""}`} title={tr("view.label")} onClick={() => { const n = !instViewMenuOpen; closeCatMenus(); setInstViewMenuOpen(n); }}>{instancesView === "tiles" ? <LayoutGrid size={16} /> : instancesView === "table" ? <Table size={16} /> : <List size={16} />}</button>
												{instViewMenuOpen && <div className="cat-menu cat-view-menu"><button type="button" className={instancesView === "tiles" ? "active" : ""} onClick={() => changeInstancesView("tiles")}><span className="cat-menu-label"><LayoutGrid size={14} />{tr("view.tiles")}</span>{instancesView === "tiles" && <Check size={14} />}</button><button type="button" className={instancesView === "table" ? "active" : ""} onClick={() => changeInstancesView("table")}><span className="cat-menu-label"><Table size={14} />{tr("view.table")}</span>{instancesView === "table" && <Check size={14} />}</button><button type="button" className={instancesView === "list" ? "active" : ""} onClick={() => changeInstancesView("list")}><span className="cat-menu-label"><List size={14} />{tr("view.list")}</span>{instancesView === "list" && <Check size={14} />}</button></div>}
											</div>
										</div>
										<button className="ghost-btn" disabled={importingZip} onClick={handleImportModpack}><Download size={15} />{tr("profiles.import")}</button>
										<button className="primary" onClick={openCreateModal}><Plus size={16} />{tr("profiles.create")}</button>
									</div>
								</div>
								{(activeRuntimeTask || launchingIds.length > 0) && runtimeProgress && (
									<div className="install-banner runtime-banner"><div className="spinner" /><div className="install-banner-copy"><b>{tr("profiles.preparing")}</b><span>{runtimeProgress.message}</span><div className="progress-track"><div className={`progress-fill ${typeof runtimeProgress.total === "number" && runtimeProgress.total > 0 ? "" : "indeterminate"}`} style={{ width: typeof runtimeProgress.total === "number" && runtimeProgress.total > 0 ? `${Math.min(100, Math.round(((runtimeProgress.completed || 0) / runtimeProgress.total) * 100))}%` : "40%" }} /></div></div></div>
								)}
								{sortedInstances.length ? (
									instancesView === "tiles" ? (
										<div className="profile-grid" style={{ ["--inst-tile-min" as any]: `${instancesTileSize}px` }}>
											{sortedInstances.map(x => (
												<div className="profile-card clickable" key={x.id} onClick={() => openProfilePage(x)}>
													<div className="profile-card-cover">{x.iconDataUrl && <img className="profile-card-bg" src={x.iconDataUrl} alt="" decoding="async" />}<div className="profile-card-head"><div className="profile-card-logo">{x.iconDataUrl ? <img src={x.iconDataUrl} alt={x.name} decoding="async" /> : <Gamepad2 size={26} />}</div><div className="profile-card-badges">{x.running ? <span className="instance-status status-running">{tr("profiles.status.running")}</span> : x.meta ? <span className={`instance-status ${x.meta.status === "ready" ? "status-ready" : "status-partial"}`}>{x.meta.status === "ready" ? tr("profiles.status.ready") : tr("profiles.status.partial")}</span> : <span className="tag">{tr("profiles.status.local")}</span>}{x.meta && <span className="loader-pill loader-vanilla">MC {x.meta.minecraftVersion}</span>}</div></div></div>
													<div className="profile-card-body">
														<b className="profile-card-title">{x.meta?.name || x.name}</b>
														<span className="profile-card-sub">{x.meta ? `${x.runtimeStatus?.loaderType.toUpperCase() || "VANILLA"}${x.runtimeStatus?.loaderVersion ? ` ${x.runtimeStatus.loaderVersion}` : ""} · ${tr("profiles.modsCount", { n: x.meta.modsInstalled })} · ${x.meta.author || playerName}` : x.path}</span>
														<p className="profile-card-summary">{x.meta?.summary || tr("profiles.summaryFallback")}</p>
														<div className="profile-card-actions" onClick={e => e.stopPropagation()}>
															{x.running ? <button className="danger-btn profile-card-play" onClick={() => handleStopGame(x)}><Square size={14} />{tr("profiles.stop")}</button> : <button className="play-btn profile-card-play" disabled={launchingIds.includes(x.id)} onClick={() => handleLaunchGame(x)}><Play size={15} />{launchingIds.includes(x.id) ? tr("profiles.launching") : tr("profiles.play")}</button>}
															<button type="button" className={`ghost-btn profile-card-open-btn inst-kebab ${instMenu?.inst.id === x.id ? "active" : ""}`} title={tr("profiles.actions")} aria-haspopup="menu" aria-expanded={instMenu?.inst.id === x.id} onClick={e => { e.stopPropagation(); toggleInstMenu(x, e.currentTarget); }}><MoreVertical size={17} /></button>
														</div>
													</div>
												</div>
											))}
										</div>
									) : instancesView === "table" ? (
										<div className="cat-table-wrap">
											<table className="cat-table">
												<thead><tr><th><div className="cat-th-multi">{renderSortThBtn("name", "profiles.table.name")}<span className="cat-th-sep">/</span>{renderSortThBtn("author", "profiles.table.author")}</div></th><th>{tr("profiles.table.version")}</th><th>{renderSortThBtn("modsInstalled", "profiles.table.mods")}</th><th className="col-created">{renderSortThBtn("createdAt", "profiles.table.created")}</th><th>{renderSortThBtn("lastPlayedAt", "profiles.table.lastPlayed")}</th><th className="col-playstats"><div className="cat-th-multi">{renderSortThBtn("playTimeSeconds", "profiles.table.time")}<span className="cat-th-sep">/</span>{renderSortThBtn("launchCount", "profiles.table.launches")}</div></th><th style={{ textAlign: "right" }}>{tr("profiles.table.actions")}</th></tr></thead>
												<tbody>{sortedInstances.map(x => (
													<tr key={x.id} onClick={() => openProfilePage(x)}>
														<td><div className="cat-table-proj"><div className="cat-table-icon">{x.iconDataUrl ? <img src={x.iconDataUrl} alt="" decoding="async" /> : <Gamepad2 size={18} />}</div><div className="cat-table-title"><b title={x.meta?.name || x.name}>{x.meta?.name || x.name}</b><div className="cat-table-sub-line">{x.running ? <span className="instance-status status-running">{tr("profiles.status.running")}</span> : x.meta ? <span className={`instance-status ${x.meta.status === "ready" ? "status-ready" : "status-partial"}`}>{x.meta.status === "ready" ? tr("profiles.status.ready") : tr("profiles.status.partial")}</span> : null}<span className="cat-table-author">{x.meta?.author ? tr("common.by", { name: x.meta.author }) : x.path}</span></div></div></div></td>
														<td><div className="cat-table-tags">{x.meta && <span>MC {x.meta.minecraftVersion}</span>}{x.runtimeStatus && <span>{x.runtimeStatus.loaderType.toUpperCase()}{x.runtimeStatus.loaderVersion ? ` ${x.runtimeStatus.loaderVersion}` : ""}</span>}</div></td>
														<td className="cat-table-num">{x.meta?.modsInstalled ?? 0}</td>
														<td className="cat-table-num col-created">{x.meta?.installedAt ? new Date(x.meta.installedAt).toLocaleDateString(locale) : "—"}</td>
														<td className="cat-table-num"><div>{fmtLastPlayed(x.meta?.lastPlayedAt)}</div>{x.meta?.lastSessionSeconds ? <small className="table-sub-meta">{tr("profiles.session", { time: fmtPlayTime(x.meta.lastSessionSeconds) })}</small> : null}<small className="table-sub-meta table-inline-playstats">{tr("profiles.playstats", { time: fmtPlayTime(x.meta?.playTimeSeconds), n: x.meta?.launchCount || 0 })}</small></td>
														<td className="cat-table-num col-playstats">{tr("profiles.playstats", { time: fmtPlayTime(x.meta?.playTimeSeconds), n: x.meta?.launchCount || 0 })}</td>
														<td onClick={e => e.stopPropagation()}><div className="cat-table-actions">{x.running ? <button className="danger-btn" onClick={() => handleStopGame(x)}><Square size={13} />{tr("profiles.stop")}</button> : <button className="play-btn" disabled={launchingIds.includes(x.id)} onClick={() => handleLaunchGame(x)}><Play size={14} />{launchingIds.includes(x.id) ? tr("profiles.launching") : tr("profiles.play")}</button>}<button className="ghost-btn profile-card-open-btn" title={tr("profiles.open")} onClick={() => openProfilePage(x)}><Sliders size={16} /></button><button className="ghost-btn profile-card-open-btn" title={tr("profiles.openFolder")} onClick={() => openFolder(x.id)}><FolderOpen size={16} /></button><button className="ghost-btn profile-card-open-btn" title={tr("profiles.delete")} disabled={x.running} onClick={() => handleDeleteInstance(x)}><Trash2 size={16} /></button></div></td>
													</tr>
												))}</tbody>
											</table>
										</div>
									) : (
										<div className="instance-list">{sortedInstances.map(x => (
											<div className="instance-card" key={x.id}><div className="instance-row clickable" onClick={() => openProfilePage(x)}><div className="instance-logo">{x.iconDataUrl ? <img src={x.iconDataUrl} alt={x.name} decoding="async" /> : <Gamepad2 size={20} />}</div><div className="instance-main"><div className="instance-title-line"><b>{x.meta?.name || x.name}</b>{x.meta?.source === "custom" && <span className="tag">{tr("profiles.status.custom")}</span>}{x.meta?.source === "modrinth" && <span className="tag">{tr("profiles.status.modrinth")}</span>}{x.meta?.version && <span className="instance-ver">{x.meta.version}</span>}{x.running ? <span className="instance-status status-running">{tr("profiles.status.running")}</span> : x.meta ? <span className={`instance-status ${x.meta.status === "ready" ? "status-ready" : "status-partial"}`}>{x.meta.status === "ready" ? tr("profiles.status.ready") : tr("profiles.status.partialLong")}</span> : <span className="tag">{tr("profiles.status.local")}</span>}</div>{x.meta && <><div className="instance-meta-line"><span>MC {x.meta.minecraftVersion}</span>{x.meta.modLoaders?.[0]?.id && <span>· {x.meta.modLoaders[0].id}</span>}<span>· {tr("profiles.modsCount", { n: x.meta.modsInstalled })}</span><span>· {tr("profile.lastPlayed", { value: fmtLastPlayed(x.meta.lastPlayedAt) })}{x.meta.lastSessionSeconds ? ` (${fmtPlayTime(x.meta.lastSessionSeconds)})` : ""}</span><span>· {tr("profile.playTime", { value: fmtPlayTime(x.meta.playTimeSeconds) })}</span><span>· {tr("profile.launches", { n: x.meta.launchCount || 0 })}</span></div>{x.meta.summary && <div className="instance-row-summary">{x.meta.summary}</div>}</>}</div><div className="instance-actions" onClick={e => e.stopPropagation()}>{x.running ? <button className="danger-btn" onClick={() => handleStopGame(x)}><Square size={13} />{tr("profiles.stopLong")}</button> : <button className="play-btn" disabled={launchingIds.includes(x.id)} onClick={() => handleLaunchGame(x)}><Play size={14} />{launchingIds.includes(x.id) ? tr("profiles.launching") : tr("profiles.play")}</button>}<button type="button" className={`ghost-btn profile-card-open-btn inst-kebab ${instMenu?.inst.id === x.id ? "active" : ""}`} title={tr("profiles.actions")} aria-haspopup="menu" aria-expanded={instMenu?.inst.id === x.id} onClick={e => { e.stopPropagation(); toggleInstMenu(x, e.currentTarget); }}><MoreVertical size={16} /></button></div></div></div>
										))}</div>
									)
								) : (
									<div className="empty"><FolderOpen size={30} /><b>{instSearchFilter.trim() ? tr("profiles.noSearchMatch") : tr("profiles.empty.title")}</b><span>{instSearchFilter.trim() ? tr("profiles.noSearchMatch") : tr("profiles.empty.text")}</span>{!instSearchFilter.trim() && <div className="hero-buttons"><button className="primary" onClick={openCreateModal}><Plus size={15} />{tr("profiles.empty.first")}</button><button className="ghost-btn cat-side-act" disabled={importingZip} onClick={handleImportModpack}><Download size={14} />{tr("profiles.import")}</button></div>}</div>
								)}
							</div>
						);
					})()}

					{page === "profile" && profileInstance && !addContentOpen && (
						<div className="profile-page cf-profile-shell page-anim" key={`profile-${profileInstance.id}`}>
							{(activeRuntimeTask || launchingIds.includes(profileInstance.id)) && runtimeProgress && (
								<div className="install-banner runtime-banner"><div className="spinner" /><div className="install-banner-copy"><b>{tr("profiles.preparing")}</b><span>{runtimeProgress.message}</span><div className="progress-track"><div className={`progress-fill ${typeof runtimeProgress.total === "number" && runtimeProgress.total > 0 ? "" : "indeterminate"}`} style={{ width: typeof runtimeProgress.total === "number" && runtimeProgress.total > 0 ? `${Math.min(100, Math.round(((runtimeProgress.completed || 0) / runtimeProgress.total) * 100))}%` : "40%" }} /></div></div></div>
							)}
							<div className="cf-profile-header">
								<div className="cf-profile-top-row">
									<div className="cf-profile-left">
										<button className="icon-btn back-square-btn" title={tr("profile.back")} onClick={() => { navigateSidebar("instances"); refreshInstances(); }}><ArrowLeft size={17} /></button>
										<div className="cf-profile-avatar" onClick={handlePickProfileIcon} title={tr("profile.changeIcon")}>{profileInstance.iconDataUrl ? <img src={profileInstance.iconDataUrl} alt={profileInstance.name} decoding="async" /> : <Gamepad2 size={32} />}</div>
										<div className="cf-profile-title-block">
											<div className="cf-profile-name-line"><h1>{profileInstance.meta?.name || profileInstance.name}</h1><span className="cf-author">{tr("common.by", { name: profileInstance.meta?.author || playerName })}</span></div>
											<div className="cf-profile-file-line"><span className="cf-r-badge">R</span><span>{profileInstance.meta?.fileName || `v${profileInstance.meta?.version || "1.0.0"}`}</span></div>
											<div className="cf-profile-tag-row">
												<span className="cf-chip">{profileInstance.meta?.source === "curseforge" ? tr("profile.source.cf") : profileInstance.meta?.source === "modrinth" ? tr("profile.source.mr") : tr("profile.source.custom")}</span>
												{profileInstance.runtimeStatus && !profileInstance.runtimeStatus.loaderInstalled && <button className="inline-install-link" disabled={isKeyRunning(`loader:${profileInstance.runtimeStatus.loaderType}:${profileInstance.meta.minecraftVersion}`)} onClick={() => handleInstallLoader(profileInstance.runtimeStatus!.loaderType, profileInstance.meta!.minecraftVersion, profileInstance.runtimeStatus!.loaderVersion)}>{tr("profile.installLoader", { loader: profileInstance.runtimeStatus.loaderType.toUpperCase() })}</button>}
											</div>
										</div>
									</div>
									<div className="cf-profile-right">
										<div className="cf-profile-primary-actions">
											{profileInstance.running ? <button className="danger-btn cf-play-btn" onClick={() => handleStopGame(profileInstance)}><Square size={14} />{tr("profiles.stopLong")}</button> : <button className="cf-play-btn" disabled={launchingIds.includes(profileInstance.id)} onClick={() => handleLaunchGame(profileInstance)}><Play size={15} />{launchingIds.includes(profileInstance.id) ? tr("profiles.launching") : tr("profiles.play")}</button>}
											<button type="button" className={`ghost-btn inst-kebab ${instMenu?.inst.id === profileInstance.id ? "active" : ""}`} title={tr("profiles.actions")} aria-haspopup="menu" aria-expanded={instMenu?.inst.id === profileInstance.id} onClick={e => { e.stopPropagation(); toggleInstMenu(profileInstance, e.currentTarget); }}><MoreVertical size={16} /></button>
										</div>
										<div className="cf-profile-stats-line">
											<span>{tr("profile.lastPlayed", { value: fmtLastPlayed(profileInstance.meta?.lastPlayedAt) })}{profileInstance.meta?.lastSessionSeconds ? ` (${fmtPlayTime(profileInstance.meta.lastSessionSeconds)})` : ""}</span>
											<span>{tr("profile.playTime", { value: fmtPlayTime(profileInstance.meta?.playTimeSeconds) })}</span>
											<span>{tr("profile.launches", { n: profileInstance.meta?.launchCount || 0 })}</span>
											<span>{profileInstance.meta?.installedAt ? new Date(profileInstance.meta.installedAt).toLocaleDateString(locale) : "—"}</span>
											<span>MC {profileInstance.meta?.minecraftVersion}</span>
											<span>{profileInstance.runtimeStatus?.loaderType.toUpperCase()}{profileInstance.runtimeStatus?.loaderVersion ? ` - ${profileInstance.runtimeStatus.loaderVersion}` : ""}</span>
										</div>
									</div>
								</div>
							</div>
							<div className="cf-tabs-bar">
								<div className="cf-tabs-list">
									<button className={profileTab === "description" ? "selected" : ""} onClick={() => setProfileTab("description")}>{tr("profile.tab.overview")}</button>
									<button className={profileTab === "mods" ? "selected" : ""} onClick={() => setProfileTab("mods")}>{tr("profile.tab.mods")} ({profileMods.length})</button>
									<button className={profileTab === "resourcepacks" ? "selected" : ""} onClick={() => setProfileTab("resourcepacks")}>{tr("profile.tab.resourcepacks")} ({profileResourcepacks.length})</button>
									<button className={profileTab === "shaderpacks" ? "selected" : ""} onClick={() => setProfileTab("shaderpacks")}>{tr("profile.tab.shaders")} ({profileShaderpacks.length})</button>
									<button className={profileTab === "logs" ? "selected" : ""} onClick={() => setProfileTab("logs")}>{tr("profile.tab.logs")} ({(gameLogs[profileInstance.id] || []).length})</button>
									<button className={profileTab === "settings" ? "selected" : ""} onClick={() => setProfileTab("settings")}>{tr("profile.tab.settings")}{profileDirtyCount > 0 && <i className="ps-tab-dot" title={tr("profile.dirtyHint")} />}</button>
								</div>
								<button className="ghost-btn cf-add-content-btn" onClick={() => openAddContentBrowser(profileTab === "resourcepacks" ? "resourcepacks" : profileTab === "shaderpacks" ? "shaders" : "mods")}><Plus size={14} />{tr("profile.addContent")}</button>
							</div>
							{profileLoading ? <div className="empty"><div className="spinner" /><span>{tr("profile.loading")}</span></div> : (
								<div className="profile-tab-content" key={`tab-${profileTab}`}>
									{profileTab === "description" && (
										<div className="cf-overview-wrap">
											<div className="cf-overview-links">{profileInstance.meta?.websiteUrl && <a href={profileInstance.meta.websiteUrl} target="_blank" rel="noreferrer" title={tr("detail.projectPage")}><Globe size={16} /></a>}<span className="cf-overview-meta-pill">{tr("profile.ramPill", { value: profileInstance.meta?.ramMb ? `${profileInstance.meta.ramMb} MB` : tr("profile.ramShared", { n: defaultRamMb }) })}</span><span className="cf-overview-meta-pill">{tr("profile.modsPill", { enabled: profileMods.filter(m => m.enabled).length, total: profileMods.length })}</span></div>
											<div className="cf-overview-article" onClick={e => handleDescriptionImageClick(e, profileInstance.meta?.name || profileInstance.name)}>{profileInstance.meta?.summary && <div className="cf-summary-box">{profileInstance.meta.summary}</div>}<RichDescription desc={profileInstance.meta?.description} summary={profileInstance.meta?.summary} emptyFallback={tr("profile.descEmpty")} /></div>
										</div>
									)}
									{profileTab === "mods" && (
										<div className="profile-section">
											<div className="section-toolbar">
												<div className="searchbox compact-search"><Search size={15} /><input ref={modSearchRef} value={modSearchFilter} onChange={e => setModSearchFilter(e.target.value)} placeholder={tr("profile.mods.search")} />{modSearchFilter ? <button type="button" className="search-clear" onClick={() => setModSearchFilter("")} title={tr("common.clear")}><X size={13} /></button> : <span className="search-kbd">Ctrl K</span>}</div>
												<button className="ghost-btn" onClick={() => handleImportAsset("mods")}><Download size={14} />{tr("profile.mods.addJar")}</button>
												<button className="download-btn" disabled={checkingUpdates || profileMods.length === 0} onClick={handleCheckModUpdates}><RefreshCw size={14} className={checkingUpdates ? "spin-icon" : ""} />{checkingUpdates ? tr("profile.mods.checking") : tr("profile.mods.check")}</button>
												<button className="ghost-btn" onClick={() => openFolder(profileInstance.id, "mods")}><FolderCog size={14} />{tr("profile.mods.folder")}</button>
											</div>
											{profileInstance.meta && (profileInstance.meta.restrictedFiles.length > 0 || profileInstance.meta.failedFiles.length > 0) && (
												<div className="instance-warnings rounded-warn"><div className="warning-head"><AlertTriangle size={14} /><span>{tr("profile.mods.missing", { n: profileInstance.meta.restrictedFiles.length + profileInstance.meta.failedFiles.length })}</span></div><div className="restricted-list">{profileInstance.meta.restrictedFiles.map(rf => <div className="restricted-item" key={`${rf.projectID}-${rf.fileID}`}><span>{rf.projectName || tr("profile.mods.project", { id: rf.projectID })} — {rf.displayName || rf.fileName || tr("profile.mods.file", { id: rf.fileID })}</span><div className="restricted-actions"><button className="ghost-btn" onClick={() => openAddContentBrowser("mods", "modrinth", rf.projectName || "")}>{tr("profile.mods.findOnMr")}</button>{rf.websiteUrl && <a href={rf.websiteUrl} target="_blank" rel="noreferrer">CurseForge <ExternalLink size={12} /></a>}</div></div>)}{profileInstance.meta.failedFiles.map((ff, idx) => <div className="restricted-item" key={`fail-${ff.projectID}-${ff.fileID}-${idx}`}><span>{ff.fileName || tr("profile.mods.file", { id: ff.fileID })} — {ff.reason}</span></div>)}</div></div>
											)}
											{filteredMods.length ? (
												<div className="asset-list">{filteredMods.map(mod => (
													<div className={`asset-row ${!mod.enabled ? "asset-disabled" : ""}`} key={mod.fileName}>
														<div className="asset-logo">{mod.logoUrl ? <img src={mod.logoUrl} alt="" loading="lazy" decoding="async" /> : <Blocks size={18} />}</div>
														<div className="asset-info"><div className="asset-title-line"><b>{mod.modName || mod.baseName}</b>{mod.provider === "modrinth" && <span className="tag-mr">MODRINTH</span>}{!mod.enabled && <span className="tag-off">{tr("profile.asset.off")}</span>}{mod.updateAvailable && <span className="tag-update">{tr("profile.asset.update", { name: mod.latestDisplayName || "" })}</span>}</div><span>{mod.fileName} · {fmtSize(mod.sizeBytes)}{mod.author ? ` · ${mod.author}` : ""}</span></div>
														<div className="asset-actions">
															{(mod.modId || mod.modrinthProjectId) && <button className="ghost-btn" title={tr("profile.asset.pageTitle")} onClick={() => { if (mod.modrinthProjectId) openModrinthProject({ project_id: mod.modrinthProjectId, title: mod.modName || mod.baseName, icon_url: mod.logoUrl }); else if (mod.modId) openFiles({ id: mod.modId, classId: 6, name: mod.modName || mod.baseName, summary: mod.summary, logo: mod.logoUrl ? { url: mod.logoUrl } : undefined }); }}><Eye size={14} />{tr("profile.asset.page")}</button>}
															{mod.updateAvailable && (mod.latestFileId || mod.latestVersionId) && <button className="download-btn" disabled={updatingModFile !== null} onClick={() => handleUpdateMod(mod)}><Download size={14} />{updatingModFile === mod.fileName ? tr("profile.asset.updating") : tr("profile.asset.update2")}</button>}
															<button className={`toggle-btn ${mod.enabled ? "on" : "off"}`} onClick={() => handleToggleAsset("mods", mod.fileName)}><Power size={13} />{mod.enabled ? tr("profile.asset.on") : tr("profile.asset.offBtn")}</button>
															<button className="ghost-btn" title={tr("profile.asset.delete")} onClick={() => handleDeleteAsset("mods", mod.fileName)}><Trash2 size={14} /></button>
														</div>
													</div>
												))}</div>
											) : <div className="empty compact"><Blocks size={26} /><b>{tr("profile.mods.empty.title")}</b><span>{tr("profile.mods.empty.text")}</span></div>}
										</div>
									)}
									{(profileTab === "resourcepacks" || profileTab === "shaderpacks") && (() => {
										const isRp = profileTab === "resourcepacks", list = isRp ? profileResourcepacks : profileShaderpacks, aq = assetSearchFilter.trim().toLowerCase(), filtered = !aq ? list : list.filter(it => it.name.toLowerCase().includes(aq) || it.fileName.toLowerCase().includes(aq)), Icon = isRp ? Image : Sun;
										return (
											<div className="profile-section">
												<div className="section-toolbar">
													<div className="searchbox compact-search"><Search size={15} /><input ref={assetSearchRef} value={assetSearchFilter} onChange={e => setAssetSearchFilter(e.target.value)} placeholder={tr("profile.assets.search")} />{assetSearchFilter ? <button type="button" className="search-clear" onClick={() => setAssetSearchFilter("")} title={tr("common.clear")}><X size={13} /></button> : <span className="search-kbd">Ctrl K</span>}</div>
													<button className="download-btn" onClick={() => handleImportAsset(profileTab)}><Download size={14} />{isRp ? tr("profile.rp.add") : tr("profile.sh.add")}</button>
													<button className="ghost-btn" onClick={() => openAddContentBrowser(isRp ? "resourcepacks" : "shaders")}><Search size={14} />{tr("catalog.search")}</button>
													<button className="ghost-btn" onClick={() => openFolder(profileInstance.id, profileTab)}><FolderOpen size={14} />{tr("common.folder")} {profileTab}</button>
												</div>
												{filtered.length ? <div className="asset-list">{filtered.map(it => <div className={`asset-row ${!it.enabled ? "asset-disabled" : ""}`} key={it.fileName}><div className="asset-logo">{it.iconDataUrl ? <img src={it.iconDataUrl} alt="" decoding="async" /> : <Icon size={18} />}</div><div className="asset-info"><div className="asset-title-line"><b>{it.name}</b>{!it.enabled && <span className="tag-off">{tr("profile.asset.off")}</span>}{it.isDirectory && <span className="tag">{tr("profile.asset.folder")}</span>}</div><span>{it.fileName}{!it.isDirectory ? ` · ${fmtSize(it.sizeBytes)}` : ""}</span></div><div className="asset-actions">{!it.isDirectory && <button className={`toggle-btn ${it.enabled ? "on" : "off"}`} onClick={() => handleToggleAsset(profileTab, it.fileName)}><Power size={13} />{it.enabled ? tr("profile.asset.on") : tr("profile.asset.offBtn")}</button>}<button className="ghost-btn" title={tr("common.delete")} onClick={() => handleDeleteAsset(profileTab, it.fileName)}><Trash2 size={14} /></button></div></div>)}</div> : <div className="empty compact"><Icon size={26} /><b>{list.length === 0 ? (isRp ? tr("profile.rp.empty.title") : tr("profile.sh.empty.title")) : tr("profile.assets.noMatch")}</b><span>{list.length === 0 ? (isRp ? tr("profile.rp.empty.text") : tr("profile.sh.empty.text")) : tr("profile.assets.noMatch")}</span></div>}
											</div>
										);
									})()}
									{profileTab === "settings" && (
										<div className="profile-section profile-settings-v2">
											<div className="ps-tabs" role="tablist" aria-label={tr("profile.set.tabs")}>
												{([{ id: "general", labelKey: "profile.set.general", icon: User }, { id: "launch", labelKey: "profile.set.launch", icon: Play }, { id: "about", labelKey: "profile.set.about", icon: Pencil }] as const).map(s => (
													<button key={s.id} type="button" role="tab" aria-selected={profileSettingsSection === s.id} className={`ps-tab ${profileSettingsSection === s.id ? "active" : ""}`} onClick={() => setProfileSettingsSection(s.id)}><s.icon size={15} /><span>{tr(s.labelKey)}</span>{profileDirtySections[s.id] && <i className="ps-dot" title={tr("profile.dirtyHint")} />}</button>
												))}
											</div>
											{profileSettingsSection === "general" && (
												<div className="ps-section" key="ps-general">
													<div className="ps-icon-row">
														<div className="create-icon-tile" role="button" tabIndex={0} title={tr("profile.set.pickIcon")} onClick={handlePickProfileIcon} onKeyDown={e => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); handlePickProfileIcon(); } }}>
															{profileInstance.iconDataUrl || editLogoUrl ? <img src={profileInstance.iconDataUrl || editLogoUrl} alt="" decoding="async" /> : <Gamepad2 size={36} />}
															<span className="create-icon-edit" aria-hidden="true"><Pencil size={16} /></span>
														</div>
														<div className="ps-icon-info"><b>{tr("profile.set.icon")}</b><span>{tr("profile.set.iconHint")}</span><div className="icon-picker-btns"><button className="ghost-btn" onClick={handlePickProfileIcon}><Upload size={14} />{tr("profile.set.pickImage")}</button>{profileInstance.meta?.iconFile && <button className="ghost-btn" onClick={() => saveProfileSettings(true)} disabled={profileSaving}><Trash2 size={14} />{tr("profile.set.resetIcon")}</button>}</div></div>
													</div>
													<div className="two-col">
														<label className="ps-field"><span>{tr("profile.set.name")}</span><input className="key-input" value={editName} onChange={e => setEditName(e.target.value)} /></label>
														<label className="ps-field"><span>{tr("profile.set.version")}</span><input className="key-input" value={editVersion} onChange={e => setEditVersion(e.target.value)} /></label>
													</div>
													<div className="two-col">
														<label className="ps-field"><span>{tr("profile.set.author")}</span><input className="key-input" value={editAuthor} onChange={e => setEditAuthor(e.target.value)} /></label>
														<label className="ps-field"><span>{tr("profile.set.logoUrl")} <small className="ps-field-hint">{tr("profile.set.logoHint")}</small></span><input className="key-input" value={editLogoUrl} onChange={e => setEditLogoUrl(e.target.value)} placeholder="https://..." /></label>
													</div>
													<label className="ps-field"><span>{tr("profile.set.summary")} <small className="ps-field-hint">{tr("profile.set.summaryHint", { n: editSummary.length })}</small></span><input className="key-input" value={editSummary} onChange={e => setEditSummary(e.target.value)} placeholder={tr("profile.set.summaryPlaceholder")} /></label>
												</div>
											)}
											{profileSettingsSection === "launch" && (
												<div className="ps-section" key="ps-launch">
													<div className="two-col">
														<label className="ps-field"><span>{tr("profile.set.mcVersion")}</span><select value={editMcVersion} onChange={e => { setEditMcVersion(e.target.value); setEditLoaderVersion(""); setEditLoaderManual(false); setEditLoaderVerMenuOpen(false); }}>{mcVersions.map(v => <option key={v} value={v}>{v}</option>)}</select></label>
														<label className="ps-field"><span>{tr("profile.set.nickname")}</span><input className="key-input" value={editPlayerName} onChange={e => setEditPlayerName(e.target.value)} placeholder={tr("profile.set.nicknamePlaceholder", { name: sidebarAccountName })} /></label>
													</div>
													<div className="ps-field">
														<span>{tr("profile.set.loader")}</span>
														<div className="loader-type-grid ps-loader-grid">{loaderTabs.map(lt => <button key={lt.id} type="button" className={`loader-type-btn ${editLoader === lt.id ? "selected" : ""}`} onClick={() => { setEditLoader(lt.id); setEditLoaderVersion(""); setEditLoaderManual(false); setEditLoaderVerMenuOpen(false); }}><b>{lt.label}</b><span>{tr(lt.descKey)}</span></button>)}</div>
													</div>
													{editLoader !== "vanilla" && (
														<div className="ps-field">
															<span>{tr("profile.set.loaderVersion")}{editLoaderVersionIsCustom && <span className="loader-ver-badge custom">{tr("profile.set.custom")}</span>}{!editLoaderVersion && !editLoaderOptsLoading && <small className="ps-field-hint">{tr("profile.set.autoHint")}{editLoaderRecVer ? ` → ${editLoaderRecVer}` : ""}</small>}</span>
															{editLoaderManual || editLoaderOptsError ? (
																<><div className="loader-ver-manual-row"><input className="key-input" value={editLoaderVersion} onChange={e => setEditLoaderVersion(e.target.value)} placeholder={tr("profile.set.manualPlaceholder")} autoFocus={editLoaderManual} />{editLoaderOptsError ? <button type="button" className="ghost-btn" onClick={() => { setEditLoaderOptsError(false); setEditLoaderOptsTick(t => t + 1); }}><RefreshCw size={14} />{tr("common.retry")}</button> : <button type="button" className="ghost-btn" onClick={() => setEditLoaderManual(false)}><List size={14} />{tr("profile.set.toList")}</button>}</div><small className="loader-ver-note">{editLoaderOptsError ? tr("profile.set.errorNote") : tr("profile.set.manualNote")}</small></>
															) : (
																<div className="cat-menu-anchor loader-ver-anchor">
																	<button type="button" className={`loader-ver-trigger ${editLoaderVerMenuOpen ? "open" : ""}`} disabled={editLoaderOptsLoading} onClick={() => { const n = !editLoaderVerMenuOpen; closeCatMenus(); setEditLoaderVerMenuOpen(n); }}>
																		<span className="loader-ver-current">{editLoaderOptsLoading ? tr("profile.set.loadingVersions") : editLoaderVersion || tr("profile.set.autoPick")}</span>
																		<span className="loader-ver-trigger-right">{editLoaderOptsLoading ? <div className="spinner-sm" /> : <>{editLoaderSelOpt?.recommended && <span className="loader-ver-badge rec">{tr("profile.set.rec")}</span>}{editLoaderSelOpt?.latest && !editLoaderSelOpt?.recommended && <span className="loader-ver-badge latest">{tr("profile.set.latest")}</span>}{editLoaderVersionIsCustom && <span className="loader-ver-badge custom">{tr("profile.set.custom")}</span>}</>}<ChevronDown size={14} /></span>
																	</button>
																	{editLoaderVerMenuOpen && (
																		<div className="cat-menu loader-ver-menu">
																			<button type="button" className={editLoaderVersion === "" ? "active" : ""} onClick={() => { setEditLoaderVersion(""); setEditLoaderVerMenuOpen(false); }}><span className="loader-ver-opt-label">{tr("profile.set.autoPick")}</span>{editLoaderVersion === "" && <Check size={14} />}</button>
																			{editLoaderVersionIsCustom && <button type="button" className="active" onClick={() => setEditLoaderVerMenuOpen(false)}><span className="loader-ver-opt-label">{editLoaderVersion}</span><span className="loader-ver-opt-meta"><span className="loader-ver-badge custom">{tr("profile.set.custom")}</span><Check size={14} /></span></button>}
																			{editLoaderOpts.map(opt => <button key={opt.version} type="button" className={editLoaderVersion === opt.version ? "active" : ""} onClick={() => { setEditLoaderVersion(opt.version); setEditLoaderVerMenuOpen(false); }}><span className="loader-ver-opt-label">{opt.version}</span><span className="loader-ver-opt-meta">{opt.recommended && <span className="loader-ver-badge rec">{tr("profile.set.rec")}</span>}{opt.latest && !opt.recommended && <span className="loader-ver-badge latest">{tr("profile.set.latest")}</span>}{editLoaderVersion === opt.version && <Check size={14} />}</span></button>)}
																			<div className="loader-ver-menu-sep" role="separator" />
																			<button type="button" onClick={() => { setEditLoaderManual(true); setEditLoaderVerMenuOpen(false); }}><span className="loader-ver-manual-label"><Pencil size={13} />{tr("profile.set.manual")}</span></button>
																		</div>
																	)}
																</div>
															)}
														</div>
													)}
													<div className="ram-slider-box">
														<div className="ram-slider-head"><span>{tr("profile.set.ram")}</span><div className="view-toggle"><button type="button" className={editUseDefaultRam ? "active" : ""} onClick={() => setEditUseDefaultRam(true)}>{tr("profile.set.ramShared", { n: defaultRamMb })}</button><button type="button" className={!editUseDefaultRam ? "active" : ""} onClick={() => setEditUseDefaultRam(false)}>{tr("profile.set.ramOwn")}</button></div></div>
														{editUseDefaultRam ? <div className="ram-inherited-note">{tr("profile.set.ramInherited")} <b>{defaultRamMb} MB · {(defaultRamMb / 1024).toFixed(2)} GB</b>.</div> : (
															<><div className="ram-slider-head" style={{ marginTop: 2 }}><span>{tr("profile.set.ramAllocated")} <b>{editRamMb} MB · {(editRamMb / 1024).toFixed(2)} GB</b></span><button type="button" className="ram-rec-pill" onClick={() => setEditRamMb(effectiveSys.recommendedRamMb)}><Sparkles size={11} />{tr("profile.set.ramRec", { n: (effectiveSys.recommendedRamMb / 1024).toFixed(1) })}</button></div>
															<input className="fl-range" type="range" min={effectiveSys.minRamMb} max={effectiveSys.maxRamMb} step={256} value={Math.min(effectiveSys.maxRamMb, Math.max(effectiveSys.minRamMb, editRamMb))} style={{ ["--p" as any]: `${((Math.min(effectiveSys.maxRamMb, Math.max(effectiveSys.minRamMb, editRamMb)) - effectiveSys.minRamMb) / Math.max(1, effectiveSys.maxRamMb - effectiveSys.minRamMb)) * 100}%` }} onChange={e => setEditRamMb(Number(e.target.value))} />
															<div className="ram-scale-marks"><span>{tr("profile.set.ramMin", { n: (effectiveSys.minRamMb / 1024).toFixed(1) })}</span><span>{tr("profile.set.ramRecMark", { n: (effectiveSys.recommendedRamMb / 1024).toFixed(1) })}</span><span>{tr("profile.set.ramMaxMark", { n: (effectiveSys.maxRamMb / 1024).toFixed(1) })}</span></div></>
														)}
													</div>
													<div className="jvm-profile-block">
														<label className="ps-field"><span>{tr("profile.set.jvm")} <small className="ps-field-hint">{tr("profile.set.jvmHint")}</small></span><input className="key-input" value={editJvmArgs} onChange={e => setEditJvmArgs(e.target.value)} placeholder={tr("profile.set.jvmPlaceholder")} /></label>
														<div className="jvm-inherited-note"><small>{tr("profile.set.jvmInherited")}</small>{defaultJvmArgs.trim() ? <code>{defaultJvmArgs.trim()}</code> : <span className="jvm-inherited-empty">{tr("profile.set.jvmEmpty")}</span>}</div>
													</div>
													<div className="ps-note"><AlertTriangle size={14} /><span>{tr("profile.set.warning")}</span></div>
												</div>
											)}
											{profileSettingsSection === "about" && <div className="ps-section" key="ps-about"><DescriptionEditor value={editDescription} onChange={setEditDescription} summary={editSummary} placeholder={tr("profile.set.descPlaceholder")} onPreviewClick={handleProfileDescPreviewClick} /></div>}
											<div className={`ps-savebar ${profileDirtyCount > 0 ? "dirty" : ""}`}>
												{profileDirtyCount > 0 ? <><div className="ps-savebar-info"><AlertTriangle size={15} /><div><b>{tr("profile.set.dirtyCount", { n: profileDirtyCount })}</b><span>{profileDirtyLabels.join(" · ")}</span></div></div><div className="ps-savebar-actions"><button className="ghost-btn" disabled={profileSaving} onClick={discardProfileEdits}><RotateCcw size={14} />{tr("common.cancel")}</button><button className="primary" disabled={profileSaving} onClick={() => saveProfileSettings(false)}>{profileSaving ? <div className="spinner-sm" /> : <Save size={15} />}{profileSaving ? tr("common.saving") : tr("common.save")}{!profileSaving && profileDirtyCount > 0 && <span className="search-kbd save-kbd">Ctrl S</span>}</button></div></> : <div className="ps-savebar-info clean"><CheckCircle2 size={15} /><span>{tr("common.savedAll")}</span></div>}
											</div>
										</div>
									)}
									{profileTab === "logs" && (() => {
										const allLogs = gameLogs[profileInstance.id] || [], lq = logSearchFilter.trim().toLowerCase(), shown = !lq ? allLogs : allLogs.filter(line => line.toLowerCase().includes(lq));
										return (
											<div className="profile-section logs-card">
												<div className="log-head"><span>{tr("profile.logs.title", { name: profileInstance.meta?.name || profileInstance.name })}</span><div className="searchbox compact-search"><Search size={15} /><input ref={logSearchRef} value={logSearchFilter} onChange={e => setLogSearchFilter(e.target.value)} placeholder={tr("profile.assets.search")} />{logSearchFilter ? <button type="button" className="search-clear" onClick={() => setLogSearchFilter("")} title={tr("common.clear")}><X size={13} /></button> : <span className="search-kbd">Ctrl K</span>}</div><button className="text-btn" onClick={() => setGameLogs(prev => ({ ...prev, [profileInstance.id]: [] }))}>{tr("profile.logs.clear")}</button></div>
												<pre className="log-output log-output-tall" ref={logPreRef}>{(shown.length ? shown : [lq ? tr("profile.assets.noMatch") : tr("profile.logs.empty")]).join("\n")}</pre>
											</div>
										);
									})()}
								</div>
							)}
						</div>
					)}

					{page === "profile" && profileInstance && addContentOpen && (() => {
						const acKindTabs: Array<{ id: "mods" | "resourcepacks" | "shaders"; labelKey: string; icon: any }> = [{ id: "mods", labelKey: "kind.mods", icon: Blocks }, { id: "resourcepacks", labelKey: "kind.resourcepacks", icon: Image }, { id: "shaders", labelKey: "kind.shaders", icon: Sun }];
						const activeAcTab = acKindTabs.find(t => t.id === acKind) || acKindTabs[0], acTileLabel = acTileSize < 174 ? "S" : acTileSize > 218 ? "L" : "M";
						const acFilterCount = (acKind === "mods" && acUseLoader && profileInstance.runtimeStatus?.loaderType !== "vanilla" ? 1 : 0) + (acUseVersion && profileInstance.meta?.minecraftVersion ? 1 : 0) + (acKind === "mods" && acHideInstalled ? 1 : 0) + (acOnlyFavorites ? 1 : 0) + acSelectedCatKeys.length;
						return (
							<div className="cat-shell page-anim" key="page-add-content">
								<div className="ac-header">
									<div className="ac-header-profile"><button className="ghost-btn" title={tr("catalog.backHint")} onClick={() => { setAddContentOpen(false); closeCatMenus(); loadProfileContent(profileInstance.id, true); }}><ArrowLeft size={14} />{tr("catalog.backToProfile")} <span className="kbd-hint">Alt+←</span></button><div className="ac-header-icon">{profileInstance.iconDataUrl ? <img src={profileInstance.iconDataUrl} alt="" decoding="async" /> : <Gamepad2 size={20} />}</div><b>{profileInstance.meta?.name || profileInstance.name}</b></div>
									<button className="icon-btn" title={tr("catalog.backHint")} onClick={() => { setAddContentOpen(false); closeCatMenus(); loadProfileContent(profileInstance.id, true); }}><X size={18} /></button>
								</div>
								<div className="cat-top-search">
									<div className="view-toggle">{(["all", "curseforge", "modrinth"] as const).map(src => <button key={src} className={acSource === src ? "active" : ""} onClick={() => { setAcSource(src); setAcSelectedCatKeys([]); }}>{src === "all" ? tr("common.all") : src === "curseforge" ? "CurseForge" : "Modrinth"}</button>)}</div>
									<div className="ac-search-bar cat-ac-searchbar">
										<Search size={17} />
										<div className="ac-chips">
											{acKind === "mods" && acUseLoader && profileInstance.runtimeStatus?.loaderType && profileInstance.runtimeStatus.loaderType !== "vanilla" && <span className="ac-chip">{profileInstance.runtimeStatus.loaderType.toUpperCase()}{!acLoaderLocked && <button type="button" onClick={() => setAcUseLoader(false)}><X size={12} /></button>}</span>}
											{acUseVersion && profileInstance.meta?.minecraftVersion && <span className="ac-chip">{profileInstance.meta.minecraftVersion}{!acVersionLocked && <button type="button" onClick={() => setAcUseVersion(false)}><X size={12} /></button>}</span>}
										</div>
										<input ref={acSearchRef} value={acQuery} onChange={e => setAcQuery(e.target.value)} onKeyDown={e => e.key === "Enter" && runAddContentSearch(false)} placeholder={tr("catalog.searchPlaceholder", { kind: tr(`${activeAcTab.labelKey}.lower`) })} />
										{acQuery && <button type="button" className="ac-lock-btn" title={tr("common.clear")} onClick={() => { setAcQuery(""); runAddContentSearch(false, ""); }}><X size={14} /></button>}
										<button type="button" className="download-btn" onClick={() => runAddContentSearch(false)}>{tr("common.search")}</button>
									</div>
								</div>
								<div className="cat-toolbar">
									<div className="cat-toolbar-left"><div className="cat-menu-anchor"><button type="button" className="cat-dropdown-trigger" onClick={() => { const n = !acTypeMenuOpen; closeCatMenus(); setAcTypeMenuOpen(n); }}><activeAcTab.icon size={15} /><span>{tr(activeAcTab.labelKey)}</span>{acTypeMenuOpen ? <ChevronUp size={14} /> : <ChevronDown size={14} />}</button>{acTypeMenuOpen && <div className="cat-menu cat-type-menu">{acKindTabs.map(t => <button key={t.id} type="button" className={acKind === t.id ? "active" : ""} onClick={() => { setAcKind(t.id); setAcTypeMenuOpen(false); setAcSelectedCatKeys([]); }}><span className="cat-menu-label"><t.icon size={14} />{tr(t.labelKey)}</span>{acKind === t.id && <Check size={14} />}</button>)}</div>}</div></div>
									<div className="cat-toolbar-count">{tr("catalog.found", { n: acTotalCount.toLocaleString(locale) })}</div>
									<div className="cat-toolbar-right">
										<div className="cat-menu-anchor"><button type="button" className="cat-tool-btn" onClick={() => { const n = !acSortMenuOpen; closeCatMenus(); setAcSortMenuOpen(n); }}><span>{tr("sort.label")} <b>{tr(acSortOptions.find(s => s.id === acSortField)?.labelKey || "sort.featured")}</b></span><ChevronDown size={14} /></button>{acSortMenuOpen && <div className="cat-menu cat-sort-menu">{acSortOptions.map(opt => <button key={opt.id} type="button" className={acSortField === opt.id ? "active" : ""} onClick={() => { setAcSortField(opt.id); setAcSortMenuOpen(false); }}><span>{tr(opt.labelKey)}</span>{acSortField === opt.id && <Check size={14} />}</button>)}</div>}</div>
										<button type="button" className={`cat-tool-btn ${acFiltersOpen ? "active" : ""}`} onClick={() => { closeCatMenus(); setAcFiltersOpen(v => !v); }}><Filter size={14} /><span>{tr("catalog.filters")}</span>{acFilterCount > 0 && <span className="cat-filter-count">{acFilterCount}</span>}</button>
										{acView === "tiles" && <div className="cat-menu-anchor"><button type="button" className={`cat-size-badge-btn ${acTileSizeMenuOpen ? "active" : ""}`} title={tr("view.tileSize")} onClick={() => { const n = !acTileSizeMenuOpen; closeCatMenus(); setAcTileSizeMenuOpen(n); }}><span>{acTileLabel}</span></button>{acTileSizeMenuOpen && <div className="cat-menu cat-size-popover"><div className="cat-size-popover-head"><span>{tr("view.tileSize")}</span><b>{acTileLabel}</b></div><input className="cat-size-slider" type="range" min={148} max={256} step={4} value={acTileSize} onChange={e => changeAcTileSize(Number(e.target.value))} /><div className="cat-size-marks"><button type="button" onClick={() => changeAcTileSize(156)}>S</button><button type="button" onClick={() => changeAcTileSize(192)}>M</button><button type="button" onClick={() => changeAcTileSize(242)}>L</button></div></div>}</div>}
										<div className="cat-menu-anchor"><button type="button" className={`cat-icon-tool-btn ${acViewMenuOpen ? "active" : ""}`} title={tr("view.label")} onClick={() => { const n = !acViewMenuOpen; closeCatMenus(); setAcViewMenuOpen(n); }}>{acView === "tiles" ? <LayoutGrid size={16} /> : acView === "table" ? <Table size={16} /> : <List size={16} />}</button>{acViewMenuOpen && <div className="cat-menu cat-view-menu"><button type="button" className={acView === "tiles" ? "active" : ""} onClick={() => changeAcView("tiles")}><span className="cat-menu-label"><LayoutGrid size={14} />{tr("view.tiles")}</span>{acView === "tiles" && <Check size={14} />}</button><button type="button" className={acView === "table" ? "active" : ""} onClick={() => changeAcView("table")}><span className="cat-menu-label"><Table size={14} />{tr("view.table")}</span>{acView === "table" && <Check size={14} />}</button><button type="button" className={acView === "list" ? "active" : ""} onClick={() => changeAcView("list")}><span className="cat-menu-label"><List size={14} />{tr("view.list")}</span>{acView === "list" && <Check size={14} />}</button></div>}</div>
									</div>
								</div>
								<div className={`cat-workspace ${acFiltersOpen ? "with-filters" : ""}`}>
									<div className="cat-results">
										{acLoading ? <div className="empty"><div className="spinner" /><span>{tr("catalog.loading")}</span></div> : (() => {
											const instCf = new Set(profileMods.map(m => m.modId).filter(Boolean)), instMr = new Set(profileMods.map(m => m.modrinthProjectId).filter(Boolean));
											const visible = acEntries.filter(entry => {
												if (acOnlyFavorites && !acFavorites.includes(String(entry.id))) return false;
												if (acHideInstalled && acKind === "mods") { if (entry.provider === "modrinth" && instMr.has(String(entry.id))) return false; if (entry.provider === "curseforge" && instCf.has(Number(entry.id))) return false; }
												return true;
											});
											if (visible.length === 0) return <div className="empty"><Search size={28} /><b>{tr("catalog.empty.title")}</b><span>{tr("catalog.empty.add")}</span></div>;
											const hasMore = (acSource !== "modrinth" && acPaging.cfLoaded < acPaging.cfTotal) || (acSource !== "curseforge" && acPaging.mrLoaded < acPaging.mrTotal);
											const buildAc = (entry: CatalogEntry) => {
												const isMr = entry.provider === "modrinth", isInstalled = acKind === "mods" && (isMr ? instMr.has(String(entry.id)) : instCf.has(Number(entry.id)));
												const isFav = acFavorites.includes(String(entry.id)), installingThis = isKeyRunning(`ac:${entry.provider}:${profileInstance.id}:${entry.id}`);
												const downloadingThis = isKeyRunning(isMr ? `card-mr-dl:${entry.id}` : `card-cf-dl:${entry.id}`);
												return { isMr, isInstalled, isFav, installingThis, downloadingThis, openDetail: () => (isMr ? openModrinthProject(entry.raw) : openFiles(entry.raw)), onDownload: () => (isMr ? handleMrCardDownload(entry.raw, acKind, acUseVersion ? profileInstance.meta?.minecraftVersion : undefined) : handleCardDownload(entry.raw, acKind, acUseVersion ? profileInstance.meta?.minecraftVersion : undefined)) };
											};
											return (
												<>
													{acView === "tiles" && <div className="cat-tiles-grid" style={{ ["--tile-min" as any]: `${acTileSize}px` }}>{visible.map(entry => { const d = buildAc(entry); return (
														<div className="cat-tile" key={entry.uid} onClick={d.openDetail}>
															<div className="cat-tile-media">{entry.logoUrl ? <img src={entry.logoUrl} alt={entry.title} loading="lazy" decoding="async" onError={e => handleCatalogImgError(e, entry.logoFallbackUrl)} /> : <Package size={34} />}{renderSourceBadges(entry, true)}<button type="button" className={`cat-tile-fav ${d.isFav ? "fav" : ""}`} title={tr("catalog.favorite")} onClick={e => { e.stopPropagation(); toggleFavorite(entry.id); }}><Star size={13} /></button><span className={`cat-tile-badge ${entry.isFeatured ? "pop" : "gem"}`}>{entry.isFeatured ? tr("catalog.popular") : tr("catalog.gem")}</span><div className="cat-tile-hover-actions" onClick={e => e.stopPropagation()}><button type="button" className={`cat-tile-act ${d.isInstalled ? "" : "primary"}`} disabled={d.installingThis} onClick={() => openEntryVersionPicker(entry, acKind, "install", profileInstance)}>{d.installingThis ? "..." : d.isInstalled ? tr("catalog.installed") : tr("catalog.install")}</button><button type="button" className="cat-tile-act" title={tr("catalog.downloadFile")} disabled={d.downloadingThis} onClick={() => openEntryVersionPicker(entry, acKind, "download", profileInstance)}><Download size={12} /></button></div></div>
															<div className="cat-tile-body"><b title={entry.title}>{entry.title}</b><div className="cat-tile-sub"><span>{tr("common.by", { name: entry.author })}</span><small>{fmt(entry.downloads)}</small></div></div>
														</div>
													); })}</div>}
													{acView === "table" && <div className="cat-table-wrap"><table className="cat-table"><thead><tr><th>{tr("catalog.col.project")}</th><th>{tr("catalog.col.categories")}</th><th>{tr("catalog.col.downloads")}</th><th>{tr("catalog.col.updated")}</th><th style={{ textAlign: "right" }}>{tr("catalog.col.actions")}</th></tr></thead><tbody>{visible.map(entry => { const d = buildAc(entry); return (
														<tr key={entry.uid} onClick={d.openDetail}><td><div className="cat-table-proj"><div className="cat-table-icon">{entry.logoUrl ? <img src={entry.logoUrl} alt={entry.title} loading="lazy" decoding="async" onError={e => handleCatalogImgError(e, entry.logoFallbackUrl)} /> : <Package size={16} />}</div><div className="cat-table-title"><div className="cat-table-title-line"><b>{entry.title}</b>{renderSourceBadges(entry)}</div><span>{tr("common.by", { name: entry.author })}</span></div></div></td><td><div className="cat-table-tags">{entry.categories.slice(0, 2).map((t, i) => <span key={`${t}-${i}`}>{t}</span>)}</div></td><td className="cat-table-num">{fmt(entry.downloads)}</td><td className="cat-table-num">{entry.dateModified ? new Date(entry.dateModified).toLocaleDateString(locale) : "—"}</td><td onClick={e => e.stopPropagation()}><div className="cat-table-actions"><button type="button" className={`ac-fav-btn ${d.isFav ? "fav" : ""}`} onClick={() => toggleFavorite(entry.id)} title={tr("catalog.favorite")}><Star size={14} /></button><button type="button" className={d.isInstalled ? "ghost-btn" : "download-btn"} disabled={d.installingThis} onClick={() => openEntryVersionPicker(entry, acKind, "install", profileInstance)}>{d.installingThis ? "..." : d.isInstalled ? tr("catalog.installed") : tr("catalog.install")}</button><button type="button" className="ghost-btn" title={tr("catalog.downloadFile")} disabled={d.downloadingThis} onClick={() => openEntryVersionPicker(entry, acKind, "download", profileInstance)}><Download size={13} /></button></div></td></tr>
													); })}</tbody></table></div>}
													{acView === "list" && <div className="ac-list">{visible.map(entry => { const d = buildAc(entry); return (
														<div className="ac-row" key={entry.uid}><div className="ac-row-logo" onClick={d.openDetail}>{entry.logoUrl ? <img src={entry.logoUrl} alt={entry.title} loading="lazy" decoding="async" onError={e => handleCatalogImgError(e, entry.logoFallbackUrl)} /> : <Package size={30} />}<span className={`ac-badge ${entry.isFeatured ? "pop" : "gem"}`}>{entry.isFeatured ? tr("catalog.popular") : tr("catalog.gem")}</span></div><div className="ac-row-main"><div className="ac-row-title-line"><b onClick={d.openDetail}>{entry.title}</b>{renderSourceBadges(entry)}<span className="ac-row-author">{tr("common.by", { name: entry.author })}</span><button type="button" className={`ac-fav-btn ${d.isFav ? "fav" : ""}`} onClick={() => toggleFavorite(entry.id)} title={tr("catalog.favorite")}><Star size={13} /></button></div><p className="ac-row-summary">{entry.summary || tr("catalog.noSummary")}</p><div className="ac-row-tags">{entry.categories.map((c, idx) => <span key={`${c}-${idx}`}>{c}</span>)}</div><div className="ac-row-meta"><span>{tr("catalog.downloadsCount", { n: fmt(entry.downloads) })}</span><span>·</span><span>{entry.dateModified ? new Date(entry.dateModified).toLocaleDateString(locale) : "—"}</span><span>·</span><span>{entry.sizeLabel}</span></div></div><div className="ac-row-actions"><button className={d.isInstalled ? "ghost-btn" : "cf-play-btn ac-install-btn"} disabled={d.installingThis} onClick={() => openEntryVersionPicker(entry, acKind, "install", profileInstance)}>{d.installingThis ? tr("catalog.installing") : d.isInstalled ? tr("catalog.installed") : tr("catalog.install")}</button><div className="ac-row-sub-actions"><button className="ghost-btn" disabled={d.downloadingThis} onClick={() => openEntryVersionPicker(entry, acKind, "download", profileInstance)}><Download size={13} />{d.downloadingThis ? "..." : tr("catalog.download")}</button><button className="ghost-btn" onClick={d.openDetail}>{tr("catalog.versions")}</button></div></div></div>
													); })}</div>}
													{hasMore && <div className="load-more-wrap"><div ref={acSentinelRef} className="scroll-sentinel" aria-hidden="true" /><button className="load-more" disabled={acLoadingMore} onClick={() => runAddContentSearch(true)}>{acLoadingMore ? tr("catalog.loadingMore") : tr("catalog.loadMore")} <ChevronDown size={15} /></button></div>}
												</>
											);
										})()}
									</div>
									{acFiltersOpen && (
										<aside className="cat-sidebar">
											<div className="cat-sidebar-head"><b>{tr("catalog.filters")}</b>{(acSelectedCatKeys.length > 0 || acHideInstalled || acOnlyFavorites) && <button type="button" className="text-btn" onClick={() => { setAcSelectedCatKeys([]); setAcHideInstalled(false); setAcOnlyFavorites(false); }}>{tr("common.reset")}</button>}</div>
											<label className="ac-check"><input type="checkbox" checked={acHideInstalled} disabled={acKind !== "mods"} onChange={e => setAcHideInstalled(e.target.checked)} /><span>{tr("catalog.hideInstalled")}</span></label>
											<label className="ac-check"><input type="checkbox" checked={acOnlyFavorites} onChange={e => setAcOnlyFavorites(e.target.checked)} /><span>{tr("catalog.onlyFavorites")}</span></label>
											{acKind === "mods" && profileInstance.runtimeStatus?.loaderType && profileInstance.runtimeStatus.loaderType !== "vanilla" && <div className="ac-filter-section"><div className="ac-filter-head">{tr("profile.set.loader")}</div><div className="ac-locked-row"><label className="ac-check"><input type="checkbox" checked={acUseLoader} disabled={acLoaderLocked} onChange={e => setAcUseLoader(e.target.checked)} /><span>{profileInstance.runtimeStatus.loaderType.toUpperCase()}</span></label><button type="button" className="ac-lock-btn" title={acLoaderLocked ? tr("catalog.unlock") : tr("catalog.lock")} onClick={() => setAcLoaderLocked(v => !v)}>{acLoaderLocked ? <Lock size={13} /> : <Unlock size={13} />}</button></div></div>}
											{profileInstance.meta?.minecraftVersion && <div className="ac-filter-section"><div className="ac-filter-head">{tr("catalog.gameVersion")}</div><div className="ac-locked-row"><label className="ac-check"><input type="checkbox" checked={acUseVersion} disabled={acVersionLocked} onChange={e => setAcUseVersion(e.target.checked)} /><span>{profileInstance.meta.minecraftVersion}</span></label><button type="button" className="ac-lock-btn" title={acVersionLocked ? tr("catalog.unlock") : tr("catalog.lock")} onClick={() => setAcVersionLocked(v => !v)}>{acVersionLocked ? <Lock size={13} /> : <Unlock size={13} />}</button></div></div>}
											<div className="ac-filter-section"><button type="button" className="ac-cat-toggle" onClick={() => setAcCategoriesOpen(v => !v)}><span>{tr("catalog.categories")}</span>{acCategoriesOpen ? <ChevronUp size={14} /> : <ChevronDown size={14} />}</button>{acCategoriesOpen && <div className="ac-cat-list">{acCategories.map(cat => <label className="ac-check" key={cat.key}><input type="checkbox" checked={acSelectedCatKeys.includes(cat.key)} onChange={() => setAcSelectedCatKeys(prev => (prev.includes(cat.key) ? prev.filter(x => x !== cat.key) : [...prev, cat.key]))} /><span>{cat.name}</span></label>)}</div>}</div>
										</aside>
									)}
								</div>
							</div>
						);
					})()}

					{page === "catalog" && (
						<div className="cat-shell page-anim" key="page-catalog">
							<div className="cat-top-search">
								<div className="view-toggle">
									{catSourceOptions.map(src => (
										<button key={src} className={catalogSource === src ? "active" : ""} onClick={() => { setCatalogSource(src); setCatSelectedCatKeys([]); searchCatalog({ source: src, categoryKeys: [], append: false }); }}>
											{src === "all" ? tr("common.all") : src === "curseforge" ? "CurseForge" : src === "modrinth" ? "Modrinth" : "ModpackIndex"}
										</button>
									))}
								</div>
								<div className="searchbox cat-searchbox">
									<Search size={17} />
									<input ref={catSearchRef} value={query} onChange={e => setQuery(e.target.value)} onKeyDown={e => e.key === "Enter" && searchCatalog({ append: false })} placeholder={tr("catalog.searchPlaceholder", { kind: tr(`${activeKindTab.labelKey}.lower`) })} />
									{query ? <button type="button" className="ac-lock-btn" title={tr("common.clear")} onClick={() => { setQuery(""); searchCatalog({ query: "", append: false }); }}><X size={14} /></button> : <span className="search-kbd">Ctrl K</span>}
									<button type="button" onClick={() => searchCatalog({ append: false })}>{tr("common.search")}</button>
								</div>
								{kind === "modpacks" ? (
									<button className="ghost-btn cat-side-act" disabled={importingZip} onClick={handleImportModpack}><Download size={14} />{tr("catalog.importZip")}</button>
								) : (
									<div className="catalog-profile-picker cat-profile-picker"><span>{tr("catalog.target")}</span><select value={targetInstanceId} onChange={e => setTargetInstanceId(e.target.value)} disabled={instances.length === 0}>{instances.length ? instances.map(inst => <option key={inst.id} value={inst.id}>{inst.meta?.name || inst.name}</option>) : <option value="">{tr("catalog.noProfiles")}</option>}</select></div>
								)}
								<button type="button" className="icon-btn" title={tr("common.refresh")} onClick={() => searchCatalog({ append: false })}><RefreshCw size={16} /></button>
							</div>
							<div className="cat-toolbar">
								<div className="cat-toolbar-left">
									<div className="cat-menu-anchor">
										<button type="button" className="cat-dropdown-trigger" onClick={() => { const n = !catTypeMenuOpen; closeCatMenus(); setCatTypeMenuOpen(n); }}><activeKindTab.icon size={15} /><span>{tr(activeKindTab.labelKey)}</span>{catTypeMenuOpen ? <ChevronUp size={14} /> : <ChevronDown size={14} />}</button>
										{catTypeMenuOpen && <div className="cat-menu cat-type-menu">{tabs.map(t => <button key={t.id} type="button" className={kind === t.id ? "active" : ""} onClick={() => { setKind(t.id); setCatTypeMenuOpen(false); setCatSelectedCatKeys([]); const nextSrc = t.id !== "modpacks" && catalogSource === "modpackindex" ? "all" : catalogSource; if (nextSrc !== catalogSource) setCatalogSource(nextSrc); const nextLd = t.id === "resourcepacks" || t.id === "shaders" ? "" : catLoader; if (t.id === "resourcepacks" || t.id === "shaders") setCatLoader(""); searchCatalog({ kind: t.id, source: nextSrc, categoryKeys: [], loader: nextLd, append: false }); }}><span className="cat-menu-label"><t.icon size={14} />{tr(t.labelKey)}</span>{kind === t.id && <Check size={14} />}</button>)}</div>}
									</div>
									{(version || catLoader || mpiFilters.includedMods.length > 0 || mpiFilters.excludedMods.length > 0 || mpiFilters.authorQuery.trim()) && (
										<div className="cat-active-pills">
											{version && <span className="ac-chip">{version}<button type="button" onClick={() => { setVersion(""); setCatVersionInput(""); searchCatalog({ version: "", append: false }); }}><X size={11} /></button></span>}
											{catLoader && <span className="ac-chip">{catLoader.toUpperCase()}<button type="button" onClick={() => { setCatLoader(""); searchCatalog({ loader: "", append: false }); }}><X size={11} /></button></span>}
											{mpiFilters.authorQuery.trim() && <span className="ac-chip">{mpiFilters.authorQuery.trim()}<button type="button" onClick={() => setMpiFilters(p => ({ ...p, authorQuery: "" }))}><X size={11} /></button></span>}
											{kind === "modpacks" && mpiFilters.includedMods.map(m => <span key={`inc-${m.id}`} className="mpi-chip"><span>+ {m.name}</span><button type="button" onClick={() => setMpiFilters(p => ({ ...p, includedMods: p.includedMods.filter(x => x.id !== m.id) }))}><X size={11} /></button></span>)}
											{kind === "modpacks" && mpiFilters.excludedMods.map(m => <span key={`exc-${m.id}`} className="mpi-chip exclude"><span>− {m.name}</span><button type="button" onClick={() => setMpiFilters(p => ({ ...p, excludedMods: p.excludedMods.filter(x => x.id !== m.id) }))}><X size={11} /></button></span>)}
										</div>
									)}
								</div>
								<div className="cat-toolbar-count">{tr("catalog.found", { n: catTotalCount.toLocaleString(locale) })}</div>
								<div className="cat-toolbar-right">
									<div className="cat-menu-anchor"><button type="button" className="cat-tool-btn" onClick={() => { const n = !catSortMenuOpen; closeCatMenus(); setCatSortMenuOpen(n); }}><span>{tr("sort.label")} <b>{tr(acSortOptions.find(s => s.id === catSortField)?.labelKey || "sort.featured")}</b></span><ChevronDown size={14} /></button>{catSortMenuOpen && <div className="cat-menu cat-sort-menu">{acSortOptions.map(opt => <button key={opt.id} type="button" className={catSortField === opt.id ? "active" : ""} onClick={() => { setCatSortField(opt.id); setCatSortMenuOpen(false); searchCatalog({ sortField: opt.id, append: false }); }}><span>{tr(opt.labelKey)}</span>{catSortField === opt.id && <Check size={14} />}</button>)}</div>}</div>
									<button type="button" className={`cat-tool-btn ${catFiltersOpen ? "active" : ""}`} onClick={() => { closeCatMenus(); setCatFiltersOpen(v => !v); }}><Filter size={14} /><span>{tr("catalog.filters")}</span>{((catLoader ? 1 : 0) + (version.trim() ? 1 : 0) + (catHideInstalled ? 1 : 0) + (catOnlyFavorites ? 1 : 0) + catSelectedCatKeys.length + mpiFilterBadgeCount) > 0 && <span className="cat-filter-count">{(catLoader ? 1 : 0) + (version.trim() ? 1 : 0) + (catHideInstalled ? 1 : 0) + (catOnlyFavorites ? 1 : 0) + catSelectedCatKeys.length + mpiFilterBadgeCount}</span>}</button>
									{catView === "tiles" && <div className="cat-menu-anchor"><button type="button" className={`cat-size-badge-btn ${catTileSizeMenuOpen ? "active" : ""}`} title={tr("view.tileSize")} onClick={() => { const n = !catTileSizeMenuOpen; closeCatMenus(); setCatTileSizeMenuOpen(n); }}><span>{tileSizeLabel}</span></button>{catTileSizeMenuOpen && <div className="cat-menu cat-size-popover"><div className="cat-size-popover-head"><span>{tr("view.tileSize")}</span><b>{tileSizeLabel}</b></div><input className="cat-size-slider" type="range" min={148} max={256} step={4} value={catTileSize} onChange={e => changeCatTileSize(Number(e.target.value))} /><div className="cat-size-marks"><button type="button" onClick={() => changeCatTileSize(156)}>S</button><button type="button" onClick={() => changeCatTileSize(192)}>M</button><button type="button" onClick={() => changeCatTileSize(242)}>L</button></div></div>}</div>}
									<div className="cat-menu-anchor"><button type="button" className={`cat-icon-tool-btn ${catViewMenuOpen ? "active" : ""}`} title={tr("view.label")} onClick={() => { const n = !catViewMenuOpen; closeCatMenus(); setCatViewMenuOpen(n); }}>{catView === "tiles" ? <LayoutGrid size={16} /> : catView === "table" ? <Table size={16} /> : <List size={16} />}</button>{catViewMenuOpen && <div className="cat-menu cat-view-menu"><button type="button" className={catView === "tiles" ? "active" : ""} onClick={() => changeCatView("tiles")}><span className="cat-menu-label"><LayoutGrid size={14} />{tr("view.tiles")}</span>{catView === "tiles" && <Check size={14} />}</button><button type="button" className={catView === "table" ? "active" : ""} onClick={() => changeCatView("table")}><span className="cat-menu-label"><Table size={14} />{tr("view.table")}</span>{catView === "table" && <Check size={14} />}</button><button type="button" className={catView === "list" ? "active" : ""} onClick={() => changeCatView("list")}><span className="cat-menu-label"><List size={14} />{tr("view.list")}</span>{catView === "list" && <Check size={14} />}</button></div>}</div>
								</div>
							</div>
							<div className={`cat-workspace ${catFiltersOpen ? "with-filters" : ""}`}>
								<div className="cat-results">
									{loading ? <div className="empty"><div className="spinner" /><span>{tr("catalog.loading")}</span></div> : (() => {
										const authorFilterLc = !isUsingMpi ? mpiFilters.authorQuery.trim().toLowerCase() : "";
										const visibleList = catalogEntries.filter(entry => {
											if (catOnlyFavorites && !acFavorites.includes(String(entry.id))) return false;
											if (authorFilterLc && !entry.author.toLowerCase().includes(authorFilterLc)) return false;
											if (catHideInstalled && kind === "mods" && targetInstanceId) {
												if (entry.provider === "modrinth" && targetInstalledMods.mr.has(String(entry.id))) return false;
												if (entry.provider === "curseforge" && targetInstalledMods.cf.has(Number(entry.id))) return false;
											}
											return true;
										});
										if (visibleList.length === 0) return (
											<div className="empty">
												<Search size={30} /><b>{tr("catalog.empty.title")}</b><span>{tr("catalog.empty.catalog")}</span>
												{(catLoader || version || catSelectedCatKeys.length > 0 || catHideInstalled || catOnlyFavorites || mpiFilterBadgeCount > 0) && (
													<button className="ghost-btn" onClick={() => { setVersion(""); setCatVersionInput(""); setCatLoader(""); setCatSelectedCatKeys([]); setCatHideInstalled(false); setCatOnlyFavorites(false); setMpiFilters(EMPTY_MPI_FILTERS); searchCatalog({ version: "", loader: "", categoryKeys: [], mpiFiltersOverride: EMPTY_MPI_FILTERS, append: false }); }}>{tr("catalog.resetFilters")}</button>
												)}
												{isUsingMpi && mpiFinderUrl && <a className="mpi-finder-link" href={mpiFinderUrl} target="_blank" rel="noreferrer"><ExternalLink size={13} />{tr("catalog.mpi.openFinder")}</a>}
											</div>
										);
										const hasMore = isUsingMpi ? catPaging.mpiHasMore : (catalogSource !== "modrinth" && catPaging.cfLoaded < catPaging.cfTotal) || (catalogSource !== "curseforge" && catPaging.mrLoaded < catPaging.mrTotal);
										const buildAct = (entry: CatalogEntry) => {
											const isMr = entry.provider === "modrinth", isMpi = entry.provider === "modpackindex", isFav = acFavorites.includes(String(entry.id));
											const installingPack = isMpi ? false : isMr ? tasks.some(t => t.status === "running" && t.itemKey?.startsWith(`mr-pack:${entry.id}:`)) : tasks.some(t => t.status === "running" && t.itemKey?.startsWith(`cf-pack:${entry.id}:`));
											const installingContent = isMpi ? false : isMr ? isKeyRunning(`card-mr-inst:${targetInstanceId}:${entry.id}`) : isKeyRunning(`card-cf-inst:${targetInstanceId}:${entry.id}`);
											const downloadingFile = isMpi ? false : isMr ? isKeyRunning(`card-mr-dl:${entry.id}`) : isKeyRunning(`card-cf-dl:${entry.id}`);
											const openDetail = () => {
												if (isMpi) { if (entry.raw?.url) window.open(entry.raw.url, "_blank", "noopener,noreferrer"); return; }
												if (isMr) openModrinthProject(entry.raw); else openFiles(entry.raw);
											};
											const ctk = kind === "resourcepacks" ? "resourcepacks" : kind === "shaders" ? "shaders" : "mods";
											const onInstallAction = () => {
											  if (isMpi) {
											    openDetail();
											    return;
											  }
										  
											  openEntryVersionPicker(entry, kind, "install");
											};

											const onDownloadAction = () => {
											  if (isMpi) {
											    if (entry.mpiId) void openMpiModsModal(entry.mpiId, entry.title);
											    return;
											  }
										  
											  openEntryVersionPicker(entry, kind, "download");
											};
											const primaryBusy = kind === "modpacks" ? installingPack : installingContent;
											const primaryDisabled = isMpi ? false : (kind === "modpacks" ? installingPack : installingContent || !targetInstanceId);
											return { isMr, isMpi, isFav, downloadingFile, openDetail, onInstallAction, onDownloadAction, primaryBusy, primaryDisabled };
										};
										return (
											<>
												{catView === "tiles" && <div className="cat-tiles-grid" style={{ ["--tile-min" as any]: `${catTileSize}px` }}>{visibleList.map(entry => { const d = buildAct(entry); return (
													<div className="cat-tile" key={entry.uid} onClick={d.openDetail}>
														<div className="cat-tile-media">
															{entry.logoUrl ? <img src={entry.logoUrl} alt={entry.title} loading="lazy" decoding="async" onError={e => handleCatalogImgError(e, entry.logoFallbackUrl)} /> : <Package size={34} />}
															{renderSourceBadges(entry, true)}
															<button type="button" className={`cat-tile-fav ${d.isFav ? "fav" : ""}`} title={tr("catalog.favorite")} onClick={e => { e.stopPropagation(); toggleFavorite(entry.id); }}><Star size={13} /></button>
															<span className={`cat-tile-badge ${entry.isFeatured ? "pop" : "gem"}`}>{entry.isFeatured ? tr("catalog.popular") : tr("catalog.gem")}</span>
															<div className="cat-tile-hover-actions" onClick={e => e.stopPropagation()}>
																{(kind === "modpacks" || instances.length > 0) && <button type="button" className="cat-tile-act primary" disabled={d.primaryDisabled} onClick={d.onInstallAction}>{d.isMpi ? <ExternalLink size={12} /> : kind === "modpacks" ? <Package size={12} /> : <Plus size={12} />}{d.isMpi ? (tr("catalog.mpi.site")) : d.primaryBusy ? "..." : kind === "modpacks" ? tr("catalog.install") : tr("catalog.toProfile")}</button>}
																{entry.mpiId && d.isMpi ? <button type="button" className="cat-tile-act" title={tr("catalog.mpi.modsListTitle")} onClick={() => void openMpiModsModal(entry.mpiId!, entry.title)}><Blocks size={12} /></button> : !d.isMpi && <button type="button" className="cat-tile-act" title={tr("catalog.downloadFile")} disabled={d.downloadingFile} onClick={d.onDownloadAction}><Download size={12} /></button>}
															</div>
														</div>
														<div className="cat-tile-body"><b title={entry.title}>{entry.title}</b><div className="cat-tile-sub"><span>{tr("common.by", { name: entry.author })}</span><small>{fmt(entry.downloads)}</small></div></div>
													</div>
												); })}</div>}
												{catView === "table" && <div className="cat-table-wrap"><table className="cat-table"><thead><tr><th>{tr("catalog.col.project")}</th><th>{tr("catalog.col.categories")}</th><th>{tr("catalog.col.downloads")}</th><th>{tr("catalog.col.updated")}</th><th style={{ textAlign: "right" }}>{tr("catalog.col.actions")}</th></tr></thead><tbody>{visibleList.map(entry => { const d = buildAct(entry); return (
													<tr key={entry.uid} onClick={d.openDetail}><td><div className="cat-table-proj"><div className="cat-table-icon">{entry.logoUrl ? <img src={entry.logoUrl} alt={entry.title} loading="lazy" decoding="async" onError={e => handleCatalogImgError(e, entry.logoFallbackUrl)} /> : <Package size={16} />}</div><div className="cat-table-title"><div className="cat-table-title-line"><b>{entry.title}</b>{renderSourceBadges(entry)}</div><span>{tr("common.by", { name: entry.author })}</span></div></div></td><td><div className="cat-table-tags">{entry.categories.slice(0, 2).map((t, i) => <span key={`${t}-${i}`}>{t}</span>)}</div></td><td className="cat-table-num">{fmt(entry.downloads)}</td><td className="cat-table-num">{entry.dateModified ? new Date(entry.dateModified).toLocaleDateString(locale) : "—"}</td><td onClick={e => e.stopPropagation()}><div className="cat-table-actions"><button type="button" className={`ac-fav-btn ${d.isFav ? "fav" : ""}`} onClick={() => toggleFavorite(entry.id)} title={tr("catalog.favorite")}><Star size={14} /></button>{entry.mpiId && <button type="button" className="ghost-btn" title={tr("catalog.mpi.modsListTitle")} onClick={() => void openMpiModsModal(entry.mpiId!, entry.title)}><Blocks size={13} /></button>}{(kind === "modpacks" || instances.length > 0) && <button type="button" className="download-btn" disabled={d.primaryDisabled} onClick={d.onInstallAction}>{d.isMpi ? (tr("catalog.mpi.site")) : d.primaryBusy ? "..." : kind === "modpacks" ? tr("catalog.install") : tr("catalog.toProfile")}</button>}{!d.isMpi && <button type="button" className="ghost-btn" title={tr("catalog.downloadFile")} disabled={d.downloadingFile} onClick={d.onDownloadAction}><Download size={13} /></button>}</div></td></tr>
												); })}</tbody></table></div>}
												{catView === "list" && <div className="ac-list">{visibleList.map(entry => { const d = buildAct(entry); return (
													<div className="ac-row" key={entry.uid}><div className="ac-row-logo" onClick={d.openDetail}>{entry.logoUrl ? <img src={entry.logoUrl} alt={entry.title} loading="lazy" decoding="async" onError={e => handleCatalogImgError(e, entry.logoFallbackUrl)} /> : <Package size={30} />}<span className={`ac-badge ${entry.isFeatured ? "pop" : "gem"}`}>{entry.isFeatured ? tr("catalog.popular") : tr("catalog.gem")}</span></div><div className="ac-row-main"><div className="ac-row-title-line"><b onClick={d.openDetail}>{entry.title}</b>{renderSourceBadges(entry)}<span className="ac-row-author">{tr("common.by", { name: entry.author })}</span><button type="button" className={`ac-fav-btn ${d.isFav ? "fav" : ""}`} onClick={() => toggleFavorite(entry.id)} title={tr("catalog.favorite")}><Star size={13} /></button></div><p className="ac-row-summary">{entry.summary || tr("catalog.noSummary")}</p><div className="ac-row-tags">{entry.categories.map((c, idx) => <span key={`${c}-${idx}`}>{c}</span>)}</div><div className="ac-row-meta"><span>{tr("catalog.downloadsCount", { n: fmt(entry.downloads) })}</span><span>·</span><span>{entry.dateModified ? new Date(entry.dateModified).toLocaleDateString(locale) : "—"}</span><span>·</span><span>{entry.sizeLabel}</span></div></div><div className="ac-row-actions">{(kind === "modpacks" || instances.length > 0) && <button type="button" className="cf-play-btn ac-install-btn" disabled={d.primaryDisabled} onClick={d.onInstallAction}>{d.isMpi ? (tr("catalog.mpi.open")) : d.primaryBusy ? tr("catalog.installing") : kind === "modpacks" ? tr("catalog.install") : tr("catalog.toProfile")}</button>}<div className="ac-row-sub-actions">{entry.mpiId && <button type="button" className="ghost-btn" onClick={() => void openMpiModsModal(entry.mpiId!, entry.title)}><Blocks size={13} />{tr("catalog.mpi.modsShort")}</button>}{!d.isMpi && <><button type="button" className="ghost-btn" disabled={d.downloadingFile} onClick={d.onDownloadAction}><Download size={13} />{d.downloadingFile ? "..." : tr("catalog.download")}</button><button type="button" className="ghost-btn" onClick={d.openDetail}>{tr("catalog.versions")}</button></>}</div></div></div>
												); })}</div>}
												{hasMore && <div className="load-more-wrap"><div ref={catSentinelRef} className="scroll-sentinel" aria-hidden="true" /><button className="load-more" disabled={catLoadingMore} onClick={() => searchCatalog({ append: true })}>{catLoadingMore ? tr("catalog.loadingMore") : tr("catalog.loadMore")} <ChevronDown size={15} /></button></div>}
											</>
										);
									})()}
								</div>
								{catFiltersOpen && (
									<aside className="cat-sidebar">
										<div className="cat-sidebar-head">
											<b>{tr("catalog.filters")}</b>
											{(catLoader || version || catSelectedCatKeys.length > 0 || catHideInstalled || catOnlyFavorites || mpiFilterBadgeCount > 0) && (
												<button type="button" className="text-btn" onClick={() => { setVersion(""); setCatVersionInput(""); setCatLoader(""); setCatSelectedCatKeys([]); setCatHideInstalled(false); setCatOnlyFavorites(false); setMpiFilters(EMPTY_MPI_FILTERS); searchCatalog({ version: "", loader: "", categoryKeys: [], mpiFiltersOverride: EMPTY_MPI_FILTERS, append: false }); }}>{tr("common.reset")}</button>
											)}
										</div>
										<label className="ac-check"><input type="checkbox" checked={catHideInstalled} disabled={kind !== "mods" || !targetInstanceId} onChange={e => setCatHideInstalled(e.target.checked)} /><span>{tr("catalog.hideInstalled")}</span></label>
										<label className="ac-check"><input type="checkbox" checked={catOnlyFavorites} onChange={e => setCatOnlyFavorites(e.target.checked)} /><span>{tr("catalog.onlyFavorites")}</span></label>
										{(kind === "mods" || kind === "modpacks") && !isUsingMpi && (
											<div className="ac-filter-section"><button type="button" className="ac-cat-toggle" onClick={() => setCatLoaderOpen(v => !v)}><span>{tr("profile.set.loader")}</span>{catLoaderOpen ? <ChevronUp size={14} /> : <ChevronDown size={14} />}</button>{catLoaderOpen && <div className="cat-loader-pills">{[{ id: "", label: tr("common.any") }, { id: "forge", label: "Forge" }, { id: "fabric", label: "Fabric" }, { id: "neoforge", label: "NeoForge" }].map(ld => <button key={ld.id || "all"} type="button" className={`cat-filter-pill ${catLoader === ld.id ? "active" : ""}`} onClick={() => { setCatLoader(ld.id); searchCatalog({ loader: ld.id, append: false }); }}>{ld.label}</button>)}</div>}</div>
										)}
										<div className="ac-filter-section">
											<div className="ac-filter-head">{tr("catalog.gameVersion")}</div>
											<input className="cat-version-input" value={catVersionInput} onChange={e => setCatVersionInput(e.target.value)} onKeyDown={e => { if (e.key === "Enter") { const nv = catVersionInput.trim(); setVersion(nv); searchCatalog({ version: nv, append: false }); } }} placeholder={tr("catalog.versionPlaceholder")} />
											<div className="cat-version-chips"><button type="button" className={`cat-filter-pill ${version === "" ? "active" : ""}`} onClick={() => { setVersion(""); setCatVersionInput(""); searchCatalog({ version: "", append: false }); }}>{tr("common.all")}</button>{QUICK_MC_VERSIONS.map(v => <button key={v} type="button" className={`cat-filter-pill ${version === v ? "active" : ""}`} onClick={() => { setVersion(v); setCatVersionInput(v); searchCatalog({ version: v, append: false }); }}>{v}</button>)}</div>
										</div>
										{kind === "modpacks" ? (
											<ModpackIndexFilters
												value={mpiFilters}
												onChange={setMpiFilters}
												onApplyAuthor={author => setMpiFilters(p => ({ ...p, authorQuery: author }))}
												query={query}
												mcVersion={version}
												finderUrl={mpiFinderUrl}
												isMpiMode={isUsingMpi}
											/>
										) : (
											<div className="ac-filter-section">
												<div className="ac-filter-head">{tr("catalog.authorLabel")}</div>
												<input className="cat-version-input" value={mpiFilters.authorQuery} onChange={e => setMpiFilters(p => ({ ...p, authorQuery: e.target.value }))} placeholder={tr("catalog.authorPlaceholder")} />
											</div>
										)}
										{!isUsingMpi && (
											<div className="ac-filter-section"><button type="button" className="ac-cat-toggle" onClick={() => setCatCategoriesOpen(v => !v)}><span>{tr("catalog.categories")}</span>{catCategoriesOpen ? <ChevronUp size={14} /> : <ChevronDown size={14} />}</button>{catCategoriesOpen && <div className="ac-cat-list">{catCategories.map(cat => <label className="ac-check" key={cat.key}><input type="checkbox" checked={catSelectedCatKeys.includes(cat.key)} onChange={() => { const nk = catSelectedCatKeys.includes(cat.key) ? catSelectedCatKeys.filter(x => x !== cat.key) : [...catSelectedCatKeys, cat.key]; setCatSelectedCatKeys(nk); searchCatalog({ categoryKeys: nk, append: false }); }} /><span>{cat.name}</span></label>)}</div>}</div>
										)}
									</aside>
								)}
							</div>
						</div>
					)}
				</div>
			</main>

			{mpiModsModal && (
				<ModalBackdrop onClose={() => setMpiModsModal(null)}>
					<div className="mpi-mods-modal" onClick={e => e.stopPropagation()}>
						<div className="mpi-mods-modal-head">
							<div><h3>{mpiModsModal.title}</h3><small style={{ color: "#8f95ab" }}>ModpackIndex · {tr("catalog.mpi.modsCount", { n: mpiModsModal.total || mpiModsModal.items.length })}</small></div>
							<button className="icon-btn" onClick={() => setMpiModsModal(null)} title={tr("common.close")}><X size={17} /></button>
						</div>
						<div className="mpi-mods-modal-list">
							{mpiModsModal.loading ? <div className="empty compact"><div className="spinner" /><span>{tr("catalog.loading")}</span></div> : mpiModsModal.error ? <div className="empty compact"><AlertTriangle size={22} /><span>{mpiModsModal.error}</span></div> : mpiModsModal.items.length === 0 ? <div className="empty compact"><span>{tr("catalog.mpi.modsUnavailable")}</span></div> : mpiModsModal.items.map(m => (
								<div className="mpi-mod-row" key={m.id}>
									{m.thumbnailUrl ? <img src={m.thumbnailUrl} alt="" loading="lazy" /> : <Blocks size={18} />}
									<div className="mpi-mod-row-main"><b>{m.name}</b>{m.authors?.length > 0 && <small>{m.authors.join(", ")}</small>}</div>
									{m.curseId ? <button type="button" className="ghost-btn" onClick={() => { setMpiModsModal(null); void openFiles({ id: m.curseId!, classId: 6, name: m.name }); }}>CF</button> : m.modrinthId ? <button type="button" className="ghost-btn" onClick={() => { setMpiModsModal(null); void openModrinthProject(m.modrinthId!); }}>MR</button> : m.url ? <a className="ghost-btn" href={m.url} target="_blank" rel="noreferrer"><ExternalLink size={13} /></a> : null}
								</div>
							))}
						</div>
					</div>
				</ModalBackdrop>
			)}

			{selected && (
				<ModalBackdrop className="modal-backdrop detail-backdrop" onClose={closeCfModal}>
					<div className="detail-modal" onClick={e => e.stopPropagation()}>
						<div className="detail-cover" style={{ backgroundImage: details?.screenshots?.[0]?.url ? `linear-gradient(90deg,#10121bed,#10121b88),url("${details.screenshots[0].url}")` : undefined }}>
							<div className="detail-cover-top"><span className="eyebrow">{tr("detail.cfEyebrow", { id: selected.id })}</span><button className="icon-btn" onClick={closeCfModal} title={tr("common.close")}><X /></button></div>
							<div className="detail-project"><div className="detail-project-logo">{details?.logo?.url || selected.logo?.url ? <img src={details?.logo?.url || selected.logo?.url} alt={tr("detail.logo")} decoding="async" /> : <Package size={28} />}</div><div><h2>{details?.name || selected.name}</h2><div className="detail-meta"><span>{details?.authors?.map((a: any) => a.name).join(", ") || selected.authors?.[0]?.name || "CurseForge"}</span><span>·</span><span>{tr("detail.downloads", { n: fmt(details?.downloadCount || selected.downloadCount || 0) })}</span></div></div></div>
							<div className="detail-stats"><span><Tag size={13} /> {details?.categories?.[0]?.name || tr(activeKindTab.labelKey)}</span><span><CalendarDays size={13} /> {tr("detail.updated", { date: details?.dateModified ? new Date(details.dateModified).toLocaleDateString(locale) : "—" })}</span>{details?.links?.websiteUrl && <a href={details.links.websiteUrl} target="_blank" rel="noreferrer" onClick={e => e.stopPropagation()}><Globe size={13} /> {tr("detail.projectPage")} <ExternalLink size={12} /></a>}</div>
						</div>
						<div className="detail-tabs">
							<button className={detailTab === "description" ? "selected" : ""} onClick={() => setDetailTab("description")}>{tr("detail.description")}</button>
							<button className={detailTab === "gallery" ? "selected" : ""} onClick={() => setDetailTab("gallery")}><Images size={14} /> {tr("detail.gallery")} <span>{details?.screenshots?.length || 0}</span></button>
							<button className={detailTab === "versions" ? "selected" : ""} onClick={() => setDetailTab("versions")}>{tr("detail.versions")} <span>{files.length || details?.latestFiles?.length || 0}</span></button>
						</div>
						<div className="modal-quick-bar">
							{isModpackProject ? <><span className="modal-quick-label">{files[0] ? tr("detail.lastFile", { name: files[0].displayName || files[0].fileName }) : tr("detail.loadingFiles")}</span><div className="modal-quick-actions"><button className="download-btn" disabled={!files[0] || Boolean(activeModalPackTask)} onClick={() => files[0] && installModpack(files[0])}><Package size={14} />{activeModalPackTask ? tr("detail.installingBg") : tr("detail.installAsProfile")}</button><button className="ghost-btn" disabled={!files[0]} onClick={() => files[0] && download(files[0])}><Download size={14} />{tr("detail.downloadArchive")}</button></div></> : <><div className="target-instance-picker"><span>{tr("detail.profile")}</span><select value={addContentOpen && profileInstance ? profileInstance.id : targetInstanceId} onChange={e => setTargetInstanceId(e.target.value)} disabled={addContentOpen || instances.length === 0}>{instances.length ? instances.map(inst => <option key={inst.id} value={inst.id}>{inst.meta?.name || inst.name}</option>) : <option value="">{tr("catalog.noProfiles")}</option>}</select></div><div className="modal-quick-actions">{(addContentOpen ? Boolean(profileInstance) : instances.length > 0) && <button className="download-btn" disabled={!files[0] || (!addContentOpen && !targetInstanceId)} onClick={() => files[0] && installFileIntoInstance(files[0])}><Plus size={14} />{tr("detail.downloadToProfile")}</button>}<button className="ghost-btn" disabled={!files[0]} onClick={() => files[0] && download(files[0])}><Download size={14} />{tr("catalog.downloadFile")}</button></div></>}
						</div>
						{activeModalPackTask && <div className="install-banner"><div className="spinner" /><div className="install-banner-copy"><b>{tr("detail.installBg")}</b><span>{activeModalPackTask.message}</span><div className="progress-track"><div className={`progress-fill ${typeof activeModalPackTask.total === "number" && activeModalPackTask.total > 0 ? "" : "indeterminate"}`} style={{ width: typeof activeModalPackTask.total === "number" && activeModalPackTask.total > 0 ? `${Math.min(100, Math.round(((activeModalPackTask.completed || 0) / activeModalPackTask.total) * 100))}%` : "40%" }} /></div></div><button className="danger-btn" onClick={() => handleCancelTask(activeModalPackTask)}>{tr("common.cancel")}</button><button className="ghost-btn" onClick={() => setSelected(null)}>{tr("detail.minimize")}</button></div>}
						{installResult && <div className="install-summary"><div className="install-summary-head">{installResult.meta.restrictedFiles.length === 0 && installResult.meta.failedFiles.length === 0 ? <CheckCircle2 size={18} className="ok-icon" /> : <AlertTriangle size={18} className="warn-icon" />}<div><b>{installResult.meta.name} (MC {installResult.meta.minecraftVersion})</b><span>{tr("detail.summaryMods", { a: installResult.meta.modsInstalled, b: installResult.meta.modsTotal, n: installResult.meta.overridesExtracted })}{installResult.meta.modrinthRescuedFiles?.length ? tr("detail.rescued", { n: installResult.meta.modrinthRescuedFiles.length }) : ""}</span></div><div className="install-summary-actions"><button className="ghost-btn" onClick={() => openFolder(installResult.meta.id, "mods")}>{tr("detail.modsFolder")}</button><button className="primary" onClick={() => { setSelected(null); navigateSidebar("instances"); refreshInstances(); }}>{tr("detail.toProfiles")}</button></div></div></div>}
						{detailLoading && <div className="empty detail-loading"><div className="spinner" /><span>{tr("detail.loadingDesc")}</span></div>}
						{!detailLoading && detailTab === "description" && <div className="detail-body"><div className="description-content" onClick={e => handleDescriptionImageClick(e, details?.name || selected.name)}>{details?.summary && <div className="cf-summary-box">{details.summary}</div>}<RichDescription desc={details?.description} summary={details?.summary || selected.summary} emptyFallback={tr("detail.descEmpty")} /></div><aside className="project-sidebar"><b>{tr("detail.info")}</b><span><small>{tr("detail.game")}</small>Minecraft</span><span><small>{tr("detail.author")}</small>{details?.authors?.map((a: any) => a.name).join(", ") || "—"}</span><span><small>{tr("detail.created")}</small>{details?.dateCreated ? new Date(details.dateCreated).toLocaleDateString(locale) : "—"}</span><span><small>{tr("detail.lastUpdate")}</small>{details?.dateModified ? new Date(details.dateModified).toLocaleDateString(locale) : "—"}</span><span><small>{tr("detail.downloadsLabel")}</small>{fmt(details?.downloadCount || selected.downloadCount || 0)}</span>{details?.categories?.length > 0 && <span><small>{tr("detail.categories")}</small>{details.categories.map((c: any) => c.name).join(", ")}</span>}</aside></div>}
						{!detailLoading && detailTab === "gallery" && <div className="gallery-area">{details?.screenshots?.length ? <div className="gallery-grid">{details.screenshots.map((shot: any, i: number) => <button className="gallery-shot" key={shot.id || i} onClick={() => setLightbox({ images: details.screenshots.map((s: any, idx: number) => ({ url: s.url, title: s.title || tr("detail.shotNamed", { name: details?.name || selected.name, n: idx + 1 }) })), index: i })}><img src={shot.thumbnailUrl || shot.url} alt={shot.title || tr("detail.shot", { n: i + 1 })} loading="lazy" decoding="async" /><span>{shot.title || tr("detail.shot", { n: i + 1 })}</span></button>)}</div> : <div className="empty compact"><Images size={25} /><b>{tr("detail.galleryEmpty")}</b><span>{tr("detail.galleryEmptyText")}</span></div>}</div>}
						{!detailLoading && detailTab === "versions" && <div className="versions-area"><div className="versions-header-row"><div className="versions-caption">{tr("detail.filesCaption")}</div></div>{files.length ? <div className="file-list">{files.map(f => { const instThis = isKeyRunning(`cf-pack:${selected.id}:${f.id}`); return <div className="file-row version-row" key={f.id}><div className="version-info"><b>{f.displayName || f.fileName}</b><span>{(f.gameVersions || []).slice(0, 5).join(" · ") || tr("detail.noGameVersion")}</span><small>{f.fileDate ? new Date(f.fileDate).toLocaleDateString(locale) : tr("detail.unknownDate")} · {((f.fileLength || 0) / 1024 / 1024).toFixed(1)} MB · {tr("detail.downloads", { n: fmt(f.downloadCount || 0) })}</small></div><div className="version-actions"><span className={`release-tag release-${f.releaseType}`}>{f.releaseType === 1 ? tr("detail.release") : f.releaseType === 2 ? tr("detail.beta") : tr("detail.alpha")}</span>{isModpackProject ? <button className="download-btn" onClick={() => installModpack(f)} disabled={instThis}><Package size={15} />{instThis ? tr("catalog.installing") : tr("catalog.install")}</button> : (addContentOpen ? Boolean(profileInstance) : instances.length > 0) && <button className="download-btn" onClick={() => installFileIntoInstance(f)} disabled={!addContentOpen && !targetInstanceId}><Plus size={15} />{tr("catalog.toProfile")}</button>}<button className={isModpackProject || instances.length > 0 ? "ghost-btn" : "download-btn"} onClick={() => download(f)}><Download size={15} />{isModpackProject ? tr("detail.archive") : tr("catalog.download")}</button></div></div>; })}</div> : <div className="empty compact"><span>{tr("detail.noFiles")}</span></div>}{filesHasMore && <div className="load-more-wrap"><div ref={filesSentinelRef} className="scroll-sentinel" aria-hidden="true" /><button className="load-more" onClick={loadMoreFiles} disabled={filesLoading}>{filesLoading ? tr("catalog.loadingMore") : tr("detail.moreVersions")} <ChevronDown size={15} /></button></div>}</div>}
						<div className="modal-note">{tr("detail.noteCf")}</div>
					</div>
				</ModalBackdrop>
			)}

			{selectedMr && (() => {
				const mrProj = mrDetails?.project, mrVersions: any[] = mrDetails?.versions || [], mrGallery: any[] = Array.isArray(mrProj?.gallery) ? mrProj.gallery : [];
				const mrCoverShot = mrGallery.find(g => g.featured) || mrGallery[0], mrCoverUrl = mrCoverShot?.raw_url || mrCoverShot?.url;
				const mrIconUrl = improveModrinthIconUrl(mrProj?.icon_url || selectedMr.icon_url || mrProj?.raw_icon_url || selectedMr.raw_icon_url);
				const mrProjId = mrProj?.id || selectedMr.project_id || selectedMr.id, mrTitle = mrProj?.title || selectedMr.title || mrProjId, mrType = mrProj?.project_type || selectedMr.project_type || "mod";
				const isMrModpack = mrType === "modpack", mrTargetKind: "mods" | "resourcepacks" | "shaders" = mrType === "resourcepack" ? "resourcepacks" : mrType === "shader" ? "shaders" : "mods";
				const activeTargetId = addContentOpen && profileInstance ? profileInstance.id : targetInstanceId, activeTargetInst = instances.find(x => x.id === activeTargetId);
				const fMc = addContentOpen && acUseVersion ? profileInstance?.meta?.minecraftVersion : activeTargetInst?.meta?.minecraftVersion, fLd = addContentOpen && acUseLoader ? profileInstance?.runtimeStatus?.loaderType : activeTargetInst?.runtimeStatus?.loaderType;
				const bestQ = mrVersions.find(v => { if (isMrModpack || !fMc) return true; const gvs: string[] = v.game_versions || []; if (gvs.length > 0 && !gvs.includes(fMc)) return false; if (mrTargetKind === "mods" && fLd && fLd !== "vanilla") { const lds: string[] = (v.loaders || []).map((x: string) => x.toLowerCase()); if (lds.length > 0 && !lds.includes(fLd.toLowerCase())) return false; } return true; }) || mrVersions[0];
				const bestFile = bestQ?.files?.find((f: any) => f.primary) || bestQ?.files?.[0];
				const sideLabel = (v?: string) => (v === "required" ? tr("detail.required") : v === "optional" ? tr("detail.optional") : v === "unsupported" ? tr("detail.unsupported") : "—");
				const installMrV = async (v: any) => {
					if (!activeTargetId) return; const ik = `mr-ver-inst:${mrProjId}:${v.id}`; if (isKeyRunning(ik)) return; const tid = createTaskId();
					addTask({ id: tid, itemKey: ik, title: mrTitle, subtitle: tr("detail.subtitleIn", { name: activeTargetInst?.meta?.name || activeTargetId }), kind: "content", status: "running", stage: "download", message: tr("detail.downloadingMr") });
					try { const r = await window.launcher.installModrinthToProfile({ taskId: tid, instanceId: activeTargetId, projectId: mrProjId, versionId: v.id, kind: mrTargetKind }); await refreshInstances(); if (activeProfileIdRef.current === activeTargetId) await loadProfileContent(activeTargetId, true); patchTask(tid, { status: "done", stage: "done", message: tr("detail.installedTo", { name: r.fileName }), finishedAt: Date.now(), instanceId: activeTargetId }); triggerNotice(tr("detail.installedTo", { name: r.fileName })); }
					catch (e: any) { if (isCancelErr(e)) { patchTask(tid, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() }); return; } patchTask(tid, { status: "error", stage: "error", message: e.message || tr("detail.installFailed"), error: e.message, finishedAt: Date.now() }); triggerError(e.message || tr("detail.installFailed")); }
				};
				const dlMrV = async (v: any, fo: any) => {
					if (!fo?.url) return; const ik = `mr-ver-dl:${mrProjId}:${v.id}`; if (isKeyRunning(ik)) return; const tid = createTaskId();
					addTask({ id: tid, itemKey: ik, title: mrTitle, subtitle: fo.filename, kind: "file", status: "running", stage: "download", message: tr("detail.downloading") });
					try { const r = await window.launcher.downloadModrinthVersion({ taskId: tid, url: fo.url, fileName: fo.filename, projectName: mrTitle, kind: mrType }); patchTask(tid, { status: "done", stage: "done", message: tr("detail.savedNamed", { name: r.fileName }), finishedAt: Date.now() }); triggerNotice(tr("detail.savedFile", { path: r.path })); }
					catch (e: any) { if (isCancelErr(e)) { patchTask(tid, { status: "cancelled", stage: "cancelled", message: tr("downloads.cancelled"), finishedAt: Date.now() }); return; } patchTask(tid, { status: "error", stage: "error", message: e.message || tr("detail.downloadFailed"), error: e.message, finishedAt: Date.now() }); triggerError(e.message || tr("detail.downloadFailed")); }
				};
				return (
					<ModalBackdrop className="modal-backdrop detail-backdrop" onClose={closeMrModal}>
						<div className="detail-modal" onClick={e => e.stopPropagation()}>
							<div className="detail-cover" style={{ backgroundImage: mrCoverUrl ? `linear-gradient(90deg,#10121bed,#10121b88),url("${mrCoverUrl}")` : undefined }}>
								<div className="detail-cover-top"><span className="eyebrow">{tr("detail.mrEyebrow", { id: mrProjId })}</span><button className="icon-btn" onClick={closeMrModal} title={tr("common.close")}><X /></button></div>
								<div className="detail-project"><div className="detail-project-logo">{mrIconUrl ? <img src={mrIconUrl} alt={mrTitle} decoding="async" /> : <Package size={28} />}</div><div><h2>{mrTitle}</h2><div className="detail-meta"><span>{selectedMr.author || "Modrinth"}</span><span>·</span><span>{tr("detail.downloads", { n: fmt(mrProj?.downloads || selectedMr.downloads || 0) })}</span>{typeof mrProj?.followers === "number" && <><span>·</span><span>{tr("detail.followersCount", { n: fmt(mrProj.followers) })}</span></>}</div></div></div>
								<div className="detail-stats"><span><Tag size={13} /> {(mrProj?.categories || selectedMr.categories || []).slice(0, 3).join(", ") || "Modrinth"}</span><span><CalendarDays size={13} /> {tr("detail.updated", { date: mrProj?.updated ? new Date(mrProj.updated).toLocaleDateString(locale) : "—" })}</span>{mrProj?.slug && <a href={`https://modrinth.com/${mrType}/${mrProj.slug}`} target="_blank" rel="noreferrer" onClick={e => e.stopPropagation()}><Globe size={13} /> Modrinth <ExternalLink size={12} /></a>}{mrProj?.source_url && <a href={mrProj.source_url} target="_blank" rel="noreferrer" onClick={e => e.stopPropagation()}>{tr("detail.sources")} <ExternalLink size={12} /></a>}{mrProj?.wiki_url && <a href={mrProj.wiki_url} target="_blank" rel="noreferrer" onClick={e => e.stopPropagation()}>{tr("detail.wiki")} <ExternalLink size={12} /></a>}{mrProj?.issues_url && <a href={mrProj.issues_url} target="_blank" rel="noreferrer" onClick={e => e.stopPropagation()}>{tr("detail.issues")} <ExternalLink size={12} /></a>}{mrProj?.discord_url && <a href={mrProj.discord_url} target="_blank" rel="noreferrer" onClick={e => e.stopPropagation()}>{tr("detail.discord")} <ExternalLink size={12} /></a>}</div>
							</div>
							<div className="detail-tabs">
								<button className={mrDetailTab === "description" ? "selected" : ""} onClick={() => setMrDetailTab("description")}>{tr("detail.description")}</button>
								<button className={mrDetailTab === "gallery" ? "selected" : ""} onClick={() => setMrDetailTab("gallery")}><Images size={14} /> {tr("detail.gallery")} <span>{mrGallery.length}</span></button>
								<button className={mrDetailTab === "versions" ? "selected" : ""} onClick={() => setMrDetailTab("versions")}>{tr("detail.versions")} <span>{mrVersions.length}</span></button>
							</div>
							<div className="modal-quick-bar">
								{isMrModpack ? <><span className="modal-quick-label">{bestQ ? tr("detail.lastVersion", { name: bestQ.name || bestQ.version_number }) : tr("detail.loadingVersions")}</span><div className="modal-quick-actions"><button className="download-btn" disabled={!bestQ || Boolean(activeModalPackTask)} onClick={() => bestQ && startModrinthModpackBackground(mrProjId, mrTitle, bestQ.id)}><Package size={14} />{activeModalPackTask ? tr("detail.installingBg") : tr("detail.installAsProfile")}</button><button className="ghost-btn" disabled={!bestFile} onClick={() => bestQ && bestFile && dlMrV(bestQ, bestFile)}><Download size={14} />{tr("detail.downloadArchive")}</button></div></> : <><div className="target-instance-picker"><span>{tr("detail.profile")}</span><select value={activeTargetId} onChange={e => setTargetInstanceId(e.target.value)} disabled={addContentOpen || instances.length === 0}>{instances.length ? instances.map(inst => <option key={inst.id} value={inst.id}>{inst.meta?.name || inst.name}</option>) : <option value="">{tr("catalog.noProfiles")}</option>}</select></div><div className="modal-quick-actions">{(addContentOpen ? Boolean(profileInstance) : instances.length > 0) && <button className="download-btn" disabled={!bestQ || !activeTargetId || isKeyRunning(`mr-ver-inst:${mrProjId}:${bestQ?.id}`)} onClick={() => bestQ && installMrV(bestQ)}><Plus size={14} />{tr("detail.downloadToProfile")}</button>}<button className="ghost-btn" disabled={!bestFile || isKeyRunning(`mr-ver-dl:${mrProjId}:${bestQ?.id}`)} onClick={() => bestQ && bestFile && dlMrV(bestQ, bestFile)}><Download size={14} />{tr("catalog.downloadFile")}</button></div></>}
							</div>
							{activeModalPackTask && <div className="install-banner"><div className="spinner" /><div className="install-banner-copy"><b>{tr("detail.installBgMr")}</b><span>{activeModalPackTask.message}</span><div className="progress-track"><div className={`progress-fill ${typeof activeModalPackTask.total === "number" && activeModalPackTask.total > 0 ? "" : "indeterminate"}`} style={{ width: typeof activeModalPackTask.total === "number" && activeModalPackTask.total > 0 ? `${Math.min(100, Math.round(((activeModalPackTask.completed || 0) / activeModalPackTask.total) * 100))}%` : "40%" }} /></div></div><button className="danger-btn" onClick={() => handleCancelTask(activeModalPackTask)}>{tr("common.cancel")}</button><button className="ghost-btn" onClick={() => setSelectedMr(null)}>{tr("detail.minimize")}</button></div>}
							{mrLoading && <div className="empty detail-loading"><div className="spinner" /><span>{tr("detail.loadingProject")}</span></div>}
							{!mrLoading && mrDetailTab === "description" && <div className="detail-body"><div className="description-content" onClick={e => handleDescriptionImageClick(e, mrTitle)}>{(mrProj?.description || selectedMr.description) && <div className="cf-summary-box">{mrProj?.description || selectedMr.description}</div>}<RichDescription desc={mrProj?.body} summary={mrProj?.description || selectedMr.description} emptyFallback={tr("detail.descEmpty")} /></div><aside className="project-sidebar"><b>{tr("detail.info")}</b><span><small>{tr("detail.game")}</small>Minecraft</span><span><small>{tr("detail.author")}</small>{selectedMr.author || "Modrinth"}</span><span><small>{tr("detail.created")}</small>{mrProj?.published ? new Date(mrProj.published).toLocaleDateString(locale) : "—"}</span><span><small>{tr("detail.lastUpdate")}</small>{mrProj?.updated ? new Date(mrProj.updated).toLocaleDateString(locale) : "—"}</span><span><small>{tr("detail.downloadsLabel")}</small>{fmt(mrProj?.downloads || selectedMr.downloads || 0)}</span>{typeof mrProj?.followers === "number" && <span><small>{tr("detail.followers")}</small>{fmt(mrProj.followers)}</span>}{mrProj?.license && <span><small>{tr("detail.license")}</small>{mrProj.license.name || mrProj.license.id || "—"}</span>}{(mrProj?.client_side || mrProj?.server_side) && <span><small>{tr("detail.compatibility")}</small>{tr("detail.client")} {sideLabel(mrProj.client_side)}<br />{tr("detail.server")} {sideLabel(mrProj.server_side)}</span>}{Array.isArray(mrProj?.loaders) && mrProj.loaders.length > 0 && <span><small>{tr("detail.loaders")}</small>{mrProj.loaders.join(", ")}</span>}{(mrProj?.categories?.length > 0 || mrProj?.additional_categories?.length > 0) && <span><small>{tr("detail.categories")}</small>{[...(mrProj.categories || []), ...(mrProj.additional_categories || [])].join(", ")}</span>}</aside></div>}
							{!mrLoading && mrDetailTab === "gallery" && <div className="gallery-area">{mrGallery.length ? <div className="gallery-grid">{mrGallery.map((shot: any, i: number) => <button className="gallery-shot" key={shot.url || i} onClick={() => setLightbox({ images: mrGallery.map((s: any, idx: number) => ({ url: s.raw_url || s.url, title: s.title || s.description || tr("detail.shotNamed", { name: mrTitle, n: idx + 1 }) })), index: i })}><img src={shot.url} alt={shot.title || tr("detail.shot", { n: i + 1 })} loading="lazy" decoding="async" /><span>{shot.title || shot.description || tr("detail.shot", { n: i + 1 })}</span></button>)}</div> : <div className="empty compact"><Images size={25} /><b>{tr("detail.galleryEmpty")}</b><span>{tr("detail.galleryEmptyText")}</span></div>}</div>}
							{!mrLoading && mrDetailTab === "versions" && <div className="versions-area">{mrVersions.length ? <div className="file-list">{mrVersions.slice(0, mrVersionsLimit).map((v: any) => { const pf = v.files?.find((f: any) => f.primary) || v.files?.[0], ip = isKeyRunning(`mr-pack:${mrProjId}:${v.id}`), ic = isKeyRunning(`mr-ver-inst:${mrProjId}:${v.id}`), df = isKeyRunning(`mr-ver-dl:${mrProjId}:${v.id}`); return <div className="file-row version-row" key={v.id}><div className="version-info"><b>{v.name || v.version_number}</b><span>{(v.game_versions || []).slice(0, 5).join(" · ") || tr("detail.noVersion")}{v.loaders?.length ? ` · ${v.loaders.join(", ")}` : ""}</span><small>{v.date_published ? new Date(v.date_published).toLocaleDateString(locale) : tr("detail.unknownDate")}{pf?.size ? ` · ${(pf.size / 1024 / 1024).toFixed(1)} MB` : ""}{pf?.filename ? ` · ${pf.filename}` : ""}</small></div><div className="version-actions"><span className={`release-tag ${v.version_type === "beta" ? "release-2" : v.version_type === "alpha" ? "release-3" : ""}`}>{v.version_type === "beta" ? tr("detail.beta") : v.version_type === "alpha" ? tr("detail.alpha") : tr("detail.release")}</span>{isMrModpack ? <button className="download-btn" disabled={ip} onClick={() => startModrinthModpackBackground(mrProjId, mrTitle, v.id)}><Package size={15} />{ip ? tr("catalog.installing") : tr("catalog.install")}</button> : (addContentOpen ? Boolean(profileInstance) : instances.length > 0) && <button className="download-btn" disabled={ic || (!addContentOpen && !targetInstanceId)} onClick={() => installMrV(v)}><Plus size={15} />{ic ? "..." : tr("catalog.toProfile")}</button>}{pf?.url && <button className={isMrModpack || instances.length > 0 ? "ghost-btn" : "download-btn"} disabled={df} onClick={() => dlMrV(v, pf)}><Download size={15} />{df ? "..." : isMrModpack ? tr("detail.archive") : tr("catalog.download")}</button>}</div></div>; })}</div> : <div className="empty compact"><span>{tr("detail.noVersions")}</span></div>}{mrVersions.length > mrVersionsLimit && <button className="load-more" onClick={() => setMrVersionsLimit(n => n + 40)}>{tr("detail.moreVersions")} <ChevronDown size={15} /></button>}</div>}
							<div className="modal-note">{tr("detail.noteMr")}</div>
						</div>
					</ModalBackdrop>
				);
			})()}

			{createOpen && (
				<ModalBackdrop onClose={() => { if (!creatingProfile) setCreateOpen(false); }}>
					<div className="settings-modal create-modal" onClick={e => e.stopPropagation()}>
						<div className="modal-head"><div><div className="eyebrow">{tr("create.eyebrow")}</div><h2>{tr("create.title")}</h2></div><button className="icon-btn" disabled={creatingProfile} onClick={() => setCreateOpen(false)} title={tr("common.close")}><X /></button></div>
						<div className="loader-form profile-form">
							<div className="create-hero-row">
								<div className="create-icon-tile" role="button" tabIndex={0} title={tr("create.pickIcon")} onClick={handlePickCreateIcon} onKeyDown={e => (e.key === "Enter" || e.key === " ") && handlePickCreateIcon()}>
									{newIconPreview || newLogoUrl ? <img src={newIconPreview || newLogoUrl} alt="" decoding="async" /> : <Gamepad2 size={36} />}
									<span className="create-icon-edit" aria-hidden="true"><Pencil size={16} /></span>
									{(newIconPreview || newIconSourcePath) && <button type="button" className="create-icon-clear" title={tr("create.resetIcon")} onClick={e => { e.stopPropagation(); setNewIconSourcePath(""); setNewIconPreview(""); }}><X size={13} /></button>}
								</div>
								<label className="create-name-field"><span>{tr("create.name")}</span><input className="key-input" value={newName} onChange={e => setNewName(e.target.value)} placeholder={tr("create.namePlaceholder")} /></label>
							</div>
							<div className="two-col">
								<label><span>{tr("create.mcVersion")}</span><select value={newMcVersion} onChange={e => setNewMcVersion(e.target.value)}>{mcVersions.map(v => <option key={v} value={v}>{v}</option>)}</select></label>
								<label><span>{tr("create.loader")}</span><select value={newLoader} onChange={e => setNewLoader(e.target.value as LoaderType)}><option value="vanilla">Vanilla</option><option value="fabric">Fabric</option><option value="forge">Forge</option><option value="neoforge">NeoForge</option></select></label>
							</div>
							{newLoader !== "vanilla" && <label><span>{tr("create.loaderVersion", { loader: newLoader.toUpperCase() })}</span><select value={newLoaderVersion} onChange={e => setNewLoaderVersion(e.target.value)} disabled={newLoaderLoading || newLoaderOpts.length === 0}>{newLoaderLoading ? <option value="">{tr("create.loadingVersions")}</option> : newLoaderOpts.length === 0 ? <option value="">{tr("create.noBuilds")}</option> : newLoaderOpts.map(opt => <option key={opt.version} value={opt.version}>{opt.version}{opt.recommended ? tr("create.recommended") : ""}</option>)}</select></label>}
							<div className="two-col">
								<label><span>{tr("create.ram", { mb: newRamMb, gb: (newRamMb / 1024).toFixed(2) })}</span><input className="fl-range" type="range" min={effectiveSys.minRamMb} max={effectiveSys.maxRamMb} step={256} value={Math.min(effectiveSys.maxRamMb, Math.max(effectiveSys.minRamMb, newRamMb))} style={{ ["--p" as any]: `${((Math.min(effectiveSys.maxRamMb, Math.max(effectiveSys.minRamMb, newRamMb)) - effectiveSys.minRamMb) / Math.max(1, effectiveSys.maxRamMb - effectiveSys.minRamMb)) * 100}%` }} onChange={e => setNewRamMb(Number(e.target.value))} /></label>
								<label><span>{tr("create.nickname")}</span><input className="key-input" value={newPlayerName} onChange={e => setNewPlayerName(e.target.value)} placeholder={sidebarAccountName} /></label>
							</div>
							<label><span>{tr("create.summary")}</span><input className="key-input" value={newSummary} onChange={e => setNewSummary(e.target.value)} placeholder={tr("create.summaryPlaceholder")} /></label>
							<div className="ps-field"><span>{tr("create.description")} <small className="ps-field-hint">{tr("create.descriptionHint")}</small></span><DescriptionEditor value={newDescription} onChange={setNewDescription} compact placeholder={tr("create.descriptionPlaceholder")} /></div>
							<label className="check-row"><input type="checkbox" checked={newInstallEnv} onChange={e => setNewInstallEnv(e.target.checked)} /><span>{tr("create.installEnv")}</span></label>
							{creatingProfile && runtimeProgress && <div className="install-banner inline-banner"><div className="spinner" /><div className="install-banner-copy"><b>{tr("create.preparing")}</b><span>{runtimeProgress.message}</span><div className="progress-track"><div className={`progress-fill ${typeof runtimeProgress.total === "number" && runtimeProgress.total > 0 ? "" : "indeterminate"}`} style={{ width: typeof runtimeProgress.total === "number" && runtimeProgress.total > 0 ? `${Math.min(100, Math.round(((runtimeProgress.completed || 0) / runtimeProgress.total) * 100))}%` : "40%" }} /></div></div></div>}
							<button className="primary full" disabled={creatingProfile || !newName.trim() || (newInstallEnv && newLoader !== "vanilla" && (!newLoaderVersion || newLoaderLoading))} onClick={handleCreateInstance}><Plus size={16} />{creatingProfile ? tr("create.creating") : tr("create.submit")}</button>
						</div>
					</div>
				</ModalBackdrop>
			)}

			{settingsOpen && (
				<SettingsModal
					initialTab={settingsTab} autoOpenAuth={autoOpenAuth} onAutoOpenAuthConsumed={() => setAutoOpenAuth(false)} onClose={closeSettingsModal}
					values={{ defaultRamMb, defaultJvmArgs, autoOpenLogs, customResolution, gameWidth, gameHeight, preferredSource, downloadConcurrency, useElySkins, animationsMode, animationSpeed, ambientOrbits }}
					customJavaPaths={customJavaPaths} onCustomJavaChange={setCustomJavaPaths} systemInfo={systemInfo} effectiveSys={effectiveSys}
					hasMsaClientId={hasMsaClientId} eulaAccepted={eulaAccepted} accountsState={accountsState} sidebarAccountName={sidebarAccountName} sidebarAccountSub={sidebarAccountSub} activeProvider={activeAccount?.provider || accountMode}
					onSnoozeUpdate={snoozeUpdate} onSkipUpdate={skipUpdateVersion}
					onSaveDraft={async next => {
						const saved = await window.launcher.updateSettings(next);
						setDefaultRamMb(saved.defaultRamMb); setDefaultJvmArgs(saved.defaultJvmArgs); setAutoOpenLogs(Boolean(saved.autoOpenLogs)); setCustomResolution(Boolean(saved.customResolution));
						setGameWidth(saved.gameWidth || 1280); setGameHeight(saved.gameHeight || 720); setPreferredSource(saved.preferredSource || "curseforge"); setCatalogSource(saved.preferredSource || "curseforge");
						setAcSource(saved.preferredSource || "curseforge"); setDownloadConcurrency(saved.downloadConcurrency || 4); setUseElySkins(saved.useElySkins !== false);
						setAnimationsMode(saved.animationsMode || "full"); setAnimationSpeed(saved.animationSpeed || "normal"); setAmbientOrbits(saved.ambientOrbits !== false);
					}}
					onChangeLanguage={async (nextLang: AppLanguage) => { void setLang(nextLang); try { await window.launcher.updateSettings({ language: nextLang }); toast.success(tr("toast.langUpdated"), tr("toast.langUpdatedMsg", { name: languages.find(l => l.code === nextLang)?.nativeName || nextLang })); } catch (e: any) { triggerError(e?.message || tr("common.error")); } }}
					onAcceptEula={async () => { await window.launcher.updateSettings({ eulaNoticeAccepted: true }); setEulaAccepted(true); triggerNotice(tr("settings.about.eulaAccepted")); }}
					onToggleElySkins={async val => { setUseElySkins(val); await window.launcher.updateSettings({ useElySkins: val }); }}
					onAccountsStateChange={next => { setAccountsState(next); if (next.active) { setAccountMode(next.active.provider); if (next.active.provider === "offline") setPlayerName(next.active.username); } }}
					onSkinChange={setActiveSkin} onNotify={triggerNotice} onError={triggerError}
					javaList={javaList} installedLoaders={installedLoaders} mcVersions={mcVersions} loaderTabs={loaderTabs}
					selLoader={selLoader} setSelLoader={setSelLoader} selMcVersion={selMcVersion} setSelMcVersion={setSelMcVersion}
					loaderVersionOpts={loaderVersionOpts} selLoaderVersion={selLoaderVersion} setSelLoaderVersion={setSelLoaderVersion} loaderOptsLoading={loaderOptsLoading}
					runtimeProgress={runtimeProgress} activeRuntimeTask={activeRuntimeTask} isKeyRunning={isKeyRunning}
					onInstallJava={handleInstallJava} onInstallLoader={handleInstallLoader} onRefreshRuntime={refreshRuntimeData}
					storageStats={storageStats} instancesCount={instances.length} pathDataDir={pathDataDir} setPathDataDir={setPathDataDir}
					pathInstancesDir={pathInstancesDir} setPathInstancesDir={setPathInstancesDir} defaultDataDir={defaultDataDir} defaultInstancesDir={defaultInstancesDir}
					moveExistingPaths={moveExistingPaths} setMoveExistingPaths={setMoveExistingPaths} pathsBusy={pathsBusy}
					onApplyPaths={applyLauncherPaths} onResetPaths={handleResetPaths} onRefreshStorage={refreshStorageStats} fmtSize={fmtSize}
					appUpdate={appUpdate} updatingApp={updatingApp} checkingUpdate={checkingUpdate} onCheckUpdate={() => void handleCheckUpdate(true)} onInstallUpdate={() => void handleInstallAppUpdate()}
				/>
			)}

			{instMenu && (
				<InstanceActionsMenu
					inst={instMenu.inst} anchorRect={instMenu.rect} animMode={animationsMode} duplicating={duplicatingIds.includes(instMenu.inst.id)} onClose={() => closeInstMenu(true)}
					onAction={a => { const inst = instMenu.inst; if (a === "folder") openFolder(inst.id); else if (a === "duplicate") handleDuplicateInstance(inst); else if (a === "shortcut") handleCreateShortcut(inst); else if (a === "settings") openProfilePage(inst, "settings"); else if (a === "delete") handleDeleteInstance(inst); }}
					onPickIcon={() => handlePickInstanceIcon(instMenu.inst)} onResetIcon={() => handleResetInstanceIcon(instMenu.inst)}
				/>
			)}

			{sidebarAccOpen && sidebarAccPos && createPortal(
				<div ref={sidebarAccMenuRef} className="sb-acc-menu" role="menu" data-anim={animationsMode} style={{ left: sidebarAccPos.left, bottom: sidebarAccPos.bottom, width: sidebarAccPos.width ?? 248 }}>
					<div className="sb-acc-list">
						{accountsState.accounts.length ? accountsState.accounts.map(acc => {
							const isAct = acc.id === accountsState.activeId, info = isAct ? activeSkin : sidebarAccSkins[acc.id], headUrl = info?.skinDataUrl || info?.skinUrl;
							return (
								<button key={acc.id} type="button" role="menuitem" className={`sb-acc-item ${isAct ? "active" : ""}`} onClick={async () => {
									if (!isAct) { try { const next = await window.launcher.setActiveAccount(acc.id); setAccountsState(next); if (next.active) { setAccountMode(next.active.provider); if (next.active.provider === "offline") setPlayerName(next.active.username); } setActiveSkin(await window.launcher.getAccountSkin({ accountId: next.activeId })); triggerNotice(tr("accounts.switched", { name: acc.username })); } catch (e: any) { triggerError(e?.message || tr("accounts.switchFailed")); } }
									setSidebarAccOpen(false);
								}}>
									<span className="sb-acc-head"><SkinCanvas skinUrl={headUrl} model={info?.model || "classic"} headOnly size={0.75} /></span><span className="sb-acc-name">{acc.username}</span>{isAct && <Check size={14} className="sb-acc-check" />}
								</button>
							);
						}) : <div className="sb-acc-empty">{tr("accounts.empty.title")}</div>}
					</div>
					<button type="button" role="menuitem" className="sb-acc-btn add" onClick={() => { setSidebarAccOpen(false); setSettingsTab("accounts"); setAutoOpenAuth(true); setSettingsOpen(true); }}><Plus size={15} /><span>{tr("accounts.signIn")}</span></button>
					<div className="sb-acc-divider" />
					<button type="button" role="menuitem" className="sb-acc-btn" onClick={() => { setSidebarAccOpen(false); setSettingsTab("accounts"); setSettingsOpen(true); }}><Settings size={14} /><span>{tr("nav.accounts")}</span></button>
					{activeAccount && (sidebarAccConfirmOut ? (
						<div className="sb-acc-confirm">
							<button type="button" className="sb-acc-btn danger" onClick={async () => { try { const next = await window.launcher.removeAccount(activeAccount.id); setAccountsState(next); setActiveSkin(await window.launcher.getAccountSkin({ accountId: next.activeId })); triggerNotice(tr("accounts.removed", { name: activeAccount.username })); } catch (e: any) { triggerError(e?.message || tr("accounts.removeFailed")); } finally { setSidebarAccConfirmOut(false); setSidebarAccOpen(false); } }}><LogOut size={14} /><span>{tr("common.remove")}</span></button>
							<button type="button" className="sb-acc-cancel" title={tr("common.cancel")} onClick={() => setSidebarAccConfirmOut(false)}><X size={13} /></button>
						</div>
					) : (
						<button type="button" role="menuitem" className="sb-acc-btn danger" onClick={() => setSidebarAccConfirmOut(true)}><LogOut size={14} /><span>{tr("accounts.removeTitle")}</span></button>
					))}
				</div>,
				document.body
			)}

			{versionPicker && (
				<VersionPickerModal
					target={versionPicker}
					onClose={() => setVersionPicker(null)}
					onConfirm={(item, mode, rawProj, provider, projectId) =>
						void handleVersionPickerConfirm(item, mode, rawProj, provider, projectId)
					}
				/>
			)}

			{updateModalOpen && activeProfileId && (
				<UpdateModsModal
					instanceId={activeProfileId}
					mods={profileMods}
					initialFocusFile={updateModalFocusFile}
					onClose={() => setUpdateModalOpen(false)}
					onApplied={(updatedList, okCount, failCount) => {
						setProfileMods(updatedList);
						void refreshInstances();
						if (okCount > 0) triggerNotice(tr("profile.mods.updatedCount", { n: okCount }));
						if (failCount > 0) triggerError(tr("profile.mods.updateFailedCount", { n: failCount }));
					}}
				/>
			)}
			{bootChecked && !eulaAccepted && <EulaGate onAccept={async () => { await window.launcher.updateSettings({ eulaNoticeAccepted: true }); setEulaAccepted(true); triggerNotice(tr("settings.about.eulaAccepted")); }} onLanguageChange={async (nextLang: AppLanguage) => { void setLang(nextLang); try { await window.launcher.updateSettings({ language: nextLang }); } catch {} }} />}
			{lightbox && <ImageLightbox images={lightbox.images} initialIndex={lightbox.index} onClose={() => setLightbox(null)} />}
		</div>
	);
}
