use crate::core::content_intel::{
    color_formats, detect_language, parse_url_info, validate_and_analyze_json, CodeLanguage,
};
use crate::core::domain::{ClipId, SemanticKind};
use crate::core::image_decode::DecodedImage;
use crate::core::syntax::tokenize_line;
use crate::core::transforms::{actions_for_kind, TransformKind};
use crate::ui::icons::{
    render_icon, ICON_BACK, ICON_BRACES, ICON_CHECK, ICON_CHECK_CIRCLE, ICON_CHEVRON_RIGHT,
    ICON_CLOSE, ICON_CODE, ICON_COPY, ICON_EYE, ICON_FILTER, ICON_FOLDER, ICON_GLYPH_MARK,
    ICON_GRIP, ICON_HISTORY, ICON_IMAGE, ICON_INFO, ICON_LINK, ICON_LOCK, ICON_MORE,
    ICON_PALETTE, ICON_PASTE, ICON_PIN, ICON_SEARCH, ICON_SETTINGS, ICON_SHIELD, ICON_SNIPPETS,
    ICON_TEXT, ICON_TRANSFORM, ICON_TRASH,
};
use crate::ui::state::{
    is_recent_15m, timeline_bucket, ActiveTab, DisplayItem, GlyphUiState, PasteMode, PreviewMode,
    SortMode, TypeFilter, ViewLayout,
};
use crate::ui::theme::{
    card_style, flat_style, parse_hex_color, DesignTokens, Density, SyntaxPalette, ThemeMode,
};
use iced::widget::{
    button, column, container, mouse_area, row, scrollable, stack, text, text_editor, text_input,
    Space,
};
use iced::{Alignment, Background, Border, Color, Element, Length};
use std::collections::HashMap;

pub const SEARCH_INPUT_ID: &str = "glyph-search-input";
pub const HISTORY_SCROLL_ID: &str = "glyph-history-scroll";

#[derive(Debug, Clone)]
pub enum Message {
    QueryChanged(String),
    ClearQuery,
    TabSelected(ActiveTab),
    SelectItem(ClipId),
    PasteSelected(PasteMode),
    CopyItemInline(ClipId),
    TogglePin,
    TogglePinItem(ClipId),
    DeleteSelected,
    UndoDelete,
    OpenTransformMenu,
    PreviewTransform(TransformKind),
    CopyTransformResult,
    ExpandSnippet(i64),
    ToggleActions,
    OpenContextMenu(ClipId),
    OpenPreviewItem(ClipId),
    CloseOverlays,
    TogglePreview,
    EnterEditMode,
    ExitEditMode,
    DraftChanged(String),
    EditorAction(text_editor::Action),
    PreviewEditorAction(text_editor::Action),
    CopyTextExact(String, String),
    SaveDraftAsNew,
    OpenUrlSafe(String),
    ToastExpired(u64),
    SwitchPreviewTab(usize),
    ClosePreviewTab(usize),
    ZoomCode(i8),
    ToggleWordWrap,
    ToggleJsonTreeMode,
    SetPreviewMode(PreviewMode),
    TogglePreviewAlwaysOnTop,
    ImageZoomStep(f32),
    ImageFitToggle,
    ImageActualSize,
    FitWindowToImage,
    ImageLoaded(ClipId, Result<DecodedImage, String>),
    CopyOriginalImage(ClipId),
    SaveImageToDisk(ClipId),
    CycleSortMode,
    ToggleViewLayout,
    SetTypeFilter(TypeFilter),
    ToggleTimelineBucket(&'static str),
    SetSortMode(SortMode),
    ResetManualOrder,
    MoveItemOrder(ClipId, isize),
    MoveSnippetOrder(usize, isize),
    DragStart(ClipId, usize),
    DragSnippetStart(i64, usize),
    DragPointerMoved(f32),
    DragDrop,
    DragCancel,
    WindowEvent(iced::window::Id, iced::window::Event),
    WindowOpened(iced::window::Id, crate::ui::WindowRole),
    WindowUnfocused,
    HistoryScrolled(f32, f32),
    JumpToTop,
    LiveClipCaptured(DisplayItem),
    Noop,
    ToggleSettings,
    TogglePrivacyPause,
    ToggleReducedMotion,
    ToggleAutostart,
    ToggleReplaceWinV,
    SetTheme(ThemeMode),
    SetDensity(Density),
    DismissStatus,
    MoveSelection(isize),
    DragWindow,
    CloseOrCancel,
    AutoExitTick,
}

fn kind_icon_data(kind: SemanticKind) -> &'static [u8] {
    match kind {
        SemanticKind::Code => ICON_CODE,
        SemanticKind::Json => ICON_BRACES,
        SemanticKind::Url | SemanticKind::Email => ICON_LINK,
        SemanticKind::Image => ICON_IMAGE,
        SemanticKind::Path | SemanticKind::Files => ICON_FOLDER,
        SemanticKind::PlainText | SemanticKind::Color | SemanticKind::Unknown => ICON_TEXT,
    }
}

fn kind_title(kind: SemanticKind) -> &'static str {
    match kind {
        SemanticKind::Code => "Code snippet",
        SemanticKind::Json => "JSON object",
        SemanticKind::Url => "Link",
        SemanticKind::Email => "Email address",
        SemanticKind::Image => "Image",
        SemanticKind::Path => "File path",
        SemanticKind::Files => "File list",
        SemanticKind::Color => "Color",
        SemanticKind::PlainText | SemanticKind::Unknown => "Text",
    }
}

pub fn render_popup<'a>(
    state: &'a GlyphUiState,
    full_texts: &'a HashMap<ClipId, String>,
    draft_editor: &'a text_editor::Content,
    preview_editor: &'a text_editor::Content,
) -> Element<'a, Message> {
    let t = DesignTokens::for_mode(state.theme);

    let base: Element<'_, Message> = if state.show_settings {
        render_settings_view(state, t)
    } else if state.show_preview {
        render_full_detail_view(state, full_texts, draft_editor, preview_editor, t)
    } else {
        render_main_view(state, t)
    };

    let base_wrapped = container(base)
        .padding([12, 16])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| flat_style(t.window_bg, 0.0));

    let mut layers: Vec<Element<'_, Message>> = vec![base_wrapped.into()];

    // Level 2: Floating toast ONLY for errors and Delete+Undo.
    // Ordinary success feedback lives in the fixed footer status region (no overlap).
    if let Some(ref toast) = state.notifications.current() {
        if (toast.is_error || toast.has_undo) && !state.show_actions && !state.show_preview {
            let notice = crate::ui::state::StatusNotice {
                text: toast.message.clone(),
                is_error: toast.is_error,
            };
            layers.push(render_floating_toast(notice, toast.has_undo, t));
        }
    }

    // Floating anchored context menu / transform submenu overlay.
    if state.show_actions {
        layers.push(render_context_menu_overlay(state, t));
    }

    stack(layers)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn render_main_view(state: &GlyphUiState, t: DesignTokens) -> Element<'_, Message> {
    let header = render_header(t);
    let search_bar = render_search_bar(state, t);
    let tabs = render_tabs(state, t);

    let mut top = column![header, search_bar, tabs].spacing(10);

    // Level 3: Persistent status ONLY when monitoring is actually paused.
    if state.privacy_paused {
        let banner = container(
            row![
                column![
                    text("Monitoring paused").size(12).color(t.warning),
                    text("New copies are skipped until resumed")
                        .size(11)
                        .color(t.text_secondary),
                ]
                .spacing(1),
                Space::with_width(Length::Fill),
                button(text("Resume").size(11).color(t.warning))
                    .on_press(Message::TogglePrivacyPause)
                    .padding([4, 10])
                    .style(move |_, _| button::Style {
                        background: Some(Background::Color(Color::from_rgba8(242, 192, 96, 0.14))),
                        border: Border {
                            color: t.warning,
                            width: 1.0,
                            radius: 6.0.into(),
                        },
                        text_color: t.warning,
                        ..Default::default()
                    }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([8, 12])
        .width(Length::Fill)
        .style(move |_| card_style(t.surface_alt, t.border, t.corner_pill));
        top = top.push(banner);
    }

    let sort_mode = state.active_sort_mode();
    let sort_controls: Element<'_, Message> = if state.tab == ActiveTab::Vault {
        Space::with_width(0).into()
    } else if sort_mode == SortMode::Manual {
        row![
            choice_pill("Reset order", false, t, Message::ResetManualOrder),
            button(
                row![
                    render_icon(ICON_FILTER, 13.0, t.accent),
                    text(sort_mode.label()).size(11).color(t.accent),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .on_press(Message::CycleSortMode)
            .padding([3, 7])
            .style(move |_, status| button::Style {
                background: Some(Background::Color(match status {
                    button::Status::Hovered => t.surface_hover,
                    _ => t.accent_soft,
                })),
                border: Border {
                    color: t.accent,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                text_color: t.accent,
                ..Default::default()
            }),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into()
    } else {
        button(
            row![
                render_icon(ICON_FILTER, 13.0, t.text_muted),
                text(sort_mode.label()).size(11).color(t.text_secondary),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .on_press(Message::CycleSortMode)
        .padding([3, 7])
        .style(move |_, status| button::Style {
            background: Some(Background::Color(match status {
                button::Status::Hovered => t.surface_hover,
                _ => Color::TRANSPARENT,
            })),
            border: Border {
                color: t.border,
                width: 1.0,
                radius: 6.0.into(),
            },
            text_color: t.text_secondary,
            ..Default::default()
        })
        .into()
    };

    let layout_toggle: Element<'_, Message> = if matches!(state.tab, ActiveTab::History | ActiveTab::Pinned) {
        let is_grid = state.view_layout == ViewLayout::Grid;
        choice_pill(
            if is_grid { "List" } else { "Grid" },
            is_grid,
            t,
            Message::ToggleViewLayout,
        )
    } else {
        Space::with_width(0).into()
    };

    let filter_chips: Element<'_, Message> = if matches!(state.tab, ActiveTab::History | ActiveTab::Pinned) {
        let (n_all, n_txt, n_img, n_lnk, n_code) = state.type_filter_counts();
        let chip = |label: String, target: TypeFilter| {
            let active = state.type_filter == target;
            choice_pill_owned(label, active, t, Message::SetTypeFilter(target))
        };
        row![
            chip(format!("All {n_all}"), TypeFilter::All),
            chip(format!("Text {n_txt}"), TypeFilter::Text),
            chip(format!("Images {n_img}"), TypeFilter::Images),
            chip(format!("Links {n_lnk}"), TypeFilter::Links),
            chip(format!("Code {n_code}"), TypeFilter::Code),
        ]
        .spacing(5)
        .align_y(Alignment::Center)
        .into()
    } else {
        Space::with_height(0).into()
    };

    let section_bar = row![
        text(match state.tab {
            ActiveTab::History => "RECENT",
            ActiveTab::Pinned => "PINNED",
            ActiveTab::Snippets => "TEMPLATES",
            ActiveTab::Vault => "PRIVATE",
        })
        .size(11)
        .color(t.text_muted),
        Space::with_width(Length::Fill),
        layout_toggle,
        sort_controls,
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    // Strictly clip scrollable viewport so thumbnails/rows NEVER overlap the fixed footer.
    let list_area = container(render_body(state, t))
        .width(Length::Fill)
        .height(Length::Fill)
        .clip(true);

    // Explicit opaque footer wrapper prevents any tiny-skia image primitive from bleeding across.
    let footer_shell = container(
        column![divider_line(t.divider), render_footer(state, t)].spacing(8),
    )
    .width(Length::Fill)
    .padding(iced::Padding {
        top: 2.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    })
    .style(move |_| flat_style(t.window_bg, 0.0));

    let new_banner: Element<'_, Message> = if state.pending_new_items > 0 {
        let label = format!("{} new item(s) · Jump to top", state.pending_new_items);
        container(
            button(text(label).size(11).color(t.accent))
                .on_press(Message::JumpToTop)
                .padding([4, 10])
                .width(Length::Fill)
                .style(move |_, _| button::Style {
                    background: Some(Background::Color(t.accent_soft)),
                    border: Border {
                        color: t.accent,
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    text_color: t.accent,
                    ..Default::default()
                }),
        )
        .width(Length::Fill)
        .into()
    } else {
        Space::with_height(0).into()
    };

    column![
        top,
        filter_chips,
        section_bar,
        new_banner,
        list_area,
        footer_shell,
    ]
    .spacing(8)
    .height(Length::Fill)
    .into()
}

fn render_header<'a>(t: DesignTokens) -> Element<'a, Message> {
    let logo = container(render_icon(ICON_GLYPH_MARK, 18.0, t.accent))
        .width(30)
        .height(30)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .style(move |_| card_style(t.surface_tile, t.border, 8.0));

    let title = text("Glyph").size(15).color(t.text_primary);

    let drag_region = mouse_area(
        row![
            logo,
            Space::with_width(10),
            title,
            Space::with_width(Length::Fill),
            render_icon(ICON_GRIP, 18.0, t.text_muted),
            Space::with_width(Length::Fill),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .on_press(Message::DragWindow)
    .interaction(iced::mouse::Interaction::Grab);

    let controls = row![
        icon_button(ICON_SETTINGS, 16.0, t.text_secondary, t.surface_hover, Message::ToggleSettings),
        icon_button(ICON_CLOSE, 15.0, t.text_secondary, t.surface_hover, Message::CloseOrCancel),
    ]
    .spacing(2)
    .align_y(Alignment::Center);

    row![drag_region, controls]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
}

fn render_search_bar<'a>(state: &'a GlyphUiState, t: DesignTokens) -> Element<'a, Message> {
    let input = text_input("Search clipboard", &state.query)
        .id(text_input::Id::new(SEARCH_INPUT_ID))
        .on_input(Message::QueryChanged)
        .size(13)
        .padding([8, 6])
        .width(Length::Fill)
        .style(move |_, _| text_input::Style {
            background: Background::Color(Color::TRANSPARENT),
            border: Border::default(),
            icon: t.text_muted,
            placeholder: t.text_muted,
            value: t.text_primary,
            selection: t.accent_soft,
        });

    let right_hint: Element<'a, Message> = if !state.query.is_empty() {
        icon_button(ICON_CLOSE, 13.0, t.text_muted, t.surface_hover, Message::ClearQuery)
    } else {
        text("Ctrl F").size(11).color(t.text_muted).into()
    };

    container(
        row![
            render_icon(ICON_SEARCH, 15.0, t.text_muted),
            input,
            right_hint,
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([2, 12])
    .width(Length::Fill)
    .style(move |_| card_style(t.surface, t.border, 10.0))
    .into()
}

fn render_tabs<'a>(state: &'a GlyphUiState, t: DesignTokens) -> Element<'a, Message> {
    let tab_item = |label: &'a str, icon: &'static [u8], target: ActiveTab| {
        let active = state.tab == target;
        let fg = if active { t.text_primary } else { t.text_muted };
        let underline = if active { t.accent } else { Color::TRANSPARENT };

        button(
            column![
                row![render_icon(icon, 14.0, fg), text(label).size(12).color(fg)]
                    .spacing(6)
                    .align_y(Alignment::Center),
                container(Space::new(Length::Fill, 2)).style(move |_| flat_style(underline, 1.0)),
            ]
            .spacing(5),
        )
        .on_press(Message::TabSelected(target))
        .padding([2, 4])
        .style(move |_, _| button::Style {
            background: None,
            text_color: fg,
            ..Default::default()
        })
    };

    row![
        tab_item("History", ICON_HISTORY, ActiveTab::History),
        tab_item("Pinned", ICON_PIN, ActiveTab::Pinned),
        tab_item("Snippets", ICON_SNIPPETS, ActiveTab::Snippets),
        tab_item("Vault", ICON_LOCK, ActiveTab::Vault),
    ]
    .spacing(16)
    .align_y(Alignment::Center)
    .into()
}

fn render_body<'a>(state: &'a GlyphUiState, t: DesignTokens) -> Element<'a, Message> {
    if state.tab == ActiveTab::Vault {
        return render_vault_locked_state(t);
    }

    if state.tab == ActiveTab::Snippets {
        let snips = state.filtered_snippets();
        if snips.is_empty() {
            return empty_state("No matching snippets", "Clear search to browse templates.", t);
        }
        let can_reorder = state.can_reorder_manually();
        let mut list = column![].spacing(state.density.row_spacing());
        if !can_reorder && state.tab == ActiveTab::Snippets && !state.query.trim().is_empty() {
            list = list.push(
                text("Clear search to reorder snippets manually.")
                    .size(11)
                    .color(t.text_muted),
            );
        }
        for (idx, s) in snips.iter().enumerate() {
            let sid = s.id;
            let is_drag_target = state
                .drag
                .as_ref()
                .map(|d| d.active && d.is_snippet && d.hover_index == idx)
                .unwrap_or(false);
            if is_drag_target {
                list = list.push(container(Space::new(Length::Fill, 2)).style(move |_| flat_style(t.accent, 1.0)));
            }
            let grip: Element<'a, Message> = if can_reorder {
                mouse_area(
                    container(render_icon(ICON_GRIP, 13.0, t.text_muted))
                        .padding([4, 2]),
                )
                .on_press(Message::DragSnippetStart(sid, idx))
                .interaction(iced::mouse::Interaction::Grab)
                .into()
            } else {
                Space::with_width(0).into()
            };
            let reorder_btns: Element<'a, Message> = if can_reorder {
                row![
                    button(text("↑").size(11).color(t.text_secondary))
                        .on_press(Message::MoveSnippetOrder(idx, -1))
                        .padding([2, 5])
                        .style(move |_, status| button::Style {
                            background: Some(Background::Color(match status {
                                button::Status::Hovered => t.surface_hover,
                                _ => Color::TRANSPARENT,
                            })),
                            text_color: t.text_secondary,
                            ..Default::default()
                        }),
                    button(text("↓").size(11).color(t.text_secondary))
                        .on_press(Message::MoveSnippetOrder(idx, 1))
                        .padding([2, 5])
                        .style(move |_, status| button::Style {
                            background: Some(Background::Color(match status {
                                button::Status::Hovered => t.surface_hover,
                                _ => Color::TRANSPARENT,
                            })),
                            text_color: t.text_secondary,
                            ..Default::default()
                        }),
                ]
                .spacing(2)
                .into()
            } else {
                Space::with_width(0).into()
            };
            let row_btn = button(
                row![
                    grip,
                    container(render_icon(ICON_SNIPPETS, 16.0, t.text_secondary))
                        .width(34)
                        .height(34)
                        .align_x(iced::alignment::Horizontal::Center)
                        .align_y(iced::alignment::Vertical::Center)
                        .style(move |_| flat_style(t.surface_tile, 8.0)),
                    column![
                        row![
                            text(&s.title).size(13).color(t.text_primary),
                            Space::with_width(Length::Fill),
                            text(&s.alias).size(11).color(t.accent),
                        ],
                        text(&s.template).size(11).color(t.text_muted),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    reorder_btns,
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .on_press(Message::ExpandSnippet(sid))
            .padding([8, 10])
            .width(Length::Fill)
            .style(move |_, status| button::Style {
                background: Some(Background::Color(match status {
                    button::Status::Hovered => t.surface_hover,
                    _ => Color::TRANSPARENT,
                })),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: t.corner_card.into(),
                },
                text_color: t.text_primary,
                ..Default::default()
            });
            list = list.push(row_btn);
        }
        return styled_scroll_id(list, HISTORY_SCROLL_ID, t);
    }

    let filtered = state.filtered_items();
    if filtered.is_empty() {
        let (title, sub) = if state.query.is_empty() {
            (
                "No clipboard items yet",
                "Copy text, code, links, colors, or images to populate History.",
            )
        } else {
            (
                "No matching items",
                "Try fewer keywords or clear active type:/app:/pinned: filters.",
            )
        };
        return empty_state(title, sub, t);
    }

    if state.view_layout == ViewLayout::Grid {
        return render_grid_body(state, &filtered, t);
    }

    let can_reorder = state.can_reorder_manually();
    let mut list = column![].spacing(state.density.row_spacing());
    if state.active_sort_mode() == SortMode::Manual && !state.query.trim().is_empty() {
        list = list.push(
            text("Clear search filter to reorder items manually.")
                .size(11)
                .color(t.text_muted),
        );
    }
    if let Some(ref d) = state.drag {
        if d.active {
            list = list.push(
                container(
                    text("Dragging item — release to drop, Esc to cancel")
                        .size(11)
                        .color(t.accent),
                )
                .padding([4, 10])
                .width(Length::Fill)
                .style(move |_| flat_style(t.accent_soft, 6.0)),
            );
        }
    }
    let mut y_cursor = 0.0f32;
    let row_gap = state.density.row_spacing();
    let vp_h = if state.scroll_viewport_h > 40.0 {
        state.scroll_viewport_h
    } else {
        // Initial fallback before the first `on_scroll` reports exact measured bounds.
        396.0
    };
    let vp_top = (state.scroll_offset_y - 2.0).max(0.0);
    let vp_bottom = state.scroll_offset_y + vp_h;
    let show_timeline = state.tab == ActiveTab::History
        && matches!(
            state.active_sort_mode(),
            SortMode::RecentlyCopied | SortMode::RecentlyUsed | SortMode::OldestFirst
        );
    let now_ms = chrono::Utc::now().timestamp_millis();
    let mut last_bucket: Option<&'static str> = None;

    for (idx, item) in filtered.iter().enumerate() {
        let mut is_collapsed = false;
        if show_timeline {
            let ts = match state.active_sort_mode() {
                SortMode::RecentlyUsed => item.last_used_at,
                SortMode::OldestFirst => item.created_at,
                _ => item.last_copied_at,
            };
            let bucket = timeline_bucket(ts, now_ms);
            is_collapsed = state.collapsed_buckets.contains(bucket);
            if last_bucket != Some(bucket) {
                if last_bucket.is_some() {
                    list = list.push(Space::with_height(4));
                    y_cursor += 4.0 + row_gap;
                }
                let bcount = filtered
                    .iter()
                    .filter(|it| {
                        let its = match state.active_sort_mode() {
                            SortMode::RecentlyUsed => it.last_used_at,
                            SortMode::OldestFirst => it.created_at,
                            _ => it.last_copied_at,
                        };
                        timeline_bucket(its, now_ms) == bucket
                    })
                    .count();
                let is_fresh_bucket = bucket == "LAST 15 MIN";
                let arrow = if is_collapsed { "+" } else { "−" };
                let label_color = if is_fresh_bucket {
                    Color::from_rgb8(121, 226, 255) // Spark Cyan highlight for <15m
                } else {
                    t.accent
                };
                let bg_col = if is_fresh_bucket {
                    Color::from_rgba8(121, 226, 255, 0.10)
                } else {
                    Color::TRANSPARENT
                };
                let header_btn = button(
                    row![
                        text(arrow).size(11).color(label_color),
                        text(bucket).size(10).color(label_color),
                        text(format!("· {bcount}")).size(10).color(t.text_muted),
                        Space::with_width(Length::Fill),
                        text(if is_collapsed { "Show" } else { "Hide" })
                            .size(10)
                            .color(t.text_muted),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::ToggleTimelineBucket(bucket))
                .padding([3, 8])
                .width(Length::Fill)
                .style(move |_, status| button::Style {
                    background: Some(Background::Color(match status {
                        button::Status::Hovered => t.surface_hover,
                        _ => bg_col,
                    })),
                    border: Border {
                        color: if is_fresh_bucket {
                            Color::from_rgba8(121, 226, 255, 0.25)
                        } else {
                            Color::TRANSPARENT
                        },
                        width: if is_fresh_bucket { 1.0 } else { 0.0 },
                        radius: 6.0.into(),
                    },
                    text_color: label_color,
                    ..Default::default()
                });
                list = list.push(header_btn);
                y_cursor += 24.0 + row_gap;
                last_bucket = Some(bucket);
            }
            if is_collapsed {
                continue;
            }
        }
        let selected = state.selected_id == Some(item.id);
        let is_fresh = is_recent_15m(item.last_copied_at, now_ms);
        let _ = is_collapsed;
        let row_est_h = match (selected, state.density) {
            (true, Density::Compact) => 94.0,
            (true, Density::Comfortable) => 104.0,
            (false, Density::Compact) => 56.0,
            (false, Density::Comfortable) => 64.0,
        };
        // tiny-skia 0.13 rasterized `image` widgets can bleed past scrollable bounds when
        // partially clipped; check the actual thumbnail box against the measured viewport.
        let (thumb_top, thumb_bottom) = if selected {
            (y_cursor + 6.0, y_cursor + 46.0)
        } else {
            let pad_y = (row_est_h - 36.0) * 0.5;
            (y_cursor + pad_y, y_cursor + pad_y + 36.0)
        };
        let allow_raster_thumb = thumb_top >= vp_top && thumb_bottom <= vp_bottom;
        let just_copied = state.copied_item_id == Some(item.id);
        let is_drag_target = state
            .drag
            .as_ref()
            .map(|d| d.active && !d.is_snippet && d.hover_index == idx)
            .unwrap_or(false);
        let is_being_dragged = state
            .drag
            .as_ref()
            .map(|d| d.active && !d.is_snippet && d.item_id == item.id)
            .unwrap_or(false);
        if is_drag_target {
            list = list.push(
                container(Space::new(Length::Fill, 2))
                    .width(Length::Fill)
                    .style(move |_| flat_style(t.accent, 1.0)),
            );
            y_cursor += 2.0 + row_gap;
        }
        list = list.push(render_item_row(
            item,
            idx,
            selected,
            just_copied,
            can_reorder,
            is_being_dragged,
            allow_raster_thumb,
            is_fresh,
            state.density,
            t,
        ));
        y_cursor += row_est_h + row_gap;
        if !selected && idx + 1 < filtered.len() {
            list = list.push(container(divider_line(t.divider)).padding([0, 12]));
            y_cursor += 1.0 + row_gap;
        }
    }

    styled_scroll_id(list, HISTORY_SCROLL_ID, t)
}

fn render_grid_body<'a>(
    state: &'a GlyphUiState,
    filtered: &[&'a DisplayItem],
    t: DesignTokens,
) -> Element<'a, Message> {
    let mut grid = column![].spacing(8);
    let vp_h = if state.scroll_viewport_h > 40.0 {
        state.scroll_viewport_h
    } else {
        396.0
    };
    let vp_top = (state.scroll_offset_y - 2.0).max(0.0);
    let vp_bottom = state.scroll_offset_y + vp_h;
    let mut y_cursor = 0.0f32;

    for pair in filtered.chunks(2) {
        let card_est_h = 132.0f32;
        let allow_raster = y_cursor >= vp_top && (y_cursor + card_est_h - 12.0) <= vp_bottom;
        let left = render_grid_card(pair[0], state.selected_id == Some(pair[0].id), allow_raster, t);
        let right: Element<'a, Message> = if pair.len() > 1 {
            render_grid_card(pair[1], state.selected_id == Some(pair[1].id), allow_raster, t)
        } else {
            Space::with_width(Length::Fill).into()
        };
        grid = grid.push(row![left, right].spacing(8).width(Length::Fill));
        y_cursor += card_est_h + 8.0;
    }
    styled_scroll_id(grid, HISTORY_SCROLL_ID, t)
}

fn render_grid_card<'a>(
    item: &'a DisplayItem,
    selected: bool,
    allow_raster_thumb: bool,
    t: DesignTokens,
) -> Element<'a, Message> {
    let preview_visual: Element<'a, Message> = if item.kind == SemanticKind::Color {
        let swatch = parse_hex_color(&item.preview).unwrap_or(t.accent);
        container(
            text(&item.preview)
                .size(13)
                .color(Color::from_rgb8(18, 22, 34)),
        )
        .width(Length::Fill)
        .height(64)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .style(move |_| flat_style(swatch, 8.0))
        .into()
    } else if allow_raster_thumb {
        if let Some((tw, th, ref rgba)) = item.thumbnail {
            let handle = iced::widget::image::Handle::from_rgba(tw, th, rgba.clone());
            container(
                iced::widget::image(handle)
                    .width(Length::Fill)
                    .height(64)
                    .content_fit(iced::ContentFit::Cover),
            )
            .width(Length::Fill)
            .height(64)
            .clip(true)
            .style(move |_| flat_style(Color::TRANSPARENT, 8.0))
            .into()
        } else {
            container(
                text(truncate_display(&item.preview, 46))
                    .size(12)
                    .color(t.text_primary),
            )
            .width(Length::Fill)
            .height(64)
            .padding([8, 10])
            .style(move |_| flat_style(t.surface_tile, 8.0))
            .into()
        }
    } else {
        container(render_icon(kind_icon_data(item.kind), 20.0, t.text_secondary))
            .width(Length::Fill)
            .height(64)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Center)
            .style(move |_| flat_style(t.surface_tile, 8.0))
            .into()
    };

    let footer_row = row![
        text(truncate_display(&item.source_app, 14))
            .size(10)
            .color(t.text_muted),
        Space::with_width(Length::Fill),
        icon_button(
            ICON_EYE,
            13.0,
            t.text_secondary,
            t.surface_hover,
            Message::OpenPreviewItem(item.id),
        ),
        icon_button(
            ICON_MORE,
            13.0,
            t.text_secondary,
            t.surface_hover,
            Message::OpenContextMenu(item.id),
        ),
    ]
    .spacing(2)
    .align_y(Alignment::Center);

    let card_bg = if selected { t.surface_selected } else { t.surface };
    let border_col = if selected { t.accent } else { t.border };

    let mut content = column![preview_visual, footer_row].spacing(6);
    if selected {
        content = content.push(
            row![
                choice_pill("Paste", true, t, Message::PasteSelected(PasteMode::Preferred)),
                choice_pill("Copy", false, t, Message::CopyItemInline(item.id)),
            ]
            .spacing(6),
        );
    }

    button(content)
        .on_press(Message::SelectItem(item.id))
        .padding(8)
        .width(Length::Fill)
        .style(move |_, status| button::Style {
            background: Some(Background::Color(match status {
                button::Status::Hovered if !selected => t.surface_hover,
                _ => card_bg,
            })),
            border: Border {
                color: border_col,
                width: 1.0,
                radius: 10.0.into(),
            },
            text_color: t.text_primary,
            ..Default::default()
        })
        .into()
}

fn render_item_row<'a>(
    item: &'a DisplayItem,
    index: usize,
    selected: bool,
    just_copied: bool,
    can_reorder: bool,
    is_being_dragged: bool,
    allow_raster_thumb: bool,
    is_fresh: bool,
    density: Density,
    t: DesignTokens,
) -> Element<'a, Message> {
    let drag_handle: Element<'a, Message> = if can_reorder {
        mouse_area(
            container(render_icon(
                ICON_GRIP,
                13.0,
                if is_being_dragged { t.accent } else { t.text_muted },
            ))
            .padding([6, 2]),
        )
        .on_press(Message::DragStart(item.id, index))
        .interaction(if is_being_dragged {
            iced::mouse::Interaction::Grabbing
        } else {
            iced::mouse::Interaction::Grab
        })
        .into()
    } else {
        Space::with_width(0).into()
    };

    let icon_tile: Element<'a, Message> = if item.kind == SemanticKind::Color {
        let swatch = parse_hex_color(&item.preview).unwrap_or(t.accent);
        container(Space::new(34, 34))
            .width(34)
            .height(34)
            .style(move |_| flat_style(swatch, 8.0))
            .into()
    } else if allow_raster_thumb {
        if let Some((tw, th, ref rgba)) = item.thumbnail {
            let handle = iced::widget::image::Handle::from_rgba(tw, th, rgba.clone());
            container(
                iced::widget::image(handle)
                    .width(60)
                    .height(36)
                    .content_fit(iced::ContentFit::Cover),
            )
            .width(60)
            .height(36)
            .clip(true)
            .style(move |_| flat_style(Color::TRANSPARENT, 7.0))
            .into()
        } else {
            let icon_color = if selected {
                t.accent
            } else {
                t.text_secondary
            };
            container(render_icon(kind_icon_data(item.kind), 16.0, icon_color))
                .width(34)
                .height(34)
                .align_x(iced::alignment::Horizontal::Center)
                .align_y(iced::alignment::Vertical::Center)
                .style(move |_| flat_style(t.surface_tile, 8.0))
                .into()
        }
    } else {
        let icon_color = if selected {
            t.accent
        } else {
            t.text_secondary
        };
        container(render_icon(kind_icon_data(item.kind), 16.0, icon_color))
            .width(34)
            .height(34)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Center)
            .style(move |_| flat_style(t.surface_tile, 8.0))
            .into()
    };

    let max_chars = if can_reorder { 36 } else { 42 };
    let primary_line = truncate_display(&item.preview, max_chars);
    let meta_text = if item.kind == SemanticKind::Color {
        format!("{} · {}", item.detail, item.source_app)
    } else {
        format!("{} · {}", item.source_app, item.relative_time)
    };

    let meta_color = if is_fresh {
        Color::from_rgb8(121, 226, 255) // highlight fresh (<15m) metadata in Spark Cyan
    } else {
        t.text_muted
    };
    let text_col = column![
        text(primary_line)
            .size(13)
            .color(t.text_primary)
            .wrapping(text::Wrapping::None),
        text(meta_text).size(11).color(meta_color),
    ]
    .spacing(2)
    .width(Length::Fill);

    // Gate 7: Preview icon ALWAYS sits directly beside More on EVERY row (selected or not).
    let trailing: Element<'a, Message> = if just_copied {
        row![
            render_icon(ICON_CHECK, 13.0, t.success),
            text("Copied").size(11).color(t.success),
            icon_button(ICON_EYE, 14.0, t.text_secondary, t.surface_hover, Message::OpenPreviewItem(item.id)),
            icon_button(ICON_MORE, 14.0, t.text_secondary, t.surface_hover, Message::OpenContextMenu(item.id)),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .into()
    } else {
        row![
            icon_button(
                ICON_EYE,
                14.0,
                if selected { t.text_secondary } else { t.text_muted },
                t.surface_hover,
                Message::OpenPreviewItem(item.id),
            ),
            icon_button(
                ICON_MORE,
                14.0,
                if selected { t.text_secondary } else { t.text_muted },
                t.surface_hover,
                Message::OpenContextMenu(item.id),
            ),
        ]
        .spacing(2)
        .align_y(Alignment::Center)
        .into()
    };

    let top_row = row![drag_handle, icon_tile, text_col, trailing]
        .spacing(10)
        .align_y(Alignment::Center);

    let pv = density.row_padding_v();

    if selected {
        let paste_btn = button(
            row![
                render_icon(ICON_PASTE, 13.0, t.accent_on),
                text("Paste").size(12).color(t.accent_on),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .on_press(Message::PasteSelected(PasteMode::Preferred))
        .padding([5, 12])
        .style(move |_, status| button::Style {
            background: Some(Background::Color(match status {
                button::Status::Hovered => Color { a: 0.9, ..t.accent },
                _ => t.accent,
            })),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 7.0.into(),
            },
            text_color: t.accent_on,
            ..Default::default()
        });

        let plain_btn = button(
            row![
                render_icon(ICON_TEXT, 13.0, t.text_secondary),
                text("Plain text").size(12).color(t.text_secondary),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .on_press(Message::PasteSelected(PasteMode::PlainText))
        .padding([5, 8])
        .style(move |_, status| button::Style {
            background: Some(Background::Color(match status {
                button::Status::Hovered => t.surface_hover,
                _ => Color::TRANSPARENT,
            })),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 6.0.into(),
            },
            text_color: t.text_secondary,
            ..Default::default()
        });

        let show_plain_text = !matches!(item.kind, SemanticKind::Image | SemanticKind::Color);
        let mut inline_actions = row![Space::with_width(46), paste_btn]
            .spacing(6)
            .align_y(Alignment::Center);
        if show_plain_text {
            inline_actions = inline_actions.push(plain_btn);
        }
        inline_actions = inline_actions.push(Space::with_width(Length::Fill));
        if can_reorder {
            inline_actions = inline_actions
                .push(
                    button(text("↑").size(12).color(t.text_secondary))
                        .on_press(Message::MoveItemOrder(item.id, -1))
                        .padding([4, 7])
                        .style(move |_, status| button::Style {
                            background: Some(Background::Color(match status {
                                button::Status::Hovered => t.surface_hover,
                                _ => Color::TRANSPARENT,
                            })),
                            border: Border {
                                color: t.border,
                                width: 1.0,
                                radius: 6.0.into(),
                            },
                            text_color: t.text_secondary,
                            ..Default::default()
                        }),
                )
                .push(
                    button(text("↓").size(12).color(t.text_secondary))
                        .on_press(Message::MoveItemOrder(item.id, 1))
                        .padding([4, 7])
                        .style(move |_, status| button::Style {
                            background: Some(Background::Color(match status {
                                button::Status::Hovered => t.surface_hover,
                                _ => Color::TRANSPARENT,
                            })),
                            border: Border {
                                color: t.border,
                                width: 1.0,
                                radius: 6.0.into(),
                            },
                            text_color: t.text_secondary,
                            ..Default::default()
                        }),
                );
        }
        inline_actions = inline_actions
            // Gate 7 fix: NO duplicate eye icon here (single Preview sits beside More).
            .push(icon_button(
                if just_copied { ICON_CHECK } else { ICON_COPY },
                14.0,
                if just_copied { t.success } else { t.text_secondary },
                t.surface_hover,
                Message::CopyItemInline(item.id),
            ))
            .push(icon_button(
                ICON_PIN,
                14.0,
                if item.pinned { t.accent } else { t.text_secondary },
                t.surface_hover,
                Message::TogglePinItem(item.id),
            ));

        let row_bg = if is_being_dragged {
            t.accent_soft
        } else {
            t.surface_selected
        };
        container(column![top_row, inline_actions].spacing(8))
            .padding([pv, 10])
            .width(Length::Fill)
            .style(move |_| flat_style(row_bg, t.corner_card))
            .into()
    } else {
        button(top_row)
            .on_press(Message::SelectItem(item.id))
            .padding([pv, 10])
            .width(Length::Fill)
            .style(move |_, status| button::Style {
                background: Some(Background::Color(match status {
                    button::Status::Hovered => t.surface_hover,
                    _ => Color::TRANSPARENT,
                })),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: t.corner_card.into(),
                },
                text_color: t.text_primary,
                ..Default::default()
            })
            .into()
    }
}

fn render_context_menu_overlay<'a>(state: &'a GlyphUiState, t: DesignTokens) -> Element<'a, Message> {
    let item = state.selected_item();
    let header_title = item.map(|i| kind_title(i.kind)).unwrap_or("Item");
    let is_pinned = item.map(|i| i.pinned).unwrap_or(false);

    let menu_body: Element<'a, Message> = if state.show_transforms {
        let mut col = column![
            row![
                icon_button(ICON_BACK, 14.0, t.text_primary, t.surface_hover, Message::OpenTransformMenu),
                text("Transform").size(13).color(t.text_primary),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            divider_line(t.divider),
        ]
        .spacing(4);

        if let Some(it) = item {
            for tr in actions_for_kind(it.kind) {
                col = col.push(menu_row(
                    ICON_TRANSFORM,
                    tr.label(),
                    "",
                    t.text_primary,
                    t,
                    Message::PreviewTransform(tr),
                ));
            }
        }

        if let Some((tr, ref preview_text)) = state.transform_preview {
            col = col.push(divider_line(t.divider));
            col = col.push(
                container(
                    column![
                        text(format!("Preview · {}", tr.label())).size(11).color(t.text_muted),
                        text(truncate_display(preview_text, 64))
                            .size(12)
                            .color(t.text_primary),
                        button(
                            row![
                                render_icon(ICON_COPY, 12.0, t.accent_on),
                                text("Copy result").size(11).color(t.accent_on),
                            ]
                            .spacing(5)
                            .align_y(Alignment::Center),
                        )
                        .on_press(Message::CopyTransformResult)
                        .padding([5, 10])
                        .style(move |_, _| button::Style {
                            background: Some(Background::Color(t.accent)),
                            border: Border {
                                color: Color::TRANSPARENT,
                                width: 0.0,
                                radius: 6.0.into(),
                            },
                            text_color: t.accent_on,
                            ..Default::default()
                        }),
                    ]
                    .spacing(6),
                )
                .padding([8, 10])
                .width(Length::Fill)
                .style(move |_| flat_style(t.surface, 8.0)),
            );
        }
        col.into()
    } else {
        column![
            column![
                text(header_title).size(13).color(t.text_primary),
                text("Actions for selected item").size(11).color(t.text_muted),
            ]
            .spacing(1)
            .padding([2, 8]),
            divider_line(t.divider),
            menu_row(ICON_PASTE, "Paste", "Enter", t.text_primary, t, Message::PasteSelected(PasteMode::Preferred)),
            menu_row(ICON_TEXT, "Paste as plain text", "Shift+Enter", t.text_primary, t, Message::PasteSelected(PasteMode::PlainText)),
            menu_row(ICON_COPY, "Copy", "Ctrl+Enter", t.text_primary, t, Message::PasteSelected(PasteMode::CopyOnly)),
            menu_row(ICON_PIN, if is_pinned { "Unpin from history" } else { "Pin to history" }, "Ctrl+P", t.text_primary, t, Message::TogglePin),
            divider_line(t.divider),
            menu_row_chevron(ICON_TRANSFORM, "Transform", t.text_primary, t, Message::OpenTransformMenu),
            menu_row(ICON_EYE, "Preview full content", "", t.text_primary, t, Message::TogglePreview),
            divider_line(t.divider),
            menu_row(ICON_TRASH, "Delete", "Del", t.danger, t, Message::DeleteSelected),
        ]
        .spacing(2)
        .into()
    };

    let card = container(menu_body)
        .width(276)
        .padding([10, 8])
        .style(move |_| card_style(t.surface_alt, t.border, 12.0));

    // Clicking outside the floating menu closes it cleanly.
    let backdrop = mouse_area(
        container(
            container(card)
                .padding(iced::Padding {
                    top: 120.0,
                    right: 22.0,
                    bottom: 0.0,
                    left: 0.0,
                })
                .width(Length::Fill)
                .align_x(iced::alignment::Horizontal::Right),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| flat_style(Color::from_rgba8(0, 0, 0, 0.35), 0.0)),
    )
    .on_press(Message::CloseOverlays);

    backdrop.into()
}

fn render_full_detail_view<'a>(
    state: &'a GlyphUiState,
    full_texts: &'a HashMap<ClipId, String>,
    draft_editor: &'a text_editor::Content,
    preview_editor: &'a text_editor::Content,
    t: DesignTokens,
) -> Element<'a, Message> {
    let Some(item) = state.selected_item() else {
        return empty_state("No item selected", "Go back to select an item.", t);
    };

    let mode_label = if state.edit_mode { "Editing draft" } else { kind_title(item.kind) };
    let badge_text = item_detail_badge(item);

    let mut header = row![
        icon_button(ICON_BACK, 16.0, t.text_primary, t.surface_hover, Message::CloseOverlays),
        column![
            text(mode_label).size(14).color(t.text_primary),
            text(format!("{} · {}", badge_text, item.source_app))
                .size(11)
                .color(t.text_muted),
        ]
        .spacing(1),
        Space::with_width(Length::Fill),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    header = header.push(render_content_subtoolbar(state, item, t));
    header = header.push(icon_button(
        ICON_CLOSE,
        15.0,
        t.text_secondary,
        t.surface_hover,
        Message::CloseOrCancel,
    ));

    // Embedded multi-tab strip (shown ONLY in embedded detail view, never inside native workspace).
    let tab_strip: Element<'a, Message> = if state.preview_tabs.len() > 1 {
        let mut r = row![].spacing(4);
        for (i, pt) in state.preview_tabs.iter().enumerate() {
            let active = i == state.active_preview_tab;
            let title = state
                .items
                .iter()
                .find(|it| it.id == pt.clip_id)
                .map(|it| truncate_display(&it.preview, 14))
                .unwrap_or_else(|| "Deleted".into());
            let fg = if active { t.text_primary } else { t.text_muted };
            let bg = if active { t.surface_selected } else { t.surface_alt };
            r = r.push(
                container(
                    row![
                        button(text(title).size(11).color(fg))
                            .on_press(Message::SwitchPreviewTab(i))
                            .padding([3, 6])
                            .style(move |_, _| button::Style {
                                background: None,
                                text_color: fg,
                                ..Default::default()
                            }),
                        icon_button(ICON_CLOSE, 10.0, t.text_muted, t.surface_hover, Message::ClosePreviewTab(i)),
                    ]
                    .align_y(Alignment::Center),
                )
                .padding([1, 4])
                .style(move |_| flat_style(bg, 6.0)),
            );
        }
        r.into()
    } else {
        Space::with_height(0).into()
    };

    let main_body = render_content_viewer(state, item, full_texts, draft_editor, preview_editor, t);
    let footer_actions = render_content_action_bar(state, item, true, t);

    column![header, tab_strip, main_body, divider_line(t.divider), footer_actions]
        .spacing(10)
        .height(Length::Fill)
        .into()
}

fn item_detail_badge(item: &DisplayItem) -> String {
    match item.kind {
        SemanticKind::Code => detect_language(&item.preview).label().to_string(),
        SemanticKind::Json => match validate_and_analyze_json(&item.preview) {
            Ok(s) => format!(
                "Valid · depth {} · {}",
                s.max_depth,
                s.top_level_keys
                    .map(|k| format!("{k} keys"))
                    .or_else(|| s.array_len.map(|n| format!("{n} items")))
                    .unwrap_or_else(|| "value".into())
            ),
            Err(e) => format!("Invalid at {}:{}", e.line, e.col),
        },
        SemanticKind::Url => parse_url_info(&item.preview)
            .map(|u| u.scheme.to_uppercase())
            .unwrap_or_else(|| "URL".into()),
        _ => format!("{} bytes", item.byte_len),
    }
}

/// Shell-free content-specific controls (NO Back button, NO Close button, NO tab strip).
fn render_content_subtoolbar<'a>(
    state: &'a GlyphUiState,
    item: &'a DisplayItem,
    t: DesignTokens,
) -> Element<'a, Message> {
    let mut r = row![].spacing(6).align_y(Alignment::Center);
    if item.kind == SemanticKind::Code && !state.edit_mode {
        r = r.push(choice_pill("A-", false, t, Message::ZoomCode(-1)));
        r = r.push(choice_pill("A+", false, t, Message::ZoomCode(1)));
        r = r.push(choice_pill("Wrap", state.word_wrap, t, Message::ToggleWordWrap));
    }
    if item.kind == SemanticKind::Json && !state.edit_mode {
        r = r.push(choice_pill(
            if state.json_tree_mode { "Source" } else { "Tree" },
            state.json_tree_mode,
            t,
            Message::ToggleJsonTreeMode,
        ));
    }
    if item.kind != SemanticKind::Image {
        r = r.push(choice_pill(
            if state.edit_mode { "Preview" } else { "Edit" },
            state.edit_mode,
            t,
            if state.edit_mode {
                Message::ExitEditMode
            } else {
                Message::EnterEditMode
            },
        ));
    }
    r.into()
}

/// Unified content action bar reused by both EmbeddedDetailShell and PreviewWorkspaceShell.
fn render_content_action_bar<'a>(
    state: &'a GlyphUiState,
    item: &'a DisplayItem,
    show_back: bool,
    t: DesignTokens,
) -> Element<'a, Message> {
    if state.edit_mode {
        row![
            choice_pill("Save as new", true, t, Message::SaveDraftAsNew),
            choice_pill(
                "Copy changes",
                false,
                t,
                Message::CopyTextExact(state.draft_text.clone(), "Draft copied".into()),
            ),
            Space::with_width(Length::Fill),
            choice_pill("Discard", false, t, Message::ExitEditMode),
        ]
        .spacing(6)
        .into()
    } else {
        let mut r = row![
            choice_pill("Copy", true, t, Message::CopyItemInline(item.id)),
            choice_pill("Paste", false, t, Message::PasteSelected(PasteMode::Preferred)),
            Space::with_width(Length::Fill),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        if show_back {
            r = r.push(choice_pill("Back", false, t, Message::CloseOverlays));
        } else {
            r = r.push(
                text(format!("{} · {}", item.source_app, item.relative_time))
                    .size(11)
                    .color(t.text_muted),
            );
        }
        r.into()
    }
}

/// Shell-free content viewer body (used inside both Embedded and detached Preview Workspace).
fn render_content_viewer<'a>(
    state: &'a GlyphUiState,
    item: &'a DisplayItem,
    full_texts: &'a HashMap<ClipId, String>,
    draft_editor: &'a text_editor::Content,
    preview_editor: &'a text_editor::Content,
    t: DesignTokens,
) -> Element<'a, Message> {
    let syntax = SyntaxPalette::for_mode(state.theme);
    let full_text: &'a str = full_texts
        .get(&item.id)
        .map(|s| s.as_str())
        .unwrap_or(item.preview.as_str());

    let main_body: Element<'a, Message> = if state.edit_mode {
        let editor = text_editor(draft_editor)
            .on_action(Message::EditorAction)
            .size(13)
            .padding(10)
            .height(Length::Fill);

        let chars = state.draft_text.chars().count();
        let words = state.draft_text.split_whitespace().count();
        let lines = state.draft_text.lines().count().max(1);
        let json_note = if item.kind == SemanticKind::Json {
            match validate_and_analyze_json(&state.draft_text) {
                Ok(_) => text("Valid JSON draft").size(11).color(t.success),
                Err(e) => text(format!("JSON error at {}:{}: {}", e.line, e.col, e.message))
                    .size(11)
                    .color(t.danger),
            }
        } else {
            text(format!(
                "{lines} lines · {words} words · {chars} chars · Original item untouched"
            ))
            .size(11)
            .color(t.text_muted)
        };

        container(column![editor, json_note].spacing(10).height(Length::Fill))
            .padding(12)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| card_style(t.surface, t.border, 10.0))
            .into()
    } else {
        match item.kind {
            SemanticKind::Json => match validate_and_analyze_json(full_text) {
                Ok(summary) => {
                    let mut lines = column![].spacing(3);
                    for (i, line) in summary.pretty.lines().enumerate() {
                        let gutter = text(format!("{:>3}", i + 1)).size(11).color(t.text_muted);
                        let code_row = render_syntax_line(line, CodeLanguage::Json, state.code_font_size, syntax);
                        lines = lines.push(row![gutter, code_row].spacing(10).align_y(Alignment::Center));
                    }
                    let actions = row![
                        choice_pill(
                            "Copy formatted",
                            true,
                            t,
                            Message::CopyTextExact(summary.pretty, "Formatted JSON copied".into()),
                        ),
                        choice_pill(
                            "Copy compact",
                            false,
                            t,
                            Message::CopyTextExact(summary.compact, "Compact JSON copied".into()),
                        ),
                    ]
                    .spacing(6);
                    column![
                        container(styled_scroll(lines, t))
                            .padding(12)
                            .width(Length::Fill)
                            .height(Length::Fill)
                            .style(move |_| card_style(t.surface, t.border, 10.0)),
                        actions,
                    ]
                    .spacing(8)
                    .height(Length::Fill)
                    .into()
                }
                Err(e) => container(
                    column![
                        text(format!("Malformed JSON at {}:{}", e.line, e.col))
                            .size(12)
                            .color(t.danger),
                        styled_scroll(text(full_text).size(12).color(t.text_primary), t),
                    ]
                    .spacing(6),
                )
                .padding(14)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| card_style(t.surface, t.border, 10.0))
                .into(),
            },
            SemanticKind::Code => {
                let lang = detect_language(full_text);
                let mut lines = column![].spacing(4);
                for (i, line) in full_text.lines().enumerate() {
                    let gutter = text(format!("{:>3}", i + 1)).size(11).color(t.text_muted);
                    let code_row = render_syntax_line(line, lang, state.code_font_size, syntax);
                    lines = lines.push(row![gutter, code_row].spacing(10).align_y(Alignment::Center));
                }
                container(styled_scroll(lines, t))
                    .padding(14)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(move |_| card_style(t.surface, t.border, 10.0))
                    .into()
            }
            SemanticKind::Url => {
                let info = parse_url_info(&item.preview);
                let host = info.as_ref().map(|u| u.host.clone()).unwrap_or_else(|| "URL".into());
                let path = info.as_ref().map(|u| u.path.clone()).unwrap_or_default();
                let params = info.as_ref().map(|u| u.query_param_count).unwrap_or(0);
                let safe = info.as_ref().map(|u| u.is_safe_open_scheme).unwrap_or(false);
                let clean = crate::core::transforms::apply_transform(
                    TransformKind::StripUrlTracking,
                    &item.preview,
                );
                let open_btn: Element<'a, Message> = if safe {
                    choice_pill(
                        "Open link",
                        true,
                        t,
                        Message::OpenUrlSafe(item.preview.clone()),
                    )
                } else {
                    text("Unsafe scheme").size(11).color(t.warning).into()
                };
                container(
                    column![
                        text(host).size(15).color(t.text_primary),
                        text(path).size(12).color(t.text_secondary),
                        text(format!("{params} query parameter(s) · no auto-fetch"))
                            .size(11)
                            .color(t.text_muted),
                        divider_line(t.divider),
                        text(&item.preview).size(12).color(t.text_secondary),
                        row![
                            open_btn,
                            choice_pill(
                                "Copy clean URL",
                                false,
                                t,
                                Message::CopyTextExact(clean, "Clean link copied".into()),
                            ),
                        ]
                        .spacing(6),
                    ]
                    .spacing(10),
                )
                .padding(14)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| card_style(t.surface, t.border, 10.0))
                .into()
            }
            SemanticKind::Color => {
                let swatch = parse_hex_color(&item.preview).unwrap_or(t.accent);
                let (rgb, hsl) = color_formats(&item.preview)
                    .unwrap_or_else(|| (item.detail.clone(), "".into()));
                container(
                    column![
                        container(Space::new(Length::Fill, 84))
                            .width(Length::Fill)
                            .style(move |_| flat_style(swatch, 10.0)),
                        text(&item.preview).size(16).color(t.text_primary),
                        text(format!("{rgb}   {hsl}")).size(12).color(t.text_secondary),
                        row![
                            choice_pill("Copy HEX", true, t, Message::CopyTextExact(item.preview.clone(), format!("Color copied: {}", item.preview))),
                            choice_pill("Copy RGB", false, t, Message::CopyTextExact(rgb.clone(), format!("Color copied: {rgb}"))),
                            choice_pill("Copy HSL", false, t, Message::CopyTextExact(hsl.clone(), format!("Color copied: {hsl}"))),
                        ]
                        .spacing(6),
                    ]
                    .spacing(12),
                )
                .padding(14)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| card_style(t.surface, t.border, 10.0))
                .into()
            }
            SemanticKind::Image => {
                if let Some((tw, th, ref rgba)) = item.thumbnail {
                    let handle = iced::widget::image::Handle::from_rgba(tw, th, rgba.clone());
                    container(
                        column![
                            container(
                                iced::widget::image(handle)
                                    .width(Length::Fill)
                                    .height(Length::Fill)
                                    .content_fit(iced::ContentFit::Contain),
                            )
                            .width(Length::Fill)
                            .height(Length::Fill)
                            .align_x(iced::alignment::Horizontal::Center)
                            .align_y(iced::alignment::Vertical::Center),
                            text(format!("{} · {}", item.preview, item.source_app))
                                .size(11)
                                .color(t.text_muted),
                        ]
                        .spacing(8),
                    )
                    .padding(14)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(move |_| card_style(t.surface, t.border, 10.0))
                    .into()
                } else {
                    empty_state(
                        "Image preview unavailable",
                        "Unsupported or unreadable clipboard image payload.",
                        t,
                    )
                }
            }
            _ => {
                let line_count = full_text.lines().count().max(1);
                let word_count = full_text.split_whitespace().count();
                let char_count = full_text.chars().count();
                container(
                    column![
                        text_editor(preview_editor)
                            .on_action(Message::PreviewEditorAction)
                            .size(13)
                            .padding(10)
                            .height(Length::Fill),
                        divider_line(t.divider),
                        text(format!(
                            "{line_count} lines · {word_count} words · {char_count} chars · Select & Ctrl+C enabled"
                        ))
                        .size(11)
                        .color(t.text_muted),
                    ]
                    .spacing(8)
                    .height(Length::Fill),
                )
                .padding(12)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| card_style(t.surface, t.border, 10.0))
                .into()
            }
        }
    };

    main_body
}

fn render_syntax_line<'a>(
    line: &str,
    lang: CodeLanguage,
    font_size: u16,
    palette: SyntaxPalette,
) -> Element<'a, Message> {
    let tokens = tokenize_line(line, lang);
    let mut r = row![].spacing(0);
    for tok in tokens {
        let color = palette.color_for(tok.kind);
        r = r.push(text(tok.text).size(font_size).color(color));
    }
    r.into()
}

fn render_floating_toast<'a>(
    notice: crate::ui::state::StatusNotice,
    has_undo: bool,
    t: DesignTokens,
) -> Element<'a, Message> {
    let icon_color = if notice.is_error { t.danger } else { t.success };
    let undo_btn: Element<'a, Message> = if has_undo {
        button(text("Undo").size(12).color(t.accent))
            .on_press(Message::UndoDelete)
            .padding([2, 8])
            .style(move |_, _| button::Style {
                background: None,
                text_color: t.accent,
                ..Default::default()
            })
            .into()
    } else {
        Space::with_width(0).into()
    };

    let toast = container(
        row![
            render_icon(ICON_CHECK_CIRCLE, 15.0, icon_color),
            text(notice.text).size(12).color(t.text_primary),
            Space::with_width(Length::Fill),
            undo_btn,
            icon_button(ICON_CLOSE, 12.0, t.text_muted, t.surface_hover, Message::DismissStatus),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([8, 12])
    .width(Length::Fill)
    .style(move |_| card_style(t.surface, t.border, 10.0));

    container(toast)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(iced::Padding {
            top: 0.0,
            right: 16.0,
            bottom: 40.0,
            left: 16.0,
        })
        .align_y(iced::alignment::Vertical::Bottom)
        .into()
}

fn render_settings_view<'a>(state: &'a GlyphUiState, t: DesignTokens) -> Element<'a, Message> {
    let header = mouse_area(
        row![
            icon_button(ICON_BACK, 16.0, t.text_primary, t.surface_hover, Message::ToggleSettings),
            text("Settings").size(16).color(t.text_primary),
            Space::with_width(Length::Fill),
            render_icon(ICON_GRIP, 16.0, t.text_muted),
            Space::with_width(Length::Fill),
            icon_button(ICON_CLOSE, 15.0, t.text_secondary, t.surface_hover, Message::CloseOrCancel),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .on_press(Message::DragWindow)
    .interaction(iced::mouse::Interaction::Grab);

    let appearance_card = container(
        column![
            settings_row(
                ICON_PALETTE,
                "Theme",
                "Choose Light, Dark, or High Contrast",
                row![
                    choice_pill("Dark", state.theme == ThemeMode::Dark, t, Message::SetTheme(ThemeMode::Dark)),
                    choice_pill("Light", state.theme == ThemeMode::Light, t, Message::SetTheme(ThemeMode::Light)),
                    choice_pill("HC", state.theme == ThemeMode::HighContrast, t, Message::SetTheme(ThemeMode::HighContrast)),
                ]
                .spacing(4)
                .into(),
                t,
            ),
            divider_line(t.divider),
            settings_row(
                ICON_SNIPPETS,
                "Density",
                "Spacing between clipboard items",
                row![
                    choice_pill("Compact", state.density == Density::Compact, t, Message::SetDensity(Density::Compact)),
                    choice_pill("Comfortable", state.density == Density::Comfortable, t, Message::SetDensity(Density::Comfortable)),
                ]
                .spacing(4)
                .into(),
                t,
            ),
            divider_line(t.divider),
            settings_row(
                ICON_TRANSFORM,
                "Reduced motion",
                "Minimize UI transitions",
                choice_pill(
                    if state.reduced_motion { "On" } else { "Off" },
                    state.reduced_motion,
                    t,
                    Message::ToggleReducedMotion,
                ),
                t,
            ),
        ]
        .spacing(2),
    )
    .padding([4, 12])
    .width(Length::Fill)
    .style(move |_| card_style(t.surface, t.border, 10.0));

    let privacy_card = container(
        column![
            settings_row(
                ICON_PASTE,
                "Clipboard monitoring",
                "Capture clipboard history locally",
                choice_pill(
                    if state.privacy_paused { "Paused" } else { "Active" },
                    !state.privacy_paused,
                    t,
                    Message::TogglePrivacyPause,
                ),
                t,
            ),
            divider_line(t.divider),
            settings_row(
                ICON_EYE,
                "Preview window",
                "Open previews in a separate resizable window",
                row![
                    choice_pill(
                        "Separate",
                        state.preview_mode == PreviewMode::SeparateWindow,
                        t,
                        Message::SetPreviewMode(PreviewMode::SeparateWindow),
                    ),
                    choice_pill(
                        "Embedded",
                        state.preview_mode == PreviewMode::Embedded,
                        t,
                        Message::SetPreviewMode(PreviewMode::Embedded),
                    ),
                ]
                .spacing(6)
                .into(),
                t,
            ),
            divider_line(t.divider),
            settings_row(
                ICON_SHIELD,
                "Privacy boundary",
                "OS exclusions, secret filter, DPAPI + AES-GCM",
                text("Enabled").size(11).color(t.success).into(),
                t,
            ),
        ]
        .spacing(2),
    )
    .padding([4, 12])
    .width(Length::Fill)
    .style(move |_| card_style(t.surface, t.border, 10.0));

    let path_label = state
        .storage_path_label
        .as_deref()
        .unwrap_or("Demo mode (isolated from database)");

    let about_card = container(
        settings_row(
            ICON_INFO,
            "About Glyph",
            &format!("v{} · Native Rust · {}", env!("CARGO_PKG_VERSION"), path_label),
            text("").size(11).into(),
            t,
        ),
    )
    .padding([4, 12])
    .width(Length::Fill)
    .style(move |_| card_style(t.surface, t.border, 10.0));

    let integration_card = container(
        column![
            settings_row(
                ICON_HISTORY,
                "Start with Windows",
                "Launch silently in system tray at sign-in",
                choice_pill(
                    if state.autostart_enabled { "Enabled" } else { "Off" },
                    state.autostart_enabled,
                    t,
                    Message::ToggleAutostart,
                ),
                t,
            ),
            divider_line(t.divider),
            settings_row(
                ICON_SHIELD,
                "Replace Windows Win + V",
                "Disable native Win+V history (keeps Win+; Emoji)",
                choice_pill(
                    if state.replace_win_v { "Enabled" } else { "Off" },
                    state.replace_win_v,
                    t,
                    Message::ToggleReplaceWinV,
                ),
                t,
            ),
        ]
        .spacing(2),
    )
    .padding([4, 12])
    .width(Length::Fill)
    .style(move |_| card_style(t.surface, t.border, 10.0));

    let body = column![
        text("Personalize your clipboard experience.")
            .size(12)
            .color(t.text_secondary),
        text("WINDOWS INTEGRATION").size(10).color(t.text_muted),
        integration_card,
        text("APPEARANCE").size(10).color(t.text_muted),
        appearance_card,
        text("CLIPBOARD & PRIVACY").size(10).color(t.text_muted),
        privacy_card,
        text("APPLICATION").size(10).color(t.text_muted),
        about_card,
    ]
    .spacing(8);

    column![
        header,
        styled_scroll(body, t),
        divider_line(t.divider),
        render_footer(state, t),
    ]
    .spacing(10)
    .height(Length::Fill)
    .into()
}

fn settings_row<'a>(
    icon: &'static [u8],
    title: &'a str,
    subtitle: &str,
    control: Element<'a, Message>,
    t: DesignTokens,
) -> Element<'a, Message> {
    row![
        render_icon(icon, 16.0, t.text_secondary),
        column![
            text(title).size(13).color(t.text_primary),
            text(subtitle.to_string()).size(11).color(t.text_muted),
        ]
        .spacing(1)
        .width(Length::Fill),
        control,
    ]
    .spacing(10)
    .padding([8, 0])
    .align_y(Alignment::Center)
    .into()
}

fn render_vault_locked_state<'a>(t: DesignTokens) -> Element<'a, Message> {
    let content = column![
        container(render_icon(ICON_LOCK, 22.0, t.accent))
            .width(44)
            .height(44)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Center)
            .style(move |_| flat_style(t.accent_soft, 12.0)),
        text("Your vault is locked").size(15).color(t.text_primary),
        text("Private items are hidden from clipboard history and search.")
            .size(12)
            .color(t.text_secondary),
        text("Protected by an independent Argon2id key domain.")
            .size(11)
            .color(t.text_muted),
    ]
    .spacing(10)
    .align_x(Alignment::Center);

    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .style(move |_| flat_style(t.surface_alt, t.corner_card))
        .into()
}

fn render_footer<'a>(state: &'a GlyphUiState, t: DesignTokens) -> Element<'a, Message> {
    let left: Element<'a, Message> = if let Some(toast) = state.notifications.current() {
        if !toast.is_error && !toast.has_undo {
            row![
                render_icon(ICON_CHECK_CIRCLE, 13.0, t.success),
                text(&toast.message).size(11).color(t.success),
            ]
            .spacing(5)
            .align_y(Alignment::Center)
            .into()
        } else {
            text("↑ ↓ Navigate · Enter Paste").size(11).color(t.text_secondary).into()
        }
    } else {
        text("↑ ↓ Navigate · Enter Paste").size(11).color(t.text_secondary).into()
    };

    row![
        left,
        Space::with_width(Length::Fill),
        render_icon(ICON_CHECK_CIRCLE, 13.0, t.text_secondary),
        text("Local only").size(11).color(t.text_secondary),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .into()
}

fn styled_scroll<'a>(content: impl Into<Element<'a, Message>>, t: DesignTokens) -> Element<'a, Message> {
    styled_scroll_inner(content, None, t)
}

fn styled_scroll_id<'a>(
    content: impl Into<Element<'a, Message>>,
    id: &'static str,
    t: DesignTokens,
) -> Element<'a, Message> {
    styled_scroll_inner(content, Some(scrollable::Id::new(id)), t)
}

fn styled_scroll_inner<'a>(
    content: impl Into<Element<'a, Message>>,
    id: Option<scrollable::Id>,
    t: DesignTokens,
) -> Element<'a, Message> {
    let is_light = t.window_bg.r > 0.5;
    let scroller_base = if is_light {
        Color::from_rgba8(0, 0, 0, 0.16)
    } else {
        Color::from_rgba8(255, 255, 255, 0.14)
    };
    let scroller_hover = if is_light {
        Color::from_rgba8(0, 0, 0, 0.30)
    } else {
        Color::from_rgba8(255, 255, 255, 0.28)
    };

    let mut sc = scrollable(container(content).padding(iced::Padding {
        top: 0.0,
        right: 8.0,
        bottom: 4.0,
        left: 0.0,
    }))
    .height(Length::Fill)
    .direction(scrollable::Direction::Vertical(
        scrollable::Scrollbar::new().width(4).scroller_width(4),
    ));
    if let Some(scroll_id) = id {
        sc = sc
            .id(scroll_id)
            .on_scroll(|vp| Message::HistoryScrolled(vp.absolute_offset().y, vp.bounds().height));
    }
    sc.style(move |_, status| {
        let thumb = match status {
            scrollable::Status::Hovered { .. } | scrollable::Status::Dragged { .. } => scroller_hover,
            _ => scroller_base,
        };
        scrollable::Style {
            container: iced::widget::container::Style::default(),
            vertical_rail: scrollable::Rail {
                background: None,
                border: Border::default(),
                scroller: scrollable::Scroller {
                    color: thumb,
                    border: Border {
                        color: Color::TRANSPARENT,
                        width: 0.0,
                        radius: 2.0.into(),
                    },
                },
            },
            horizontal_rail: scrollable::Rail {
                background: None,
                border: Border::default(),
                scroller: scrollable::Scroller {
                    color: Color::TRANSPARENT,
                    border: Border::default(),
                },
            },
            gap: None,
        }
    })
    .into()
}

fn menu_row<'a>(
    icon: &'static [u8],
    label: &'a str,
    shortcut: &'a str,
    fg: Color,
    t: DesignTokens,
    msg: Message,
) -> Element<'a, Message> {
    button(
        row![
            render_icon(icon, 14.0, fg),
            text(label).size(12).color(fg),
            Space::with_width(Length::Fill),
            text(shortcut).size(11).color(t.text_muted),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .on_press(msg)
    .padding([7, 10])
    .width(Length::Fill)
    .style(move |_, status| button::Style {
        background: Some(Background::Color(match status {
            button::Status::Hovered => t.surface_hover,
            _ => Color::TRANSPARENT,
        })),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 6.0.into(),
        },
        text_color: fg,
        ..Default::default()
    })
    .into()
}

fn menu_row_chevron<'a>(
    icon: &'static [u8],
    label: &'a str,
    fg: Color,
    t: DesignTokens,
    msg: Message,
) -> Element<'a, Message> {
    button(
        row![
            render_icon(icon, 14.0, fg),
            text(label).size(12).color(fg),
            Space::with_width(Length::Fill),
            render_icon(ICON_CHEVRON_RIGHT, 13.0, t.text_muted),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .on_press(msg)
    .padding([7, 10])
    .width(Length::Fill)
    .style(move |_, status| button::Style {
        background: Some(Background::Color(match status {
            button::Status::Hovered => t.surface_hover,
            _ => Color::TRANSPARENT,
        })),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 6.0.into(),
        },
        text_color: fg,
        ..Default::default()
    })
    .into()
}

fn empty_state<'a>(title: &'a str, subtitle: &'a str, t: DesignTokens) -> Element<'a, Message> {
    container(
        column![
            text(title).size(13).color(t.text_primary),
            text(subtitle).size(12).color(t.text_secondary),
        ]
        .spacing(4)
        .align_x(Alignment::Center),
    )
    .padding(24)
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(iced::alignment::Horizontal::Center)
    .align_y(iced::alignment::Vertical::Center)
    .style(move |_| flat_style(t.surface_alt, t.corner_card))
    .into()
}

fn divider_line<'a>(color: Color) -> Element<'a, Message> {
    container(Space::new(Length::Fill, 1))
        .width(Length::Fill)
        .style(move |_| flat_style(color, 0.0))
        .into()
}

fn icon_button<'a>(
    data: &'static [u8],
    size: f32,
    fg: Color,
    hover_bg: Color,
    msg: Message,
) -> Element<'a, Message> {
    button(render_icon(data, size, fg))
        .on_press(msg)
        .padding(6)
        .style(move |_, status| button::Style {
            background: Some(Background::Color(match status {
                button::Status::Hovered => hover_bg,
                _ => Color::TRANSPARENT,
            })),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 6.0.into(),
            },
            text_color: fg,
            ..Default::default()
        })
        .into()
}

fn truncate_display(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

/// Renders the independent native Preview Workspace window (`800 × 600` default, resizable).
pub fn render_preview_workspace<'a>(
    state: &'a GlyphUiState,
    full_images: &'a HashMap<ClipId, DecodedImage>,
    full_texts: &'a HashMap<ClipId, String>,
    draft_editor: &'a text_editor::Content,
    preview_editor: &'a text_editor::Content,
) -> Element<'a, Message> {
    let t = DesignTokens::for_mode(state.theme);
    let active_tab = state.preview_tabs.get(state.active_preview_tab);
    let active_item = active_tab
        .and_then(|tab| state.items.iter().find(|it| it.id == tab.clip_id))
        .or_else(|| state.selected_item());

    // Vertical left tab sidebar: eliminates horizontal overflow/wrap and keeps
    // "Pin on top" legible at any window width.
    let mut tab_col = column![].spacing(5).width(Length::Fill);
    for (i, pt) in state.preview_tabs.iter().enumerate() {
        let active = i == state.active_preview_tab;
        let item_ref = state.items.iter().find(|it| it.id == pt.clip_id);
        let tab_icon = item_ref
            .map(|it| kind_icon_data(it.kind))
            .unwrap_or(ICON_TEXT);
        let label = item_ref
            .map(|it| match it.kind {
                SemanticKind::Image => "Screenshot".into(),
                SemanticKind::Code => detect_language(&it.preview).label().to_string(),
                SemanticKind::Json => "JSON".into(),
                SemanticKind::Color => it.preview.clone(),
                _ => truncate_display(&it.preview, 22),
            })
            .unwrap_or_else(|| "Deleted".into());
        let fg = if active { t.text_primary } else { t.text_muted };
        let bg = if active { t.surface_selected } else { t.surface };
        tab_col = tab_col.push(
            container(
                row![
                    button(
                        row![
                            render_icon(tab_icon, 12.0, if active { t.accent } else { fg }),
                            text(label)
                                .size(12)
                                .color(fg)
                                .wrapping(text::Wrapping::None),
                        ]
                        .spacing(7)
                        .align_y(Alignment::Center)
                        .width(Length::Fill),
                    )
                    .on_press(Message::SwitchPreviewTab(i))
                    .padding([6, 8])
                    .width(Length::Fill)
                    .clip(true)
                    .style(move |_, status| button::Style {
                        background: match status {
                            button::Status::Hovered if !active => {
                                Some(Background::Color(t.surface_hover))
                            }
                            _ => None,
                        },
                        text_color: fg,
                        border: Border {
                            radius: 6.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                    icon_button(
                        ICON_CLOSE,
                        11.0,
                        t.text_muted,
                        t.surface_hover,
                        Message::ClosePreviewTab(i),
                    ),
                ]
                .spacing(2)
                .align_y(Alignment::Center),
            )
            .padding([2, 3])
            .width(Length::Fill)
            .style(move |_| card_style(bg, if active { t.accent } else { t.border }, 8.0)),
        );
    }

    let pin_label = if state.preview_always_on_top {
        "Pinned on top"
    } else {
        "Pin on top"
    };
    let pin_bg = if state.preview_always_on_top {
        t.accent_soft
    } else {
        t.surface
    };
    let pin_fg = if state.preview_always_on_top {
        t.accent
    } else {
        t.text_secondary
    };
    let pin_active = state.preview_always_on_top;
    let pin_btn = button(
        text(pin_label)
            .size(11)
            .color(pin_fg)
            .wrapping(text::Wrapping::None),
    )
    .on_press(Message::TogglePreviewAlwaysOnTop)
    .padding([6, 10])
    .width(Length::Fill)
    .style(move |_, status| button::Style {
        background: Some(Background::Color(match status {
            button::Status::Hovered if !pin_active => t.surface_hover,
            _ => pin_bg,
        })),
        border: Border {
            color: if pin_active { t.accent } else { t.border },
            width: 1.0,
            radius: 7.0.into(),
        },
        text_color: pin_fg,
        ..Default::default()
    });

    let tab_sidebar = container(
        column![
            row![
                text("TABS")
                    .size(10)
                    .color(t.text_muted)
                    .wrapping(text::Wrapping::None),
                Space::with_width(Length::Fill),
                text(format!(
                    "{}/{}",
                    state.preview_tabs.len(),
                    crate::ui::state::MAX_PREVIEW_TABS
                ))
                .size(11)
                .color(t.text_muted)
                .wrapping(text::Wrapping::None),
            ]
            .padding([2, 4])
            .align_y(Alignment::Center),
            scrollable(tab_col).height(Length::Fill),
            pin_btn,
        ]
        .spacing(8)
        .height(Length::Fill),
    )
    .width(Length::Fixed(208.0))
    .height(Length::Fill)
    .padding(8)
    .style(move |_| card_style(t.surface_alt, t.border, 10.0));

    let body: Element<'a, Message> = match active_item {
        None => empty_state(
            "No preview open",
            "Select any clipboard item and click the Preview icon.",
            t,
        ),
        Some(item) if item.kind == SemanticKind::Image => {
            let iv = active_tab.map(|tab| &tab.image_view);
            let zoom = iv.map(|v| v.zoom).unwrap_or(1.0);
            let fit = iv.map(|v| v.fit_to_window).unwrap_or(true);
            let loading = iv.map(|v| v.loading).unwrap_or(false);
            let err = iv.and_then(|v| v.error.as_deref());

            let (canvas, dim_label): (Element<'a, Message>, String) = if loading {
                (
                    empty_state("Loading full-resolution image…", "Decoding original clipboard payload.", t),
                    "Decoding…".into(),
                )
            } else if let Some(msg) = err {
                (
                    empty_state("Could not decode image", msg, t),
                    "Error".into(),
                )
            } else if let Some(full) = full_images.get(&item.id) {
                let handle = iced::widget::image::Handle::from_rgba(
                    full.width,
                    full.height,
                    full.rgba.clone(),
                );
                let img_widget: Element<'a, Message> = if fit {
                    container(
                        iced::widget::image(handle)
                            .width(Length::Fill)
                            .height(Length::Fill)
                            .content_fit(iced::ContentFit::Contain),
                    )
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(iced::alignment::Horizontal::Center)
                    .align_y(iced::alignment::Vertical::Center)
                    .into()
                } else {
                    let zw = (full.width as f32 * zoom).max(16.0);
                    let zh = (full.height as f32 * zoom).max(16.0);
                    scrollable(
                        scrollable(
                            container(
                                iced::widget::image(handle)
                                    .width(zw)
                                    .height(zh)
                                    .content_fit(iced::ContentFit::Fill),
                            )
                            .padding(16),
                        )
                        .direction(scrollable::Direction::Horizontal(
                            scrollable::Scrollbar::new().width(6).scroller_width(6),
                        )),
                    )
                    .height(Length::Fill)
                    .direction(scrollable::Direction::Vertical(
                        scrollable::Scrollbar::new().width(6).scroller_width(6),
                    ))
                    .into()
                };
                let size_mib = (item.byte_len as f64) / (1024.0 * 1024.0);
                let size_str = if size_mib >= 1.0 {
                    format!("{size_mib:.2} MiB")
                } else {
                    format!("{:.0} KiB", (item.byte_len as f64) / 1024.0)
                };
                let ratio_str = if full.height > 0 {
                    format!("{:.2}:1", full.width as f32 / full.height as f32)
                } else {
                    "".into()
                };
                let canvas_bg = Color::from_rgb8(13, 15, 20);
                (
                    container(img_widget)
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .clip(true)
                        .style(move |_| card_style(canvas_bg, t.border, 12.0))
                        .into(),
                    format!(
                        "{} × {} px · {} · {} · {}",
                        full.width, full.height, ratio_str, size_str, item.source_app
                    ),
                )
            } else {
                (
                    empty_state(
                        "Full-resolution image unavailable",
                        "Re-open preview from History to decode the original payload.",
                        t,
                    ),
                    item.preview.clone(),
                )
            };

            let zoom_pct = format!("{}%", (zoom * 100.0).round() as u32);

            let info_bar = row![
                render_icon(ICON_IMAGE, 13.0, t.accent),
                text(dim_label).size(11.5).color(t.text_secondary),
                Space::with_width(Length::Fill),
                choice_pill("Fit window", false, t, Message::FitWindowToImage),
            ]
            .spacing(6)
            .align_y(Alignment::Center);

            let toolbar = row![
                button(text("Copy original").size(12).color(t.accent_on))
                    .on_press(Message::CopyOriginalImage(item.id))
                    .padding([6, 14])
                    .style(move |_, _| button::Style {
                        background: Some(Background::Color(t.accent)),
                        border: Border {
                            color: Color::TRANSPARENT,
                            width: 0.0,
                            radius: 7.0.into(),
                        },
                        text_color: t.accent_on,
                        ..Default::default()
                    }),
                choice_pill("Save image", false, t, Message::SaveImageToDisk(item.id)),
                Space::with_width(Length::Fill),
                choice_pill("−", false, t, Message::ImageZoomStep(-0.25)),
                choice_pill_owned(zoom_pct, !fit, t, Message::ImageActualSize),
                choice_pill("+", false, t, Message::ImageZoomStep(0.25)),
                choice_pill("Fit", fit, t, Message::ImageFitToggle),
            ]
            .spacing(6)
            .align_y(Alignment::Center);

            column![info_bar, canvas, toolbar].spacing(10).height(Length::Fill).into()
        }
        Some(item) => {
            let meta_row = row![
                text(format!("{} · {}", kind_title(item.kind), item_detail_badge(item)))
                    .size(12)
                    .color(t.text_secondary),
                Space::with_width(Length::Fill),
                render_content_subtoolbar(state, item, t),
            ]
            .spacing(8)
            .align_y(Alignment::Center);

            column![
                meta_row,
                render_content_viewer(state, item, full_texts, draft_editor, preview_editor, t),
                divider_line(t.divider),
                render_content_action_bar(state, item, false, t),
            ]
            .spacing(10)
            .height(Length::Fill)
            .into()
        }
    };

    container(
        row![
            tab_sidebar,
            container(body).width(Length::Fill).height(Length::Fill),
        ]
        .spacing(12)
        .height(Length::Fill),
    )
    .padding([14, 16])
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_| flat_style(t.window_bg, 0.0))
    .into()
}

fn choice_pill_owned<'a>(
    label: String,
    active: bool,
    t: DesignTokens,
    msg: Message,
) -> Element<'a, Message> {
    let bg = if active { t.accent_soft } else { t.surface_alt };
    let fg = if active { t.accent } else { t.text_secondary };
    button(text(label).size(11).color(fg).wrapping(text::Wrapping::None))
        .on_press(msg)
        .padding([4, 9])
        .style(move |_, status| button::Style {
            background: Some(Background::Color(match status {
                button::Status::Hovered if !active => t.surface_hover,
                _ => bg,
            })),
            border: Border {
                color: if active { t.accent } else { t.border },
                width: 1.0,
                radius: 6.0.into(),
            },
            text_color: fg,
            ..Default::default()
        })
        .into()
}

fn choice_pill<'a>(
    label: &'a str,
    active: bool,
    t: DesignTokens,
    msg: Message,
) -> Element<'a, Message> {
    let bg = if active { t.accent_soft } else { t.surface_alt };
    let fg = if active { t.accent } else { t.text_secondary };
    button(text(label).size(11).color(fg).wrapping(text::Wrapping::None))
        .on_press(msg)
        .padding([4, 9])
        .style(move |_, status| button::Style {
            background: Some(Background::Color(match status {
                button::Status::Hovered if !active => t.surface_hover,
                _ => bg,
            })),
            border: Border {
                color: if active { t.accent } else { t.border },
                width: 1.0,
                radius: 6.0.into(),
            },
            text_color: fg,
            ..Default::default()
        })
        .into()
}
