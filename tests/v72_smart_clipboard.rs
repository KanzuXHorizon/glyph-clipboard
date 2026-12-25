#[cfg(feature = "ui")]
mod smart_ui {
    use glyph::core::domain::{ClipId, SemanticKind};
    use glyph::ui::icons::load_embedded_window_icon;
    use glyph::ui::state::{ActiveTab, DisplayItem, DragReorderState, GlyphUiState, SortMode};

    fn make_item(id: i64, text: &str, created: i64, last_copied: i64, pinned: bool, manual: Option<i64>) -> DisplayItem {
        DisplayItem {
            id: ClipId(id),
            kind: SemanticKind::PlainText,
            preview: text.into(),
            detail: "test".into(),
            source_app: "Notepad".into(),
            relative_time: "Now".into(),
            copy_count: 1,
            paste_attempt_count: 0,
            byte_len: text.len() as u64,
            pinned,
            is_rich: false,
            created_at: created,
            last_copied_at: last_copied,
            last_used_at: created,
            manual_order: manual,
            thumbnail: None,
        }
    }

    #[test]
    fn copy_a_b_a_reorders_recently_copied_without_duplicating_or_mutating_created_at() {
        let mut state = GlyphUiState::default();
        state.history_sort = SortMode::RecentlyCopied;

        // Copy A, then B
        state.upsert_live_item(make_item(1, "A", 1_000, 1_000, false, None));
        state.upsert_live_item(make_item(2, "B", 2_000, 2_000, false, None));
        let order1: Vec<ClipId> = state.filtered_items().iter().map(|i| i.id).collect();
        assert_eq!(order1, vec![ClipId(2), ClipId(1)]);

        // Re-copy A with higher last_copied_at and copy_count = 2
        let mut a2 = make_item(1, "A", 9_999, 3_000, false, None);
        a2.copy_count = 2;
        state.upsert_live_item(a2);

        let items = state.filtered_items();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, ClipId(1));
        assert_eq!(items[1].id, ClipId(2));
        assert_eq!(items[0].copy_count, 2);
        assert_eq!(items[0].created_at, 1_000, "created_at must remain immutable");
    }

    #[test]
    fn recopying_pinned_item_moves_history_but_preserves_pinned_manual_order() {
        let mut state = GlyphUiState::default();
        state.upsert_live_item(make_item(1, "A", 1_000, 1_000, true, Some(1)));
        state.upsert_live_item(make_item(2, "B", 2_000, 2_000, true, Some(0)));

        // Re-copy A -> History (RecentlyCopied) puts A first; Pinned (Manual) keeps [B, A].
        let mut a2 = make_item(1, "A", 1_000, 5_000, false, None);
        a2.copy_count = 2;
        state.upsert_live_item(a2);

        state.tab = ActiveTab::History;
        let hist: Vec<ClipId> = state.filtered_items().iter().map(|i| i.id).collect();
        assert_eq!(hist, vec![ClipId(1), ClipId(2)]);

        state.tab = ActiveTab::Pinned;
        let pinned: Vec<ClipId> = state.filtered_items().iter().map(|i| i.id).collect();
        assert_eq!(pinned, vec![ClipId(2), ClipId(1)]);
    }

    #[test]
    fn rapid_a_b_c_produces_deterministic_order() {
        let mut state = GlyphUiState::default();
        state.upsert_live_item(make_item(10, "A", 100, 100, false, None));
        state.upsert_live_item(make_item(11, "B", 200, 200, false, None));
        state.upsert_live_item(make_item(12, "C", 300, 300, false, None));
        let order: Vec<ClipId> = state.filtered_items().iter().map(|i| i.id).collect();
        assert_eq!(order, vec![ClipId(12), ClipId(11), ClipId(10)]);
    }

    #[test]
    fn live_capture_during_scroll_or_drag_defers_jump_and_preserves_preview_tabs() {
        let mut state = GlyphUiState::with_items(GlyphUiState::demo_items());
        state.open_preview_for(ClipId(5));
        state.scroll_offset_y = 120.0;
        state.drag = Some(DragReorderState {
            item_id: ClipId(1),
            is_snippet: false,
            snippet_id: 0,
            from_index: 0,
            hover_index: 1,
            origin_y: 10.0,
            current_y: 40.0,
            active: true,
        });

        state.upsert_live_item(make_item(99, "Fresh", 9_000, 9_000, false, None));
        assert_eq!(state.pending_new_items, 1);
        assert_eq!(state.preview_tabs[0].clip_id, ClipId(5));
        assert!(state.drag.is_some());
    }

    #[test]
    fn embedded_window_icon_loads_valid_rgba() {
        assert!(load_embedded_window_icon().is_some());
    }

    #[test]
    fn long_multiline_vietnamese_text_round_trips_untruncated_for_preview() {
        use glyph::core::domain::{FormatKind, FormatVariantInput};
        use glyph::storage::GlyphStore;
        use std::fs;

        let dir = std::env::temp_dir().join(format!(
            "glyph_longtext_{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        let long_text = glyph::ui::state::demo_long_text();
        assert!(long_text.len() > 1500);

        let mut store = GlyphStore::open(&dir).expect("open");
        let saved = store
            .save_clip(
                SemanticKind::PlainText,
                None,
                &[FormatVariantInput {
                    kind: FormatKind::UnicodeText,
                    bytes: long_text.as_bytes().to_vec(),
                    mime: Some("text/plain; charset=utf-8".into()),
                }],
                1_000,
            )
            .expect("save");
        let meta = store.get_item_meta(saved.id).unwrap().unwrap();
        let u = meta
            .formats
            .iter()
            .find(|f| f.kind == FormatKind::UnicodeText)
            .unwrap();
        let decoded = String::from_utf8(store.read_variant_plaintext(saved.id, u).unwrap()).unwrap();
        assert_eq!(decoded, long_text, "full preview plaintext must never be truncated");

        drop(store);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn image_fit_window_size_scales_down_4k_and_clamps_small_images() {
        use glyph::ui::compute_image_fit_window_size;
        // Small icon-like image does not blow up past min comfortable size
        let small = compute_image_fit_window_size(120, 120, 1920.0, 1040.0);
        assert_eq!(small.width, 560.0);
        assert_eq!(small.height, 420.0);

        // 4K screenshot fits cleanly inside 84% of 1920x1040 work area
        let uhd = compute_image_fit_window_size(3840, 2160, 1920.0, 1040.0);
        assert!(uhd.width <= 1920.0 * 0.84 + 1.0);
        assert!(uhd.height <= 1040.0 * 0.84 + 1.0);
    }
}
