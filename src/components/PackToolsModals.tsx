import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import {
	AlertTriangle, Blocks, Check, CheckCircle2, Copy, Download, ExternalLink,
	Info, Lock, Package, RefreshCw, Share2, ShieldAlert, Upload, X
} from "lucide-react";
import { useI18n } from "../i18n";
import { copyText } from "../utils/helpers";
import type {
	CrashAnalysis, DependencyPlan, ExportPreview, ResolvedDependency
} from "../vite-env";
import "../styles/packtools.css";

function fmtBytes(b: number): string {
	if (b >= 1024 * 1024 * 1024) return `${(b / 1024 / 1024 / 1024).toFixed(2)} GB`;
	if (b >= 1024 * 1024) return `${(b / 1024 / 1024).toFixed(1)} MB`;
	return `${Math.max(1, Math.round(b / 1024))} KB`;
}

// ---------------------------------------------------------------------------
// 1. DependenciesModal
// ---------------------------------------------------------------------------

export function DependenciesModal({
	instanceId,
	title,
	initialPlan,
	onClose,
	onInstalled,
	onNotify,
	onError
}: {
	instanceId: string;
	title?: string;
	initialPlan?: DependencyPlan | null;
	onClose: () => void;
	onInstalled: (installedCount: number, rescuedCount: number, failedCount: number) => void;
	onNotify: (msg: string) => void;
	onError: (msg: string) => void;
}) {
	const { t } = useI18n();
	const [loading, setLoading] = useState(!initialPlan);
	const [plan, setPlan] = useState<DependencyPlan | null>(initialPlan || null);
	const [showOptional, setShowOptional] = useState(Boolean(initialPlan && initialPlan.optionalCount > 0));
	const [selected, setSelected] = useState<Set<string>>(() => {
		const s = new Set<string>();
		// По умолчанию отмечаем ТОЛЬКО обязательные зависимости
		for (const item of initialPlan?.items || []) {
			if (item.required) s.add(`${item.provider}:${item.projectId}`);
		}
		return s;
	});
	const [installing, setInstalling] = useState(false);

	useEffect(() => {
		const onKey = (e: KeyboardEvent) => {
			if (e.key === "Escape" && !installing) {
				e.preventDefault();
				e.stopPropagation();
				onClose();
			}
		};
		window.addEventListener("keydown", onKey, true);
		return () => window.removeEventListener("keydown", onKey, true);
	}, [installing, onClose]);

	const fetchPlan = async (withOptional: boolean) => {
		setLoading(true);
		try {
			const res = await window.launcher.resolveDependencies({
				instanceId,
				includeOptional: withOptional
			});
			setPlan(res);
			const s = new Set<string>();
			for (const item of res.items) {
				if (item.required) s.add(`${item.provider}:${item.projectId}`);
			}
			setSelected(s);
		} catch (e: any) {
			onError(e?.message || t("deps.checkFailed"));
		} finally {
			setLoading(false);
		}
	};

	useEffect(() => {
		if (initialPlan) return;
		void fetchPlan(showOptional);
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [initialPlan, instanceId]);

	const keyOf = (d: ResolvedDependency) => `${d.provider}:${d.projectId}`;
	const allItems = plan?.items || [];
	const reqItems = allItems.filter(i => i.required);
	const optItems = allItems.filter(i => !i.required);
	const visibleItems = showOptional ? allItems : reqItems;

	const allReqChecked = reqItems.length > 0 && reqItems.every(i => selected.has(keyOf(i)));
	const allVisibleChecked = visibleItems.length > 0 && visibleItems.every(i => selected.has(keyOf(i)));

	const toggleAllVisible = () => {
		if (allVisibleChecked) setSelected(new Set());
		else setSelected(new Set(visibleItems.map(keyOf)));
	};

	const selectOnlyRequired = () => {
		setSelected(new Set(reqItems.map(keyOf)));
	};

	const toggleOne = (d: ResolvedDependency) => {
		const k = keyOf(d);
		setSelected(prev => {
			const next = new Set(prev);
			if (next.has(k)) next.delete(k); else next.add(k);
			return next;
		});
	};

	const handleToggleShowOptional = (checked: boolean) => {
		setShowOptional(checked);
		if (!checked) {
			// Снимаем выбор со скрытых опциональных зависимостей
			setSelected(prev => {
				const next = new Set<string>();
				for (const item of reqItems) {
					const k = keyOf(item);
					if (prev.has(k)) next.add(k);
				}
				return next;
			});
		} else if (!initialPlan && optItems.length === 0) {
			void fetchPlan(true);
		}
	};

	const handleInstall = async () => {
		const queue = allItems.filter(i => selected.has(keyOf(i)));
		if (!queue.length || installing) return;
		setInstalling(true);
		try {
			const res = await window.launcher.installDependencies({ instanceId, items: queue });
			const okCount = res.installed.length;
			const rescuedCount = res.rescued.length;
			const failCount = res.failed.length;
			if (okCount + rescuedCount > 0) {
				onNotify(t("deps.installedCount", { n: okCount + rescuedCount }));
			}
			if (failCount > 0) {
				onError(t("deps.failedCount", { n: failCount }));
			}
			onInstalled(okCount, rescuedCount, failCount);
			onClose();
		} catch (e: any) {
			onError(e?.message || t("deps.installFailed"));
		} finally {
			setInstalling(false);
		}
	};

	const renderRow = (dep: ResolvedDependency) => {
		const checked = selected.has(keyOf(dep));
		return (
			<div
				className={`pt-dep-row ${checked ? "selected" : ""} ${dep.required ? "required" : "optional"} ${dep.restricted ? "restricted" : ""}`}
				key={keyOf(dep)}
			>
				<button
					type="button"
					className={`um-chk ${checked ? "checked" : ""}`}
					disabled={installing}
					onClick={() => toggleOne(dep)}
				>
					{checked && <Check size={13} strokeWidth={3} />}
				</button>
				<div className="pt-dep-ico">
					{dep.logoUrl ? <img src={dep.logoUrl} alt="" /> : <Package size={16} />}
				</div>
				<div className="pt-dep-main">
					<div className="pt-dep-title">
						<b>{dep.title}</b>
						<span className={`pt-dep-badge ${dep.required ? "required" : "optional"}`}>
							{dep.required ? t("deps.required") : t("deps.optional")}
						</span>
						<span className={dep.provider === "modrinth" ? "tag-mr" : "tag-cf"}>
							{dep.provider === "modrinth" ? "MR" : "CF"}
						</span>
						{dep.restricted && (
							<span className="tag-cf-blocked" title={t("deps.restrictedHint")}>
								<Lock size={10} /> API ⊘
							</span>
						)}
					</div>
					<small>
						{dep.versionName || dep.fileName || "—"}
						{dep.requiredBy ? ` · ${t("deps.requiredBy", { name: dep.requiredBy })}` : ""}
					</small>
				</div>
				{dep.websiteUrl && (
					<a className="icon-btn" style={{ width: 30, height: 30 }} href={dep.websiteUrl} target="_blank" rel="noreferrer" title={t("detail.projectPage")}>
						<ExternalLink size={13} />
					</a>
				)}
			</div>
		);
	};

	return createPortal(
		<div className="modal-backdrop pt-backdrop" onMouseDown={e => { if (e.target === e.currentTarget && !installing) onClose(); }}>
			<div className="pt-modal" role="dialog" aria-modal="true" onClick={e => e.stopPropagation()}>
				<div className="pt-head">
					<div className="pt-head-left">
						<span className="pt-head-ico"><Blocks size={18} /></span>
						<div>
							<b>{title || t("deps.title")}</b>
							<span>
								{plan
									? t("deps.subtitleV2", {
										req: reqItems.length,
										opt: optItems.length,
										installed: plan.alreadyInstalled
									})
									: t("deps.checking")}
							</span>
						</div>
					</div>
					<button type="button" className="icon-btn" disabled={installing} onClick={onClose} title={t("common.close")}>
						<X size={16} />
					</button>
				</div>

				<div className="pt-body">
					<div className="pt-dep-toolbar">
						{visibleItems.length > 0 && (
							<label className="ac-check" style={{ fontSize: 13 }}>
								<input type="checkbox" checked={allVisibleChecked} disabled={installing} onChange={toggleAllVisible} />
								<span>{t("um.selectAll")} ({selected.size}/{visibleItems.length})</span>
							</label>
						)}
						{reqItems.length > 0 && optItems.length > 0 && showOptional && !allReqChecked && (
							<button type="button" className="text-btn" disabled={installing} onClick={selectOnlyRequired}>
								{t("deps.selectRequired")}
							</button>
						)}
						<label className="ac-check" style={{ fontSize: 12.5, marginLeft: "auto" }}>
							<input
								type="checkbox"
								checked={showOptional}
								disabled={installing || loading}
								onChange={e => handleToggleShowOptional(e.target.checked)}
							/>
							<span>{t("deps.showOptional")}</span>
						</label>
					</div>

					{loading ? (
						<div className="empty compact"><div className="spinner" /><span>{t("deps.checking")}</span></div>
					) : visibleItems.length === 0 ? (
						<div className="pt-ok-box">
							<CheckCircle2 size={18} />
							<span>{t("deps.allOk")}</span>
						</div>
					) : (
						<>
							{reqItems.length > 0 && (
								<div className="pt-dep-group">
									<div className="pt-dep-section-head required">
										<span>{t("deps.requiredSection")}</span>
										<small>{reqItems.length}</small>
									</div>
									<div className="pt-dep-list">{reqItems.map(renderRow)}</div>
								</div>
							)}
							{showOptional && optItems.length > 0 && (
								<div className="pt-dep-group">
									<div className="pt-dep-section-head optional">
										<span>{t("deps.optionalSection")}</span>
										<small>{optItems.length}</small>
									</div>
									<div className="pt-dep-list">{optItems.map(renderRow)}</div>
								</div>
							)}
						</>
					)}

					{plan?.warnings?.length ? (
						<div className="pt-warn-box">
							<AlertTriangle size={15} />
							<div style={{ display: "grid", gap: 3 }}>
								{plan.warnings.map((w, i) => <span key={i}>{w}</span>)}
							</div>
						</div>
					) : null}
				</div>

				<div className="pt-foot">
					<button type="button" className="ghost-btn" disabled={installing} onClick={onClose}>
						{visibleItems.length === 0 ? t("common.close") : t("common.cancel")}
					</button>
					{visibleItems.length > 0 && (
						<div className="pt-foot-right">
							<button type="button" className="um-update-btn" disabled={installing || selected.size === 0} onClick={() => void handleInstall()}>
								{installing ? <div className="spinner-sm" /> : <Download size={14} />}
								{installing ? t("deps.installing") : t("deps.installSelected", { n: selected.size })}
							</button>
						</div>
					)}
				</div>
			</div>
		</div>,
		document.body
	);
}

// ---------------------------------------------------------------------------
// 2. ExportModpackModal
// ---------------------------------------------------------------------------

export function ExportModpackModal({
	instanceId,
	onClose,
	onNotify,
	onError
}: {
	instanceId: string;
	onClose: () => void;
	onNotify: (msg: string) => void;
	onError: (msg: string) => void;
}) {
	const { t } = useI18n();
	const [loading, setLoading] = useState(true);
	const [preview, setPreview] = useState<ExportPreview | null>(null);
	const [format, setFormat] = useState<"mrpack" | "curseforge">("mrpack");
	const [name, setName] = useState("");
	const [version, setVersion] = useState("1.0.0");
	const [author, setAuthor] = useState("");
	const [summary, setSummary] = useState("");
	const [overrides, setOverrides] = useState<Set<string>>(new Set());
	const [includeUnindexed, setIncludeUnindexed] = useState(true);
	const [includeDisabled, setIncludeDisabled] = useState(false);
	const [exporting, setExporting] = useState(false);

	useEffect(() => {
		const onKey = (e: KeyboardEvent) => {
			if (e.key === "Escape" && !exporting) {
				e.preventDefault();
				e.stopPropagation();
				onClose();
			}
		};
		window.addEventListener("keydown", onKey, true);
		return () => window.removeEventListener("keydown", onKey, true);
	}, [exporting, onClose]);

	useEffect(() => {
		let cancelled = false;
		setLoading(true);
		window.launcher
			.getExportPreview(instanceId)
			.then(p => {
				if (cancelled) return;
				setPreview(p);
				setName(p.name);
				setVersion(p.version || "1.0.0");
				setAuthor(p.author || "");
				setOverrides(new Set(p.overrideFolders.filter(f => f.recommended).map(f => f.name)));
				if (p.curseforgeMods > p.modrinthMods) setFormat("curseforge");
			})
			.catch((e: any) => {
				if (!cancelled) onError(e?.message || t("export.previewFailed"));
			})
			.finally(() => {
				if (!cancelled) setLoading(false);
			});
		return () => { cancelled = true; };
	}, [instanceId, onError, t]);

	const toggleOverride = (folder: string) => {
		setOverrides(prev => {
			const next = new Set(prev);
			if (next.has(folder)) next.delete(folder); else next.add(folder);
			return next;
		});
	};

	const handleExport = async () => {
		if (!preview || exporting) return;
		const destPath = await window.launcher.pickExportPath({
			name: name.trim() || preview.name,
			version: version.trim() || "1.0.0",
			format
		});
		if (!destPath) return;
		setExporting(true);
		try {
			const res = await window.launcher.exportModpack({
				instanceId,
				format,
				destPath,
				name: name.trim() || preview.name,
				version: version.trim() || "1.0.0",
				author: author.trim() || preview.author,
				summary: summary.trim() || undefined,
				overrides: Array.from(overrides),
				includeUnindexedMods: includeUnindexed,
				includeDisabledMods: includeDisabled
			});
			onNotify(t("export.done", {
				path: res.path,
				indexed: res.indexedMods,
				bundled: res.bundledMods,
				size: fmtBytes(res.sizeBytes)
			}));
			onClose();
		} catch (e: any) {
			onError(e?.message || t("export.failed"));
		} finally {
			setExporting(false);
		}
	};

	const willBundleCount = preview
		? format === "mrpack"
			? preview.curseforgeMods + preview.unindexedMods
			: preview.modrinthMods + preview.unindexedMods
		: 0;

	return createPortal(
		<div className="modal-backdrop pt-backdrop" onMouseDown={e => { if (e.target === e.currentTarget && !exporting) onClose(); }}>
			<div className="pt-modal export" role="dialog" aria-modal="true" onClick={e => e.stopPropagation()}>
				<div className="pt-head">
					<div className="pt-head-left">
						<span className="pt-head-ico export"><Share2 size={18} /></span>
						<div>
							<b>{t("export.title")}</b>
							<span>{preview ? `MC ${preview.minecraftVersion} · ${preview.loaderType.toUpperCase()}${preview.loaderVersion ? ` ${preview.loaderVersion}` : ""}` : t("catalog.loading")}</span>
						</div>
					</div>
					<button type="button" className="icon-btn" disabled={exporting} onClick={onClose} title={t("common.close")}>
						<X size={16} />
					</button>
				</div>

				<div className="pt-body">
					{loading || !preview ? (
						<div className="empty compact"><div className="spinner" /><span>{t("catalog.loading")}</span></div>
					) : (
						<>
							<div className="pt-format-grid">
								<button type="button" className={`pt-format-card ${format === "mrpack" ? "active" : ""}`} onClick={() => setFormat("mrpack")}>
									<b>Modrinth (.mrpack) {format === "mrpack" && <Check size={14} />}</b>
									<span>{t("export.mrDesc")}</span>
								</button>
								<button type="button" className={`pt-format-card cf ${format === "curseforge" ? "active" : ""}`} onClick={() => setFormat("curseforge")}>
									<b>CurseForge (.zip) {format === "curseforge" && <Check size={14} />}</b>
									<span>{t("export.cfDesc")}</span>
								</button>
							</div>

							<div className="pt-stats-row">
								<span className="pt-stat-pill">{t("export.totalMods", { n: preview.totalMods })}</span>
								<span className="pt-stat-pill mr">Modrinth: {preview.modrinthMods}</span>
								<span className="pt-stat-pill cf">CurseForge: {preview.curseforgeMods}</span>
								{preview.unindexedMods > 0 && (
									<span className="pt-stat-pill warn">{t("export.localMods", { n: preview.unindexedMods })}</span>
								)}
							</div>

							<div className="two-col">
								<label className="ps-field">
									<span>{t("profile.set.name")}</span>
									<input className="key-input" value={name} onChange={e => setName(e.target.value)} />
								</label>
								<label className="ps-field">
									<span>{t("profile.set.version")}</span>
									<input className="key-input" value={version} onChange={e => setVersion(e.target.value)} />
								</label>
							</div>

							<div className="two-col">
								<label className="ps-field">
									<span>{t("profile.set.author")}</span>
									<input className="key-input" value={author} onChange={e => setAuthor(e.target.value)} />
								</label>
								{format === "mrpack" && (
									<label className="ps-field">
										<span>{t("profile.set.summary")}</span>
										<input className="key-input" value={summary} onChange={e => setSummary(e.target.value)} placeholder={t("profile.set.summaryPlaceholder")} />
									</label>
								)}
							</div>

							{preview.overrideFolders.length > 0 && (
								<>
									<div className="pt-section-label">{t("export.overridesTitle")}</div>
									<div className="pt-overrides-grid">
										{preview.overrideFolders.map(f => (
											<label className="pt-ov-item" key={f.name}>
												<input type="checkbox" checked={overrides.has(f.name)} onChange={() => toggleOverride(f.name)} />
												<span>
													<b>{f.name}</b>
													<small>{f.files} · {fmtBytes(f.sizeBytes)}</small>
												</span>
											</label>
										))}
									</div>
								</>
							)}

							<div style={{ display: "grid", gap: 8 }}>
								<label className="ac-check">
									<input type="checkbox" checked={includeUnindexed} onChange={e => setIncludeUnindexed(e.target.checked)} />
									<span>{t("export.includeUnindexed", { n: willBundleCount })}</span>
								</label>
								<label className="ac-check">
									<input type="checkbox" checked={includeDisabled} onChange={e => setIncludeDisabled(e.target.checked)} />
									<span>{t("export.includeDisabled")}</span>
								</label>
							</div>
						</>
					)}
				</div>

				<div className="pt-foot">
					<button type="button" className="ghost-btn" disabled={exporting} onClick={onClose}>
						{t("common.cancel")}
					</button>
					<div className="pt-foot-right">
						<button type="button" className="um-update-btn" disabled={loading || !preview || exporting} onClick={() => void handleExport()}>
							{exporting ? <div className="spinner-sm" /> : <Download size={14} />}
							{exporting ? t("export.exporting") : t("export.submit", { ext: format === "mrpack" ? ".mrpack" : ".zip" })}
						</button>
					</div>
				</div>
			</div>
		</div>,
		document.body
	);
}

// ---------------------------------------------------------------------------
// 3. CrashAnalyzerPanel
// ---------------------------------------------------------------------------

export function CrashAnalyzerPanel({
	instanceId,
	liveLogText,
	refreshTick,
	onCheckDeps,
	onNotify,
	onError
}: {
	instanceId: string;
	liveLogText: string;
	refreshTick: number;
	onCheckDeps?: () => void;
	onNotify: (msg: string) => void;
	onError: (msg: string) => void;
}) {
	const { t } = useI18n();
	const [analysis, setAnalysis] = useState<CrashAnalysis | null>(null);
	const [loading, setLoading] = useState(false);
	const [uploading, setUploading] = useState(false);
	const [uploadedUrl, setUploadedUrl] = useState("");

	const runAnalyze = async () => {
		setLoading(true);
		setUploadedUrl("");
		try {
			const res = await window.launcher.analyzeCrash({
				instanceId,
				extraLog: liveLogText || undefined
			});
			setAnalysis(res);
		} catch (e: any) {
			onError(e?.message || t("crash.failed"));
		} finally {
			setLoading(false);
		}
	};

	useEffect(() => {
		void runAnalyze();
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [instanceId, refreshTick]);

	const handleCopy = async () => {
		if (!analysis) return;
		const lines = [
			`Fractal Crash Report (${analysis.fileName || analysis.source})`,
			analysis.minecraftVersion ? `MC: ${analysis.minecraftVersion}` : "",
			analysis.javaVersion ? `Java: ${analysis.javaVersion}` : "",
			analysis.exception ? `Exception: ${analysis.exception}` : "",
			analysis.issues.length ? `\nDetected issues:\n${analysis.issues.map(i => `- ${i.title}: ${i.recommendation}`).join("\n")}` : "",
			analysis.suspectedMods.length ? `\nSuspected mods: ${analysis.suspectedMods.join(", ")}` : "",
			`\n--- Excerpt ---\n${analysis.rawExcerpt}`
		].filter(Boolean).join("\n");
		const ok = await copyText(lines);
		if (ok) onNotify(t("toast.copiedReport"));
		else onError(t("common.copyFailed"));
	};

	const handleUpload = async () => {
		if (uploading) return;
		setUploading(true);
		try {
			const url = await window.launcher.uploadCrashMclogs({
				instanceId,
				extraLog: liveLogText || undefined
			});
			setUploadedUrl(url);
			await copyText(url);
			onNotify(t("crash.uploaded", { url }));
		} catch (e: any) {
			onError(e?.message || t("crash.uploadFailed"));
		} finally {
			setUploading(false);
		}
	};

	if (!analysis && !loading) return null;
	if (analysis && analysis.source === "none" && !loading) return null;

	const hasIssues = Boolean(analysis && analysis.issues.length > 0);
	const isClean = !hasIssues && analysis?.source === "latest-log";

	return (
		<div className={`ca-panel ${isClean ? "clean" : ""}`}>
			<div className="ca-head">
				<div>
					<div className="ca-title">
						{hasIssues ? <ShieldAlert size={16} /> : <Info size={16} />}
						<span>{hasIssues ? t("crash.titleDetected") : t("crash.titlePanel")}</span>
					</div>
					{analysis && (
						<div className="ca-meta" style={{ marginTop: 4 }}>
							{analysis.fileName && <code>{analysis.fileName}</code>}
							{analysis.minecraftVersion && <span>MC {analysis.minecraftVersion}</span>}
							{analysis.javaVersion && <span>Java {analysis.javaVersion}</span>}
						</div>
					)}
				</div>
				<div className="ca-actions">
					<button type="button" className="ghost-btn" style={{ padding: "6px 10px", fontSize: 12 }} disabled={loading} onClick={() => void runAnalyze()}>
						<RefreshCw size={13} className={loading ? "spin-icon" : ""} />{t("crash.analyze")}
					</button>
					{analysis && analysis.rawExcerpt && (
						<>
							<button type="button" className="ghost-btn" style={{ padding: "6px 10px", fontSize: 12 }} onClick={() => void handleCopy()}>
								<Copy size={13} />{t("common.copy")}
							</button>
							<button type="button" className="ghost-btn" style={{ padding: "6px 10px", fontSize: 12 }} disabled={uploading} onClick={() => void handleUpload()}>
								{uploading ? <div className="spinner-sm" /> : <Upload size={13} />}
								{t("crash.shareMclogs")}
							</button>
						</>
					)}
				</div>
			</div>

			{uploadedUrl && (
				<a className="ca-mclogs-link" href={uploadedUrl} target="_blank" rel="noreferrer">
					<ExternalLink size={12} />{uploadedUrl}
				</a>
			)}

			{analysis && analysis.issues.length > 0 && (
				<div className="ca-issues">
					{analysis.issues.map(issue => (
						<div className={`ca-issue ${issue.severity}`} key={issue.id}>
							<div className="ca-issue-head">
								<AlertTriangle size={14} />
								<span>{issue.title}</span>
							</div>
							<p>{issue.summary}</p>
							<span className="ca-rec">→ {issue.recommendation}</span>
							{issue.matchedLine && <pre className="ca-match">{issue.matchedLine}</pre>}
							{issue.id === "missing-dependency" && onCheckDeps && (
								<div style={{ marginTop: 4 }}>
									<button type="button" className="ghost-btn" style={{ padding: "5px 10px", fontSize: 12 }} onClick={onCheckDeps}>
										<Blocks size={13} />{t("deps.checkButton")}
									</button>
								</div>
							)}
						</div>
					))}
				</div>
			)}

			{analysis && analysis.suspectedMods.length > 0 && (
				<div className="ca-suspects">
					<span>{t("crash.suspected")}</span>
					{analysis.suspectedMods.map(name => (
						<span className="ca-suspect-chip" key={name}>{name}</span>
					))}
				</div>
			)}
		</div>
	);
}