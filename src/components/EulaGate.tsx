import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
	AlertTriangle, ArrowDown, Check, CheckCircle2, ExternalLink, FileText,
	Lock, Power, ShieldAlert, ShieldCheck, Sparkles, X, ArrowLeft,ChevronDown, 
	Languages 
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

const DOCS = [
	{
		href: "https://www.minecraft.net/en-us/eula",
		label: "Minecraft EULA",
		ru: "Лицензионное соглашение конечного пользователя Mojang",
		en: "Mojang end user licence agreement"
	},
	{
		href: "https://www.minecraft.net/en-us/usage-guidelines",
		label: "Usage Guidelines",
		ru: "Что разрешено и запрещено делать с Minecraft",
		en: "What you may and may not do with Minecraft"
	},
	{
		href: "https://www.microsoft.com/en-us/servicesagreement",
		label: "Microsoft Services Agreement",
		ru: "Условия использования учётной записи Microsoft",
		en: "Terms covering your Microsoft account"
	}
];

export default function EulaGate({ mode = "gate", onAccept, onClose, onLanguageChange }: Props) {
	const { lang, activeMeta } = useI18n();
	const [langPickerOpen, setLangPickerOpen] = useState(false);
	const ru = lang === "ru";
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


	const sections = useMemo(() => (ru ? [
		{
			title: "Неофициальный продукт",
			body: [
				"Fractal Launcher — независимый проект с открытым исходным кодом. Он не создан, не одобрен и не связан с Mojang Studios или Microsoft. Minecraft и все связанные торговые марки принадлежат их владельцам.",
				"Лаунчер лишь помогает устанавливать и запускать игру, которую вы уже приобрели, и управлять профилями, модами и ресурспаками."
			]
		},
		{
			title: "Лицензия и аккаунты",
			body: [
				"Для игры на серверах с проверкой лицензии необходима купленная копия Minecraft и вход через учётную запись Microsoft.",
				"Оффлайн-профили предназначены только для одиночной игры, локальной сети и серверов без проверки лицензии. Лаунчер не выдаёт лицензию, не обходит защиту и не предоставляет пиратский доступ к игре."
			]
		},
		{
			title: "Данные и безопасность",
			body: [
				"Вход Microsoft выполняется в вашем браузере по протоколу OAuth2 с PKCE — лаунчер никогда не видит ваш пароль. Токены Microsoft и Ely.by хранятся в системном хранилище учётных данных вашей ОС.",
				"Файлы игры, Java и загрузчиков скачиваются с официальных серверов Mojang, а моды и сборки — с CurseForge и Modrinth. Лаунчер не отправляет вашу статистику и не содержит рекламы."
			]
		},
		{
			title: "Моды, сборки и ответственность",
			body: [
				"Вы сами выбираете, какие сборки, моды, ресурспаки и шейдеры устанавливать. Проверяйте источники файлов и совместимость версий: сторонний контент может повредить миры или работать нестабильно.",
				"Программа распространяется «как есть», без каких-либо гарантий. Автор не несёт ответственности за потерю миров, данных или блокировки на серверах. Делайте резервные копии профилей."
			]
		},
		{
			title: "Ваше согласие",
			body: [
				"Нажимая «Принять и продолжить», вы подтверждаете, что прочитали Minecraft EULA, правила использования Minecraft и соглашение Microsoft, и соглашаетесь соблюдать их при работе с лаунчером.",
				"Согласие сохраняется локально на этом устройстве и распространяется на все профили лаунчера. Без него запуск игры невозможен."
			]
		}
	] : [
		{
			title: "Unofficial product",
			body: [
				"Fractal Launcher is an independent open-source project. It is not created, approved by, or associated with Mojang Studios or Microsoft. Minecraft and all related trademarks belong to their owners.",
				"The launcher only helps you install and run a game you already own, and manage profiles, mods and resource packs."
			]
		},
		{
			title: "Licence and accounts",
			body: [
				"Playing on servers with online verification requires a purchased copy of Minecraft and a Microsoft account sign-in.",
				"Offline profiles are intended for singleplayer, LAN and servers without online verification only. The launcher does not grant a licence, bypass protection or provide pirated access to the game."
			]
		},
		{
			title: "Data and security",
			body: [
				"Microsoft sign-in happens in your browser using OAuth2 with PKCE — the launcher never sees your password. Microsoft and Ely.by tokens are stored in your operating system credential store.",
				"Game files, Java and loaders are downloaded from official Mojang servers; mods and packs come from CurseForge and Modrinth. The launcher sends no telemetry and contains no advertising."
			]
		},
		{
			title: "Mods, packs and responsibility",
			body: [
				"You choose which modpacks, mods, resource packs and shaders to install. Verify file sources and version compatibility: third-party content can corrupt worlds or behave unpredictably.",
				"The software is provided “as is”, without warranty of any kind. The author is not liable for lost worlds, data or server bans. Keep backups of your profiles."
			]
		},
		{
			title: "Your consent",
			body: [
				"By pressing “Accept and continue” you confirm that you have read the Minecraft EULA, the Minecraft Usage Guidelines and the Microsoft Services Agreement, and agree to follow them while using this launcher.",
				"Consent is stored locally on this device and applies to every launcher profile. Without it the game cannot be launched."
			]
		}
	]), [ru]);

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
			setError(e?.message || (ru ? "Не удалось сохранить согласие. Попробуйте ещё раз." : "Could not save your consent. Please try again."));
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
						<i />{review ? (ru ? "ДОКУМЕНТ" : "DOCUMENT") : (ru ? "ПЕРВЫЙ ЗАПУСК · ОБЯЗАТЕЛЬНО" : "FIRST RUN · REQUIRED")}
					</span>
					<h1 id="eula-title">
						{review
							? (ru ? "Условия использования" : "Usage terms")
							: (ru ? <>Прежде чем<br /><em>начать игру</em></> : <>Before you<br /><em>start playing</em></>)}
					</h1>
					<p className="eula-lead">
						{ru
							? "Каждый пользователь лаунчера обязан принять условия Minecraft. Это занимает меньше минуты и сохраняется на этом устройстве."
							: "Every launcher user must accept the Minecraft terms. It takes less than a minute and is stored on this device."}
					</p>

					<ul className="eula-points">
						<li><ShieldCheck size={15} /><span>{ru ? "Лицензионный вход через Microsoft" : "Licensed Microsoft sign-in"}</span></li>
						<li><Lock size={15} /><span>{ru ? "Пароли не хранятся в лаунчере" : "Passwords are never stored"}</span></li>
						<li><Sparkles size={15} /><span>{ru ? "Без рекламы и телеметрии" : "No ads, no telemetry"}</span></li>
					</ul>

					<div className="eula-lang">
						<span>{ru ? "Язык документа" : "Document language"}</span>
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
							<h2>{ru ? "Запуск невозможен" : "Cannot continue"}</h2>
							<p>
								{ru
									? "Без принятия Minecraft EULA и правил использования лаунчер не может запускать игру и профили. Вы можете вернуться к документу и принять условия или закрыть лаунчер."
									: "Without accepting the Minecraft EULA and usage guidelines the launcher cannot start the game or any profile. You can return to the document and accept, or close the launcher."}
							</p>
							<div className="eula-declined-actions">
								<button type="button" className="eula-btn ghost" onClick={() => setDeclined(false)}>
									<ArrowLeft size={15} />{ru ? "Вернуться к условиям" : "Back to the terms"}
								</button>
								<button type="button" className="eula-btn danger" onClick={() => void quit()}>
									<Power size={15} />{ru ? "Закрыть лаунчер" : "Close launcher"}
								</button>
							</div>
						</div>
					) : (
						<>
							<header className="eula-panel-head">
								<div className="eula-panel-title">
									<ShieldAlert size={17} />
									<b>{ru ? "Уведомление и условия" : "Notice and terms"}</b>
								</div>
								<div className="eula-head-right">
									<span className={`eula-read-badge ${readDone ? "done" : ""}`}>
										{readDone ? <CheckCircle2 size={12} /> : <FileText size={12} />}
										{ru ? "Прочитано" : "Read"} {Math.round(progress * 100)}%
									</span>
									{review && (
										<button type="button" className="eula-icon-btn" title={ru ? "Закрыть" : "Close"} onClick={() => onClose?.()}>
											<X size={17} />
										</button>
									)}
								</div>
							</header>

							<div className="eula-scroll" ref={scrollRef} onScroll={measure}>
								<div className="eula-legal">
									NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.
								</div>

								{sections.map((s, i) => (
									<article className="eula-sec" key={s.title}>
										<h3><span>{String(i + 1).padStart(2, "0")}</span>{s.title}</h3>
										{s.body.map((p, k) => <p key={k}>{p}</p>)}
									</article>
								))}

								<article className="eula-sec">
									<h3><span>06</span>{ru ? "Официальные документы" : "Official documents"}</h3>
									<div className="eula-docs">
										{DOCS.map(d => (
											<a key={d.href} href={d.href} target="_blank" rel="noreferrer">
												<span className="eula-doc-ico"><ExternalLink size={14} /></span>
												<span className="eula-doc-meta">
													<b>{d.label}</b>
													<small>{ru ? d.ru : d.en}</small>
												</span>
											</a>
										))}
									</div>
								</article>

								<div className="eula-end">
									<CheckCircle2 size={14} />
									{ru ? "Вы дочитали документ до конца." : "You have reached the end of the document."}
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
										<span>
											{ru
												? "Я прочитал(а) Minecraft EULA, правила использования и соглашение Microsoft и принимаю их."
												: "I have read the Minecraft EULA, the Usage Guidelines and the Microsoft agreement, and I accept them."}
										</span>
									</label>
								)}

								{error && <div className="eula-error"><AlertTriangle size={14} /><span>{error}</span></div>}

								{!review && !readDone && (
									<button type="button" className="eula-scroll-hint" onClick={scrollToEnd}>
										<ArrowDown size={13} />{ru ? "Прокрутите документ до конца, чтобы принять" : "Scroll to the end to accept"}
									</button>
								)}

								<div className="eula-actions">
									{!review && (
										<button type="button" className="eula-btn ghost" disabled={busy} onClick={() => setDeclined(true)}>
											{ru ? "Отклонить" : "Decline"}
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
											? (ru ? "Сохраняем..." : "Saving...")
											: review
												? (ru ? "Закрыть" : "Close")
												: (ru ? "Принять и продолжить" : "Accept and continue")}
									</button>
								</div>

								<p className="eula-foot-note">
									{review
										? (ru ? "Условия уже приняты на этом устройстве." : "These terms are already accepted on this device.")
										: (ru ? "Согласие хранится локально и действует для всех профилей лаунчера." : "Consent is stored locally and applies to every launcher profile.")}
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