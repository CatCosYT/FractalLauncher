import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
	AlertTriangle, ArrowDown, ArrowLeft, Check, CheckCircle2, ChevronDown,
	ExternalLink, FileText, Languages, Lock, Power, ShieldAlert, ShieldCheck,
	Sparkles, X
} from "lucide-react";
import { useI18n, type AppLanguage } from "../i18n";
import { APP_VERSION_FULL } from "../version";
import "../styles/eula.css";
import LanguagePickerModal from "./LanguagePickerModal";

type Props = {
	mode?: "gate" | "review";
	onAccept: () => Promise<void> | void;
	onClose?: () => void;
	onLanguageChange?: (lang: AppLanguage) => Promise<void> | void;
};

export default function EulaGate({ mode = "gate", onAccept, onClose, onLanguageChange }: Props) {
	const { lang, activeMeta, t } = useI18n();
	const [langPickerOpen, setLangPickerOpen] = useState(false);
	const review = mode === "review";

	const rootRef = useRef<HTMLDivElement | null>(null);
	const scrollRef = useRef<HTMLDivElement | null>(null);
	const [checked, setChecked] = useState(false);
	const [progress, setProgress] = useState(0);
	const [busy, setBusy] = useState(false);
	const [error, setError] = useState("");
	const [declined, setDeclined] = useState(false);

	const measure = useCallback(() => {
		const el = scrollRef.current;
		if (!el) return;
		const max = el.scrollHeight - el.clientHeight;
		if (max <= 4) { setProgress(1); return; }
		const p = Math.min(1, Math.max(0, el.scrollTop / max));
		setProgress(prev => Math.max(prev, p));
	}, []);

	useLayoutEffect(() => { measure(); }, [measure, lang, declined, review]);

	useEffect(() => {
		const el = scrollRef.current;
		if (!el) return;
		const ro = new ResizeObserver(() => measure());
		ro.observe(el);
		return () => ro.disconnect();
	}, [measure, declined]);

	useEffect(() => {
		const prevOverflow = document.body.style.overflow;
		document.body.style.overflow = "hidden";
		if (!langPickerOpen) {
			rootRef.current?.focus({ preventScroll: true });
		}
		const onKey = (e: KeyboardEvent) => {
			if (langPickerOpen) return;
			if (e.key === "Escape") {
				e.preventDefault();
				e.stopPropagation();
				if (review) onClose?.();
				return;
			}
			if (e.key === "Tab" && rootRef.current) {
				const nodes = Array.from(rootRef.current.querySelectorAll<HTMLElement>(
					'button:not([disabled]),a[href],input:not([disabled]),[tabindex]:not([tabindex="-1"])'
				)).filter(el => el.offsetParent !== null);
				if (!nodes.length) return;
				const first = nodes[0], last = nodes[nodes.length - 1];
				if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
				else if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
				else if (!rootRef.current.contains(document.activeElement)) { e.preventDefault(); first.focus(); }
			}
		};
		window.addEventListener("keydown", onKey, true);
		return () => {
			window.removeEventListener("keydown", onKey, true);
			document.body.style.overflow = prevOverflow;
		};
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [review, langPickerOpen]);

	const sections = useMemo(() => [
		{ title: t("eula.s1.title"), body: [t("eula.s1.p1"), t("eula.s1.p2")] },
		{ title: t("eula.s2.title"), body: [t("eula.s2.p1"), t("eula.s2.p2")] },
		{ title: t("eula.s3.title"), body: [t("eula.s3.p1"), t("eula.s3.p2")] },
		{ title: t("eula.s4.title"), body: [t("eula.s4.p1"), t("eula.s4.p2")] },
		{ title: t("eula.s5.title"), body: [t("eula.s5.p1"), t("eula.s5.p2")] }
	], [t]);

	const docs = useMemo(() => [
		{ href: "https://www.minecraft.net/en-us/eula", label: "Minecraft EULA", desc: t("eula.doc.eula") },
		{ href: "https://www.minecraft.net/en-us/usage-guidelines", label: t("eula.doc.guidelinesLabel"), desc: t("eula.doc.guidelines") },
		{ href: "https://www.microsoft.com/en-us/servicesagreement", label: t("eula.doc.msaLabel"), desc: t("eula.doc.msa") }
	], [t]);

	const readDone = progress >= 0.985;
	const canAccept = review || (checked && readDone);

	const accept = async () => {
		if (busy) return;
		if (review) { onClose?.(); return; }
		if (!canAccept) return;
		setBusy(true);
		setError("");
		try {
			await onAccept();
		} catch (e: any) {
			setError(e?.message || t("eula.saveFailed"));
			setBusy(false);
		}
	};

	const quit = async () => {
		const api = window.launcher as any;
		try {
			if (typeof api?.quitApp === "function") { await api.quitApp(); return; }
			if (typeof api?.exitApp === "function") { await api.exitApp(); return; }
		} catch {}
		window.close();
	};

	const scrollToEnd = () => {
		const el = scrollRef.current;
		if (!el) return;
		el.scrollTo({ top: el.scrollHeight, behavior: "smooth" });
	};

	return (
		<div
			className="eula-gate"
			data-mode={mode}
			ref={rootRef}
			tabIndex={-1}
			role="dialog"
			aria-modal="true"
			aria-labelledby="eula-title"
		>
			<div className="eula-bg" aria-hidden="true">
				<span className="eula-aurora a" />
				<span className="eula-aurora b" />
				<span className="eula-grain" />
			</div>

			<div className="eula-shell">
				<aside className="eula-side">
					<div className="eula-brand">
						<span className="eula-mark">
							<svg viewBox="0 0 120 120" width="52" height="52" aria-hidden="true">
								<defs>
									<linearGradient id="eulaHexA" x1="10%" y1="8%" x2="90%" y2="92%">
										<stop offset="0%" stopColor="#0068ff" /><stop offset="55%" stopColor="#1b2ca6" /><stop offset="100%" stopColor="#1f115c" />
									</linearGradient>
									<linearGradient id="eulaHexB" x1="86%" y1="14%" x2="14%" y2="88%">
										<stop offset="0%" stopColor="#ff283c" /><stop offset="55%" stopColor="#9d1347" /><stop offset="100%" stopColor="#430648" />
									</linearGradient>
								</defs>
								<path d="M60 5 108 32v56L60 115 12 88V32Z" fill="url(#eulaHexA)" />
								<path d="M60 24 92 42v36l-32 18-32-18V42Z" fill="url(#eulaHexB)" />
								<path d="M60 42 76 51v18l-16 9-16-9V51Z" fill="#fff" />
							</svg>
						</span>
						<span className="eula-brand-text">
							<b>FRACTAL LAUNCHER</b>
							<span>{APP_VERSION_FULL}</span>
						</span>
					</div>

					<span className="eula-eyebrow">
						<i />{review ? t("eula.eyebrowReview") : t("eula.eyebrow")}
					</span>
					<h1 id="eula-title">
						{review
							? t("eula.titleReview")
							: <>{t("eula.title1")}<br /><em>{t("eula.title2")}</em></>}
					</h1>
					<p className="eula-lead">{t("eula.lead")}</p>

					<ul className="eula-points">
						<li><ShieldCheck size={15} /><span>{t("eula.point1")}</span></li>
						<li><Lock size={15} /><span>{t("eula.point2")}</span></li>
						<li><Sparkles size={15} /><span>{t("eula.point3")}</span></li>
					</ul>

					<div className="eula-lang">
						<span>{t("eula.docLang")}</span>
						<div className="eula-lang-pills">
							<button
								type="button"
								className="fxs-lang-trigger-sm"
								onClick={() => setLangPickerOpen(true)}
								title={activeMeta?.nativeName || lang}
							>
								<Languages size={14} />
								<b>{activeMeta?.badge || lang.toUpperCase()}</b>
								<span>{activeMeta?.nativeName || lang}</span>
								<ChevronDown size={13} />
							</button>
						</div>
					</div>

					<svg className="eula-ring" viewBox="0 0 200 200" aria-hidden="true">
						<circle cx="100" cy="100" r="92" fill="none" stroke="#2e7cf633" strokeWidth="0.8" strokeDasharray="3 9" />
						<circle cx="100" cy="100" r="70" fill="none" stroke="#ff2e4e26" strokeWidth="0.8" strokeDasharray="2 12" />
						<path d="M100 22 168 61v78l-68 39-68-39V61Z" fill="none" stroke="#7a3cf033" strokeWidth="0.9" />
					</svg>
				</aside>

				<section className="eula-panel">
					{declined ? (
						<div className="eula-declined">
							<div className="eula-declined-ico"><AlertTriangle size={24} /></div>
							<h2>{t("eula.declined.title")}</h2>
							<p>{t("eula.declined.text")}</p>
							<div className="eula-declined-actions">
								<button type="button" className="eula-btn ghost" onClick={() => setDeclined(false)}>
									<ArrowLeft size={15} />{t("eula.declined.back")}
								</button>
								<button type="button" className="eula-btn danger" onClick={() => void quit()}>
									<Power size={15} />{t("eula.declined.quit")}
								</button>
							</div>
						</div>
					) : (
						<>
							<header className="eula-panel-head">
								<div className="eula-panel-title">
									<ShieldAlert size={17} />
									<b>{t("eula.notice")}</b>
								</div>
								<div className="eula-head-right">
									<span className={`eula-read-badge ${readDone ? "done" : ""}`}>
										{readDone ? <CheckCircle2 size={12} /> : <FileText size={12} />}
										{t("eula.read", { n: Math.round(progress * 100) })}
									</span>
									{review && (
										<button type="button" className="eula-icon-btn" title={t("common.close")} onClick={() => onClose?.()}>
											<X size={17} />
										</button>
									)}
								</div>
							</header>

							<div className="eula-scroll" ref={scrollRef} onScroll={measure}>
								<div className="eula-legal">{t("eula.legal")}</div>

								{sections.map((s, i) => (
									<article className="eula-sec" key={i}>
										<h3><span>{String(i + 1).padStart(2, "0")}</span>{s.title}</h3>
										{s.body.map((p, k) => <p key={k}>{p}</p>)}
									</article>
								))}

								<article className="eula-sec">
									<h3><span>06</span>{t("eula.s6.title")}</h3>
									<div className="eula-docs">
										{docs.map(d => (
											<a key={d.href} href={d.href} target="_blank" rel="noreferrer">
												<span className="eula-doc-ico"><ExternalLink size={14} /></span>
												<span className="eula-doc-meta">
													<b>{d.label}</b>
													<small>{d.desc}</small>
												</span>
											</a>
										))}
									</div>
								</article>

								<div className="eula-end">
									<CheckCircle2 size={14} />
									{t("eula.end")}
								</div>
							</div>

							<div className="eula-progress" aria-hidden="true">
								<i style={{ width: `${Math.round(progress * 100)}%` }} />
							</div>

							<footer className="eula-foot">
								{!review && (
									<label className={`eula-consent ${checked ? "on" : ""}`}>
										<input type="checkbox" checked={checked} onChange={e => setChecked(e.target.checked)} />
										<span className="eula-box"><Check size={13} /></span>
										<span>{t("eula.consent")}</span>
									</label>
								)}

								{error && <div className="eula-error"><AlertTriangle size={14} /><span>{error}</span></div>}

								{!review && !readDone && (
									<button type="button" className="eula-scroll-hint" onClick={scrollToEnd}>
										<ArrowDown size={13} />{t("eula.scrollHint")}
									</button>
								)}

								<div className="eula-actions">
									{!review && (
										<button type="button" className="eula-btn ghost" disabled={busy} onClick={() => setDeclined(true)}>
											{t("eula.decline")}
										</button>
									)}
									<button
										type="button"
										className="eula-btn primary"
										disabled={!canAccept || busy}
										onClick={() => void accept()}
									>
										{busy ? <span className="eula-spinner" /> : review ? <X size={15} /> : <Check size={16} />}
										{busy
											? t("eula.saving")
											: review
												? t("common.close")
												: t("eula.acceptBtn")}
									</button>
								</div>

								<p className="eula-foot-note">
									{review ? t("eula.footNoteReview") : t("eula.footNote")}
								</p>
							</footer>
						</>
					)}
				</section>
			</div>

			<LanguagePickerModal
				open={langPickerOpen}
				onClose={() => setLangPickerOpen(false)}
				onSelect={async (code: AppLanguage) => {
					await onLanguageChange?.(code);
				}}
			/>
		</div>
	);
}