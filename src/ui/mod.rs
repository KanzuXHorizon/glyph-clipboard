pub mod icons;
pub mod state;
pub mod theme;
pub mod view;

use crate::core::content_intel::safe_copy_notification_label;
use crate::core::domain::{ClipId, FormatKind, FormatVariantInput, SemanticKind};
use crate::core::image_decode::{
    decode_dib_to_rgba, encode_rgba_to_bmp, encode_rgba_to_dib, make_rounded_thumbnail,
    DecodedImage,
};
use crate::core::snippets::expand_snippet;
use crate::core::transforms::apply_transform;
use crate::platform::clipboard_write::{write_dib_to_clipboard, write_unicode_text_to_clipboard};
use crate::platform::focus_paste::{restore_focus_to_target, safe_paste_to_target, TargetIdentity};
use crate::storage::GlyphStore;
use crate::ui::state::{
    demo_fullres_screenshot, demo_long_text, ActiveTab, DisplayItem, DragReorderState, GlyphUiState,
    InvocationMode, PasteMode, PreviewMode, StatusNotice, DRAG_THRESHOLD_PX, MAX_PREVIEW_TABS,
};
use crate::ui::theme::DesignTokens;
use crate::ui::view::{
    render_popup, render_preview_workspace, Message, HISTORY_SCROLL_ID, SEARCH_INPUT_ID,
};
use iced::event;
use iced::keyboard::{self, key::Named, Key, Modifiers};
use iced::mouse;
use iced::widget::{scrollable, text_editor, text_input};
use iced::window;
use iced::{Element, Point, Size, Subscription, Task, Theme};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

static UI_WAKE_TX: OnceLock<Mutex<Option<iced::futures::channel::mpsc::UnboundedSender<()>>>> =
    OnceLock::new();

/// Wakes the resident UI subscription asynchronously when a hotkey, tray click,
/// or clipboard capture arrives (0.00% CPU, zero extra OS threads while idle).
pub fn notify_ui_wake() {
    let slot = UI_WAKE_TX.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = slot.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.unbounded_send(());
        }
    }
}

fn register_ui_wake_receiver() -> iced::futures::channel::mpsc::UnboundedReceiver<()> {
    let (tx, rx) = iced::futures::channel::mpsc::unbounded();
    let slot = UI_WAKE_TX.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(tx);
    }
    rx
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowRole {
    HistoryPopup,
    PreviewWorkspace,
}

#[derive(Debug, Clone)]
pub enum RuntimeCommand {
    TogglePopupFromHotkey(Option<TargetIdentity>),
    ShowPopupFromTray,
    OpenSettings,
    TogglePause(bool),
    ExitApp,
}

pub struct LaunchOptions {
    pub start_hidden: bool,
    pub open_preview_on_start: bool,
    pub scroll_selected_on_start: bool,
    pub partial_scroll_offset_y: Option<f32>,
    pub data_dir: Option<PathBuf>,
    pub settings_path: Option<PathBuf>,
    pub live_queue: Option<Arc<Mutex<VecDeque<DisplayItem>>>>,
    pub cmd_queue: Option<Arc<Mutex<VecDeque<RuntimeCommand>>>>,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        Self {
            start_hidden: false,
            open_preview_on_start: false,
            scroll_selected_on_start: false,
            partial_scroll_offset_y: None,
            data_dir: None,
            settings_path: None,
            live_queue: None,
            cmd_queue: None,
        }
    }
}

pub struct GlyphApp {
    state: GlyphUiState,
    store: Option<GlyphStore>,
    started_at: Instant,
    bench_auto_exit: bool,
    bench_logged: bool,
    // Multi-window daemon routing (single process, independent native HWNDs).
    windows: HashMap<window::Id, WindowRole>,
    history_window: Option<window::Id>,
    history_visible: bool,
    last_history_shown_at: Option<Instant>,
    preview_window: Option<window::Id>,
    focused_window: Option<window::Id>,
    preview_geometry: (Option<f32>, Option<f32>, f32, f32),
    // Separate bounded full-resolution image & full-text caches (never display 72-char preview in Preview/Edit).
    full_images: HashMap<ClipId, DecodedImage>,
    full_texts: HashMap<ClipId, String>,
    draft_editor: text_editor::Content,
    preview_editor: text_editor::Content,
    last_paste_target: Option<TargetIdentity>,
    is_demo: bool,
    data_dir: Option<PathBuf>,
    settings_path: Option<PathBuf>,
    live_queue: Option<Arc<Mutex<VecDeque<DisplayItem>>>>,
    cmd_queue: Option<Arc<Mutex<VecDeque<RuntimeCommand>>>>,
}

impl GlyphApp {
    pub fn run(
        state: GlyphUiState,
        store: Option<GlyphStore>,
        started_at: Instant,
        bench_auto_exit: bool,
    ) -> iced::Result {
        Self::run_with_options(
            state,
            store,
            started_at,
            bench_auto_exit,
            LaunchOptions::default(),
        )
    }

    pub fn run_with_options(
        state: GlyphUiState,
        store: Option<GlyphStore>,
        started_at: Instant,
        bench_auto_exit: bool,
        opts: LaunchOptions,
    ) -> iced::Result {
        let is_demo = store.is_none();
        let width = DesignTokens::for_mode(state.theme).popup_width;
        let start_hidden = opts.start_hidden;
        let open_preview_on_start = opts.open_preview_on_start;
        let scroll_selected_on_start = opts.scroll_selected_on_start;
        let partial_scroll_offset_y = opts.partial_scroll_offset_y;
        let data_dir = opts.data_dir;
        let settings_path = opts.settings_path;
        let live_queue = opts.live_queue;
        let cmd_queue = opts.cmd_queue;

        // Pre-load persisted preview geometry when available.
        let mut preview_geo = (None, None, 800.0f32, 600.0f32);
        let mut always_on_top = state.preview_always_on_top;
        if let Some(ref sp) = settings_path {
            let (cfg, _) = crate::core::config::GlyphSettings::load_or_default(sp);
            preview_geo = (
                cfg.preview_x.map(|v| v as f32),
                cfg.preview_y.map(|v| v as f32),
                cfg.preview_w as f32,
                cfg.preview_h as f32,
            );
            always_on_top = cfg.preview_always_on_top;
        }

        iced::daemon(Self::title, Self::update, Self::view)
            .theme(Self::theme)
            .subscription(Self::subscription)
            .run_with(move || {
                let mut app = Self {
                    state,
                    store,
                    started_at,
                    bench_auto_exit,
                    bench_logged: false,
                    windows: HashMap::new(),
                    history_window: None,
                    history_visible: false,
                    last_history_shown_at: None,
                    preview_window: None,
                    focused_window: None,
                    preview_geometry: preview_geo,
                    full_images: HashMap::new(),
                    full_texts: HashMap::new(),
                    draft_editor: text_editor::Content::new(),
                    preview_editor: text_editor::Content::new(),
                    last_paste_target: None,
                    is_demo,
                    data_dir,
                    settings_path,
                    live_queue,
                    cmd_queue,
                };
                app.state.preview_always_on_top = always_on_top;

                if start_hidden && !open_preview_on_start {
                    return (app, Task::none());
                }

                let (hist_id, open_hist) = window::open(window::Settings {
                    size: Size::new(width, 600.0),
                    position: window::Position::Centered,
                    decorations: false,
                    resizable: true,
                    exit_on_close_request: false,
                    icon: crate::ui::icons::load_embedded_window_icon(),
                    ..Default::default()
                });
                app.windows.insert(hist_id, WindowRole::HistoryPopup);
                app.history_window = Some(hist_id);
                app.history_visible = true;
                app.focused_window = Some(hist_id);
                // Hide Win+V popup from Windows taskbar asynchronously once HWND is created.
                let skip_tb = Task::perform(
                    async move {
                        std::thread::sleep(Duration::from_millis(80));
                        apply_skip_taskbar_to_title("GLYPH");
                    },
                    |_| Message::Noop,
                );

                let mut tasks: Vec<Task<Message>> = vec![
                    open_hist.map(move |id| Message::WindowOpened(id, WindowRole::HistoryPopup)),
                    text_input::focus(text_input::Id::new(SEARCH_INPUT_ID)),
                    skip_tb,
                ];

                if let Some(oy) = partial_scroll_offset_y {
                    app.state.scroll_offset_y = oy;
                    tasks.push(scrollable::scroll_to(
                        scrollable::Id::new(HISTORY_SCROLL_ID),
                        scrollable::AbsoluteOffset { x: 0.0, y: oy },
                    ));
                } else if scroll_selected_on_start {
                    tasks.push(app.scroll_selected_into_view());
                }

                if open_preview_on_start {
                    if let Some(sel) = app.state.selected_id {
                        let t = app.open_preview_window_task(sel);
                        tasks.push(t);
                    }
                }

                (app, Task::batch(tasks))
            })
    }

    pub fn load_display_items_from_store(store: &GlyphStore, limit: usize) -> Vec<DisplayItem> {
        let Ok(ids) = store.list_recent_ids(limit) else {
            return Vec::new();
        };
        let manual_map = store.load_manual_order().unwrap_or_default();
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(item) = Self::load_single_display_item(store, id, &manual_map) {
                out.push(item);
            }
        }
        out
    }

    pub fn load_single_display_item(
        store: &GlyphStore,
        id: ClipId,
        manual_map: &HashMap<ClipId, i64>,
    ) -> Option<DisplayItem> {
        let meta = store.get_item_meta(id).ok()??;
        let mut thumbnail = None;
        let (preview, detail) = if let Some(u) = meta
            .formats
            .iter()
            .find(|f| f.kind == FormatKind::UnicodeText)
        {
            let text = store
                .read_variant_plaintext(id, u)
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
                .unwrap_or_else(|| "[unreadable]".into());
            let first_line: String = text.lines().next().unwrap_or("").chars().take(72).collect();
            let second_line: String = text
                .lines()
                .nth(1)
                .map(|l| l.chars().take(72).collect())
                .unwrap_or_else(|| format!("{} bytes", meta.primary_byte_len));
            (first_line, second_line)
        } else if let Some(img_var) = meta
            .formats
            .iter()
            .find(|f| f.kind == FormatKind::ImagePng)
        {
            match store
                .read_variant_plaintext(id, img_var)
                .ok()
                .and_then(|bytes| decode_dib_to_rgba(&bytes).ok())
            {
                Some(decoded) => {
                    let dim_label = format!("Screenshot · {} × {}", decoded.width, decoded.height);
                    let thumb = make_rounded_thumbnail(&decoded, 128, 12.0);
                    thumbnail = Some((thumb.width, thumb.height, thumb.rgba));
                    (dim_label, format!("{} bytes · DIB", meta.primary_byte_len))
                }
                None => (
                    "Unsupported image format".into(),
                    format!("{} bytes", meta.primary_byte_len),
                ),
            }
        } else {
            (
                format!("{:?} item", meta.semantic_kind),
                format!("{} bytes", meta.primary_byte_len),
            )
        };
        Some(DisplayItem {
            id,
            kind: meta.semantic_kind,
            preview,
            detail,
            source_app: meta.source_exe.unwrap_or_else(|| "Unknown".into()),
            relative_time: crate::ui::state::format_relative_time(
                meta.last_copied_at,
                chrono::Utc::now().timestamp_millis(),
            ),
            copy_count: meta.copy_count,
            paste_attempt_count: 0,
            byte_len: meta.primary_byte_len,
            pinned: meta.pinned,
            is_rich: meta.formats.len() > 1,
            created_at: meta.created_at,
            last_copied_at: meta.last_copied_at,
            last_used_at: meta.last_used_at.unwrap_or(meta.last_copied_at),
            manual_order: manual_map.get(&id).copied(),
            thumbnail,
        })
    }

    fn title(&self, window: window::Id) -> String {
        match self.windows.get(&window) {
            Some(WindowRole::PreviewWorkspace) => "GLYPH Preview".into(),
            _ => "GLYPH".into(),
        }
    }

    fn theme(&self, _window: window::Id) -> Theme {
        DesignTokens::iced_theme(self.state.theme)
    }

    fn view(&self, window: window::Id) -> Element<'_, Message> {
        match self.windows.get(&window) {
            Some(WindowRole::PreviewWorkspace) => render_preview_workspace(
                &self.state,
                &self.full_images,
                &self.full_texts,
                &self.draft_editor,
                &self.preview_editor,
            ),
            _ if !self.history_visible => iced::widget::Space::new(0, 0).into(),
            _ => render_popup(
                &self.state,
                &self.full_texts,
                &self.draft_editor,
                &self.preview_editor,
            ),
        }
    }

    fn sync_preview_editor(&mut self, clip_id: ClipId) {
        if let Some(txt) = self.full_texts.get(&clip_id) {
            self.preview_editor = text_editor::Content::with_text(txt);
        } else {
            self.preview_editor = text_editor::Content::new();
        }
    }

    fn ensure_full_text_loaded(&mut self, clip_id: ClipId) {
        if self.full_texts.contains_key(&clip_id) {
            self.sync_preview_editor(clip_id);
            return;
        }
        while self.full_texts.len() >= MAX_PREVIEW_TABS {
            if let Some(evict) = self.full_texts.keys().next().copied() {
                self.full_texts.remove(&evict);
            } else {
                break;
            }
        }

        if let Some(ref store) = self.store {
            if let Ok(Some(meta)) = store.get_item_meta(clip_id) {
                if let Some(u) = meta
                    .formats
                    .iter()
                    .find(|f| f.kind == FormatKind::UnicodeText)
                {
                    if let Ok(bytes) = store.read_variant_plaintext(clip_id, u) {
                        if let Ok(s) = String::from_utf8(bytes) {
                            self.full_texts.insert(clip_id, s);
                            self.sync_preview_editor(clip_id);
                            return;
                        }
                    }
                }
            }
        }

        if self.is_demo && clip_id == ClipId(3) {
            self.full_texts.insert(clip_id, demo_long_text());
            self.sync_preview_editor(clip_id);
            return;
        }

        if let Some(item) = self.state.items.iter().find(|i| i.id == clip_id) {
            let text = if item.kind == SemanticKind::Code && !item.detail.is_empty() {
                format!("{}\n{}", item.preview, item.detail)
            } else {
                item.preview.clone()
            };
            self.full_texts.insert(clip_id, text);
            self.sync_preview_editor(clip_id);
        }
    }

    fn hide_history_popup(&mut self, hid: window::Id) -> Task<Message> {
        self.history_visible = false;
        self.state.dismiss_all_menus();
        let _ = hid;
        // Minimize silently (SW_SHOWMINNOACTIVE) rather than Mode::Hidden/close:
        // avoids iced_winit 0.13's hidden/zero-window 100% CPU spin while staying
        // off the taskbar (WS_EX_TOOLWINDOW) at 0.00% CPU.
        force_hide_title("GLYPH");
        Task::none()
    }

    fn open_history_popup_task(&mut self, always_on_top: bool) -> Task<Message> {
        // Reset stale search query & filter on fresh Win+V summon so latest clips are immediately visible.
        if always_on_top {
            self.state.query.clear();
            self.state.type_filter = crate::ui::state::TypeFilter::All;
            self.state.tab = ActiveTab::History;
            self.state.pending_new_items = 0;
            self.state.stabilize_selection();
        }
        let width = DesignTokens::for_mode(self.state.theme).popup_width;
        let position = if always_on_top {
            cursor_near_popup_position(width, 600.0)
        } else {
            let work = primary_work_area();
            sanitize_window_position(None, None, width, 600.0, work)
        };

        // Fast path: reuse warm hidden HistoryPopup HWND (opens in <5ms, avoids iced_winit close-spin bug!).
        if let Some(hid) = self.history_window {
            self.history_visible = true;
            self.last_history_shown_at = Some(Instant::now());
            self.focused_window = Some(hid);
            force_show_and_focus_title("GLYPH");
            let mut batch = vec![
                window::change_mode(hid, window::Mode::Windowed),
                window::change_level(
                    hid,
                    if always_on_top {
                        window::Level::AlwaysOnTop
                    } else {
                        window::Level::Normal
                    },
                ),
                window::gain_focus(hid),
                text_input::focus(text_input::Id::new(SEARCH_INPUT_ID)),
            ];
            if let window::Position::Specific(pt) = position {
                batch.push(window::move_to(hid, pt));
            }
            return Task::batch(batch);
        }

        let (hid, open_t) = window::open(window::Settings {
            size: Size::new(width, 600.0),
            position,
            decorations: false,
            resizable: true,
            exit_on_close_request: false,
            level: if always_on_top {
                window::Level::AlwaysOnTop
            } else {
                window::Level::Normal
            },
            icon: crate::ui::icons::load_embedded_window_icon(),
            ..Default::default()
        });
        self.windows.insert(hid, WindowRole::HistoryPopup);
        self.history_window = Some(hid);
        self.history_visible = true;
        self.last_history_shown_at = Some(Instant::now());
        self.focused_window = Some(hid);
        Task::batch([
            open_t.map(move |id| Message::WindowOpened(id, WindowRole::HistoryPopup)),
            text_input::focus(text_input::Id::new(SEARCH_INPUT_ID)),
        ])
    }

    fn open_preview_window_task(&mut self, clip_id: ClipId) -> Task<Message> {
        self.state.open_preview_for(clip_id);
        self.ensure_full_text_loaded(clip_id);
        let load_task = self.ensure_full_image_loaded(clip_id);

        if self.state.preview_mode == PreviewMode::Embedded {
            return load_task;
        }

        // Open or focus independent native PreviewWorkspace HWND (History stays intact).
        let win_task = if let Some(pid) = self.preview_window {
            let focus = window::gain_focus(pid);
            if let Some(full) = self.full_images.get(&clip_id) {
                Task::batch([focus, self.fit_preview_window_to_image(pid, full.width, full.height)])
            } else {
                focus
            }
        } else {
            let work = primary_work_area();
            let (px, py, mut pw, mut ph) = self.preview_geometry;
            if let Some(full) = self.full_images.get(&clip_id) {
                let s = compute_image_fit_window_size(full.width, full.height, work.2, work.3);
                pw = s.width;
                ph = s.height;
            }
            let position = sanitize_window_position(px, py, pw, ph, work);
            let level = if self.state.preview_always_on_top {
                window::Level::AlwaysOnTop
            } else {
                window::Level::Normal
            };
            let (pid, open_t) = window::open(window::Settings {
                size: Size::new(pw.max(480.0), ph.max(360.0)),
                min_size: Some(Size::new(480.0, 360.0)),
                position,
                decorations: true,
                resizable: true,
                level,
                icon: crate::ui::icons::load_embedded_window_icon(),
                ..Default::default()
            });
            self.windows.insert(pid, WindowRole::PreviewWorkspace);
            self.preview_window = Some(pid);
            open_t.map(move |id| Message::WindowOpened(id, WindowRole::PreviewWorkspace))
        };

        Task::batch([win_task, load_task])
    }

    fn copy_item_to_clipboard(&self, id: ClipId) -> Result<String, String> {
        let item = self.state.items.iter().find(|i| i.id == id);
        if let Some(ref store) = self.store {
            if let Ok(Some(meta)) = store.get_item_meta(id) {
                // Images MUST write real CF_DIB bytes — never the "Screenshot · W × H" label!
                if let Some(img_var) = meta
                    .formats
                    .iter()
                    .find(|f| f.kind == FormatKind::ImagePng)
                {
                    let dib_bytes = store
                        .read_variant_plaintext(id, img_var)
                        .map_err(|e| format!("Failed to read image: {e}"))?;
                    write_dib_to_clipboard(&dib_bytes)?;
                    return Ok("Image copied".into());
                }
                if let Some(u) = meta
                    .formats
                    .iter()
                    .find(|f| f.kind == FormatKind::UnicodeText)
                {
                    let text = store
                        .read_variant_plaintext(id, u)
                        .ok()
                        .and_then(|b| String::from_utf8(b).ok())
                        .ok_or_else(|| "Failed to decode text".to_string())?;
                    write_unicode_text_to_clipboard(&text)?;
                    return Ok(item
                        .map(|i| safe_copy_notification_label(i.kind, &text))
                        .unwrap_or_else(|| "Copied · Ctrl+V to paste".into()));
                }
            }
        }
        if let Some(it) = item {
            if it.kind == SemanticKind::Image {
                if let Some(full) = self.full_images.get(&id) {
                    let dib = encode_rgba_to_dib(full);
                    write_dib_to_clipboard(&dib)?;
                    return Ok("Image copied".into());
                }
                if self.is_demo {
                    let full = demo_fullres_screenshot(960, 540);
                    let dib = encode_rgba_to_dib(&full);
                    write_dib_to_clipboard(&dib)?;
                    return Ok("Image copied".into());
                }
                return Err("Image payload unavailable".into());
            }
            write_unicode_text_to_clipboard(&it.preview)?;
            return Ok(safe_copy_notification_label(it.kind, &it.preview));
        }
        Err("No item selected".into())
    }

    fn fit_preview_window_to_image(&self, pid: window::Id, img_w: u32, img_h: u32) -> Task<Message> {
        let work = primary_work_area();
        let target = compute_image_fit_window_size(img_w, img_h, work.2, work.3);
        let cx = work.0 + (work.2 - target.width) * 0.5;
        let cy = work.1 + (work.3 - target.height) * 0.5;
        Task::batch([
            window::resize(pid, target),
            window::move_to(pid, Point::new(cx.max(work.0), cy.max(work.1))),
        ])
    }

    fn ensure_full_image_loaded(&mut self, clip_id: ClipId) -> Task<Message> {
        let is_image = self
            .state
            .items
            .iter()
            .find(|i| i.id == clip_id)
            .map(|i| i.kind == SemanticKind::Image)
            .unwrap_or(false);
        if !is_image || self.full_images.contains_key(&clip_id) {
            return Task::none();
        }

        // Enforce bounded full-resolution cache.
        while self.full_images.len() >= MAX_PREVIEW_TABS {
            if let Some(evict_id) = self.full_images.keys().next().copied() {
                self.full_images.remove(&evict_id);
            } else {
                break;
            }
        }

        if let Some(tab) = self
            .state
            .preview_tabs
            .iter_mut()
            .find(|t| t.clip_id == clip_id)
        {
            tab.image_view.loading = true;
            tab.image_view.error = None;
        }

        if self.is_demo {
            let full = demo_fullres_screenshot(960, 540);
            self.full_images.insert(clip_id, full);
            if let Some(tab) = self
                .state
                .preview_tabs
                .iter_mut()
                .find(|t| t.clip_id == clip_id)
            {
                tab.image_view.loading = false;
                tab.image_view.error = None;
            }
            return Task::none();
        }

        let Some(data_dir) = self.data_dir.clone() else {
            return Task::none();
        };

        // Decode full-resolution clipboard DIB off the UI thread.
        Task::perform(
            async move {
                let res = std::thread::spawn(move || -> Result<DecodedImage, String> {
                    let store =
                        GlyphStore::open(&data_dir).map_err(|e| format!("store error: {e}"))?;
                    let meta = store
                        .get_item_meta(clip_id)
                        .map_err(|e| format!("meta error: {e}"))?
                        .ok_or_else(|| "item not found".to_string())?;
                    let img_var = meta
                        .formats
                        .iter()
                        .find(|f| f.kind == FormatKind::ImagePng)
                        .ok_or_else(|| "no image format payload".to_string())?;
                    let bytes = store
                        .read_variant_plaintext(clip_id, img_var)
                        .map_err(|e| format!("decrypt error: {e}"))?;
                    decode_dib_to_rgba(&bytes).map_err(|e| e.to_string())
                })
                .join()
                .unwrap_or_else(|_| Err("image decode thread panicked".to_string()));
                (clip_id, res)
            },
            |(id, res)| Message::ImageLoaded(id, res),
        )
    }

    fn scroll_selected_into_view(&self) -> Task<Message> {
        let items = self.state.filtered_items();
        let total = items.len();
        if total == 0 {
            return Task::none();
        }
        let Some(sel) = self.state.selected_id else {
            return Task::none();
        };
        let Some(idx) = items.iter().position(|i| i.id == sel) else {
            return Task::none();
        };
        let id = scrollable::Id::new(HISTORY_SCROLL_ID);
        if idx == 0 {
            scrollable::snap_to(id, scrollable::RelativeOffset::START)
        } else if idx + 1 >= total {
            scrollable::snap_to(id, scrollable::RelativeOffset::END)
        } else {
            let y = (idx as f32) / ((total - 1) as f32);
            scrollable::snap_to(id, scrollable::RelativeOffset { x: 0.0, y })
        }
    }

    fn persist_settings_snapshot(&self) {
        let Some(ref sp) = self.settings_path else {
            return;
        };
        let (mut cfg, _) = crate::core::config::GlyphSettings::load_or_default(sp);
        cfg.history_sort_mode = self.state.history_sort.as_str().into();
        cfg.pinned_sort_mode = self.state.pinned_sort.as_str().into();
        cfg.preview_mode = match self.state.preview_mode {
            PreviewMode::SeparateWindow => "separate_window".into(),
            PreviewMode::Embedded => "embedded".into(),
        };
        cfg.preview_x = self.preview_geometry.0.map(|v| v.round() as i32);
        cfg.preview_y = self.preview_geometry.1.map(|v| v.round() as i32);
        cfg.preview_w = self.preview_geometry.2.round().max(420.0) as u32;
        cfg.preview_h = self.preview_geometry.3.round().max(320.0) as u32;
        cfg.preview_always_on_top = self.state.preview_always_on_top;
        cfg.view_layout = match self.state.view_layout {
            crate::ui::state::ViewLayout::List => "list".into(),
            crate::ui::state::ViewLayout::Grid => "grid".into(),
        };
        let _ = cfg.save_atomic(sp);
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::WindowOpened(id, role) => {
                self.windows.insert(id, role);
                match role {
                    WindowRole::HistoryPopup => {
                        self.history_window = Some(id);
                        return Task::perform(
                            async move {
                                std::thread::sleep(Duration::from_millis(25));
                                apply_skip_taskbar_to_title("GLYPH");
                            },
                            |_| Message::Noop,
                        );
                    }
                    WindowRole::PreviewWorkspace => self.preview_window = Some(id),
                }
                Task::none()
            }
            Message::WindowEvent(id, ev) => match ev {
                window::Event::Focused => {
                    self.focused_window = Some(id);
                    if self.history_window == Some(id) && !self.history_visible {
                        self.history_visible = true;
                        self.last_history_shown_at = Some(Instant::now());
                    }
                    Task::none()
                }
                window::Event::Unfocused => {
                    self.state.dismiss_all_menus();
                    // Ignore transient focus-loss fired while ShowWindow/SetWindowPos is completing.
                    let just_shown = self
                        .last_history_shown_at
                        .map(|t| t.elapsed() < Duration::from_millis(200))
                        .unwrap_or(false);
                    // Smart auto-hide: hide Win+V popup via Mode::Hidden (never destroy -> zero CPU spin).
                    if self.history_window == Some(id)
                        && self.history_visible
                        && !just_shown
                        && !self.is_demo
                        && !self.bench_auto_exit
                        && self.state.invocation_mode == InvocationMode::HotkeyQuickPaste
                        && !self.state.show_settings
                        && self.state.drag.is_none()
                    {
                        return self.hide_history_popup(id);
                    }
                    Task::none()
                }
                window::Event::Moved(point) => {
                    if self.preview_window == Some(id) {
                        self.preview_geometry.0 = Some(point.x);
                        self.preview_geometry.1 = Some(point.y);
                        self.persist_settings_snapshot();
                    }
                    Task::none()
                }
                window::Event::Resized(size) => {
                    if self.preview_window == Some(id) {
                        self.preview_geometry.2 = size.width;
                        self.preview_geometry.3 = size.height;
                        self.persist_settings_snapshot();
                    } else if self.history_window == Some(id) {
                        // Keep viewport height synced with window resize even before scrolling.
                        self.state.scroll_viewport_h = (size.height - 204.0).max(160.0);
                    }
                    Task::none()
                }
                window::Event::CloseRequested => {
                    if self.history_window == Some(id) && !self.is_demo && !self.bench_auto_exit {
                        return self.hide_history_popup(id);
                    }
                    if self.preview_window == Some(id) {
                        self.preview_window = None;
                        self.windows.remove(&id);
                        self.full_images.clear();
                        self.full_texts.clear();
                        return window::close(id);
                    }
                    iced::exit()
                }
                window::Event::Closed => {
                    let role = self.windows.remove(&id);
                    match role {
                        Some(WindowRole::HistoryPopup) => {
                            self.history_window = None;
                            self.history_visible = false;
                        }
                        Some(WindowRole::PreviewWorkspace) => {
                            self.preview_window = None;
                            // Release decoded full-resolution buffers & full texts when Preview closes.
                            self.full_images.clear();
                            self.full_texts.clear();
                        }
                        None => {}
                    }
                    if self.windows.is_empty() && (self.is_demo || self.bench_auto_exit) {
                        return iced::exit();
                    }
                    Task::none()
                }
                _ => Task::none(),
            },
            Message::QueryChanged(q) => {
                self.state.query = q;
                self.state.drag = None;
                self.state.stabilize_selection();
                Task::none()
            }
            Message::ClearQuery => {
                self.state.query.clear();
                self.state.stabilize_selection();
                text_input::focus(text_input::Id::new(SEARCH_INPUT_ID))
            }
            Message::TabSelected(tab) => {
                self.state.tab = tab;
                self.state.drag = None;
                self.state.dismiss_all_menus();
                self.state.show_settings = false;
                self.state.stabilize_selection();
                Task::none()
            }
            Message::SelectItem(id) => {
                self.state.selected_id = Some(id);
                self.state.copied_item_id = None;
                self.state.dismiss_all_menus();
                if self.state.invocation_mode == InvocationMode::HotkeyQuickPaste {
                    return self.update(Message::PasteSelected(PasteMode::Preferred));
                }
                self.scroll_selected_into_view()
            }
            Message::OpenPreviewItem(id) => self.open_preview_window_task(id),
            Message::ImageLoaded(id, res) => {
                match res {
                    Ok(decoded) => {
                        let (dw, dh) = (decoded.width, decoded.height);
                        self.full_images.insert(id, decoded);
                        if let Some(tab) =
                            self.state.preview_tabs.iter_mut().find(|t| t.clip_id == id)
                        {
                            tab.image_view.loading = false;
                            tab.image_view.error = None;
                        }
                        if let Some(pid) = self.preview_window {
                            return self.fit_preview_window_to_image(pid, dw, dh);
                        }
                    }
                    Err(e) => {
                        if let Some(tab) =
                            self.state.preview_tabs.iter_mut().find(|t| t.clip_id == id)
                        {
                            tab.image_view.loading = false;
                            tab.image_view.error = Some(e);
                        }
                    }
                }
                Task::none()
            }
            Message::FitWindowToImage => {
                if let (Some(pid), Some(tab)) = (
                    self.preview_window,
                    self.state.preview_tabs.get(self.state.active_preview_tab),
                ) {
                    if let Some(full) = self.full_images.get(&tab.clip_id) {
                        return self.fit_preview_window_to_image(pid, full.width, full.height);
                    }
                }
                Task::none()
            }
            Message::ImageZoomStep(delta) => {
                if let Some(tab) = self.state.preview_tabs.get_mut(self.state.active_preview_tab) {
                    tab.image_view.fit_to_window = false;
                    tab.image_view.zoom = (tab.image_view.zoom + delta).clamp(0.25, 4.0);
                }
                Task::none()
            }
            Message::ImageFitToggle => {
                if let Some(tab) = self.state.preview_tabs.get_mut(self.state.active_preview_tab) {
                    tab.image_view.fit_to_window = true;
                    tab.image_view.zoom = 1.0;
                }
                Task::none()
            }
            Message::ImageActualSize => {
                if let Some(tab) = self.state.preview_tabs.get_mut(self.state.active_preview_tab) {
                    tab.image_view.fit_to_window = false;
                    tab.image_view.zoom = 1.0;
                }
                Task::none()
            }
            Message::CopyOriginalImage(id) => {
                if let Some(full) = self.full_images.get(&id) {
                    let dib = encode_rgba_to_dib(full);
                    match write_dib_to_clipboard(&dib) {
                        Ok(_) => self.show_toast("Image copied", false, 2000),
                        Err(e) => self.show_toast(format!("Couldn't copy image: {e}"), true, 4000),
                    }
                } else {
                    self.show_toast("Image buffer unavailable", true, 4000)
                }
            }
            Message::SaveImageToDisk(id) => {
                if let Some(full) = self.full_images.get(&id) {
                    let base = std::env::var_os("USERPROFILE")
                        .map(PathBuf::from)
                        .unwrap_or_else(std::env::temp_dir)
                        .join("Pictures")
                        .join("GLYPH");
                    let _ = std::fs::create_dir_all(&base);
                    let fname = format!("glyph_{}.bmp", chrono::Utc::now().timestamp_millis());
                    let path = base.join(&fname);
                    let bmp = encode_rgba_to_bmp(full);
                    match std::fs::write(&path, bmp) {
                        Ok(_) => self.show_toast(format!("Saved {fname}"), false, 2400),
                        Err(e) => self.show_toast(format!("Save failed: {e}"), true, 4500),
                    }
                } else {
                    self.show_toast("Image buffer unavailable", true, 4000)
                }
            }
            Message::SetPreviewMode(mode) => {
                self.state.preview_mode = mode;
                self.persist_settings_snapshot();
                Task::none()
            }
            Message::TogglePreviewAlwaysOnTop => {
                self.state.preview_always_on_top = !self.state.preview_always_on_top;
                self.persist_settings_snapshot();
                if let Some(pid) = self.preview_window {
                    let level = if self.state.preview_always_on_top {
                        window::Level::AlwaysOnTop
                    } else {
                        window::Level::Normal
                    };
                    return window::change_level(pid, level);
                }
                Task::none()
            }
            Message::CycleSortMode => {
                let next = self.state.active_sort_mode().next();
                self.state.set_active_sort_mode(next);
                self.state.drag = None;
                self.persist_settings_snapshot();
                self.show_toast(format!("Sort: {}", next.label()), false, 1600)
            }
            Message::ToggleViewLayout => {
                self.state.view_layout = match self.state.view_layout {
                    crate::ui::state::ViewLayout::List => crate::ui::state::ViewLayout::Grid,
                    crate::ui::state::ViewLayout::Grid => crate::ui::state::ViewLayout::List,
                };
                self.persist_settings_snapshot();
                Task::none()
            }
            Message::SetTypeFilter(tf) => {
                self.state.type_filter = tf;
                self.state.drag = None;
                self.state.stabilize_selection();
                Task::none()
            }
            Message::ToggleTimelineBucket(bucket) => {
                if !self.state.collapsed_buckets.remove(bucket) {
                    self.state.collapsed_buckets.insert(bucket);
                }
                Task::none()
            }
            Message::SetSortMode(mode) => {
                self.state.set_active_sort_mode(mode);
                self.state.drag = None;
                self.persist_settings_snapshot();
                Task::none()
            }
            Message::ResetManualOrder => {
                self.state.reset_manual_order();
                if let Some(store) = &mut self.store {
                    let _ = store.reset_manual_order();
                }
                self.show_toast("Manual order reset", false, 1800)
            }
            Message::MoveItemOrder(id, delta) => {
                if !self.state.can_reorder_manually() {
                    return self.show_toast(
                        "Switch to Manual order to reorder items",
                        false,
                        2200,
                    );
                }
                let ids: Vec<ClipId> = self.state.filtered_items().iter().map(|i| i.id).collect();
                if let Some(from) = ids.iter().position(|&x| x == id) {
                    let to = (from as isize + delta).clamp(0, ids.len() as isize - 1) as usize;
                    if let Some(new_order) = self.state.move_item_manual(from, to) {
                        if let Some(store) = &mut self.store {
                            let _ = store.save_manual_order(&new_order);
                        }
                        return self.scroll_selected_into_view();
                    }
                }
                Task::none()
            }
            Message::MoveSnippetOrder(idx, delta) => {
                let len = self.state.snippets.len();
                if len < 2 {
                    return Task::none();
                }
                let to = (idx as isize + delta).clamp(0, len as isize - 1) as usize;
                if let Some(new_order) = self.state.move_snippet_manual(idx, to) {
                    if let Some(store) = &mut self.store {
                        let _ = store.save_snippet_order(&new_order);
                    }
                }
                Task::none()
            }
            Message::DragStart(item_id, from_index) => {
                if self.state.can_reorder_manually() {
                    self.state.drag = Some(DragReorderState {
                        item_id,
                        is_snippet: false,
                        snippet_id: 0,
                        from_index,
                        hover_index: from_index,
                        origin_y: -1.0,
                        current_y: -1.0,
                        active: false,
                    });
                }
                Task::none()
            }
            Message::DragSnippetStart(snippet_id, from_index) => {
                if self.state.can_reorder_manually() {
                    self.state.drag = Some(DragReorderState {
                        item_id: ClipId(0),
                        is_snippet: true,
                        snippet_id,
                        from_index,
                        hover_index: from_index,
                        origin_y: -1.0,
                        current_y: -1.0,
                        active: false,
                    });
                }
                Task::none()
            }
            Message::DragPointerMoved(y) => {
                let max_items = self.state.filtered_items().len().saturating_sub(1);
                let max_snips = self.state.snippets.len().saturating_sub(1);
                if let Some(ref mut d) = self.state.drag {
                    if d.origin_y < 0.0 {
                        d.origin_y = y;
                    }
                    d.current_y = y;
                    if !d.active && (y - d.origin_y).abs() >= DRAG_THRESHOLD_PX {
                        d.active = true;
                    }
                    if d.active {
                        let row_h = 56.0f32;
                        let delta_rows = ((y - d.origin_y) / row_h).round() as isize;
                        let max_idx = if d.is_snippet { max_snips } else { max_items };
                        let target = (d.from_index as isize + delta_rows)
                            .clamp(0, max_idx as isize) as usize;
                        d.hover_index = target;
                    }
                }
                Task::none()
            }
            Message::DragDrop => {
                if let Some(d) = self.state.drag.take() {
                    if d.active && d.from_index != d.hover_index {
                        if d.is_snippet {
                            if let Some(order) =
                                self.state.move_snippet_manual(d.from_index, d.hover_index)
                            {
                                if let Some(store) = &mut self.store {
                                    let _ = store.save_snippet_order(&order);
                                }
                                return self.show_toast("Snippet order saved", false, 1600);
                            }
                        } else if let Some(order) =
                            self.state.move_item_manual(d.from_index, d.hover_index)
                        {
                            if let Some(store) = &mut self.store {
                                let _ = store.save_manual_order(&order);
                            }
                            return self.show_toast("Order saved", false, 1600);
                        }
                    }
                }
                Task::none()
            }
            Message::DragCancel => {
                self.state.drag = None;
                Task::none()
            }
            Message::CopyItemInline(id) => {
                self.state.selected_id = Some(id);
                match self.copy_item_to_clipboard(id) {
                    Ok(label) => {
                        self.state.copied_item_id = Some(id);
                        self.show_toast(label, false, 2000)
                    }
                    Err(e) => self.show_toast(format!("Couldn't copy item: {e}"), true, 5000),
                }
            }
            Message::CopyTextExact(text, label) => match write_unicode_text_to_clipboard(&text) {
                Ok(_) => self.show_toast(label, false, 2000),
                Err(e) => self.show_toast(format!("Couldn't copy: {e}"), true, 5000),
            },
            Message::EnterEditMode => {
                if let Some(id) = self.state.selected_id {
                    self.ensure_full_text_loaded(id);
                    let initial = self
                        .full_texts
                        .get(&id)
                        .cloned()
                        .or_else(|| self.state.selected_item().map(|i| i.preview.clone()))
                        .unwrap_or_default();
                    self.state.draft_text = initial.clone();
                    self.draft_editor = text_editor::Content::with_text(&initial);
                    self.state.edit_mode = true;
                }
                Task::none()
            }
            Message::ExitEditMode => {
                self.state.edit_mode = false;
                self.state.draft_text.clear();
                self.draft_editor = text_editor::Content::new();
                Task::none()
            }
            Message::DraftChanged(s) => {
                self.state.draft_text = s;
                Task::none()
            }
            Message::EditorAction(action) => {
                self.draft_editor.perform(action);
                self.state.draft_text = self.draft_editor.text();
                Task::none()
            }
            Message::PreviewEditorAction(action) => {
                // Read-only selection/navigation/scroll in Preview (ignore mutating edits).
                if !matches!(action, text_editor::Action::Edit(_)) {
                    self.preview_editor.perform(action);
                }
                Task::none()
            }
            Message::SaveDraftAsNew => {
                let text = self.state.draft_text.clone();
                if !text.trim().is_empty() {
                    let kind = crate::core::classify::classify_text(&text);
                    let now = chrono::Utc::now().timestamp_millis();
                    let new_id = if let Some(store) = &mut self.store {
                        store
                            .save_clip(
                                kind,
                                None,
                                &[FormatVariantInput {
                                    kind: FormatKind::UnicodeText,
                                    bytes: text.as_bytes().to_vec(),
                                    mime: Some("text/plain; charset=utf-8".into()),
                                }],
                                now,
                            )
                            .map(|r| r.id)
                            .unwrap_or(ClipId(now))
                    } else {
                        ClipId(now)
                    };
                    let new_item = DisplayItem {
                        id: new_id,
                        kind,
                        byte_len: text.len() as u64,
                        preview: text,
                        detail: "Edited draft".into(),
                        source_app: "Glyph".into(),
                        relative_time: "Just now".into(),
                        copy_count: 1,
                        paste_attempt_count: 0,
                        pinned: false,
                        is_rich: false,
                        created_at: now,
                        last_copied_at: now,
                        last_used_at: now,
                        manual_order: None,
                        thumbnail: None,
                    };
                    self.state.items.insert(0, new_item);
                    self.state.selected_id = Some(new_id);
                    self.state.edit_mode = false;
                    self.state.draft_text.clear();
                    return self.show_toast("Saved as new item", false, 2000);
                }
                Task::none()
            }
            Message::OpenUrlSafe(url) => {
                if let Some(info) = crate::core::content_intel::parse_url_info(&url) {
                    if info.is_safe_open_scheme {
                        let _ = std::process::Command::new("cmd")
                            .args(["/C", "start", "", &url])
                            .spawn();
                        return self.show_toast("Opening link…", false, 2000);
                    }
                }
                self.show_toast("Blocked unsafe URL scheme", true, 4000)
            }
            Message::ToastExpired(gen) => {
                if self.state.notifications.expire(gen) {
                    self.state.status = None;
                    self.state.undo_delete = None;
                    self.state.copied_item_id = None;
                }
                Task::none()
            }
            Message::OpenContextMenu(id) => {
                self.state.selected_id = Some(id);
                self.state.show_actions = true;
                self.state.show_transforms = false;
                self.state.transform_preview = None;
                Task::none()
            }
            Message::CloseOverlays => {
                self.state.show_actions = false;
                self.state.show_transforms = false;
                self.state.show_preview = false;
                self.state.transform_preview = None;
                Task::none()
            }
            Message::OpenTransformMenu => {
                self.state.show_transforms = !self.state.show_transforms;
                self.state.transform_preview = None;
                Task::none()
            }
            Message::PreviewTransform(tr) => {
                if let Some(item) = self.state.selected_item() {
                    let out = apply_transform(tr, &item.preview);
                    self.state.transform_preview = Some((tr, out));
                }
                Task::none()
            }
            Message::CopyTransformResult => {
                if let Some((_, ref out)) = self.state.transform_preview {
                    let _ = write_unicode_text_to_clipboard(out);
                    return self.show_toast("Transformed result copied", false, 2000);
                }
                self.state.show_actions = false;
                self.state.show_transforms = false;
                self.state.transform_preview = None;
                Task::none()
            }
            Message::PasteSelected(mode) => {
                let Some(id) = self.state.selected_id else {
                    self.state.show_actions = false;
                    return self.show_toast("No item selected", true, 3000);
                };
                if let Some(store) = &mut self.store {
                    let now = chrono::Utc::now().timestamp_millis();
                    let _ = store.mark_used(id, now);
                    let _ = store.mark_clip_used(id, now);
                }
                match self.copy_item_to_clipboard(id) {
                    Ok(default_label) => {
                        let label = match mode {
                            PasteMode::Preferred => default_label,
                            PasteMode::PlainText => "Copied plain text".into(),
                            PasteMode::CopyOnly => "Copied to clipboard".into(),
                        };
                        self.state.show_actions = false;
                        if self.state.invocation_mode == InvocationMode::HotkeyQuickPaste
                            && mode != PasteMode::CopyOnly
                        {
                            if let Some(target) = self.last_paste_target.clone() {
                                let hide_task = if let Some(hid) = self.history_window {
                                    self.hide_history_popup(hid)
                                } else {
                                    Task::none()
                                };
                                std::thread::spawn(move || {
                                    std::thread::sleep(Duration::from_millis(30));
                                    let _ = safe_paste_to_target(&target, false, false);
                                });
                                return hide_task;
                            }
                        }
                        self.show_toast(label, false, 2000)
                    }
                    Err(e) => {
                        self.state.show_actions = false;
                        self.show_toast(format!("Clipboard error: {e}"), true, 4500)
                    }
                }
            }
            Message::TogglePin => {
                if let Some((id, pinned)) = self.state.toggle_pin_selected() {
                    if let Some(store) = &self.store {
                        let _ = store.set_pinned(id, pinned);
                    }
                }
                Task::none()
            }
            Message::TogglePinItem(id) => {
                self.state.selected_id = Some(id);
                if let Some((tid, pinned)) = self.state.toggle_pin_selected() {
                    if let Some(store) = &self.store {
                        let _ = store.set_pinned(tid, pinned);
                    }
                }
                Task::none()
            }
            Message::DeleteSelected => {
                if let Some(id) = self.state.delete_selected_with_undo() {
                    self.full_images.remove(&id);
                    if let Some(store) = &mut self.store {
                        let _ = store.delete_clip(id);
                    }
                    return self.show_toast("Item deleted", false, 5000);
                }
                Task::none()
            }
            Message::UndoDelete => {
                if let Some(restored) = self.state.undo_last_delete() {
                    if let Some(store) = &mut self.store {
                        let _ = store.save_clip(
                            restored.kind,
                            None,
                            &[FormatVariantInput {
                                kind: FormatKind::UnicodeText,
                                bytes: restored.preview.into_bytes(),
                                mime: Some("text/plain; charset=utf-8".into()),
                            }],
                            chrono::Utc::now().timestamp_millis(),
                        );
                    }
                }
                Task::none()
            }
            Message::ExpandSnippet(sid) => {
                if let Some(s) = self.state.snippets.iter().find(|s| s.id == sid).cloned() {
                    let clip_ctx = self
                        .state
                        .selected_item()
                        .map(|i| i.preview.as_str())
                        .unwrap_or("");
                    let expanded = expand_snippet(&s.template, clip_ctx);
                    let _ = write_unicode_text_to_clipboard(&expanded.text);
                    return self.show_toast(format!("Snippet copied: {}", s.title), false, 2000);
                }
                Task::none()
            }
            Message::ToggleReducedMotion => {
                self.state.reduced_motion = !self.state.reduced_motion;
                Task::none()
            }
            Message::ToggleAutostart => {
                let next = !self.state.autostart_enabled;
                if let Ok(exe) = std::env::current_exe() {
                    match crate::platform::autostart::set_autostart_enabled(next, &exe) {
                        Ok(_) => {
                            self.state.autostart_enabled = next;
                            return self.show_toast(
                                if next {
                                    "Start with Windows enabled"
                                } else {
                                    "Start with Windows disabled"
                                },
                                false,
                                2000,
                            );
                        }
                        Err(e) => {
                            return self.show_toast(format!("Autostart failed: {e}"), true, 4000);
                        }
                    }
                }
                Task::none()
            }
            Message::ToggleReplaceWinV => {
                let next = !self.state.replace_win_v;
                match crate::platform::autostart::set_replace_windows_win_v(next) {
                    Ok(_) => {
                        self.state.replace_win_v = next;
                        self.show_toast(
                            if next {
                                "Native Win+V disabled (Win+; kept)"
                            } else {
                                "Native Win+V restored"
                            },
                            false,
                            2200,
                        )
                    }
                    Err(e) => self.show_toast(format!("Registry error: {e}"), true, 4000),
                }
            }
            Message::ToggleActions => {
                self.state.show_actions = !self.state.show_actions;
                Task::none()
            }
            Message::TogglePreview => {
                if let Some(id) = self.state.selected_id {
                    self.open_preview_window_task(id)
                } else {
                    self.state.dismiss_all_menus();
                    Task::none()
                }
            }
            Message::SwitchPreviewTab(idx) => {
                if idx < self.state.preview_tabs.len() {
                    self.state.active_preview_tab = idx;
                    let cid = self.state.preview_tabs[idx].clip_id;
                    self.state.selected_id = Some(cid);
                    self.ensure_full_text_loaded(cid);
                    return self.ensure_full_image_loaded(cid);
                }
                Task::none()
            }
            Message::ClosePreviewTab(idx) => {
                if idx < self.state.preview_tabs.len() {
                    let closed_id = self.state.preview_tabs[idx].clip_id;
                    self.full_images.remove(&closed_id);
                    self.full_texts.remove(&closed_id);
                }
                self.state.close_preview_tab(idx);
                if self.state.preview_tabs.is_empty() {
                    if let Some(pid) = self.preview_window.take() {
                        self.windows.remove(&pid);
                        self.full_images.clear();
                        self.full_texts.clear();
                        return window::close(pid);
                    }
                }
                Task::none()
            }
            Message::ZoomCode(delta) => {
                let next = (self.state.code_font_size as i8 + delta).clamp(11, 18) as u16;
                self.state.code_font_size = next;
                Task::none()
            }
            Message::ToggleWordWrap => {
                self.state.word_wrap = !self.state.word_wrap;
                Task::none()
            }
            Message::ToggleJsonTreeMode => {
                self.state.json_tree_mode = !self.state.json_tree_mode;
                Task::none()
            }
            Message::WindowUnfocused => {
                self.state.dismiss_all_menus();
                Task::none()
            }
            Message::HistoryScrolled(y, vp_h) => {
                self.state.scroll_offset_y = y;
                if vp_h > 40.0 {
                    self.state.scroll_viewport_h = vp_h;
                }
                if y <= 8.0 {
                    self.state.pending_new_items = 0;
                }
                Task::none()
            }
            Message::JumpToTop => {
                self.state.pending_new_items = 0;
                self.state.scroll_offset_y = 0.0;
                scrollable::snap_to(
                    scrollable::Id::new(HISTORY_SCROLL_ID),
                    scrollable::RelativeOffset::START,
                )
            }
            Message::LiveClipCaptured(item) => {
                self.state.upsert_live_item(item);
                Task::none()
            }
            Message::Noop => {
                // Drain bounded background clipboard queue with zero allocations when empty.
                if let Some(ref q) = self.live_queue {
                    if let Ok(mut guard) = q.lock() {
                        while let Some(item) = guard.pop_front() {
                            self.state.upsert_live_item(item);
                        }
                    }
                }
                // Drain Win+V hotkey & system tray commands.
                let mut cmds = Vec::new();
                if let Some(ref cq) = self.cmd_queue {
                    if let Ok(mut guard) = cq.lock() {
                        while let Some(c) = guard.pop_front() {
                            cmds.push(c);
                        }
                    }
                }
                let mut tasks = Vec::new();
                for cmd in cmds {
                    match cmd {
                        RuntimeCommand::TogglePopupFromHotkey(target) => {
                            // Never overwrite the real destination app with GLYPH's own HWND.
                            if let Some(ref t) = target {
                                if t.pid != std::process::id() {
                                    self.last_paste_target = Some(t.clone());
                                }
                            }
                            self.state.invocation_mode = InvocationMode::HotkeyQuickPaste;
                            if let Some(hid) = self.history_window {
                                if self.history_visible && self.focused_window == Some(hid) {
                                    if let Some(t) = self.last_paste_target.clone() {
                                        std::thread::spawn(move || {
                                            std::thread::sleep(Duration::from_millis(20));
                                            restore_focus_to_target(&t);
                                        });
                                    }
                                    tasks.push(self.hide_history_popup(hid));
                                } else {
                                    tasks.push(self.open_history_popup_task(true));
                                }
                            } else {
                                tasks.push(self.open_history_popup_task(true));
                            }
                        }
                        RuntimeCommand::ShowPopupFromTray => {
                            self.state.invocation_mode = InvocationMode::TrayBrowse;
                            tasks.push(self.open_history_popup_task(false));
                        }
                        RuntimeCommand::OpenSettings => {
                            self.state.show_settings = true;
                            self.state.invocation_mode = InvocationMode::TrayBrowse;
                            tasks.push(self.open_history_popup_task(false));
                        }
                        RuntimeCommand::TogglePause(paused) => {
                            self.state.privacy_paused = paused;
                        }
                        RuntimeCommand::ExitApp => {
                            return iced::exit();
                        }
                    }
                }
                if tasks.is_empty() {
                    Task::none()
                } else {
                    Task::batch(tasks)
                }
            }
            Message::ToggleSettings => {
                self.state.show_settings = !self.state.show_settings;
                self.state.dismiss_all_menus();
                Task::none()
            }
            Message::TogglePrivacyPause => {
                self.state.privacy_paused = !self.state.privacy_paused;
                Task::none()
            }
            Message::SetTheme(mode) => {
                self.state.theme = mode;
                Task::none()
            }
            Message::SetDensity(d) => {
                self.state.density = d;
                Task::none()
            }
            Message::DismissStatus => {
                self.state.notifications.dismiss();
                self.state.status = None;
                self.state.undo_delete = None;
                Task::none()
            }
            Message::MoveSelection(delta) => {
                self.state.move_selection(delta);
                self.scroll_selected_into_view()
            }
            Message::DragWindow => {
                if let Some(hid) = self.history_window {
                    window::drag(hid)
                } else {
                    Task::none()
                }
            }
            Message::CloseOrCancel => {
                if self.state.drag.is_some() {
                    self.state.drag = None;
                    Task::none()
                } else if self.state.show_transforms {
                    self.state.show_transforms = false;
                    self.state.transform_preview = None;
                    Task::none()
                } else if self.state.show_actions {
                    self.state.show_actions = false;
                    Task::none()
                } else if self.state.show_preview {
                    self.state.show_preview = false;
                    Task::none()
                } else if self.state.show_settings {
                    self.state.show_settings = false;
                    Task::none()
                } else if let Some(fid) = self.focused_window {
                    if self.windows.get(&fid) == Some(&WindowRole::PreviewWorkspace) {
                        self.preview_window = None;
                        self.windows.remove(&fid);
                        self.full_images.clear();
                        self.full_texts.clear();
                        return window::close(fid);
                    }
                    // In resident mode, closing HistoryPopup hides it via Mode::Hidden (never exits app
                    // and avoids iced_winit's zero-window spin!) and restores focus to previous window.
                    if !self.is_demo && !self.bench_auto_exit {
                        if let Some(t) = self.last_paste_target.clone() {
                            std::thread::spawn(move || {
                                std::thread::sleep(Duration::from_millis(20));
                                restore_focus_to_target(&t);
                            });
                        }
                        return self.hide_history_popup(fid);
                    }
                    iced::exit()
                } else if !self.is_demo && !self.bench_auto_exit {
                    Task::none()
                } else {
                    iced::exit()
                }
            }
            Message::AutoExitTick => {
                if !self.bench_logged {
                    self.bench_logged = true;
                    let ms = self.started_at.elapsed().as_secs_f64() * 1000.0;
                    let (ws, pb) = process_mem_mib();
                    println!(
                        "GLYPH_UI_BENCH first_tick_ms={ms:.2} working_set_mib={ws:.2} private_bytes_mib={pb:.2}"
                    );
                }
                if self.started_at.elapsed() >= Duration::from_millis(800) {
                    return iced::exit();
                }
                Task::none()
            }
        }
    }

    fn show_toast(&mut self, text: impl Into<String>, is_error: bool, ms: u64) -> Task<Message> {
        let msg = text.into();
        let has_undo = self.state.undo_delete.is_some();
        let gen = self.state.notifications.show(msg.clone(), is_error, has_undo);
        self.state.status = Some(StatusNotice {
            text: msg,
            is_error,
        });
        Task::perform(
            async move {
                std::thread::sleep(Duration::from_millis(ms));
                gen
            },
            Message::ToastExpired,
        )
    }

    fn subscription(&self) -> Subscription<Message> {
        let keys = keyboard::on_key_press(|key, modifiers| map_key(key, modifiers));
        let win_ev = window::events().map(|(id, ev)| Message::WindowEvent(id, ev));
        let mut subs = vec![keys, win_ev];

        if self.state.drag.is_some() {
            let drag_ev = event::listen_with(|ev, _, _| match ev {
                iced::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    Some(Message::DragPointerMoved(position.y))
                }
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    Some(Message::DragDrop)
                }
                _ => None,
            });
            subs.push(drag_ev);
        }

        if self.live_queue.is_some() || self.cmd_queue.is_some() {
            // Pure async wakeup via unbounded mpsc channel (0.00% CPU, zero OS threads spawned,
            // never blocks Tokio executor workers).
            let wake_sub = Subscription::run(|| {
                let rx = register_ui_wake_receiver();
                iced::futures::stream::unfold(rx, |mut rx| async move {
                    use iced::futures::StreamExt;
                    rx.next().await?;
                    Some((Message::Noop, rx))
                })
            });
            subs.push(wake_sub);
        }

        if self.bench_auto_exit {
            let tick = iced::time::every(Duration::from_millis(50)).map(|_| Message::AutoExitTick);
            subs.push(tick);
        }

        Subscription::batch(subs)
    }
}

fn map_key(key: Key, mods: Modifiers) -> Option<Message> {
    // Never intercept Alt+Tab or any Alt-modified OS navigation chord.
    if mods.alt() {
        return None;
    }
    match key.as_ref() {
        Key::Named(Named::ArrowDown) if !mods.control() => Some(Message::MoveSelection(1)),
        Key::Named(Named::ArrowUp) if !mods.control() => Some(Message::MoveSelection(-1)),
        // Context menu via Shift+F10 only (Tab/Shift+Tab reserved for normal focus traversal).
        Key::Named(Named::F10) if mods.shift() => Some(Message::ToggleActions),
        Key::Named(Named::Escape) => Some(Message::CloseOrCancel),
        Key::Named(Named::Enter) => {
            if mods.shift() {
                Some(Message::PasteSelected(PasteMode::PlainText))
            } else if mods.control() {
                Some(Message::PasteSelected(PasteMode::CopyOnly))
            } else {
                Some(Message::PasteSelected(PasteMode::Preferred))
            }
        }
        Key::Character("o") if mods.control() => Some(Message::TogglePreview),
        Key::Character("g") if mods.control() => Some(Message::ToggleViewLayout),
        Key::Character("0") if mods.control() => Some(Message::ImageFitToggle),
        Key::Character("=") if mods.control() => Some(Message::ImageZoomStep(0.25)),
        Key::Character("-") if mods.control() => Some(Message::ImageZoomStep(-0.25)),
        Key::Character("z") if mods.control() => Some(Message::UndoDelete),
        Key::Character("p") if mods.control() => Some(Message::TogglePin),
        Key::Character(",") if mods.control() => Some(Message::ToggleSettings),
        Key::Character("1") if mods.control() => Some(Message::TabSelected(ActiveTab::History)),
        Key::Character("2") if mods.control() => Some(Message::TabSelected(ActiveTab::Pinned)),
        Key::Character("3") if mods.control() => Some(Message::TabSelected(ActiveTab::Snippets)),
        Key::Character("4") if mods.control() => Some(Message::TabSelected(ActiveTab::Vault)),
        _ => None,
    }
}

fn process_mem_mib() -> (f64, f64) {
    use std::mem::size_of;
    use windows::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows::Win32::System::Threading::GetCurrentProcess;
    let mut pmc = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    let ok = unsafe {
        K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut pmc as *mut _ as *mut _,
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        )
    };
    if ok.as_bool() {
        (
            pmc.WorkingSetSize as f64 / (1024.0 * 1024.0),
            pmc.PrivateUsage as f64 / (1024.0 * 1024.0),
        )
    } else {
        (0.0, 0.0)
    }
}

/// Applies `WS_EX_TOOLWINDOW` (and clears `WS_EX_APPWINDOW`) on the floating History popup HWND
/// belonging to the current process, hiding it from the Windows taskbar.
fn apply_skip_taskbar_to_title(title: &str) {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId,
    };

    struct SearchCtx {
        pid: u32,
        title: String,
    }

    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &*(lparam.0 as *const SearchCtx);
        let mut wpid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut wpid));
        if wpid == ctx.pid {
            let mut buf = [0u16; 128];
            let len = GetWindowTextW(hwnd, &mut buf);
            if len > 0 {
                let text = String::from_utf16_lossy(&buf[..len as usize]);
                if text == ctx.title {
                    apply_skip_taskbar_hwnd(hwnd);
                    return BOOL(0);
                }
            }
        }
        BOOL(1)
    }

    let ctx = SearchCtx {
        pid: unsafe { GetCurrentProcessId() },
        title: title.to_string(),
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&ctx as *const _ as isize));
    }
}

/// Computes the ideal Preview window size that fits `img_w x img_h` crisply within
/// 84% of the monitor work area without upscaling tiny images or overflowing the taskbar.
pub fn compute_image_fit_window_size(img_w: u32, img_h: u32, work_w: f32, work_h: f32) -> Size {
    const CHROME_W: f32 = 48.0;
    const CHROME_H: f32 = 152.0;
    let max_w = (work_w * 0.84).max(560.0);
    let max_h = (work_h * 0.84).max(420.0);
    let avail_w = (max_w - CHROME_W).max(320.0);
    let avail_h = (max_h - CHROME_H).max(240.0);
    let iw = img_w.max(1) as f32;
    let ih = img_h.max(1) as f32;
    let scale = (avail_w / iw).min(avail_h / ih).min(1.0);
    let w = (iw * scale + CHROME_W).clamp(560.0, max_w);
    let h = (ih * scale + CHROME_H).clamp(420.0, max_h);
    Size::new(w.round(), h.round())
}

/// Ensures the Preview window always opens inside the visible primary work area
/// (never lost off-screen after disconnecting a monitor).
pub fn sanitize_window_position(
    saved_x: Option<f32>,
    saved_y: Option<f32>,
    w: f32,
    h: f32,
    work: (f32, f32, f32, f32),
) -> window::Position {
    let (wl, wt, ww, wh) = work;
    if let (Some(x), Some(y)) = (saved_x, saved_y) {
        let min_x = wl - 20.0;
        let max_x = wl + ww - 120.0;
        let min_y = wt - 10.0;
        let max_y = wt + wh - 100.0;
        if x >= min_x && x <= max_x && y >= min_y && y <= max_y {
            let cx = x.clamp(wl, (wl + ww - w).max(wl));
            let cy = y.clamp(wt, (wt + wh - h).max(wt));
            return window::Position::Specific(Point::new(cx, cy));
        }
    }
    let cx = wl + ((ww - w) * 0.5).max(0.0);
    let cy = wt + ((wh - h) * 0.5).max(0.0);
    window::Position::Specific(Point::new(cx.round(), cy.round()))
}

/// Positions the Win+V popup near the current mouse cursor while clamping cleanly
/// inside the visible primary work area (never overflows under the taskbar).
fn cursor_near_popup_position(w: f32, h: f32) -> window::Position {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let work = primary_work_area();
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
        let cx = (pt.x as f32 + 12.0).clamp(work.0 + 8.0, (work.0 + work.2 - w - 8.0).max(work.0 + 8.0));
        let cy = (pt.y as f32 + 12.0).clamp(work.1 + 8.0, (work.1 + work.3 - h - 8.0).max(work.1 + 8.0));
        return window::Position::Specific(Point::new(cx.round(), cy.round()));
    }
    window::Position::Centered
}

fn primary_work_area() -> (f32, f32, f32, f32) {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };
    let mut rc = RECT::default();
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rc as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if ok.is_ok() && (rc.right - rc.left) > 200 && (rc.bottom - rc.top) > 200 {
        (
            rc.left as f32,
            rc.top as f32,
            (rc.right - rc.left) as f32,
            (rc.bottom - rc.top) as f32,
        )
    } else {
        (0.0, 0.0, 1440.0, 860.0)
    }
}

unsafe fn apply_skip_taskbar_hwnd(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, SWP_FRAMECHANGED,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    let next = (ex | (WS_EX_TOOLWINDOW.0 as isize)) & !(WS_EX_APPWINDOW.0 as isize);
    if next != ex {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        let _ = SetWindowPos(
            hwnd,
            windows::Win32::Foundation::HWND::default(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
        );
    }
}

/// Silently minimizes the `GLYPH` HistoryPopup HWND (`SW_SHOWMINNOACTIVE`) so it
/// stays at 0.00% CPU in `iced_winit 0.13` without flashing or stealing focus.
fn force_hide_title(title: &str) {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, ShowWindow, SW_SHOWMINNOACTIVE,
    };

    struct Ctx<'a> {
        pid: u32,
        target: &'a str,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &*(lparam.0 as *const Ctx<'_>);
        let mut wpid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut wpid));
        if wpid != ctx.pid {
            return BOOL(1);
        }
        let mut buf = [0u16; 128];
        let len = GetWindowTextW(hwnd, &mut buf) as usize;
        if len > 0 && String::from_utf16_lossy(&buf[..len]) == ctx.target {
            apply_skip_taskbar_hwnd(hwnd);
            let _ = ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
            // Park the tiny minimized WS_EX_TOOLWINDOW stub off-screen so Windows
            // never draws a 160x28 black bar over apps (e.g. Task Manager).
            use windows::Win32::UI::WindowsAndMessaging::{
                SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
            };
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                -32000,
                -32000,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        BOOL(1)
    }

    let ctx = Ctx {
        pid: unsafe { GetCurrentProcessId() },
        target: title,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&ctx as *const _ as isize));
    }
}

/// Explicitly restores and foregrounds the warm `GLYPH` HistoryPopup HWND via Win32
/// so `Win + V` and tray clicks always bring it back even when minimized.
fn force_show_and_focus_title(title: &str) {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, SetForegroundWindow, ShowWindow,
        SW_RESTORE,
    };

    struct Ctx<'a> {
        pid: u32,
        target: &'a str,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &*(lparam.0 as *const Ctx<'_>);
        let mut wpid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut wpid));
        if wpid != ctx.pid {
            return BOOL(1);
        }
        let mut buf = [0u16; 128];
        let len = GetWindowTextW(hwnd, &mut buf) as usize;
        if len > 0 && String::from_utf16_lossy(&buf[..len]) == ctx.target {
            apply_skip_taskbar_hwnd(hwnd);
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
        BOOL(1)
    }

    let ctx = Ctx {
        pid: unsafe { GetCurrentProcessId() },
        target: title,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&ctx as *const _ as isize));
    }
}

pub fn classify_and_id_unused(_: ClipId, _: SemanticKind) {}
