#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

fn default_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("glyph-clipboard")
}

fn main() {
    #[cfg(feature = "ui")]
    {
        let start = Instant::now();
        let args: Vec<String> = std::env::args().collect();
        let is_demo = args.iter().any(|a| a == "--demo");
        let is_bench = args.iter().any(|a| a == "--bench-ui");
        let is_profile = args.iter().any(|a| a == "--profile");

        // Isolated demo / UI benchmark modes (never touch production DB or live clipboard).
        if is_demo || is_bench {
            let mut state = glyph::ui::state::GlyphUiState::with_items(
                glyph::ui::state::GlyphUiState::demo_items(),
            );
            let mut opts = glyph::ui::LaunchOptions::default();
            if args.iter().any(|a| a == "--view-context") {
                state.selected_id = Some(glyph::core::domain::ClipId(7));
                state.show_actions = true;
            } else if args.iter().any(|a| a == "--view-settings-light") {
                state.theme = glyph::ui::theme::ThemeMode::Light;
                state.show_settings = true;
            } else if args.iter().any(|a| a == "--view-detail-code") {
                state.preview_mode = glyph::ui::state::PreviewMode::Embedded;
                state.open_preview_for(glyph::core::domain::ClipId(1));
            } else if args.iter().any(|a| a == "--view-detail-json") {
                state.preview_mode = glyph::ui::state::PreviewMode::Embedded;
                state.open_preview_for(glyph::core::domain::ClipId(5));
            } else if args.iter().any(|a| a == "--view-tabs") {
                state.preview_mode = glyph::ui::state::PreviewMode::Embedded;
                state.open_preview_for(glyph::core::domain::ClipId(1));
                state.open_preview_for(glyph::core::domain::ClipId(5));
                state.open_preview_for(glyph::core::domain::ClipId(4));
                state.active_preview_tab = 0;
                state.selected_id = Some(glyph::core::domain::ClipId(1));
            } else if args.iter().any(|a| a == "--view-image-selected") {
                state.selected_id = Some(glyph::core::domain::ClipId(6));
                opts.scroll_selected_on_start = true;
            } else if args.iter().any(|a| a == "--view-partial-scroll") {
                state.selected_id = Some(glyph::core::domain::ClipId(1));
                opts.partial_scroll_offset_y = Some(138.0);
            } else if args.iter().any(|a| a == "--view-image-detail") {
                state.preview_mode = glyph::ui::state::PreviewMode::Embedded;
                state.open_preview_for(glyph::core::domain::ClipId(6));
            } else if args.iter().any(|a| a == "--view-preview-window") {
                state.selected_id = Some(glyph::core::domain::ClipId(6));
                opts.open_preview_on_start = true;
            } else if args.iter().any(|a| a == "--view-preview-multitab") {
                state.open_preview_for(glyph::core::domain::ClipId(6));
                state.open_preview_for(glyph::core::domain::ClipId(5));
                state.open_preview_for(glyph::core::domain::ClipId(1));
                state.active_preview_tab = 1; // JSON tab active
                state.selected_id = Some(glyph::core::domain::ClipId(5));
                opts.open_preview_on_start = true;
            } else if args.iter().any(|a| a == "--view-longtext-preview") {
                let long_txt = glyph::ui::state::demo_long_text();
                if let Some(it) = state.items.iter_mut().find(|i| i.id == glyph::core::domain::ClipId(3)) {
                    it.byte_len = long_txt.len() as u64;
                }
                state.open_preview_for(glyph::core::domain::ClipId(3));
                state.selected_id = Some(glyph::core::domain::ClipId(3));
                opts.open_preview_on_start = true;
            } else if args.iter().any(|a| a == "--view-pinned-manual") {
                state.tab = glyph::ui::state::ActiveTab::Pinned;
                state.pinned_sort = glyph::ui::state::SortMode::Manual;
                state.selected_id = Some(glyph::core::domain::ClipId(2));
            } else if args.iter().any(|a| a == "--view-grid") {
                state.view_layout = glyph::ui::state::ViewLayout::Grid;
                state.selected_id = Some(glyph::core::domain::ClipId(1));
            } else if args.iter().any(|a| a == "--view-snippet-toast") {
                state.tab = glyph::ui::state::ActiveTab::Snippets;
                state.status = Some(glyph::ui::state::StatusNotice {
                    text: "Snippet copied: Today's date".into(),
                    is_error: false,
                });
            }
            if let Err(e) = glyph::ui::GlyphApp::run_with_options(state, None, start, is_bench, opts)
            {
                eprintln!("GLYPH UI error: {e}");
                std::process::exit(1);
            }
            return;
        }

        // Real resident runtime: single-instance, encrypted Option A store, settings,
        // WM_CLIPBOARDUPDATE listener, WH_KEYBOARD_LL hotkey, and Shell_NotifyIconW tray.
        let _guard = match glyph::platform::instance::SingleInstanceGuard::acquire() {
            Ok(Some(g)) => g,
            Ok(None) => {
                eprintln!("GLYPH is already running.");
                return;
            }
            Err(e) => {
                eprintln!("Single-instance guard error: {e}");
                std::process::exit(1);
            }
        };

        let data_dir = args
            .windows(2)
            .find(|w| w[0] == "--data-dir")
            .map(|w| PathBuf::from(&w[1]))
            .unwrap_or_else(default_data_dir);
        let settings_path = data_dir.join("settings.conf");
        let (settings, _was_corrupt) = glyph::core::config::GlyphSettings::load_or_default(&settings_path);
        let shared_settings = Arc::new(Mutex::new(settings.clone()));

        let t_store = Instant::now();
        let store = match glyph::storage::GlyphStore::open(&data_dir) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("GLYPH storage error: {e}");
                std::process::exit(1);
            }
        };
        let store_ms = t_store.elapsed().as_secs_f64() * 1000.0;

        let t_idx = Instant::now();
        let items = glyph::ui::GlyphApp::load_display_items_from_store(&store, 100);
        let idx_ms = t_idx.elapsed().as_secs_f64() * 1000.0;

        if is_profile {
            println!("STARTUP_PROFILE store_open_ms={store_ms:.2} load_items_ms={idx_ms:.2}");
        }

        // Dedicated encrypted store handle for the background clipboard capture worker.
        let bg_data_dir = data_dir.clone();
        let bg_settings = Arc::clone(&shared_settings);
        let live_queue: Arc<Mutex<std::collections::VecDeque<glyph::ui::state::DisplayItem>>> =
            Arc::new(Mutex::new(std::collections::VecDeque::with_capacity(64)));
        let bg_live_queue = Arc::clone(&live_queue);
        let (clip_tx, clip_rx) = sync_channel(128);
        let _clip_listener = thread::Builder::new()
            .name("glyph-clipboard-listener".into())
            .spawn(move || {
                let _ = glyph::platform::clipboard::run_clipboard_listener_loop(clip_tx);
            });

        let _clip_worker = thread::Builder::new()
            .name("glyph-clipboard-worker".into())
            .spawn(move || {
                let Ok(mut bg_store) = glyph::storage::GlyphStore::open(&bg_data_dir) else {
                    return;
                };
                while let Ok(ev) = clip_rx.recv() {
                    let cfg = bg_settings
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    let now_ms = chrono::Utc::now().timestamp_millis();
                    let (outcome, saved_id) = glyph::platform::runtime::process_captured_event_with_id(
                        &mut bg_store,
                        &cfg,
                        &ev,
                        now_ms,
                    );
                    if outcome == glyph::platform::runtime::CaptureOutcome::Saved {
                        if let Some(cid) = saved_id {
                            let manual = bg_store.load_manual_order().unwrap_or_default();
                            if let Some(item) = glyph::ui::GlyphApp::load_single_display_item(
                                &bg_store, cid, &manual,
                            ) {
                                if let Ok(mut q) = bg_live_queue.lock() {
                                    if q.len() >= 64 {
                                        q.pop_front();
                                    }
                                    q.push_back(item);
                                }
                                glyph::ui::notify_ui_wake();
                            }
                        }
                    }
                }
            });

        // Native WH_KEYBOARD_LL hotkey thread (zero registry changes).
        let (hk_tx, hk_rx) = sync_channel(32);
        let _hotkey_thread = thread::Builder::new()
            .name("glyph-hotkey".into())
            .spawn(move || {
                let _ = glyph::platform::hotkey::run_hotkey_loop(
                    glyph::platform::hotkey::HotkeyChord::default(),
                    hk_tx,
                );
            });

        let cmd_queue: Arc<Mutex<std::collections::VecDeque<glyph::ui::RuntimeCommand>>> =
            Arc::new(Mutex::new(std::collections::VecDeque::with_capacity(32)));
        let hk_cmd_queue = Arc::clone(&cmd_queue);
        let _hotkey_drain = thread::Builder::new()
            .name("glyph-hotkey-router".into())
            .spawn(move || {
                while let Ok(_ev) = hk_rx.recv() {
                    // Captures destination identity safely before popup focus change.
                    let target = glyph::platform::focus_paste::capture_foreground_identity();
                    if let Ok(mut q) = hk_cmd_queue.lock() {
                        q.push_back(glyph::ui::RuntimeCommand::TogglePopupFromHotkey(target));
                    }
                    glyph::ui::notify_ui_wake();
                }
            });

        // Native Shell_NotifyIconW tray thread with Explorer restart recovery.
        let (tray_tx, tray_rx) = sync_channel(32);
        let _tray_thread = thread::Builder::new()
            .name("glyph-tray".into())
            .spawn(move || {
                let _ = glyph::platform::tray_win32::run_tray_loop(tray_tx);
            });

        let tray_settings = Arc::clone(&shared_settings);
        let tray_cmd_queue = Arc::clone(&cmd_queue);
        let _tray_router = thread::Builder::new()
            .name("glyph-tray-router".into())
            .spawn(move || {
                while let Ok(cmd) = tray_rx.recv() {
                    match cmd {
                        glyph::platform::tray::TrayCommand::OpenClipboard => {
                            if let Ok(mut q) = tray_cmd_queue.lock() {
                                q.push_back(glyph::ui::RuntimeCommand::ShowPopupFromTray);
                            }
                            glyph::ui::notify_ui_wake();
                        }
                        glyph::platform::tray::TrayCommand::OpenSettings => {
                            if let Ok(mut q) = tray_cmd_queue.lock() {
                                q.push_back(glyph::ui::RuntimeCommand::OpenSettings);
                            }
                            glyph::ui::notify_ui_wake();
                        }
                        glyph::platform::tray::TrayCommand::PauseMinutes(_) => {
                            if let Ok(mut s) = tray_settings.lock() {
                                s.monitoring_enabled = false;
                            }
                            if let Ok(mut q) = tray_cmd_queue.lock() {
                                q.push_back(glyph::ui::RuntimeCommand::TogglePause(true));
                            }
                            glyph::ui::notify_ui_wake();
                        }
                        glyph::platform::tray::TrayCommand::ResumeMonitoring => {
                            if let Ok(mut s) = tray_settings.lock() {
                                s.monitoring_enabled = true;
                            }
                            if let Ok(mut q) = tray_cmd_queue.lock() {
                                q.push_back(glyph::ui::RuntimeCommand::TogglePause(false));
                            }
                            glyph::ui::notify_ui_wake();
                        }
                        glyph::platform::tray::TrayCommand::Exit => {
                            if let Ok(mut q) = tray_cmd_queue.lock() {
                                q.push_back(glyph::ui::RuntimeCommand::ExitApp);
                            }
                            glyph::ui::notify_ui_wake();
                            std::thread::sleep(std::time::Duration::from_millis(150));
                            std::process::exit(0);
                        }
                        _ => {}
                    }
                }
            });

        let mut state = glyph::ui::state::GlyphUiState::with_items(items);
        state.storage_path_label = Some(data_dir.display().to_string());
        state.autostart_enabled = glyph::platform::autostart::is_autostart_enabled();
        state.replace_win_v = glyph::platform::autostart::is_windows_win_v_disabled();
        state.history_sort = glyph::ui::state::SortMode::from_str_id(&settings.history_sort_mode);
        state.pinned_sort = glyph::ui::state::SortMode::from_str_id(&settings.pinned_sort_mode);
        state.preview_mode = if settings.preview_mode == "embedded" {
            glyph::ui::state::PreviewMode::Embedded
        } else {
            glyph::ui::state::PreviewMode::SeparateWindow
        };
        state.preview_always_on_top = settings.preview_always_on_top;
        state.view_layout = if settings.view_layout == "grid" {
            glyph::ui::state::ViewLayout::Grid
        } else {
            glyph::ui::state::ViewLayout::List
        };

        let start_hidden = args.iter().any(|a| a == "--background");
        let opts = glyph::ui::LaunchOptions {
            start_hidden,
            open_preview_on_start: false,
            scroll_selected_on_start: false,
            partial_scroll_offset_y: None,
            data_dir: Some(data_dir.clone()),
            settings_path: Some(settings_path.clone()),
            live_queue: Some(live_queue),
            cmd_queue: Some(cmd_queue),
        };

        if let Err(e) = glyph::ui::GlyphApp::run_with_options(state, Some(store), start, false, opts)
        {
            eprintln!("GLYPH UI error: {e}");
            std::process::exit(1);
        }
    }

    #[cfg(not(feature = "ui"))]
    {
        println!(
            "GLYPH v{} — core/platform/storage build. Build with `--features ui` for the Fluent popup.",
            env!("CARGO_PKG_VERSION")
        );
    }
}
