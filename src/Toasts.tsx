import { createContext, useCallback, useContext, useState, useRef, useEffect, type ReactNode } from "react";
import { X, CheckCircle2, AlertTriangle, AlertOctagon, Info } from "lucide-react";
import { useI18n } from "./i18n";

type ToastType = "info" | "success" | "error" | "warning";

interface Toast {
	id: string;
	type: ToastType;
	title: string;
	message?: string;
	duration: number;
}

interface ToastContextValue {
	toast: (t: Omit<Toast, "id">) => void;
	info: (title: string, message?: string) => void;
	success: (title: string, message?: string) => void;
	error: (title: string, message?: string) => void;
	warning: (title: string, message?: string) => void;
	dismiss: (id: string) => void;
}

const ToastContext = createContext<ToastContextValue | null>(null);

export function useToast() {
	const ctx = useContext(ToastContext);
	if (!ctx) throw new Error("useToast must be used within <ToastProvider>");
	return ctx;
}

const ICONS: Record<ToastType, any> = {
	info: Info,
	success: CheckCircle2,
	error: AlertOctagon,
	warning: AlertTriangle
};

function ToastItem({ toast, onDismiss }: { toast: Toast; onDismiss: (id: string) => void }) {
	const { t } = useI18n();
	const [removing, setRemoving] = useState(false);
	const timerRef = useRef<number | null>(null);

	const dismiss = useCallback(() => {
		setRemoving(true);
		window.setTimeout(() => onDismiss(toast.id), 220);
	}, [toast.id, onDismiss]);

	useEffect(() => {
		if (toast.duration <= 0) return;
		timerRef.current = window.setTimeout(dismiss, toast.duration);
		return () => { if (timerRef.current) window.clearTimeout(timerRef.current); };
	}, [toast.duration, dismiss]);

	const pauseTimer = () => {
		if (timerRef.current) { window.clearTimeout(timerRef.current); timerRef.current = null; }
	};
	const resumeTimer = () => {
		if (toast.duration > 0 && !timerRef.current) {
			timerRef.current = window.setTimeout(dismiss, Math.max(1000, toast.duration / 2));
		}
	};

	const Icon = ICONS[toast.type];

	return (
		<div
			className={`toast ${toast.type}${removing ? " removing" : ""}`}
			onClick={dismiss}
			onMouseEnter={pauseTimer}
			onMouseLeave={resumeTimer}
			role="alert"
		>
			<div className="toast-icon"><Icon size={18} /></div>
			<div className="toast-body">
				<div className="toast-title">{toast.title}</div>
				{toast.message && <div className="toast-message">{toast.message}</div>}
			</div>
			<button
				type="button"
				className="toast-close"
				onClick={e => { e.stopPropagation(); dismiss(); }}
				aria-label={t("common.close")}
				title={t("common.close")}
			>
				<X size={14} />
			</button>
			{toast.duration > 0 && (
				<div className="toast-progress" style={{ animationDuration: `${toast.duration}ms` }} />
			)}
		</div>
	);
}

export function ToastProvider({ children }: { children: ReactNode }) {
	const { t } = useI18n();
	const [toasts, setToasts] = useState<Toast[]>([]);

	const dismiss = useCallback((id: string) => {
		setToasts(prev => prev.filter(x => x.id !== id));
	}, []);

	const addToast = useCallback((toast: Omit<Toast, "id">) => {
		const id = `toast-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
		setToasts(prev => [...prev.slice(-4), { ...toast, id }]);
	}, []);

	const api: ToastContextValue = {
		toast: addToast,
		info: (title, message) => addToast({ type: "info", title, message, duration: 4500 }),
		success: (title, message) => addToast({ type: "success", title, message, duration: 4000 }),
		error: (title, message) => addToast({ type: "error", title, message, duration: 7000 }),
		warning: (title, message) => addToast({ type: "warning", title, message, duration: 5500 }),
		dismiss
	};

	return (
		<ToastContext.Provider value={api}>
			{children}
			<div className="toast-viewport" aria-live="polite" aria-label={t("toast.viewport")}>
				{toasts.map(toast => (
					<ToastItem key={toast.id} toast={toast} onDismiss={dismiss} />
				))}
			</div>
		</ToastContext.Provider>
	);
}