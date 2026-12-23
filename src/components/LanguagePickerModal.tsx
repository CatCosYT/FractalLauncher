import { useEffect, useMemo, useRef, useState } from "react";
import { Check, FolderOpen, Languages, RefreshCw, Search, X } from "lucide-react";
import { useI18n, type AppLanguage } from "../i18n";

type Props = {
	open: boolean;
	onClose: () => void;
	onSelect: (code: AppLanguage) => Promise<void> | void;
};

export default function LanguagePickerModal({ open, onClose, onSelect }: Props) {
	const { lang, t, languages, reload } = useI18n();
	const [query, setQuery] = useState("");
	const [busyCode, setBusyCode] = useState<string | null>(null);
	const [reloading, setReloading] = useState(false);
	const inputRef = useRef<HTMLInputElement | null>(null);

	useEffect(() => {
		if (!open) return;
		setQuery("");
		const timer = window.setTimeout(() => inputRef.current?.focus(), 40);
		const onKey = (e: KeyboardEvent) => {
			if (e.key === "Escape") {
				e.preventDefault();
				e.stopPropagation();
				onClose();
			}
		};
		window.addEventListener("keydown", onKey, true);
		return () => {
			window.clearTimeout(timer);
			window.removeEventListener("keydown", onKey, true);
		};
	}, [open, onClose]);

	const filtered = useMemo(() => {
		const q = query.trim().toLowerCase();
		const list = q
			? languages.filter(
					l =>
						l.nativeName.toLowerCase().includes(q) ||
						l.englishName.toLowerCase().includes(q) ||
						l.code.toLowerCase().includes(q) ||
						l.badge.toLowerCase().includes(q)
				)
			: languages;

		return [...list].sort((a, b) => {
			if (a.code === lang) return -1;
			if (b.code === lang) return 1;
			return 0;
		});
	}, [languages, query, lang]);

	if (!open) return null;

	const handlePick = async (code: string) => {
		if (busyCode) return;
		if (code === lang) {
			onClose();
			return;
		}
		setBusyCode(code);
		try {
			await onSelect(code);
			onClose();
		} finally {
			setBusyCode(null);
		}
	};

	const handleReload = async () => {
		if (reloading) return;
		setReloading(true);
		try {
			await reload();
		} finally {
			setReloading(false);
		}
	};

	return (
		<div
			className="fxs-lang-modal-backdrop"
			onMouseDown={e => {
				if (e.target === e.currentTarget) onClose();
			}}
		>
			<div
				className="fxs-lang-modal"
				role="dialog"
				aria-modal="true"
				aria-label={t("settings.lang.title")}
				onClick={e => e.stopPropagation()}
			>
				<div className="fxs-lang-modal-head">
					<div className="fxs-lang-modal-title">
						<span className="fxs-card-ico"><Languages size={16} /></span>
						<div>
							<b>{t("settings.lang.title")}</b>
							<span>{languages.length}</span>
						</div>
					</div>
					<div className="fxs-lang-modal-tools">
						<button
							type="button"
							className="fxs-mini-btn"
							title={t("settings.lang.reload")}
							disabled={reloading}
							onClick={() => void handleReload()}
						>
							<RefreshCw size={13} className={reloading ? "spin-icon" : ""} />
						</button>
						<button
							type="button"
							className="ghost-btn"
							onClick={() => void window.launcher.openLocalesFolder()}
						>
							<FolderOpen size={13} />
							{t("settings.lang.folder")}
						</button>
						<button type="button" className="icon-btn" title={t("common.close")} onClick={onClose}>
							<X size={16} />
						</button>
					</div>
				</div>

				<div className="fxs-lang-modal-search">
					<Search size={14} />
					<input
						ref={inputRef}
						value={query}
						onChange={e => setQuery(e.target.value)}
						placeholder={t("settings.search")}
					/>
					{query && (
						<button type="button" className="fxs-search-clear" onClick={() => setQuery("")}>
							<X size={13} />
						</button>
					)}
				</div>

				<div className="fxs-lang-modal-list">
					{filtered.length ? (
						filtered.map(opt => {
							const active = opt.code === lang;
							const loadingThis = busyCode === opt.code;
							return (
								<button
									key={opt.code}
									type="button"
									className={`fxs-lang-row ${active ? "active" : ""}`}
									disabled={Boolean(busyCode)}
									onClick={() => void handlePick(opt.code)}
								>
									<span className="fxs-lang-badge">{opt.badge}</span>
									<span className="fxs-lang-row-meta">
										<b>{opt.nativeName}</b>
										<small>
											{opt.englishName} · <code>{opt.code}</code>
										</small>
									</span>
									<span className="fxs-lang-row-right">
										{!opt.builtin && (
											<span className="fxs-lang-cov" title={t("settings.lang.coverage", { n: opt.coverage })}>
												{opt.coverage}%
											</span>
										)}
										{loadingThis ? (
											<div className="spinner-sm" />
										) : active ? (
											<Check size={16} className="fxs-lang-check" />
										) : null}
									</span>
								</button>
							);
						})
					) : (
						<div className="fxs-empty-res">
							<Search size={20} />
							<span>{t("settings.noMatches")}</span>
						</div>
					)}
				</div>
			</div>
		</div>
	);
}
