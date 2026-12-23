import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./tauriBridge";
import "./styles/style.css";
import { I18nProvider } from "./i18n";
import { ToastProvider } from "./Toasts";

class ErrorBoundary extends React.Component<
  { children: React.ReactNode },
  { error: Error | null; info: string }
> {
  state = { error: null as Error | null, info: "" };

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  componentDidCatch(error: Error, info: React.ErrorInfo) {
    this.setState({ error, info: info.componentStack || "" });
    console.error("UI crash:", error, info);
  }

  render() {
    if (this.state.error) {
      return (
        <div
          style={{
            padding: 24,
            color: "#ff9fae",
            background: "#080a13",
            minHeight: "100vh",
            fontFamily: "Consolas, monospace"
          }}
        >
          <h2 style={{ marginTop: 0 }}>Критическая ошибка интерфейса</h2>
          <pre style={{ whiteSpace: "pre-wrap", color: "#fff" }}>
            {String(this.state.error.stack || this.state.error.message)}
          </pre>
          <pre style={{ whiteSpace: "pre-wrap", color: "#9da5c8", fontSize: 12 }}>
            {this.state.info}
          </pre>
          <button
            onClick={() => window.location.reload()}
            style={{
              marginTop: 12,
              padding: "10px 16px",
              background: "#ff2e4e",
              color: "#fff",
              border: 0,
              borderRadius: 8,
              cursor: "pointer"
            }}
          >
            Перезагрузить
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <ErrorBoundary>
      <I18nProvider>
        <ToastProvider>
          <App />
        </ToastProvider>
      </I18nProvider>
    </ErrorBoundary>
  </React.StrictMode>
);