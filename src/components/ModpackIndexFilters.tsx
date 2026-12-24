import { useEffect, useRef, useState } from "react";
import { ChevronDown, ChevronUp, ExternalLink, Package, Plus, Search, User, X } from "lucide-react";
import { useI18n } from "../i18n";
import type { MpiAuthorItem, MpiModItem, MpiTagItem } from "../vite-env";

export type MpiFilterState = {
	includedMods: MpiModItem[];
	excludedMods: MpiModItem[];
	selectedAuthors: MpiAuthorItem[];
	authorQuery: string;
	tags: string[];
	platform: "all" | "curseforge" | "modrinth";
	minMods: string;
	maxMods: string;
};

export const EMPTY_MPI_FILTERS: MpiFilterState = {
	includedMods: [],
	excludedMods: [],
	selectedAuthors: [],
	authorQuery: "",
	tags: [],
	platform: "all",
	minMods: "",
	maxMods: ""
};

export function hasActiveMpiOnlyFilters(f: MpiFilterState): boolean {
	return (
		f.includedMods.length > 0 ||
		f.excludedMods.length > 0 ||
		f.selectedAuthors.length > 0 ||
		f.tags.length > 0 ||
		f.platform !== "all" ||
		f.minMods.trim() !== "" ||
		f.maxMods.trim() !== ""
	);
}

export function buildMpiFinderUrl(f: MpiFilterState, query: string, mcVersion: string): string {
	const p = new URLSearchParams();
	if (query.trim()) p.set("name", query.trim());
	if (mcVersion.trim()) p.set("version", mcVersion.trim().replace(/\./g, "-"));
	if (f.includedMods.length) p.set("included_mods", f.includedMods.map(m => m.id).join(","));
	if (f.excludedMods.length) p.set("excluded_mods", f.excludedMods.map(m => m.id).join(","));
	if (f.tags.length) p.set("tags", f.tags.join(","));
	if (f.authorQuery.trim()) p.set("author", f.authorQuery.trim());
	const s = p.toString();
	return s ? `https://www.modpackindex.com/modpack/finder?${s}` : "https://www.modpackindex.com/modpack/finder";
}

function useLabel() {
	const { t, lang } = useI18n();
	const ru = lang.startsWith("ru");
	return (key: string, ruFallback: string, enFallback: string) => {
		const res = t(key);
		return res !== key ? res : ru ? ruFallback : enFallback;
	};
}

function ModPickerField({
	label,
	hint,
	placeholder,
	selected,
	variant,
	excludeIds,
	onAdd,
	onRemove
}: {
	label: string;
	hint?: string;
	placeholder: string;
	selected: MpiModItem[];
	variant: "include" | "exclude";
	excludeIds: Set<number>;
	onAdd: (item: MpiModItem) => void;
	onRemove: (id: number) => void;
}) {
	const L = useLabel();
	const [input, setInput] = useState("");
	const [open, setOpen] = useState(false);
	const [busy, setBusy] = useState(false);
	const [results, setResults] = useState<MpiModItem[]>([]);
	const wrapRef = useRef<HTMLDivElement | null>(null);
	const seqRef = useRef(0);

	useEffect(() => {
		const onDoc = (e: MouseEvent) => {
			if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) setOpen(false);
		};
		window.addEventListener("mousedown", onDoc);
		return () => window.removeEventListener("mousedown", onDoc);
	}, []);

	useEffect(() => {
		const q = input.trim();
		if (q.length < 2) {
			setResults([]);
			setBusy(false);
			return;
		}
		const seq = ++seqRef.current;
		setBusy(true);
		const timer = window.setTimeout(async () => {
			try {
				const list = await window.launcher.mpiSearchMods(q, 10);
				if (seq === seqRef.current) setResults(list.filter(m => !excludeIds.has(m.id)));
			} catch {
				if (seq === seqRef.current) setResults([]);
			} finally {
				if (seq === seqRef.current) setBusy(false);
			}
		}, 320);
		return () => window.clearTimeout(timer);
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [input, selected.length]);

	return (
		<div className="mpi-field" ref={wrapRef}>
			<div className="mpi-field-label">
				<span>{label}</span>
				{hint && <small>{hint}</small>}
			</div>
			<div className="mpi-input-wrap">
				<Search size={13} />
				<input
					value={input}
					placeholder={placeholder}
					onFocus={() => setOpen(true)}
					onChange={e => {
						setInput(e.target.value);
						setOpen(true);
					}}
				/>
				{busy ? (
					<div className="spinner-sm" />
				) : input ? (
					<button type="button" className="mpi-input-clear" onClick={() => { setInput(""); setResults([]); }}>
						<X size={12} />
					</button>
				) : null}
			</div>
			{open && input.trim().length >= 2 && (
				<div className="mpi-suggest">
					{busy ? (
						<div className="mpi-suggest-empty">{L("catalog.loading", "Загрузка...", "Loading...")}</div>
					) : results.length ? (
						results.map(m => (
							<button
								key={m.id}
								type="button"
								className="mpi-suggest-item"
								onClick={() => {
									onAdd(m);
									setInput("");
									setResults([]);
									setOpen(false);
								}}
							>
								{m.thumbnailUrl ? (
									<img className="mpi-suggest-thumb" src={m.thumbnailUrl} alt="" loading="lazy" />
								) : (
									<Package size={14} />
								)}
								<span className="mpi-suggest-name">{m.name}</span>
								<Plus size={13} />
							</button>
						))
					) : (
						<div className="mpi-suggest-empty">{L("catalog.mpi.noModsFound", "Моды не найдены", "No mods found")}</div>
					)}
				</div>
			)}
			{selected.length > 0 && (
				<div className="mpi-chips">
					{selected.map(m => (
						<span key={m.id} className={`mpi-chip ${variant === "exclude" ? "exclude" : ""}`}>
							<span>{variant === "exclude" ? `− ${m.name}` : m.name}</span>
							<button type="button" onClick={() => onRemove(m.id)} aria-label="Remove">
								<X size={11} />
							</button>
						</span>
					))}
				</div>
			)}
		</div>
	);
}

export default function ModpackIndexFilters({
	value,
	onChange,
	onApplyAuthor,
	query,
	mcVersion,
	finderUrl,
	isMpiMode
}: {
	value: MpiFilterState;
	onChange: (next: MpiFilterState) => void;
	onApplyAuthor: (author: string) => void;
	query: string;
	mcVersion: string;
	finderUrl?: string;
	isMpiMode: boolean;
}) {
	const L = useLabel();
	const [open, setOpen] = useState(true);
	const [tagsOpen, setTagsOpen] = useState(false);
	const [tags, setTags] = useState<MpiTagItem[]>([]);
	const [authorDraft, setAuthorDraft] = useState(value.authorQuery);
	const [authorBusy, setAuthorBusy] = useState(false);
	const [authorOpen, setAuthorOpen] = useState(false);
	const [authorSuggestions, setAuthorSuggestions] = useState<MpiAuthorItem[]>([]);
	const authorWrapRef = useRef<HTMLDivElement | null>(null);
	const authorSeqRef = useRef(0);

	useEffect(() => {
		setAuthorDraft(value.authorQuery);
	}, [value.authorQuery]);

	useEffect(() => {
		let cancelled = false;
		window.launcher
			.mpiGetTags()
			.then(list => {
				if (!cancelled) setTags(list);
			})
			.catch(() => {});
		return () => {
			cancelled = true;
		};
	}, []);

	useEffect(() => {
		const onDoc = (e: MouseEvent) => {
			if (authorWrapRef.current && !authorWrapRef.current.contains(e.target as Node)) setAuthorOpen(false);
		};
		window.addEventListener("mousedown", onDoc);
		return () => window.removeEventListener("mousedown", onDoc);
	}, []);

	useEffect(() => {
		const q = authorDraft.trim();
		if (q.length < 2) {
			setAuthorSuggestions([]);
			setAuthorBusy(false);
			return;
		}
		const seq = ++authorSeqRef.current;
		setAuthorBusy(true);
		const timer = window.setTimeout(async () => {
			try {
				const list = await window.launcher.mpiSearchAuthors(q, 8);
				if (seq === authorSeqRef.current) {
					const taken = new Set(value.selectedAuthors.map(a => a.id));
					setAuthorSuggestions(list.filter(a => !taken.has(a.id)));
				}
			} catch {
				if (seq === authorSeqRef.current) setAuthorSuggestions([]);
			} finally {
				if (seq === authorSeqRef.current) setAuthorBusy(false);
			}
		}, 350);
		return () => window.clearTimeout(timer);
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [authorDraft, value.selectedAuthors.length]);

	const takenModIds = new Set([...value.includedMods.map(m => m.id), ...value.excludedMods.map(m => m.id)]);
	const resolvedFinderUrl = finderUrl || buildMpiFinderUrl(value, query, mcVersion);

	const toggleTag = (slug: string) => {
		const next = value.tags.includes(slug) ? value.tags.filter(t => t !== slug) : [...value.tags, slug];
		onChange({ ...value, tags: next });
	};

	return (
		<div className="ac-filter-section">
			<button type="button" className="ac-cat-toggle" onClick={() => setOpen(v => !v)}>
				<span>
					{L("catalog.mpi.title", "ModpackIndex фильтры", "ModpackIndex filters")}
				</span>
				{open ? <ChevronUp size={14} /> : <ChevronDown size={14} />}
			</button>

			{open && (
				<div className="mpi-panel">
					<ModPickerField
						label={L("catalog.mpi.includeMods", "Содержит моды", "Includes mods")}
						hint="ModpackIndex"
						placeholder={L("catalog.mpi.modPlaceholder", "Напр. Create, JEI...", "e.g. Create, JEI...")}
						selected={value.includedMods}
						variant="include"
						excludeIds={takenModIds}
						onAdd={m => onChange({ ...value, includedMods: [...value.includedMods, m] })}
						onRemove={id => onChange({ ...value, includedMods: value.includedMods.filter(m => m.id !== id) })}
					/>

					<ModPickerField
						label={L("catalog.mpi.excludeMods", "Исключить моды", "Excludes mods")}
						placeholder={L("catalog.mpi.modPlaceholder", "Напр. Create, GregTech...", "e.g. Create, GregTech...")}
						selected={value.excludedMods}
						variant="exclude"
						excludeIds={takenModIds}
						onAdd={m => onChange({ ...value, excludedMods: [...value.excludedMods, m] })}
						onRemove={id => onChange({ ...value, excludedMods: value.excludedMods.filter(m => m.id !== id) })}
					/>

					<div className="mpi-field" ref={authorWrapRef}>
						<div className="mpi-field-label">
							<span>{L("catalog.mpi.author", "Автор сборки", "Modpack author")}</span>
							<small>{isMpiMode ? "API" : L("catalog.mpi.authorHint", "Enter", "Enter")}</small>
						</div>
						<div className="mpi-input-wrap">
							<User size={13} />
							<input
								value={authorDraft}
								placeholder={L("catalog.mpi.authorPlaceholder", "Ник автора (напр. ATMTeam)", "Author (e.g. ATMTeam)")}
								onFocus={() => setAuthorOpen(true)}
								onChange={e => {
									setAuthorDraft(e.target.value);
									setAuthorOpen(true);
								}}
								onKeyDown={e => {
									if (e.key === "Enter") {
										e.preventDefault();
										setAuthorOpen(false);
										onApplyAuthor(authorDraft.trim());
									}
								}}
							/>
							{authorBusy ? (
								<div className="spinner-sm" />
							) : authorDraft ? (
								<button
									type="button"
									className="mpi-input-clear"
									onClick={() => {
										setAuthorDraft("");
										setAuthorSuggestions([]);
										onApplyAuthor("");
									}}
								>
									<X size={12} />
								</button>
							) : null}
						</div>
						{authorOpen && authorSuggestions.length > 0 && (
							<div className="mpi-suggest">
								{authorSuggestions.map(a => (
									<button
										key={a.id}
										type="button"
										className="mpi-suggest-item"
										onClick={() => {
											onChange({
												...value,
												selectedAuthors: [...value.selectedAuthors, a],
												authorQuery: ""
											});
											setAuthorDraft("");
											setAuthorSuggestions([]);
											setAuthorOpen(false);
										}}
									>
										<User size={13} />
										<span className="mpi-suggest-name">{a.name}</span>
										<Plus size={13} />
									</button>
								))}
							</div>
						)}
						{(value.selectedAuthors.length > 0 || value.authorQuery.trim()) && (
							<div className="mpi-chips">
								{value.selectedAuthors.map(a => (
									<span key={a.id} className="mpi-chip author">
										<span>{a.name}</span>
										<button
											type="button"
											onClick={() => onChange({ ...value, selectedAuthors: value.selectedAuthors.filter(x => x.id !== a.id) })}
										>
											<X size={11} />
										</button>
									</span>
								))}
								{value.authorQuery.trim() && (
									<span className="mpi-chip author">
										<span>{value.authorQuery.trim()}</span>
										<button type="button" onClick={() => onApplyAuthor("")}>
											<X size={11} />
										</button>
									</span>
								)}
							</div>
						)}
					</div>

					<div className="mpi-field">
						<div className="mpi-field-label">
							<span>{L("catalog.mpi.platform", "Платформа", "Platform")}</span>
						</div>
						<div className="cat-loader-pills">
							{(["all", "curseforge", "modrinth"] as const).map(p => (
								<button
									key={p}
									type="button"
									className={`cat-filter-pill ${value.platform === p ? "active" : ""}`}
									onClick={() => onChange({ ...value, platform: p })}
								>
									{p === "all" ? L("common.all", "Все", "All") : p === "curseforge" ? "CurseForge" : "Modrinth"}
								</button>
							))}
						</div>
					</div>

					<div className="mpi-field">
						<div className="mpi-field-label">
							<span>{L("catalog.mpi.modCount", "Кол-во модов", "Mod count")}</span>
						</div>
						<div className="mpi-range-row">
							<input
								className="mpi-num-input"
								type="number"
								min={0}
								placeholder={L("catalog.mpi.min", "От", "Min")}
								value={value.minMods}
								onChange={e => onChange({ ...value, minMods: e.target.value })}
							/>
							<input
								className="mpi-num-input"
								type="number"
								min={0}
								placeholder={L("catalog.mpi.max", "До", "Max")}
								value={value.maxMods}
								onChange={e => onChange({ ...value, maxMods: e.target.value })}
							/>
						</div>
					</div>

					<div className="mpi-field">
						<button type="button" className="ac-cat-toggle" onClick={() => setTagsOpen(v => !v)}>
							<span>
								{L("catalog.mpi.tags", "Теги ModpackIndex", "ModpackIndex tags")}
								{value.tags.length > 0 ? ` (${value.tags.length})` : ""}
							</span>
							{tagsOpen ? <ChevronUp size={13} /> : <ChevronDown size={13} />}
						</button>
						{tagsOpen && (
							<div className="mpi-tags-wrap">
								{tags.map(tg => {
									const key = tg.slug || tg.id;
									const active = value.tags.includes(key);
									return (
										<button
											key={key}
											type="button"
											className={`cat-filter-pill ${active ? "active" : ""}`}
											onClick={() => toggleTag(key)}
										>
											{tg.name}
										</button>
									);
								})}
							</div>
						)}
					</div>

					<a className="mpi-finder-link" href={resolvedFinderUrl} target="_blank" rel="noreferrer">
						<ExternalLink size={13} />
						{L("catalog.mpi.openFinder", "Открыть в ModpackIndex", "Open on ModpackIndex")}
					</a>
				</div>
			)}
		</div>
	);
}
