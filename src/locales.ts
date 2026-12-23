import { invoke } from "@tauri-apps/api/core";

export type LanguageMeta = {
	id: string; name: string; englishName: string; badge: string; direction: "ltr" | "rtl";
	builtin: boolean; fileName: string; keys: number; referenceKeys: number;
	missingKeys: number; coverage: number; version: number; updatedAt: string; active: boolean;
};

export type LanguagePack = {
	id: string; name: string; englishName: string; badge: string; direction: "ltr" | "rtl";
	strings: Record<string, string>; version: number; updatedAt: string; builtin: boolean; fileName: string;
};

export type LanguageList = {
	dir: string; activeId: string; referenceId: string;
	languages: LanguageMeta[]; broken: string[];
};

export type LanguageSeed = {
	name?: string; englishName?: string; badge?: string; direction?: string;
	strings: Record<string, string>;
};

export const locales = {
	list: () => invoke<LanguageList>("i18n_list"),
	get: (id: string) => invoke<LanguagePack>("i18n_get", { id }),
	missingKeys: (id: string) => invoke<string[]>("i18n_missing_keys", { id }),
	save: (pack: LanguagePack) => invoke<LanguageMeta>("i18n_save", { pack }),
	create: (args: {
		id: string; name: string; englishName?: string; badge?: string;
		direction?: string; copyFrom?: string; strings?: Record<string, string>;
	}) => invoke<LanguageMeta>("i18n_create", { args }),
	remove: (id: string) => invoke<LanguageList>("i18n_delete", { id }),
	reset: (id: string) => invoke<LanguagePack>("i18n_reset", { id }),
	setActive: (id: string) => invoke<LanguageList>("i18n_set_active", { id }),
	syncDefaults: (seeds: Record<string, LanguageSeed>) =>
		invoke<{ created: string[]; updated: string[]; addedKeys: number; languages: LanguageMeta[] }>(
			"i18n_sync_defaults", { seeds }
		),
	openFolder: () => invoke<{ ok: boolean }>("i18n_open_folder"),
	importFile: (replace = false) => invoke<LanguageMeta | null>("i18n_import", { args: { replace } }),
	exportFile: (id: string) => invoke<string | null>("i18n_export", { id })
};