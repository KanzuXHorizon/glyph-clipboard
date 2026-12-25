use glyph::core::domain::{ClipId, SemanticKind};
use glyph::core::search::{BoundedSearchIndex, SearchQuery};

#[test]
fn id_index_stays_consistent_across_updates_removals_and_evictions() {
    let mut idx = BoundedSearchIndex::new(256, 5);
    for i in 1..=5 {
        idx.upsert(
            ClipId(i),
            &format!("item {i} payload"),
            SemanticKind::PlainText,
            Some("code.exe"),
            i == 1, // pin id 1 so eviction must skip it
            i * 100,
        );
    }
    assert_eq!(idx.len(), 5);

    // Update existing id 3 (must not duplicate).
    idx.upsert(
        ClipId(3),
        "updated alpha three",
        SemanticKind::Code,
        Some("code.exe"),
        false,
        900,
    );
    assert_eq!(idx.len(), 5);
    let hits = idx.search(&SearchQuery::parse("alpha three"), 10);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, ClipId(3));

    // Remove middle entry (forces swap_remove index fixup).
    idx.remove(ClipId(2));
    assert_eq!(idx.len(), 4);
    assert!(idx.search(&SearchQuery::parse("item 2"), 10).is_empty());
    // Remaining entries including swapped last (id 5) must stay searchable and removable.
    assert_eq!(idx.search(&SearchQuery::parse("item 5"), 10).len(), 1);
    idx.remove(ClipId(5));
    assert_eq!(idx.len(), 3);
    assert!(idx.search(&SearchQuery::parse("item 5"), 10).is_empty());

    // Refill beyond max_items=5 -> must evict oldest unpinned (never pinned id 1).
    idx.upsert(ClipId(6), "item 6", SemanticKind::PlainText, None, false, 1_000);
    idx.upsert(ClipId(7), "item 7", SemanticKind::PlainText, None, false, 1_100);
    idx.upsert(ClipId(8), "item 8", SemanticKind::PlainText, None, false, 1_200);
    assert_eq!(idx.len(), 5);
    assert_eq!(idx.search(&SearchQuery::parse("item 1"), 10).len(), 1); // pinned survives
    assert!(idx.search(&SearchQuery::parse("item 4"), 10).is_empty()); // oldest unpinned evicted
}

#[cfg(feature = "ui")]
#[test]
fn ui_state_navigation_filter_pin_delete_undo_and_vault_isolation() {
    use glyph::ui::state::{ActiveTab, GlyphUiState};

    let mut state = GlyphUiState::with_items(GlyphUiState::demo_items());
    assert_eq!(state.filtered_items().len(), 7);
    assert_eq!(state.selected_id, Some(ClipId(1)));

    // Move selection down.
    state.move_selection(1);
    assert_eq!(state.selected_id, Some(ClipId(2)));

    // Toggle pin on id 2 (unpin -> pin) and verify Pinned tab reflects it.
    let was_pinned = state.selected_item().unwrap().pinned;
    state.toggle_pin_selected();
    state.tab = ActiveTab::Pinned;
    assert_eq!(state.filtered_items().iter().any(|i| i.id == ClipId(2)), !was_pinned);
    if was_pinned {
        state.tab = ActiveTab::History;
        state.selected_id = Some(ClipId(2));
        state.toggle_pin_selected();
        state.tab = ActiveTab::Pinned;
        assert!(state.filtered_items().iter().any(|i| i.id == ClipId(2)));
    }

    // Delete with Undo restores exact item and selection.
    state.delete_selected_with_undo();
    assert!(!state.filtered_items().iter().any(|i| i.id == ClipId(2)));
    state.undo_last_delete();
    assert!(state.filtered_items().iter().any(|i| i.id == ClipId(2)));

    // Vault tab never shows ordinary History items.
    state.tab = ActiveTab::Vault;
    assert!(state.filtered_items().is_empty());

    // Vietnamese diacritic-insensitive search.
    state.tab = ActiveTab::History;
    state.query = "tieng viet".into();
    state.stabilize_selection();
    assert_eq!(state.filtered_items().len(), 1);
    assert_eq!(state.selected_id, Some(ClipId(3)));
}
