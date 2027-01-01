use tauri::menu::{Menu, MenuBuilder, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Emitter, Manager, WebviewWindow, Wry};

use crate::config::AppState;
use crate::l10n;

pub const TRAY_ID: &str = "main-tray";

fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
	app.get_webview_window("main").or_else(|| {
		app.webview_windows()
			.into_values()
			.find(|w| w.label() != "ely-skins")
	})
}

fn navigate_to(app: &AppHandle, target: &str) {
	show_main_window(app);
	if let Some(w) = main_window(app) {
		eprintln!("[tray] navigate -> {target} (window='{}')", w.label());
		if let Err(e) = w.emit("tray:navigate", target) {
			eprintln!("[tray] w.emit failed: {e}");
		}
	} else {
		eprintln!("[tray] main window not found, app.emit -> {target}");
		if let Err(e) = app.emit("tray:navigate", target) {
			eprintln!("[tray] app.emit failed: {e}");
		}
	}
}

pub fn show_main_window(app: &AppHandle) {
	if let Some(w) = main_window(app) {
		let _ = w.unminimize();
		let _ = w.show();
		let _ = w.set_focus();
	}
}

pub fn toggle_main_window(app: &AppHandle) {
	let Some(w) = main_window(app) else {
		return;
	};
	let visible = w.is_visible().unwrap_or(false);
	let minimized = w.is_minimized().unwrap_or(false);
	let focused = w.is_focused().unwrap_or(false);

	// Прячем только если окно реально открыто и в фокусе; иначе поднимаем наверх
	if visible && !minimized && focused {
		let _ = w.hide();
	} else {
		let _ = w.unminimize();
		let _ = w.show();
		let _ = w.set_focus();
	}
}

fn tooltip_text(running_count: usize) -> String {
	if running_count > 0 {
		format!(
			"Fractal Launcher — {}",
			l10n::f("tray.runningCount", &[("n", running_count.to_string())])
		)
	} else {
		"Fractal Launcher".to_string()
	}
}

fn build_menu(app: &AppHandle, running_count: usize) -> tauri::Result<Menu<Wry>> {
	let open = MenuItem::with_id(app, "open", l10n::t("tray.open"), true, None::<&str>)?;
	let profiles = MenuItem::with_id(app, "profiles", l10n::t("tray.profiles"), true, None::<&str>)?;
	let catalog = MenuItem::with_id(app, "catalog", l10n::t("tray.catalog"), true, None::<&str>)?;
	let settings = MenuItem::with_id(app, "settings", l10n::t("tray.settings"), true, None::<&str>)?;

	let status_label = if running_count > 0 {
		l10n::f("tray.runningCount", &[("n", running_count.to_string())])
	} else {
		l10n::t("tray.runningNone")
	};
	let status = MenuItem::with_id(app, "status", status_label, false, None::<&str>)?;
	let quit = MenuItem::with_id(app, "quit", l10n::t("tray.quit"), true, None::<&str>)?;

	let mut mb = MenuBuilder::new(app)
		.item(&open)
		.item(&profiles)
		.item(&catalog)
		.item(&settings)
		.separator()
		.item(&status);

	if running_count > 0 {
		let stop_all =
			MenuItem::with_id(app, "stop_all", l10n::t("tray.stopAll"), true, None::<&str>)?;
		mb = mb.item(&stop_all);
	}

	mb.separator().item(&quit).build()
}

pub fn refresh_tray(app: &AppHandle) {
	let Some(tray) = app.tray_by_id(TRAY_ID) else {
		return;
	};
	let running_count = app
		.state::<AppState>()
		.running_games
		.lock()
		.map(|m| m.len())
		.unwrap_or(0);

	if let Ok(menu) = build_menu(app, running_count) {
		let _ = tray.set_menu(Some(menu));
	}
	let _ = tray.set_tooltip(Some(tooltip_text(running_count)));
}

pub fn setup_tray(app: &App) -> tauri::Result<()> {
	let handle = app.handle();
	let running_count = handle
		.state::<AppState>()
		.running_games
		.lock()
		.map(|m| m.len())
		.unwrap_or(0);
	let menu = build_menu(handle, running_count)?;

	let mut builder = TrayIconBuilder::with_id(TRAY_ID)
		.menu(&menu)
		.tooltip(tooltip_text(running_count))
		.show_menu_on_left_click(cfg!(target_os = "macos"))
		.on_tray_icon_event(|tray, event| {
			if let TrayIconEvent::Click {
				button: MouseButton::Left,
				button_state: MouseButtonState::Up,
				..
			} = event
			{
				toggle_main_window(tray.app_handle());
			}
		})
		.on_menu_event(|app, event| {
			eprintln!("[tray] click: {}", event.id().as_ref());
			match event.id().as_ref() {
				"open" => show_main_window(app),
				"profiles" => navigate_to(app, "instances"),
				"catalog" => navigate_to(app, "catalog"),
				"settings" => navigate_to(app, "settings"),
				"stop_all" => {
					{
						let state = app.state::<AppState>();
						if let Ok(mut map) = state.running_games.lock() {
							for (_, tx) in map.drain() {
								let _ = tx.send(());
							}
						}
					}
					refresh_tray(app);
				}
				"quit" => {
					app.exit(0);
				}
				_ => {}
			}
		});

	if let Some(icon) = app.default_window_icon() {
		builder = builder.icon(icon.clone());
	}

	builder.build(app)?;
	Ok(())
}