import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import DOMPurify from "dompurify";
import {
	AlertTriangle, ArrowRight, Check, ChevronDown, Download, ExternalLink, FileText,
	Lock, Package, Plus, Search, X
} from "lucide-react";
import { useI18n } from "../i18n";
import type { ModUpdateOption, ProfileModItem } from "../vite-env";

type Channel = "release" | "beta" | "alpha";

export type PickerVersionItem = {
	id: string;
	fileId?: number;
	displayName: string;
	fileName: string;
	releaseType: Channel;
	gameVersions: string[];
	loaders: string[];
	date?: string;
	sizeBytes?: number;
	downloadUrl?: string;
	downloadable: boolean;
	raw: any;
};

export type VersionPickerSource = {
	provider: "curseforge" | "modrinth";
	projectId: string | number;
	projectLogo?: string;
	websiteUrl?: string;
	cfRestricted?: boolean;
	rawProject: any;
};

export type VersionPickerTarget = VersionPickerSource & {
	kind: "modpacks" | "mods" | "resourcepacks" | "shaders";
	mode: "install" | "download";
	projectTitle: string;
	targetProfileName?: string;
	filterMcVersion?: string;
	filterLoader?: string;
	alt?: VersionPickerSource;
};

function channelLetter(t: string): { letter: "R" | "B" | "A"; cls: string; label: string } {
	const lc = (t || "release").toLowerCase();
	if (lc === "beta" || lc === "2") return { letter: "B", cls: "beta", label: "Beta" };
	if (lc === "alpha" || lc === "3") return { letter: "A", cls: "alpha", label: "Alpha" };
	return { letter: "R", cls: "release", label: "Release" };
}

function fmtBytes(b?: number): string {
	if (!b || b <= 0) return "";
	return b >= 1024 * 1024 ? `${(b / 1024 / 1024).toFixed(1)} MB` : `${Math.max(1, Math.round(b / 1024))} KB`;
}

function shortVersionLabel(raw: string): string {
	const cleaned = raw.replace(/\.(jar|zip)(\.disabled)?$/i, "").trim();
	return cleaned.length > 34 ? `${cleaned.slice(0, 31)}…` : cleaned;
}

function changelogToSafeHtml(raw: string): string {
	const text = (raw || "").trim();
	if (!text) return "";
	const looksHtml = /<(p|div|ul|ol|li|h[1-6]|br|a|code|pre|strong|em|b|i)\b/i.test(text);
	const html = looksHtml
		? text
		: text
				.replace(/&/g, "&amp;")
				.replace(/</g, "&lt;")
				.replace(/>/g, "&gt;")
				.replace(/^###\s+(.*)$/gm, "<h4>$1</h4>")
				.replace(/^##\s+(.*)$/gm, "<h3>$1</h3>")
				.replace(/^#\s+(.*)$/gm, "<h2>$1</h2>")
				.replace(/\*\*([^*\n]+)\*\*/g, "<strong>$1</strong>")
				.replace(/`([^`\n]+)`/g, "<code>$1</code>")
				.replace(/^- (.*)$/gm, "<li>$1</li>")
				.replace(/\n/g, "<br />");
	return DOMPurify.sanitize(html, { USE_PROFILES: { html: true }, ADD_ATTR: ["target"] });
}

export function ChangelogModal({
	title,
	subtitle,
	content,
	loading,
	onClose
}: {
	title: string;
	subtitle?: string;
	content: string;
	loading: boolean;
	onClose: () => void;
}) {
	const { t } = useI18n();
	const html = useMemo(() => changelogToSafeHtml(content), [content]);

	useEffect(() => {
		const onKey = (e: KeyboardEvent) => {
			if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); onClose(); }
		};
		window.addEventListener("keydown", onKey, true);
		return () => window.removeEventListener("keydown", onKey, true);
	}, [onClose]);

	return createPortal(
		<div className="modal-backdrop vp-backdrop" onMouseDown={e => e.target === e.currentTarget && onClose()}>
			<div className="cl-modal" role="dialog" aria-modal="true" onClick={e => e.stopPropagation()}>
				<div className="vp-head">
					<div className="vp-head-info">
						<div className="vp-head-icon"><FileText size={18} /></div>
						<div>
							<b>{title}</b>
							{subtitle && <span>{subtitle}</span>}
						</div>
					</div>
					<button type="button" className="icon-btn" onClick={onClose} title={t("common.close")}>
						<X size={16} />
					</button>
				</div>
				<div className="cl-body cf-description">
					{loading ? (
						<div className="empty compact"><div className="spinner" /><span>{t("cl.loading")}</span></div>
					) : html ? (
						<div dangerouslySetInnerHTML={{ __html: html }} />
					) : (
						<div className="empty compact"><span>{t("cl.empty")}</span></div>
					)}
				</div>
			</div>
		</div>,
		document.body
	);
}

export function VersionPickerModal({
	target,
	onClose,
	onConfirm
}: {
	target: VersionPickerTarget;
	onClose: () => void;
	onConfirm: (
		item: PickerVersionItem,
		mode: "install" | "download",
		rawProject: any,
		provider: "curseforge" | "modrinth",
		projectId: string | number
	) => void;
}) {
	const { t, locale } = useI18n();

	const sources = useMemo<VersionPickerSource[]>(() => {
		const list: VersionPickerSource[] = [{
			provider: target.provider,
			projectId: target.projectId,
			projectLogo: target.projectLogo,
			websiteUrl: target.websiteUrl,
			cfRestricted: target.cfRestricted,
			rawProject: target.rawProject
		}];
		if (target.alt && target.alt.provider !== target.provider) list.push(target.alt);
		return list;
	}, [target]);

	const [activeProvider, setActiveProvider] = useState<"curseforge" | "modrinth">(target.provider);
	const activeSrc = sources.find(s => s.provider === activeProvider) || sources[0];

	const [loading, setLoading] = useState(true);
	const [error, setError] = useState("");
	const [versions, setVersions] = useState<PickerVersionItem[]>([]);
	const [rawProject, setRawProject] = useState<any>(activeSrc.rawProject);
	const [selectedId, setSelectedId] = useState<string>("");
	const [search, setSearch] = useState("");
	const [channel, setChannel] = useState<"all" | Channel>("all");
	const [onlyCompat, setOnlyCompat] = useState(Boolean(target.filterMcVersion));

	useEffect(() => {
		setActiveProvider(target.provider);
	}, [target.provider, target.projectId]);

	useEffect(() => {
		const onKey = (e: KeyboardEvent) => {
			if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); onClose(); }
		};
		window.addEventListener("keydown", onKey, true);
		return () => window.removeEventListener("keydown", onKey, true);
	}, [onClose]);

	useEffect(() => {
		let cancelled = false;
		setLoading(true);
		setError("");
		setVersions([]);
		setSelectedId("");
		setRawProject(activeSrc.rawProject);
		(async () => {
			try {
				if (activeSrc.provider === "curseforge") {
					const [detRes, filesRes] = await Promise.allSettled([
						window.launcher.getCurseForgeDetails(Number(activeSrc.projectId)),
						window.launcher.getCurseForgeFiles({ modId: Number(activeSrc.projectId), index: 0, pageSize: 50 })
					]);
					if (cancelled) return;
					const projData = detRes.status === "fulfilled" ? detRes.value?.data : activeSrc.rawProject;
					if (projData) setRawProject(projData);
					const projDisallows = projData?.allowModDistribution === false;
					const rawFiles: any[] = filesRes.status === "fulfilled" ? filesRes.value?.data || [] : [];
					if (filesRes.status === "rejected") throw filesRes.reason;
					const mapped: PickerVersionItem[] = rawFiles.map(f => {
						const gvs: string[] = Array.isArray(f.gameVersions) ? f.gameVersions : [];
						const loaders = gvs.filter(v => /^(forge|fabric|neoforge|quilt)$/i.test(v));
						const mcVersions = gvs.filter(v => /^\d+\.\d+/.test(v));
						const rt: Channel = f.releaseType === 1 ? "release" : f.releaseType === 2 ? "beta" : "alpha";
						return {
							id: String(f.id),
							fileId: Number(f.id),
							displayName: f.displayName || f.fileName,
							fileName: f.fileName || "file.jar",
							releaseType: rt,
							gameVersions: mcVersions,
							loaders,
							date: f.fileDate,
							sizeBytes: f.fileLength,
							downloadUrl: f.downloadUrl || undefined,
							downloadable: !projDisallows && f.isAvailable !== false && Boolean(f.downloadUrl),
							raw: f
						};
					});
					mapped.sort((a, b) => (b.date || "").localeCompare(a.date || ""));
					setVersions(mapped);
				} else {
					const res = await window.launcher.getModrinthDetails(String(activeSrc.projectId));
					if (cancelled) return;
					if (res?.project) setRawProject(res.project);
					const rawVers: any[] = res?.versions || [];
					const mapped: PickerVersionItem[] = rawVers.map(v => {
						const pf = v.files?.find((f: any) => f.primary) || v.files?.[0];
						const rt: Channel = v.version_type === "beta" ? "beta" : v.version_type === "alpha" ? "alpha" : "release";
						return {
							id: String(v.id),
							displayName: v.name || v.version_number || pf?.filename || v.id,
							fileName: pf?.filename || "file.jar",
							releaseType: rt,
							gameVersions: Array.isArray(v.game_versions) ? v.game_versions : [],
							loaders: Array.isArray(v.loaders) ? v.loaders : [],
							date: v.date_published,
							sizeBytes: pf?.size,
							downloadUrl: pf?.url,
							downloadable: Boolean(pf?.url),
							raw: v
						};
					});
					mapped.sort((a, b) => (b.date || "").localeCompare(a.date || ""));
					setVersions(mapped);
				}
			} catch (e: any) {
				if (!cancelled) setError(e?.message || t("vp.loadFailed"));
			} finally {
				if (!cancelled) setLoading(false);
			}
		})();
		return () => { cancelled = true; };
	}, [activeSrc.provider, activeSrc.projectId, t]);

	const filtered = useMemo(() => {
		const q = search.trim().toLowerCase();
		const mc = (target.filterMcVersion || "").trim();
		const ld = (target.filterLoader || "").trim().toLowerCase();
		return versions.filter(v => {
			if (channel !== "all" && v.releaseType !== channel) return false;
			if (onlyCompat && mc) {
				if (v.gameVersions.length > 0 && !v.gameVersions.includes(mc)) return false;
				if (target.kind === "mods" && ld && ld !== "vanilla" && v.loaders.length > 0) {
					const lds = v.loaders.map(x => x.toLowerCase());
					const ok = ld === "neoforge" && mc === "1.20.1"
						? lds.includes("neoforge") || lds.includes("forge")
						: lds.includes(ld) || lds.includes("minecraft");
					if (!ok) return false;
				}
			}
			if (q) {
				const hay = `${v.displayName} ${v.fileName} ${v.gameVersions.join(" ")} ${v.loaders.join(" ")}`.toLowerCase();
				if (!hay.includes(q)) return false;
			}
			return true;
		});
	}, [versions, channel, onlyCompat, search, target.filterMcVersion, target.filterLoader, target.kind]);

	useEffect(() => {
		if (filtered.length === 0) { setSelectedId(""); return; }
		if (filtered.some(v => v.id === selectedId)) return;
		const best =
			filtered.find(v => v.downloadable && v.releaseType === "release") ||
			filtered.find(v => v.downloadable) ||
			filtered.find(v => v.releaseType === "release") ||
			filtered[0];
		setSelectedId(best.id);
	}, [filtered, selectedId]);

	const selectedItem = filtered.find(v => v.id === selectedId) || null;
	const cfBlocked = activeSrc.provider === "curseforge" && (
		activeSrc.cfRestricted ||
		rawProject?.allowModDistribution === false ||
		(versions.length > 0 && versions.every(v => !v.downloadable))
	);
	const mrAlt = sources.find(s => s.provider === "modrinth");
	const siteUrl = activeSrc.provider === "curseforge"
		? (rawProject?.links?.websiteUrl || activeSrc.websiteUrl || `https://www.curseforge.com/projects/${activeSrc.projectId}`)
		: (rawProject?.slug ? `https://modrinth.com/${target.kind === "modpacks" ? "modpack" : target.kind === "resourcepacks" ? "resourcepack" : target.kind === "shaders" ? "shader" : "mod"}/${rawProject.slug}` : activeSrc.websiteUrl);

	const actionText = target.mode === "download"
		? t("vp.downloadFile")
		: target.kind === "modpacks"
			? t("vp.installPack")
			: target.targetProfileName
				? t("vp.installTo", { name: target.targetProfileName })
				: t("catalog.install");

	return createPortal(
		<div className="modal-backdrop vp-backdrop" onMouseDown={e => e.target === e.currentTarget && onClose()}>
			<div className="vp-modal" role="dialog" aria-modal="true" onClick={e => e.stopPropagation()}>
				<div className="vp-head">
					<div className="vp-head-info">
						<div className="vp-head-icon">
							{(activeSrc.projectLogo || target.projectLogo) ? <img src={activeSrc.projectLogo || target.projectLogo} alt="" /> : <Package size={20} />}
						</div>
						<div>
							<b>{target.projectTitle}</b>
							<span>
								{activeSrc.provider === "modrinth" ? "Modrinth" : "CurseForge"}
								{target.targetProfileName ? ` → ${target.targetProfileName}` : ""}
								{target.filterMcVersion ? ` · MC ${target.filterMcVersion}` : ""}
								{target.filterLoader && target.filterLoader !== "vanilla" ? ` · ${target.filterLoader.toUpperCase()}` : ""}
							</span>
						</div>
					</div>
					<button type="button" className="icon-btn" onClick={onClose} title={t("common.close")}>
						<X size={16} />
					</button>
				</div>

				{sources.length > 1 && (
					<div className="vp-platform-bar">
						<span className="vp-platform-label">{t("vp.platformLabel")}</span>
						<div className="vp-platform-pills">
							{sources.map(src => {
								const active = src.provider === activeSrc.provider;
								const restricted = src.provider === "curseforge" && src.cfRestricted;
								return (
									<button
										key={src.provider}
										type="button"
										className={`vp-plat-btn ${src.provider} ${active ? "active" : ""}`}
										onClick={() => setActiveProvider(src.provider)}
									>
										<span>{src.provider === "curseforge" ? "CurseForge" : "Modrinth"}</span>
										{restricted && <Lock size={11} />}
									</button>
								);
							})}
						</div>
					</div>
				)}

				{cfBlocked && (
					<div className="vp-restricted-note">
						<AlertTriangle size={15} />
						<span>
							{t("vp.cfBlocked")}
							{mrAlt ? t("vp.cfBlockedMr") : "."}
						</span>
						<div className="vp-restricted-actions">
							{mrAlt && (
								<button type="button" className="vp-switch-mr-btn" onClick={() => setActiveProvider("modrinth")}>
									Modrinth
								</button>
							)}
							{siteUrl && (
								<a className="ghost-btn" href={siteUrl} target="_blank" rel="noreferrer">
									<ExternalLink size={12} />{t("vp.site")}
								</a>
							)}
						</div>
					</div>
				)}

				<div className="vp-toolbar">
					<div className="vp-search">
						<Search size={14} />
						<input
							value={search}
							onChange={e => setSearch(e.target.value)}
							placeholder={t("vp.search")}
						/>
						{search && <button type="button" className="mpi-input-clear" onClick={() => setSearch("")}><X size={12} /></button>}
					</div>
					<div className="vp-channels">
						{(["all", "release", "beta", "alpha"] as const).map(ch => (
							<button
								key={ch}
								type="button"
								className={`vp-ch-btn ${ch} ${channel === ch ? "active" : ""}`}
								onClick={() => setChannel(ch)}
							>
								{ch === "all" ? t("common.all") : ch === "release" ? "R" : ch === "beta" ? "B" : "A"}
							</button>
						))}
					</div>
					{target.filterMcVersion && (
						<label className="ac-check vp-compat-check">
							<input type="checkbox" checked={onlyCompat} onChange={e => setOnlyCompat(e.target.checked)} />
							<span>{t("vp.compatOnly")}</span>
						</label>
					)}
				</div>

				<div className="vp-list">
					{loading ? (
						<div className="empty compact"><div className="spinner" /><span>{t("vp.loading")}</span></div>
					) : error ? (
						<div className="empty compact"><AlertTriangle size={22} /><span>{error}</span></div>
					) : filtered.length === 0 ? (
						<div className="empty compact">
							<span>{t("vp.empty")}</span>
							{onlyCompat && (
								<button type="button" className="ghost-btn" onClick={() => setOnlyCompat(false)}>
									{t("vp.showAll")}
								</button>
							)}
						</div>
					) : (
						filtered.map(v => {
							const b = channelLetter(v.releaseType);
							const active = v.id === selectedId;
							return (
								<button
									key={v.id}
									type="button"
									className={`vp-row ${active ? "selected" : ""} ${!v.downloadable ? "restricted" : ""}`}
									onClick={() => setSelectedId(v.id)}
									onDoubleClick={() => {
										if (v.downloadable) onConfirm(v, target.mode, rawProject, activeSrc.provider, activeSrc.projectId);
									}}
								>
									<span className={`um-ch-badge ${b.cls}`} title={b.label}>{b.letter}</span>
									<div className="vp-row-main">
										<div className="vp-row-title-line">
											<b title={v.displayName}>{v.displayName}</b>
											{!v.downloadable && (
												<span className="tag-cf-blocked" title={t("vp.apiBlockedTitle")}>
													<Lock size={10} /> API ⊘
												</span>
											)}
										</div>
										<small>
											{v.gameVersions.slice(0, 4).join(", ") || "—"}
											{v.loaders.length ? ` · ${v.loaders.join(", ")}` : ""}
											{v.date ? ` · ${new Date(v.date).toLocaleDateString(locale)}` : ""}
											{v.sizeBytes ? ` · ${fmtBytes(v.sizeBytes)}` : ""}
										</small>
									</div>
									<span className="vp-row-check">{active && <Check size={15} />}</span>
								</button>
							);
						})
					)}
				</div>

				<div className="vp-foot">
					<button type="button" className="ghost-btn" onClick={onClose}>
						<X size={14} />{t("common.cancel")}
					</button>
					<div className="vp-foot-right">
						{selectedItem && !selectedItem.downloadable && siteUrl ? (
							<a
								className="ghost-btn"
								href={activeSrc.provider === "curseforge" && selectedItem.fileId ? `${siteUrl.replace(/\/$/, "")}/files/${selectedItem.fileId}` : siteUrl}
								target="_blank"
								rel="noreferrer"
							>
								<ExternalLink size={14} />{t("vp.openSite")}
							</a>
						) : null}
						{target.mode === "install" && selectedItem?.downloadable && (
							<button
								type="button"
								className="ghost-btn"
								onClick={() => onConfirm(selectedItem, "download", rawProject, activeSrc.provider, activeSrc.projectId)}
							>
								<Download size={14} />{t("vp.downloadFile")}
							</button>
						)}
						<button
							type="button"
							className="um-update-btn"
							disabled={!selectedItem || (activeSrc.provider === "curseforge" && !selectedItem.downloadable && !mrAlt)}
							onClick={() => {
								if (!selectedItem) return;
								if (!selectedItem.downloadable && activeSrc.provider === "curseforge" && mrAlt) {
									setActiveProvider("modrinth");
									return;
								}
								onConfirm(selectedItem, target.mode, rawProject, activeSrc.provider, activeSrc.projectId);
							}}
						>
							{target.mode === "download" ? <Download size={14} /> : <Plus size={14} />}
							{selectedItem && !selectedItem.downloadable && activeSrc.provider === "curseforge" && mrAlt
								? t("vp.switchMr")
								: actionText}
						</button>
					</div>
				</div>
			</div>
		</div>,
		document.body
	);
}

function UpdateVersionDropdown({
	options,
	selectedId,
	disabled,
	onSelect
}: {
	options: ModUpdateOption[];
	selectedId: string;
	disabled?: boolean;
	onSelect: (opt: ModUpdateOption) => void;
}) {
	const { locale } = useI18n();
	const [open, setOpen] = useState(false);
	const wrapRef = useRef<HTMLDivElement | null>(null);
	const current = options.find(o => o.versionId === selectedId) || options[0];
	const canSwitch = options.length > 1;

	useEffect(() => {
		if (!open) return;
		const onDoc = (e: MouseEvent) => {
			if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) setOpen(false);
		};
		window.addEventListener("mousedown", onDoc);
		return () => window.removeEventListener("mousedown", onDoc);
	}, [open]);

	if (!current) return null;
	const b = channelLetter(current.releaseType);
	const label = current.versionNumber || current.displayName;

	return (
		<div className="um-dd-wrap" ref={wrapRef}>
			<button
				type="button"
				className={`um-ver-pill ${canSwitch ? "clickable" : ""} ${open ? "open" : ""}`}
				disabled={disabled || !canSwitch}
				onClick={() => canSwitch && setOpen(v => !v)}
				title={current.displayName}
			>
				<span className={`um-ch-badge ${b.cls}`}>{b.letter}</span>
				<span className="um-ver-text">{shortVersionLabel(label)}</span>
				{canSwitch && <ChevronDown size={13} className="um-ver-chev" />}
			</button>
			{open && canSwitch && (
				<div className="um-dd-menu">
					{options.map(opt => {
						const ob = channelLetter(opt.releaseType);
						const active = opt.versionId === current.versionId;
						return (
							<button
								key={opt.versionId}
								type="button"
								className={`um-dd-item ${active ? "active" : ""}`}
								onClick={() => {
									onSelect(opt);
									setOpen(false);
								}}
							>
								<span className={`um-ch-badge ${ob.cls}`}>{ob.letter}</span>
								<span className="um-dd-item-name" title={opt.displayName}>
									{opt.versionNumber || opt.displayName}
								</span>
								{opt.fileDate && (
									<small className="um-dd-date">{new Date(opt.fileDate).toLocaleDateString(locale)}</small>
								)}
								{active && <Check size={13} />}
							</button>
						);
					})}
				</div>
			)}
		</div>
	);
}

export function UpdateModsModal({
	instanceId,
	mods,
	initialFocusFile,
	onClose,
	onApplied
}: {
	instanceId: string;
	mods: ProfileModItem[];
	initialFocusFile?: string | null;
	onClose: () => void;
	onApplied: (updatedMods: ProfileModItem[], updatedCount: number, failedCount: number) => void;
}) {
	const { t } = useI18n();

	const updatableMods = useMemo(
		() => mods.filter(m => m.updateAvailable && ((m.availableUpdates && m.availableUpdates.length > 0) || m.latestFileId || m.latestVersionId)),
		[mods]
	);

	const getOptions = (m: ProfileModItem): ModUpdateOption[] => {
		if (m.availableUpdates && m.availableUpdates.length > 0) return m.availableUpdates;
		const provider = m.latestProvider || m.provider || "curseforge";
		const vid = m.latestVersionId || (m.latestFileId ? String(m.latestFileId) : "");
		if (!vid) return [];
		return [{
			provider,
			versionId: vid,
			fileId: m.latestFileId,
			displayName: m.latestDisplayName || m.latestFileName || vid,
			versionNumber: m.latestDisplayName || undefined,
			fileName: m.latestFileName,
			releaseType: "release",
			downloadUrl: m.latestDownloadUrl || undefined
		}];
	};

	const [checked, setChecked] = useState<Set<string>>(() => {
		if (initialFocusFile) return new Set([initialFocusFile]);
		return new Set(updatableMods.map(m => m.fileName));
	});

	const [chosen, setChosen] = useState<Record<string, string>>(() => {
		const map: Record<string, string> = {};
		for (const m of updatableMods) {
			const opts = getOptions(m);
			const best = opts.find(o => o.releaseType === "release") || opts[0];
			if (best) map[m.fileName] = best.versionId;
		}
		return map;
	});

	const [busy, setBusy] = useState(false);
	const [progress, setProgress] = useState<{ done: number; total: number; current: string } | null>(null);
	const [rowState, setRowState] = useState<Record<string, "done" | "error">>({});
	const [changelogModal, setChangelogModal] = useState<{ title: string; subtitle: string; content: string; loading: boolean } | null>(null);

	useEffect(() => {
		const onKey = (e: KeyboardEvent) => {
			if (changelogModal) return;
			if (e.key === "Escape" && !busy) { e.preventDefault(); e.stopPropagation(); onClose(); }
		};
		window.addEventListener("keydown", onKey, true);
		return () => window.removeEventListener("keydown", onKey, true);
	}, [busy, changelogModal, onClose]);

	const allChecked = updatableMods.length > 0 && updatableMods.every(m => checked.has(m.fileName));
	const toggleAll = () => {
		if (allChecked) setChecked(new Set());
		else setChecked(new Set(updatableMods.map(m => m.fileName)));
	};
	const toggleOne = (fn: string) => {
		setChecked(prev => {
			const next = new Set(prev);
			if (next.has(fn)) next.delete(fn); else next.add(fn);
			return next;
		});
	};

	const openChangelog = async (m: ProfileModItem) => {
		const opts = getOptions(m);
		const opt = opts.find(o => o.versionId === chosen[m.fileName]) || opts[0];
		if (!opt) return;
		if (opt.changelog && opt.changelog.trim()) {
			setChangelogModal({ title: m.modName || m.baseName, subtitle: opt.displayName, content: opt.changelog, loading: false });
			return;
		}
		if (opt.provider === "curseforge" && m.modId && opt.fileId) {
			setChangelogModal({ title: m.modName || m.baseName, subtitle: opt.displayName, content: "", loading: true });
			try {
				const text = await window.launcher.getCurseForgeFileChangelog(m.modId, opt.fileId);
				setChangelogModal(prev => prev ? { ...prev, content: text, loading: false } : null);
			} catch {
				setChangelogModal(prev => prev ? { ...prev, content: "", loading: false } : null);
			}
			return;
		}
		setChangelogModal({ title: m.modName || m.baseName, subtitle: opt.displayName, content: "", loading: false });
	};

	const runUpdates = async () => {
		const queue = updatableMods.filter(m => checked.has(m.fileName));
		if (!queue.length || busy) return;
		setBusy(true);
		setRowState({});
		let latestModsList = mods;
		let updatedCount = 0;
		let failedCount = 0;

		for (let i = 0; i < queue.length; i++) {
			const m = queue[i];
			const opts = getOptions(m);
			const opt = opts.find(o => o.versionId === chosen[m.fileName]) || opts[0];
			setProgress({ done: i, total: queue.length, current: m.modName || m.baseName });
			if (!opt) {
				failedCount++;
				setRowState(s => ({ ...s, [m.fileName]: "error" }));
				continue;
			}
			try {
				const resList = await window.launcher.updateInstanceMod({
					instanceId,
					fileName: m.fileName,
					provider: opt.provider,
					modId: m.modId,
					newFileId: opt.fileId,
					newVersionId: opt.versionId
				});
				const prevMeta = new Map(latestModsList.map(x => [x.baseName, x]));
				latestModsList = resList.map(item => {
					if (item.fileName === m.fileName || item.baseName === m.baseName) return item;
					const old = prevMeta.get(item.baseName);
					if (!old || !old.updateAvailable) return item;
					return {
						...item,
						updateAvailable: old.updateAvailable,
						latestProvider: old.latestProvider,
						latestVersionId: old.latestVersionId,
						latestFileId: old.latestFileId,
						latestFileName: old.latestFileName,
						latestDisplayName: old.latestDisplayName,
						latestDownloadUrl: old.latestDownloadUrl,
						availableUpdates: old.availableUpdates
					};
				});
				updatedCount++;
				setRowState(s => ({ ...s, [m.fileName]: "done" }));
			} catch {
				failedCount++;
				setRowState(s => ({ ...s, [m.fileName]: "error" }));
			}
		}

		setProgress({ done: queue.length, total: queue.length, current: "" });
		setBusy(false);
		onApplied(latestModsList, updatedCount, failedCount);
		onClose();
	};

	return createPortal(
		<div className="modal-backdrop vp-backdrop" onMouseDown={e => { if (e.target === e.currentTarget && !busy) onClose(); }}>
			<div className="um-modal" role="dialog" aria-modal="true" onClick={e => e.stopPropagation()}>
				<div className="um-head">
					<h2>{t("um.title")}</h2>
					<button type="button" className="icon-btn" disabled={busy} onClick={onClose} title={t("common.close")}>
						<X size={17} />
					</button>
				</div>

				<div className="um-table-wrap">
					<table className="um-table">
						<thead>
							<tr>
								<th className="um-col-chk">
									<button type="button" className={`um-chk ${allChecked ? "checked" : ""}`} disabled={busy} onClick={toggleAll} aria-label={t("um.selectAll")}>
										{allChecked && <Check size={13} strokeWidth={3} />}
									</button>
								</th>
								<th className="um-col-proj">{t("um.colProject")}</th>
								<th className="um-col-ver">{t("um.colVersions")}</th>
								<th className="um-col-cl">{t("um.colChangelog")}</th>
							</tr>
						</thead>
						<tbody>
							{updatableMods.map(m => {
								const opts = getOptions(m);
								const isChecked = checked.has(m.fileName);
								const curVer = shortVersionLabel(m.displayName || m.baseName);
								const st = rowState[m.fileName];
								return (
									<tr key={m.fileName} className={isChecked ? "selected" : ""}>
										<td className="um-col-chk">
											{st === "done" ? <span className="um-state-ok"><Check size={15} /></span> : st === "error" ? <span className="um-state-err"><AlertTriangle size={15} /></span> : (
												<button type="button" className={`um-chk ${isChecked ? "checked" : ""}`} disabled={busy} onClick={() => toggleOne(m.fileName)}>
													{isChecked && <Check size={13} strokeWidth={3} />}
												</button>
											)}
										</td>
										<td>
											<div className="um-proj">
												<div className="um-proj-ico">{m.logoUrl ? <img src={m.logoUrl} alt="" /> : <Package size={16} />}</div>
												<b title={m.modName || m.baseName}>{m.modName || m.baseName}</b>
											</div>
										</td>
										<td>
											<div className="um-ver-flow">
												<span className="um-cur-ver" title={m.displayName || m.baseName}>{curVer}</span>
												<ArrowRight size={14} className="um-arrow" />
												<UpdateVersionDropdown
													options={opts}
													selectedId={chosen[m.fileName] || opts[0]?.versionId || ""}
													disabled={busy}
													onSelect={opt => setChosen(prev => ({ ...prev, [m.fileName]: opt.versionId }))}
												/>
											</div>
										</td>
										<td className="um-col-cl">
											<button type="button" className="um-view-btn" onClick={() => void openChangelog(m)}>
												<FileText size={13} />{t("um.view")}
											</button>
										</td>
									</tr>
								);
							})}
						</tbody>
					</table>
				</div>

				{progress && (
					<div className="um-progress-bar">
						<div className="um-progress-meta">
							<span>{progress.current ? t("um.updating", { name: progress.current }) : t("common.done")}</span>
							<b>{progress.done} / {progress.total}</b>
						</div>
						<div className="progress-track">
							<div className="progress-fill" style={{ width: `${Math.round((progress.done / Math.max(1, progress.total)) * 100)}%` }} />
						</div>
					</div>
				)}

				<div className="um-foot">
					<div className="um-warn">
						<AlertTriangle size={16} />
						<span>{t("um.warning")}</span>
					</div>
					<div className="um-foot-actions">
						<button type="button" className="ghost-btn" disabled={busy} onClick={onClose}><X size={14} />{t("common.cancel")}</button>
						<button type="button" className="um-update-btn" disabled={busy || checked.size === 0} onClick={() => void runUpdates()}>
							{busy ? <div className="spinner-sm" /> : <Download size={14} />}
							{t("um.submit", { n: checked.size })}
						</button>
					</div>
				</div>
			</div>

			{changelogModal && (
				<ChangelogModal
					title={changelogModal.title}
					subtitle={changelogModal.subtitle}
					content={changelogModal.content}
					loading={changelogModal.loading}
					onClose={() => setChangelogModal(null)}
				/>
			)}
		</div>,
		document.body
	);
}