import {
	createContext, useCallback, useContext, useEffect, useMemo, useRef, useState,
	type ReactNode
} from "react";
import { ru } from "./locales/ru";
import { en } from "./locales/en";
import { locales, type LanguageMeta } from "./locales";

export type AppLanguage = string;

export interface LanguageOption {
	code: string;
	badge: string;
	nativeName: string;
	englishName: string;
	builtin: boolean;
	dir: "ltr" | "rtl";
	coverage: number;
}

type Vars = Record<string, string | number>;

interface I18nValue {
	lang: AppLanguage;
	locale: string;
	dir: "ltr" | "rtl";
	ready: boolean;
	languages: LanguageOption[];
	activeMeta: LanguageOption | null;
	t: (key: string, vars?: Vars) => string;
	setLang: (code: AppLanguage) => Promise<void>;
	reload: () => Promise<void>;
}

const FALLBACKS: Record<string, Record<string, string>> = { ru, en };
const LS_LANG = "fl_lang";

export const LANGUAGE_OPTIONS: LanguageOption[] = [
	{ code: "ru", badge: "RU", nativeName: "Русский", englishName: "Russian", builtin: true, dir: "ltr", coverage: 100 },
	{ code: "en", badge: "EN", nativeName: "English", englishName: "English", builtin: true, dir: "ltr", coverage: 100 }
];

const metaToOption = (m: LanguageMeta): LanguageOption => ({
	code: m.id,
	badge: (m.badge || m.id.slice(0, 2)).toUpperCase(),
	nativeName: m.name || m.id,
	englishName: m.englishName || m.name || m.id,
	builtin: m.builtin,
	dir: m.direction === "rtl" ? "rtl" : "ltr",
	coverage: m.coverage
});

const sortOptions = (opts: LanguageOption[]) =>
	[...opts].sort((a, b) => {
		if (a.builtin !== b.builtin) return a.builtin ? -1 : 1;
		if (!a.builtin && a.coverage !== b.coverage) return b.coverage - a.coverage;
		return a.nativeName.localeCompare(b.nativeName);
	});

const interpolate = (tpl: string, vars?: Vars) =>
	vars ? tpl.replace(/\{(\w+)\}/g, (m, k) => (k in vars ? String(vars[k]) : m)) : tpl;

const readInitialLang = () => {
	try {
		const saved = localStorage.getItem(LS_LANG);
		if (saved && saved.trim()) return saved.trim();
	} catch {}
	return "ru";
};

const I18nContext = createContext<I18nValue | null>(null);

export function useI18n() {
	const ctx = useContext(I18nContext);
	if (!ctx) throw new Error("useI18n must be used within <I18nProvider>");
	return ctx;
}

export function I18nProvider({ children }: { children: ReactNode }) {
	const [lang, setLangState] = useState<AppLanguage>(readInitialLang);
	const [packs, setPacks] = useState<Record<string, Record<string, string>>>(FALLBACKS);
	const [languages, setLanguages] = useState<LanguageOption[]>(LANGUAGE_OPTIONS);
	const [ready, setReady] = useState(false);

	const langRef = useRef(lang);
	langRef.current = lang;
	const packsRef = useRef(packs);
	packsRef.current = packs;

	const ensurePackLoaded = useCallback(async (id: string, force = false) => {
		if (!force && packsRef.current[id]) return;
		try {
			const pack = await locales.get(id);
			setPacks(prev => ({
				...prev,
				[id]: { ...(FALLBACKS[id] || {}), ...pack.strings }
			}));
		} catch {}
	}, []);

	const refreshMetaAndActive = useCallback(async (prefer?: string, forceReloadPack = false) => {
		const list = await locales.list();
		const options = sortOptions(list.languages.map(metaToOption));
		setLanguages(options.length ? options : LANGUAGE_OPTIONS);

		// При старте источником истины служит list.activeId из settings.json бэкенда
		const wanted = prefer || list.activeId || langRef.current;
		const next = options.some(o => o.code === wanted)
			? wanted
			: options.some(o => o.code === list.activeId)
				? list.activeId
				: options[0]?.code || "ru";

		await ensurePackLoaded(next, forceReloadPack);
		setLangState(next);
		try { localStorage.setItem(LS_LANG, next); } catch {}
		return next;
	}, [ensurePackLoaded]);

	useEffect(() => {
		let cancelled = false;
		(async () => {
			try {
				await locales.syncDefaults({
					ru: { name: "Русский", englishName: "Russian", badge: "RU", strings: ru },
					en: { name: "English", englishName: "English", badge: "EN", strings: en }
				});
				if (!cancelled) await refreshMetaAndActive(undefined, true);
			} catch {
			} finally {
				if (!cancelled) setReady(true);
			}
		})();
		return () => { cancelled = true; };
	}, [refreshMetaAndActive]);

	const activeMeta = useMemo(
		() => languages.find(l => l.code === lang) || null,
		[languages, lang]
	);
	const dir = activeMeta?.dir || "ltr";

	useEffect(() => {
		const root = document.documentElement;
		root.lang = lang;
		root.dir = dir;
	}, [lang, dir]);

	const t = useCallback(
		(key: string, vars?: Vars) => {
			const raw =
				packs[lang]?.[key] ??
				packs.ru?.[key] ??
				packs.en?.[key] ??
				ru[key] ??
				en[key] ??
				key;
			return interpolate(raw, vars);
		},
		[lang, packs]
	);

	const setLang = useCallback(
		async (code: AppLanguage) => {
			if (!code || code === langRef.current) return;
			await ensurePackLoaded(code, true);
			setLangState(code);
			try { localStorage.setItem(LS_LANG, code); } catch {}
			try {
				await locales.setActive(code);
			} catch {}
		},
		[ensurePackLoaded]
	);

	const reload = useCallback(async () => {
		try {
			setPacks(FALLBACKS);
			packsRef.current = FALLBACKS;
			await refreshMetaAndActive(langRef.current, true);
		} catch {}
	}, [refreshMetaAndActive]);

	const value: I18nValue = {
		lang,
		locale: lang,
		dir,
		ready,
		languages,
		activeMeta,
		t,
		setLang,
		reload
	};

	return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}