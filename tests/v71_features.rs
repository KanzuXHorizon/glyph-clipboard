use glyph::core::domain::{ClipId, FormatKind, FormatVariantInput, SemanticKind};
use glyph::core::image_decode::{
    apply_rounded_corners, decode_dib_to_rgba, encode_rgba_to_bmp, encode_rgba_to_dib, DecodedImage,
};
use glyph::storage::GlyphStore;
use std::fs;
use std::path::PathBuf;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glyph_v71_{}_{}",
        name,
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    dir
}

#[test]
fn rounded_corners_mask_outer_pixels_and_preserve_center() {
    let mut img = DecodedImage {
        width: 40,
        height: 40,
        rgba: vec![255u8; 40 * 40 * 4],
    };
    apply_rounded_corners(&mut img, 10.0);
    // Corner pixel (0,0) must be transparent.
    assert_eq!(img.rgba[3], 0);
    // Bottom-right corner must be transparent.
    let br = ((39 * 40 + 39) * 4) + 3;
    assert_eq!(img.rgba[br], 0);
    // Center pixel (20,20) must remain fully opaque.
    let center = ((20 * 40 + 20) * 4) + 3;
    assert_eq!(img.rgba[center], 255);
}

#[test]
fn dib_and_bmp_round_trip_preserves_dimensions_and_pixels() {
    let img = DecodedImage {
        width: 4,
        height: 3,
        rgba: (0..4 * 3)
            .flat_map(|i| [(i * 20) as u8, (i * 15) as u8, (i * 10) as u8, 255u8])
            .collect(),
    };
    let dib = encode_rgba_to_dib(&img);
    let decoded = decode_dib_to_rgba(&dib).expect("decode dib");
    assert_eq!(decoded.width, 4);
    assert_eq!(decoded.height, 3);
    assert_eq!(decoded.rgba, img.rgba);

    let bmp = encode_rgba_to_bmp(&img);
    assert_eq!(&bmp[0..2], b"BM");
    assert_eq!(bmp.len(), 14 + dib.len());
}

#[test]
fn manual_order_persists_across_reopen_without_mutating_timestamps() {
    let dir = temp_dir("manual_order");
    let (id1, id2, id3, ts1_before) = {
        let mut store = GlyphStore::open(&dir).expect("open");
        let a = store
            .save_clip(
                SemanticKind::PlainText,
                None,
                &[FormatVariantInput {
                    kind: FormatKind::UnicodeText,
                    bytes: b"alpha".to_vec(),
                    mime: None,
                }],
                1_000,
            )
            .unwrap()
            .id;
        let b = store
            .save_clip(
                SemanticKind::PlainText,
                None,
                &[FormatVariantInput {
                    kind: FormatKind::UnicodeText,
                    bytes: b"beta".to_vec(),
                    mime: None,
                }],
                2_000,
            )
            .unwrap()
            .id;
        let c = store
            .save_clip(
                SemanticKind::PlainText,
                None,
                &[FormatVariantInput {
                    kind: FormatKind::UnicodeText,
                    bytes: b"gamma".to_vec(),
                    mime: None,
                }],
                3_000,
            )
            .unwrap()
            .id;
        let ts = store.get_item_meta(a).unwrap().unwrap().created_at;
        store.save_manual_order(&[c, a, b]).unwrap();
        store.save_snippet_order(&[30, 10, 20]).unwrap();
        (a, b, c, ts)
    };

    // Reopen fresh store instance and verify persistence.
    let mut reopened = GlyphStore::open(&dir).expect("reopen");
    let map = reopened.load_manual_order().unwrap();
    assert_eq!(map.get(&id3), Some(&0));
    assert_eq!(map.get(&id1), Some(&1));
    assert_eq!(map.get(&id2), Some(&2));
    let ts_after = reopened.get_item_meta(id1).unwrap().unwrap().created_at;
    assert_eq!(ts1_before, ts_after, "manual reorder must not overwrite created_at");
    assert_eq!(reopened.load_snippet_order().unwrap(), vec![30, 10, 20]);

    reopened.reset_manual_order().unwrap();
    assert!(reopened.load_manual_order().unwrap().is_empty());

    drop(reopened);
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(feature = "ui")]
#[test]
fn sort_mode_and_manual_reorder_guards() {
    use glyph::ui::state::{ActiveTab, GlyphUiState, SortMode};

    let mut state = GlyphUiState::with_items(GlyphUiState::demo_items());
    state.tab = ActiveTab::Pinned;
    state.pinned_sort = SortMode::Manual;
    let before: Vec<ClipId> = state.filtered_items().iter().map(|i| i.id).collect();
    assert!(before.len() >= 3);

    // Filtered query must block ambiguous manual reorder.
    state.query = "github".into();
    assert!(!state.can_reorder_manually());
    assert!(state.move_item_manual(0, 1).is_none());

    // Clearing query allows manual reorder.
    state.query.clear();
    assert!(state.can_reorder_manually());
    let moved = state.move_item_manual(0, 2).expect("reorder should succeed");
    assert_eq!(moved[2], before[0]);

    // Switching to RecentlyCopied blocks manual reorder until user switches back.
    state.pinned_sort = SortMode::RecentlyCopied;
    assert!(!state.can_reorder_manually());
    assert!(state.move_item_manual(0, 1).is_none());
}
