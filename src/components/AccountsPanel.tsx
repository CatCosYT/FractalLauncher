import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
	AlertTriangle, Check, CheckCircle2, ChevronDown, Copy, ExternalLink, Eye, EyeOff,
	Globe, Info, KeyRound, LogIn, LogOut, Mail, Monitor,
	Plus, Search, ShieldCheck, Sparkles, Timer, Trash2, User, Users, X
} from "lucide-react";
import { useI18n } from "../i18n";
import { copyText } from "../utils/helpers";
import type { AccountProvider, AccountsState, StoredAccount, UnifiedSkinInfo } from "../vite-env";

const NICK_RE = /^[A-Za-z0-9_]{3,16}$/;

const PROVIDERS: Array<{ id: AccountProvider; name: string; icon: any }> = [
	{ id: "msa", name: "Microsoft", icon: ShieldCheck },
	{ id: "ely", name: "Ely.by", icon: Globe },
	{ id: "offline", name: "Offline", icon: Monitor }
];

const PROVIDER_BADGE: Record<AccountProvider, string> = {
	msa: "fxs-badge-msa",
	ely: "fxs-badge-ely",
	offline: "fxs-badge-offline"
};

function SkinHead({ url, size = 48 }: { url?: string; size?: number }) {
	const ref = useRef<HTMLCanvasElement | null>(null);
	useEffect(() => {
		const c = ref.current;
		if (!c) return;
		const ctx = c.getContext("2d");
		if (!ctx) return;
		c.width = 64; c.height = 64;
		ctx.clearRect(0, 0, 64, 64);
		if (!url) return;
		let cancelled = false;
		const img = new window.Image();
		img.onload = () => {
			if (cancelled) return;
			const s = Math.max(1, img.width / 64);
			ctx.imageSmoothingEnabled = false;
			ctx.clearRect(0, 0, 64, 64);
			ctx.drawImage(img, 8 * s, 8 * s, 8 * s, 8 * s, 0, 0, 64, 64);
			ctx.drawImage(img, 40 * s, 8 * s, 8 * s, 8 * s, 0, 0, 64, 64);
		};
		img.src = url;
		return () => { cancelled = true; };
	}, [url]);
	return <canvas ref={ref} className="fxs-head-canvas" style={{ width: size, height: size }} aria-hidden="true" />;
}

export default function AccountsPanel({
	accountsState, hasMsaClientId, eulaAccepted, useElySkins, autoOpenAuth, onAutoOpenAuthConsumed,
	onOpenSkins, onAcceptEula, onToggleElySkins, onStateChange, onSkinChange, onNotify, onError,
	onAuthOpenChange, onDropdownOpenChange
}: {
	accountsState: AccountsState;
	hasMsaClientId: boolean;
	eulaAccepted: boolean;
	useElySkins: boolean;
	autoOpenAuth?: boolean;
	onAutoOpenAuthConsumed?: () => void;
	onOpenSkins?: () => void;
	onAcceptEula: () => Promise<void>;
	onToggleElySkins: (val: boolean) => void;
	onStateChange: (next: AccountsState) => void;
	onSkinChange: (skin: UnifiedSkinInfo | null) => void;
	onNotify: (msg: string) => void;
	onError: (msg: string) => void;
	onAuthOpenChange?: (open: boolean) => void;
	onDropdownOpenChange?: (open: boolean) => void;
}) {
	const { t } = useI18n();

	const [dropdownOpen, setDropdownOpen] = useState(false);
	const [filter, setFilter] = useState("");
	const [confirmId, setConfirmId] = useState<string | null>(null);
	const [confirmSignOut, setConfirmSignOut] = useState(false);
	const [switchingId, setSwitchingId] = useState<string | null>(null);
	const [removingId, setRemovingId] = useState<string | null>(null);

	const dropdownWrapRef = useRef<HTMLDivElement | null>(null);
	const dropdownOpenCbRef = useRef(onDropdownOpenChange);
	dropdownOpenCbRef.current = onDropdownOpenChange;

	const [skin, setSkin] = useState<UnifiedSkinInfo | null>(null);
	const [skinLoading, setSkinLoading] = useState(false);

	const [authOpen, setAuthOpen] = useState(false);
	const [provider, setProvider] = useState<AccountProvider>(hasMsaClientId ? "msa" : "ely");
	const [busy, setBusy] = useState(false);
	const [error, setError] = useState("");
	const [added, setAdded] = useState<StoredAccount | null>(null);
	const [addedNoLicense, setAddedNoLicense] = useState(false);
	const [elyLogin, setElyLogin] = useState("");
	const [elyPass, setElyPass] = useState("");
	const [elyTotp, setElyTotp] = useState("");
	const [need2fa, setNeed2fa] = useState(false);
	const [showPass, setShowPass] = useState(false);
	const [nick, setNick] = useState("");
	const [nickSkin, setNickSkin] = useState<UnifiedSkinInfo | null>(null);
	const [nickChecking, setNickChecking] = useState(false);
	const [elapsed, setElapsed] = useState(0);

	const authRef = useRef<HTMLDivElement | null>(null);
	const cancelRef = useRef(false);
	const timerRef = useRef<number | null>(null);
	const authCbRef = useRef(onAuthOpenChange);
	authCbRef.current = onAuthOpenChange;

	const active = accountsState.active;
	const activeSkinUrl = skin?.skinDataUrl || skin?.skinUrl;
	const providerLabel = (p: AccountProvider) => t(`provider.${p}`);

	const skinReqSeqRef = useRef(0);

	useEffect(() => {
		const seq = ++skinReqSeqRef.current;
		setSkinLoading(true);
		window.launcher
			.getAccountSkin({ accountId: accountsState.activeId })
			.then(info => {
				if (seq !== skinReqSeqRef.current) return;
				setSkin(info);
				setSkinLoading(false);
				onSkinChange(info);
			})
			.catch(() => {
				if (seq === skinReqSeqRef.current) {
					setSkin(null);
					setSkinLoading(false);
				}
			});
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [accountsState.activeId]);

	useEffect(() => () => {
		authCbRef.current?.(false);
		dropdownOpenCbRef.current?.(false);
		if (timerRef.current !== null) window.clearInterval(timerRef.current);
	}, []);

	useEffect(() => {
		dropdownOpenCbRef.current?.(dropdownOpen);
		if (!dropdownOpen) {
			setFilter("");
			setConfirmId(null);
			setConfirmSignOut(false);
			return;
		}
		const onDocDown = (e: MouseEvent) => {
			if (dropdownWrapRef.current && !dropdownWrapRef.current.contains(e.target as Node)) {
				setDropdownOpen(false);
			}
		};
		const onKey = (e: KeyboardEvent) => {
			if (e.key === "Escape") {
				e.preventDefault();
				e.stopPropagation();
				setDropdownOpen(false);
			}
		};
		window.addEventListener("mousedown", onDocDown);
		window.addEventListener("keydown", onKey, true);
		return () => {
			window.removeEventListener("mousedown", onDocDown);
			window.removeEventListener("keydown", onKey, true);
		};
	}, [dropdownOpen]);

	useEffect(() => {
		if (!confirmId) return;
		const tmo = window.setTimeout(() => setConfirmId(null), 5000);
		return () => window.clearTimeout(tmo);
	}, [confirmId]);

	useEffect(() => {
		if (!confirmSignOut) return;
		const tmo = window.setTimeout(() => setConfirmSignOut(false), 5000);
		return () => window.clearTimeout(tmo);
	}, [confirmSignOut]);

	const [accountSkins, setAccountSkins] = useState<Record<string, UnifiedSkinInfo | null>>({});
	useEffect(() => {
		let cancelled = false;
		const missing = accountsState.accounts.filter(a => !(a.id in accountSkins));
		if (!missing.length) return;
		void Promise.all(missing.map(async acc => {
			try {
				const info = await window.launcher.getAccountSkin({ accountId: acc.id });
				if (!cancelled) setAccountSkins(prev => ({ ...prev, [acc.id]: info }));
			} catch {
				if (!cancelled) setAccountSkins(prev => ({ ...prev, [acc.id]: null }));
			}
		}));
		return () => { cancelled = true; };
	}, [accountsState.accounts, accountSkins]);

	const othersCount = Math.max(0, accountsState.accounts.length - (active ? 1 : 0));

	const visibleAccounts = useMemo(() => {
		const q = filter.trim().toLowerCase();
		if (!q) return accountsState.accounts;
		return accountsState.accounts.filter(a =>
			(a.username + " " + a.provider + " " + a.uuid).toLowerCase().includes(q)
		);
	}, [accountsState.accounts, filter]);

	async function copyUuid(acc: StoredAccount) {
		const ok = await copyText(acc.uuid);
		if (ok) onNotify(t("toast.copiedUuid"));
		else onError(t("common.copyFailed"));
	}

	async function makeActive(acc: StoredAccount) {
		if (acc.id === accountsState.activeId) {
			setDropdownOpen(false);
			return;
		}
		if (switchingId || removingId) return;
		setSwitchingId(acc.id);
		try {
			const next = await window.launcher.setActiveAccount(acc.id);
			onStateChange(next);
			setDropdownOpen(false);
			onNotify(t("accounts.switched", { name: acc.username }));
		} catch (e: any) {
			onError(e?.message || t("accounts.switchFailed"));
		} finally {
			setSwitchingId(null);
		}
	}

	async function removeAccount(acc: StoredAccount) {
		setConfirmId(null);
		setConfirmSignOut(false);
		setRemovingId(acc.id);
		try {
			const next = await window.launcher.removeAccount(acc.id);
			onStateChange(next);
			onNotify(t("accounts.removed", { name: acc.username }));
			if (next.accounts.length === 0) setDropdownOpen(false);
		} catch (e: any) {
			onError(e?.message || t("accounts.removeFailed"));
		} finally {
			setRemovingId(null);
		}
	}

	const openAuth = useCallback((p?: AccountProvider) => {
		setDropdownOpen(false);
		setProvider(p ?? (hasMsaClientId ? "msa" : "ely"));
		setError(""); setAdded(null); setAddedNoLicense(false);
		setNeed2fa(false); setElyTotp(""); setShowPass(false);
		setNick(""); setNickSkin(null); setElapsed(0);
		cancelRef.current = false;
		setAuthOpen(true);
		authCbRef.current?.(true);
	}, [hasMsaClientId]);

	useEffect(() => {
		if (!autoOpenAuth) return;
		openAuth();
		onAutoOpenAuthConsumed?.();
	}, [autoOpenAuth, openAuth, onAutoOpenAuthConsumed]);

	const closeAuth = useCallback(() => {
		if (busy && provider === "msa") cancelRef.current = true;
		if (timerRef.current !== null) { window.clearInterval(timerRef.current); timerRef.current = null; }
		setBusy(false);
		setAuthOpen(false);
		authCbRef.current?.(false);
	}, [busy, provider]);

	const pickProvider = (p: AccountProvider) => {
		setProvider(p);
		setAdded(null);
		setAddedNoLicense(false);
		setError("");
		setNeed2fa(false);
		setElyTotp("");
	};

	useEffect(() => {
		if (!authOpen) return;
		const onKey = (e: KeyboardEvent) => {
			if (e.key === "Escape") {
				e.preventDefault(); e.stopPropagation();
				if (!busy) closeAuth();
				return;
			}
			if (e.key === "Tab" && authRef.current) {
				const nodes = Array.from(authRef.current.querySelectorAll<HTMLElement>(
					'button:not([disabled]),input:not([disabled]),a[href],[tabindex]:not([tabindex="-1"])'
				)).filter(el => el.offsetParent !== null);
				if (!nodes.length) return;
				const first = nodes[0], last = nodes[nodes.length - 1];
				if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
				else if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
				else if (!authRef.current.contains(document.activeElement)) { e.preventDefault(); first.focus(); }
			}
		};
		window.addEventListener("keydown", onKey, true);
		const timer = window.setTimeout(() => authRef.current?.focus({ preventScroll: true }), 30);
		return () => { window.removeEventListener("keydown", onKey, true); window.clearTimeout(timer); };
	}, [authOpen, busy, closeAuth]);

	useEffect(() => {
		if (!authOpen || provider !== "offline" || added) return;
		const n = nick.trim();
		if (!NICK_RE.test(n)) { setNickSkin(null); setNickChecking(false); return; }
		let cancelled = false;
		setNickChecking(true);
		const timer = window.setTimeout(async () => {
			try {
				const info = await window.launcher.getAccountSkin({ accountId: accountsState.activeId, username: n });
				if (!cancelled) setNickSkin(info);
			} catch {
				if (!cancelled) setNickSkin(null);
			} finally {
				if (!cancelled) setNickChecking(false);
			}
		}, 450);
		return () => { cancelled = true; window.clearTimeout(timer); };
	}, [nick, authOpen, provider, added, accountsState.activeId]);

	async function finishAuth(acc: StoredAccount, noLicense = false) {
		const next = await window.launcher.getAccountsState();
		onStateChange(next);
		setAdded(acc);
		setAddedNoLicense(noLicense);
		onNotify(t("accounts.added", { name: acc.username }));
	}

	async function signInMsa() {
		setBusy(true); setError(""); setElapsed(0);
		cancelRef.current = false;
		const t0 = Date.now();
		if (timerRef.current !== null) window.clearInterval(timerRef.current);
		timerRef.current = window.setInterval(() => setElapsed(Math.floor((Date.now() - t0) / 1000)), 1000);
		try {
			const res = await window.launcher.loginMsaAccount();
			if (cancelRef.current) {
				if (res.ok && res.account) onStateChange(await window.launcher.getAccountsState());
				return;
			}
			if (res.ok && res.account) await finishAuth(res.account, res.ownsGame === false);
			else setError(res.error || t("accounts.msaFailed"));
		} catch (e: any) {
			if (!cancelRef.current) setError(e?.message || t("accounts.msaError"));
		} finally {
			if (timerRef.current !== null) { window.clearInterval(timerRef.current); timerRef.current = null; }
			if (!cancelRef.current) setBusy(false);
		}
	}

	async function signInEly() {
		setBusy(true); setError("");
		try {
			const res = await window.launcher.loginElyAccount({
				username: elyLogin.trim(), password: elyPass, totp: elyTotp.trim() || undefined
			});
			if (res.ok && res.account) {
				setElyLogin(""); setElyPass(""); setElyTotp(""); setNeed2fa(false);
				await finishAuth(res.account);
			} else {
				setNeed2fa(Boolean(res.needsTwoFactor));
				setError(res.error || t("accounts.elyFailed"));
			}
		} catch (e: any) {
			setError(e?.message || t("accounts.elyError"));
		} finally { setBusy(false); }
	}

	async function addOffline() {
		setBusy(true); setError("");
		try {
			const res = await window.launcher.addOfflineAccount(nick.trim());
			if (res.ok && res.account) { setNick(""); await finishAuth(res.account); }
			else setError(res.error || t("accounts.nickBad"));
		} catch (e: any) {
			setError(e?.message || t("accounts.addFailed"));
		} finally { setBusy(false); }
	}

	const nickValid = NICK_RE.test(nick.trim());
	const elyValid = elyLogin.trim().length > 0 && elyPass.length > 0 && (!need2fa || /^\d{6}$/.test(elyTotp.trim()));
	const providerMeta = PROVIDERS.find(p => p.id === provider)!;
	const ProviderIcon = providerMeta.icon;
	const submitDisabled =
		busy ||
		(provider === "msa" && (!hasMsaClientId || !eulaAccepted)) ||
		(provider === "ely" && !elyValid) ||
		(provider === "offline" && !nickValid);

	const submit = () => {
		if (submitDisabled) return;
		if (provider === "msa") void signInMsa();
		else if (provider === "ely") void signInEly();
		else void addOffline();
	};

	const skinUrlFor = (acc: StoredAccount) =>
		acc.id === accountsState.activeId
			? activeSkinUrl
			: accountSkins[acc.id]?.skinDataUrl || accountSkins[acc.id]?.skinUrl;

	return (
		<>
			<section className="fxs-card fxs-acc-hero" id="fxs-accounts">
				<div className="fxs-card-head">
					<div className="fxs-card-ico"><Users size={16} /></div>
					<div className="fxs-card-title">{t("accounts.title")}</div>
					<div className="fxs-card-right">
						<span className="fxs-count">{accountsState.accounts.length}</span>
					</div>
				</div>

				{accountsState.accounts.length > 0 ? (
					<div className="acs-wrap" ref={dropdownWrapRef}>
						<span className="acs-label">{t("accounts.playingAs")}</span>

						<button
							type="button"
							className={`acs-trigger ${dropdownOpen ? "open" : ""}`}
							data-provider={active?.provider || "offline"}
							aria-haspopup="listbox"
							aria-expanded={dropdownOpen}
							onClick={() => setDropdownOpen(v => !v)}
						>
							<span className="acs-avatar">
								<User size={18} />
								<SkinHead url={activeSkinUrl} size={38} />
								{skinLoading && !activeSkinUrl && <span className="acx-avatar-skel" aria-hidden="true" />}
							</span>
							<span className="acs-trigger-meta">
								<b>{active ? active.username : t("accounts.noneSelected")}</b>
								<span>
									{active
										? `${providerLabel(active.provider)} · ${t("accounts.minecraftAccount")}`
										: t("accounts.chooseFromList")}
								</span>
							</span>
							{active?.provider === "msa" && active.ownsGame === false && (
								<span className="fxs-badge fxs-badge-warn">{t("accounts.noLicense")}</span>
							)}
							<ChevronDown size={17} className="acs-chevron" />
						</button>

						{dropdownOpen && (
							<div className="acs-menu" role="listbox" aria-label={t("accounts.title")}>
								{accountsState.accounts.length > 5 && (
									<div className="acs-search">
										<Search size={13} />
										<input
											value={filter}
											onChange={e => setFilter(e.target.value)}
											placeholder={t("accounts.filter")}
											autoFocus
										/>
										{filter && (
											<button type="button" className="acx-search-clear" onClick={() => setFilter("")}>
												<X size={12} />
											</button>
										)}
									</div>
								)}

								<div className="acs-menu-list">
									{visibleAccounts.length ? visibleAccounts.map(acc => {
										const isActive = acc.id === accountsState.activeId;
										const isSwitching = switchingId === acc.id;
										const isConfirming = confirmId === acc.id;
										const accSkin = skinUrlFor(acc);
										const skinLoaded = acc.id === accountsState.activeId ? !skinLoading : (acc.id in accountSkins);

										return (
											<div
												key={acc.id}
												role="option"
												aria-selected={isActive}
												tabIndex={0}
												className={`acs-item ${isActive ? "active" : ""} ${isConfirming ? "confirming" : ""}`}
												data-provider={acc.provider}
												onClick={() => { if (!isConfirming) void makeActive(acc); }}
												onKeyDown={e => {
													if ((e.key === "Enter" || e.key === " ") && !isConfirming) {
														e.preventDefault();
														void makeActive(acc);
													}
												}}
											>
												<span className="acs-avatar sm">
													<User size={15} />
													<SkinHead url={accSkin} size={30} />
													{!skinLoaded && !accSkin && <span className="acx-avatar-skel" aria-hidden="true" />}
												</span>

												<div className="acs-item-info">
													<b>{acc.username}</b>
													<span className={`fxs-badge ${PROVIDER_BADGE[acc.provider]}`}>
														{providerLabel(acc.provider)}
													</span>
													{acc.provider === "msa" && acc.ownsGame === false && (
														<span className="fxs-badge fxs-badge-warn">{t("accounts.noLicense")}</span>
													)}
												</div>

												{isConfirming ? (
													<div className="acs-item-confirm" onClick={e => e.stopPropagation()}>
														<button
															type="button"
															className="acx-act danger-fill"
															disabled={removingId === acc.id}
															onClick={() => void removeAccount(acc)}
														>
															{removingId === acc.id ? <span className="spinner-sm" /> : <Trash2 size={12} />}
															{t("common.remove")}
														</button>
														<button
															type="button"
															className="acx-act icon"
															title={t("common.cancel")}
															onClick={() => setConfirmId(null)}
														>
															<X size={12} />
														</button>
													</div>
												) : (
													<div className="acs-item-right">
														<div className="acs-item-actions" onClick={e => e.stopPropagation()}>
															<button
																type="button"
																className="acx-act icon"
																title={t("accounts.copyUuid")}
																onClick={() => void copyUuid(acc)}
															>
																<Copy size={12} />
															</button>
															<button
																type="button"
																className="acx-act icon danger"
																title={t("accounts.removeTitle")}
																onClick={() => setConfirmId(acc.id)}
															>
																<Trash2 size={12} />
															</button>
														</div>
														{isSwitching ? (
															<span className="spinner-sm" />
														) : isActive ? (
															<Check size={16} className="acs-item-check" />
														) : null}
													</div>
												)}
											</div>
										);
									}) : (
										<div className="acs-empty">{t("accounts.noMatch")}</div>
									)}
								</div>

								<div className="acs-divider" />

								<button
									type="button"
									className="acs-action-btn add"
									onClick={() => openAuth()}
								>
									<Plus size={15} />
									<span>{t("accounts.addAccount")}</span>
								</button>

								{active && (
									confirmSignOut ? (
										<div className="acs-signout-confirm">
											<span>{t("accounts.signOutConfirm")}</span>
											<button
												type="button"
												className="acx-act danger-fill"
												disabled={removingId === active.id}
												onClick={() => void removeAccount(active)}
											>
												{removingId === active.id ? <span className="spinner-sm" /> : <LogOut size={12} />}
												{t("accounts.signOut")}
											</button>
											<button
												type="button"
												className="acx-act icon"
												title={t("common.cancel")}
												onClick={() => setConfirmSignOut(false)}
											>
												<X size={12} />
											</button>
										</div>
									) : (
										<button
											type="button"
											className="acs-action-btn danger"
											onClick={() => setConfirmSignOut(true)}
										>
											<LogOut size={15} />
											<span>{t("accounts.signOut")}</span>
										</button>
									)
								)}
							</div>
						)}
					</div>
				) : (
					<div className="fxs-acc-empty">
						<div className="fxs-acc-empty-ico"><LogIn size={22} /></div>
						<b>{t("accounts.empty.title")}</b>
						<span>{t("accounts.empty.text")}</span>
						<div className="acx-provider-grid">
							{PROVIDERS.map(p => {
								const PIcon = p.icon;
								const unavailable = p.id === "msa" && !hasMsaClientId;
								return (
									<button
										key={p.id} type="button" className="acx-provider-card" data-provider={p.id}
										disabled={unavailable} onClick={() => openAuth(p.id)}
									>
										<span className="acx-provider-ico"><PIcon size={18} /></span>
										<b>{t(`provider.${p.id}`)}</b>
										<span>{t(`accounts.prov.${p.id}.tag`)}</span>
										{unavailable && <small>{t("accounts.clientIdRequired")}</small>}
									</button>
								);
							})}
						</div>
					</div>
				)}

				{active && (
					<div className="fxs-acc-stats acs-meta-bar">
						<span><i className="dot-count" />{t("accounts.stat.others", { n: othersCount })}</span>
						<span className="acs-uuid-pill">
							<code className="fxs-mono">{active.uuid}</code>
							<button type="button" className="fxs-mini-btn" title={t("accounts.copyUuid")} onClick={() => void copyUuid(active)}>
								<Copy size={12} />
							</button>
						</span>
						{onOpenSkins && (
							<button type="button" className="ghost-btn" onClick={onOpenSkins}>
								<Sparkles size={13} />{t("accounts.skin.title")}
							</button>
						)}
					</div>
				)}
			</section>

			{authOpen && createPortal(
				<div className="fxs-auth-layer" onMouseDown={e => { if (e.target === e.currentTarget && !busy) closeAuth(); }}>
					<div className="fxs-auth" data-provider={provider} ref={authRef} tabIndex={-1} role="dialog" aria-modal="true">
						<aside className="fxs-auth-side">
							<span className="fxs-auth-side-label">{t("accounts.method")}</span>
							{PROVIDERS.map(p => {
								const PIcon = p.icon;
								const disabled = (p.id === "msa" && !hasMsaClientId) || busy;
								return (
									<button
										key={p.id} type="button"
										className={`fxs-prov-card ${provider === p.id ? "active" : ""}`}
										data-provider={p.id}
										disabled={disabled}
										onClick={() => pickProvider(p.id)}
									>
										<span className="fxs-prov-ico"><PIcon size={17} /></span>
										<span className="fxs-prov-meta">
											<b>{t(`provider.${p.id}`)}</b>
											<small>{t(`accounts.prov.${p.id}.tag`)}</small>
										</span>
										{provider === p.id && <Check size={15} className="fxs-prov-check" />}
									</button>
								);
							})}
							<div className="fxs-auth-side-note">
								<ShieldCheck size={13} />
								<span>{t("accounts.securityNote")}</span>
							</div>
						</aside>
						<section className="fxs-auth-main">
							<header className="fxs-auth-head">
								<div className="fxs-auth-head-main">
									<span className="fxs-auth-head-ico">
										{added ? <CheckCircle2 size={18} /> : <ProviderIcon size={18} />}
									</span>
									<div className="fxs-auth-head-copy">
										<h3>{added ? t("accounts.addedTitle") : t(`accounts.prov.${provider}.title`)}</h3>
										<p>{added ? t("accounts.addedLead") : t(`accounts.prov.${provider}.desc`)}</p>
									</div>
								</div>
								<button type="button" className="fxs-mini-btn" title={t("accounts.closeHint")} disabled={busy} onClick={closeAuth}>
									<X size={14} />
								</button>
							</header>
							<div className="fxs-auth-body">
								{added ? (
									<div className="fxs-auth-success">
										<div className="fxs-auth-success-ico"><CheckCircle2 size={26} /></div>
										<div className="fxs-acc-tile wide" data-provider={added.provider}>
											<span className="fxs-avatar">
												<User size={18} />
												<SkinHead url={skinUrlFor(added)} size={40} />
											</span>
											<div className="fxs-acc-tile-info">
												<b>{added.username}</b>
												<span className={`fxs-badge ${PROVIDER_BADGE[added.provider]}`}>
													{providerLabel(added.provider)}
												</span>
											</div>
											{accountsState.activeId === added.id && (
												<span className="fxs-badge fxs-badge-ok">{t("accounts.active")}</span>
											)}
										</div>
										{addedNoLicense && (
											<div className="fxs-note warn">
												<AlertTriangle size={14} />
												<span>{t("accounts.noLicenseNote")}</span>
											</div>
										)}
										<p>{t("accounts.addedNote")}</p>
									</div>
								) : (
									<div className="fxs-auth-form">
										{error && <div className="fxs-note danger"><AlertTriangle size={14} /><span>{error}</span></div>}
										{provider === "msa" && (
											busy ? (
												<div className="fxs-msa-wait">
													<div className="fxs-msa-orbit"><span /><span /><span /><div className="spinner" /></div>
													<b>{t("accounts.waitTitle")}</b>
													<p>{t("accounts.waitText")}</p>
													<span className="fxs-msa-timer"><Timer size={13} />{String(Math.floor(elapsed / 60)).padStart(2, "0")}:{String(elapsed % 60).padStart(2, "0")}</span>
													<button type="button" className="ghost-btn" onClick={() => { cancelRef.current = true; setBusy(false); setError(t("accounts.waitCancelled")); }}>
														<X size={13} />{t("accounts.cancelWait")}
													</button>
												</div>
											) : (
												<>
													<div className="fxs-auth-lead">
														<ShieldCheck size={18} />
														<p>{t("accounts.msaLead")}</p>
													</div>
													<ul className="fxs-auth-list">
														<li><Check size={13} />{t("accounts.msaPoint1")}</li>
														<li><Check size={13} />{t("accounts.msaPoint2")}</li>
														<li><Check size={13} />{t("accounts.msaPoint3")}</li>
													</ul>
													{!hasMsaClientId && (
														<div className="fxs-note warn">
															<AlertTriangle size={14} />
															<span>{t("accounts.msaUnavailable")}</span>
														</div>
													)}
													{!eulaAccepted && (
														<div className="fxs-note warn">
															<AlertTriangle size={14} />
															<span>{t("accounts.acceptEulaFirst")}</span>
															<button type="button" className="ghost-btn" onClick={() => void onAcceptEula().catch((e: any) => onError(e?.message || t("accounts.consentFailed")))}>
																<CheckCircle2 size={13} />{t("accounts.accept")}
															</button>
														</div>
													)}
												</>
											)
										)}
										{provider === "ely" && (
											<>
												<div className="fxs-grid2">
													<div className="fxs-field">
														<span className="fxs-field-label"><Mail size={12} />{t("accounts.login")}</span>
														<input className="key-input" value={elyLogin} autoFocus disabled={busy}
															onChange={e => setElyLogin(e.target.value)} placeholder="player@example.com" />
													</div>
													<div className="fxs-field">
														<span className="fxs-field-label"><KeyRound size={12} />{t("accounts.password")}</span>
														<div className="fxs-pass-wrap">
															<input className="key-input" type={showPass ? "text" : "password"} value={elyPass} disabled={busy}
																onChange={e => setElyPass(e.target.value)} placeholder="••••••••"
																onKeyDown={e => { if (e.key === "Enter") submit(); }} />
															<button type="button" className="fxs-pass-toggle" title={showPass ? t("accounts.hidePass") : t("accounts.showPass")}
																onClick={() => setShowPass(v => !v)}>
																{showPass ? <EyeOff size={14} /> : <Eye size={14} />}
															</button>
														</div>
													</div>
												</div>
												{need2fa && (
													<div className="fxs-field">
														<span className="fxs-field-label"><ShieldCheck size={12} />{t("accounts.totp")}</span>
														<input className="key-input fxs-code-input" value={elyTotp} inputMode="numeric" maxLength={6} autoFocus disabled={busy}
															onChange={e => setElyTotp(e.target.value.replace(/\D/g, "").slice(0, 6))}
															onKeyDown={e => { if (e.key === "Enter") submit(); }}
															placeholder="000000" />
													</div>
												)}
												<div className="fxs-note info">
													<Info size={14} />
													<span>{t("accounts.elyNote")}</span>
													<a className="fxs-inline-link" href="https://ely.by/register" target="_blank" rel="noreferrer">
														ely.by <ExternalLink size={11} />
													</a>
												</div>
											</>
										)}
										{provider === "offline" && (
											<>
												<div className="fxs-offline-row">
													<span className="fxs-avatar lg">
														<User size={26} />
														<SkinHead url={nickSkin?.skinUrl || nickSkin?.skinDataUrl} size={64} />
														{nickChecking && <span className="fxs-avatar-busy"><span className="spinner-sm" /></span>}
													</span>
													<div className="fxs-field">
														<span className="fxs-field-label">
															{t("accounts.nickname")}
															<small>{t("accounts.nickHint")}</small>
														</span>
														<input className="key-input" value={nick} maxLength={16} autoFocus disabled={busy}
															onChange={e => setNick(e.target.value.replace(/[^A-Za-z0-9_]/g, ""))}
															onKeyDown={e => { if (e.key === "Enter") submit(); }}
															placeholder="Player" />
														<span className={`fxs-validation ${nickValid ? "ok" : nick.length ? "bad" : ""}`}>
															{nick.length === 0
																? t("accounts.nickEmpty")
																: nickValid
																	? (nickSkin?.hasSkin ? t("accounts.nickFound") : t("accounts.nickDefault"))
																	: t("accounts.nickInvalid")}
														</span>
													</div>
												</div>
												<div className="fxs-note warn">
													<AlertTriangle size={14} />
													<span>{t("accounts.offlineWarning")}</span>
												</div>
												<label className="fxs-check">
													<input type="checkbox" checked={useElySkins} onChange={e => onToggleElySkins(e.target.checked)} />
													<span>{t("accounts.elySkins")}</span>
												</label>
											</>
										)}
									</div>
								)}
							</div>
							<footer className="fxs-auth-foot">
								<span className="fxs-auth-status">
									{added ? <CheckCircle2 size={13} /> : <ShieldCheck size={13} />}
									{added ? t("common.done") : t(`accounts.prov.${provider}.status`)}
								</span>
								<div className="fxs-auth-foot-right">
									{added ? (
										<>
											{accountsState.activeId !== added.id && (
												<button type="button" className="ghost-btn" onClick={() => void makeActive(added)}>
													<Check size={13} />{t("accounts.makeActive")}
												</button>
											)}
											<button type="button" className="ghost-btn" onClick={() => { setAdded(null); setAddedNoLicense(false); setError(""); }}>
												<Plus size={13} />{t("accounts.addAnother")}
											</button>
											<button type="button" className="primary" onClick={closeAuth}>
												<Check size={15} />{t("common.done")}
											</button>
										</>
									) : (
										<>
											<button type="button" className="ghost-btn" disabled={busy} onClick={closeAuth}>
												{t("common.cancel")}
											</button>
											<button type="button" className="primary" disabled={submitDisabled} onClick={submit}>
												{busy ? <div className="spinner-sm" /> : provider === "offline" ? <Plus size={15} /> : <LogIn size={15} />}
												{busy
													? (provider === "msa" ? t("accounts.waiting") : provider === "ely" ? t("accounts.signingIn") : t("accounts.creating"))
													: provider === "msa" ? t("accounts.signInMsa")
														: provider === "ely" ? t("accounts.signInEly")
															: t("accounts.createProfile")}
											</button>
										</>
									)}
								</div>
							</footer>
						</section>
					</div>
				</div>,
				document.body
			)}
		</>
	);
}