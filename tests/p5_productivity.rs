use glyph::core::domain::{ClipId, FormatKind, FormatVariantInput, RetentionClass, SemanticKind};
use glyph::core::paste_stack::PasteStack;
use glyph::core::search::SearchQuery;
use glyph::core::snippets::expand_snippet;
use glyph::core::transforms::{actions_for_kind, apply_transform, TransformKind};
use glyph::storage::GlyphStore;
use std::fs;
use std::sync::atomic::AtomicBool;

#[test]
fn snippet_expansion_handles_date_clipboard_and_cursor() {
    let exp = expand_snippet("TODO({{date}}): [{{cursor}}]({{clipboard}})", "https://glyph.app");
    assert!(exp.text.contains("https://glyph.app"));
    assert!(!exp.text.contains("{{cursor}}"));
    assert!(!exp.text.contains("{{date}}"));
    assert!(exp.cursor_offset.is_some());
}

#[test]
fn contextual_transforms_work_deterministically() {
    assert_eq!(
        apply_transform(
            TransformKind::StripUrlTracking,
            "https://example.com/p?id=1&utm_source=x&fbclid=y#top"
        ),
        "https://example.com/p?id=1#top"
    );
    assert_eq!(
        apply_transform(TransformKind::PathToPosix, "C:\\a\\b\\c.rs"),
        "C:/a/b/c.rs"
    );
    assert_eq!(
        apply_transform(TransformKind::PathToWindows, "C:/a/b/c.rs"),
        "C:\\a\\b\\c.rs"
    );
    assert_eq!(
        apply_transform(TransformKind::HexToRgb, "#6C8EBF"),
        "rgb(108, 142, 191)"
    );
    assert!(actions_for_kind(SemanticKind::Url).contains(&TransformKind::StripUrlTracking));
    assert!(actions_for_kind(SemanticKind::Color).contains(&TransformKind::HexToRgb));
}

#[test]
fn paste_stack_preserves_fifo_order() {
    let mut stack = PasteStack::new();
    stack.push("first");
    stack.push("second");
    stack.push("third");
    assert_eq!(stack.len(), 3);
    assert_eq!(stack.pop_next(), Some("first"));
    assert_eq!(stack.pop_next(), Some("second"));
    assert_eq!(stack.pop_next(), Some("third"));
    assert_eq!(stack.pop_next(), None);
}

#[test]
fn tier2_deep_search_finds_text_beyond_256_bytes_and_skips_vault() {
    let dir = std::env::temp_dir().join(format!("glyph-p5-deep-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut store = GlyphStore::open(&dir).expect("open");

    let long_text = format!("{} NEEDLE_DEEP_END", "a".repeat(600));
    let saved = store
        .save_clip_with_class(
            SemanticKind::Code,
            None,
            &[FormatVariantInput {
                kind: FormatKind::UnicodeText,
                bytes: long_text.into_bytes(),
                mime: None,
            }],
            RetentionClass::History,
            1_000,
        )
        .expect("save");

    // Tier 1 bounded 256 B index misses text past byte 256.
    let idx = store.build_bounded_index(100).expect("idx");
    let q = SearchQuery::parse("needle_deep_end");
    assert!(idx.search(&q, 10).is_empty());

    // Tier 2 deep search finds it cleanly in decrypted full content!
    let cancel = AtomicBool::new(false);
    let deep = store.search_deep_decrypted(&q, &[], &cancel, 10).expect("deep");
    assert_eq!(deep.len(), 1);
    assert_eq!(deep[0].id, saved.id);

    // Already-matched ID is skipped.
    let skipped = store
        .search_deep_decrypted(&q, &[ClipId(saved.id.0)], &cancel, 10)
        .expect("skip");
    assert!(skipped.is_empty());

    drop(store);
    let _ = fs::remove_dir_all(&dir);
}
