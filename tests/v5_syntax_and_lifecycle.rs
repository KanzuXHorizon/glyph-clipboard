use glyph::core::content_intel::CodeLanguage;
use glyph::core::domain::ClipId;
use glyph::core::syntax::{tokenize_line, TokenKind};
#[cfg(feature = "ui")]
use glyph::ui::state::{GlyphUiState, PreviewMode, MAX_PREVIEW_TABS};

#[test]
fn rust_python_json_token_highlighting() {
    let rust = tokenize_line("pub fn search(q: &str) -> u32 // ok", CodeLanguage::Rust);
    assert!(rust.iter().any(|t| t.kind == TokenKind::Keyword && t.text == "pub"));
    assert!(rust.iter().any(|t| t.kind == TokenKind::Keyword && t.text == "fn"));
    assert!(rust.iter().any(|t| t.kind == TokenKind::Function && t.text == "search"));
    assert!(rust.iter().any(|t| t.kind == TokenKind::Comment));

    let py = tokenize_line("def greet(name): # hi", CodeLanguage::Python);
    assert!(py.iter().any(|t| t.kind == TokenKind::Keyword && t.text == "def"));
    assert!(py.iter().any(|t| t.kind == TokenKind::Function && t.text == "greet"));
    assert!(py.iter().any(|t| t.kind == TokenKind::Comment));

    let json = tokenize_line("{\"ok\": true, \"n\": 42, \"s\": \"hi\"}", CodeLanguage::Json);
    assert!(json.iter().any(|t| t.kind == TokenKind::JsonKey && t.text == "\"ok\""));
    assert!(json.iter().any(|t| t.kind == TokenKind::BoolNull && t.text == "true"));
    assert!(json.iter().any(|t| t.kind == TokenKind::Number && t.text == "42"));
    assert!(json.iter().any(|t| t.kind == TokenKind::StringLit && t.text == "\"hi\""));
}

#[cfg(feature = "ui")]
#[test]
fn context_menu_dismisses_on_preview_and_tabs_capped() {
    let mut state = GlyphUiState::with_items(GlyphUiState::demo_items());
    state.show_actions = true;
    state.show_transforms = true;

    // Default SeparateWindow mode MUST dismiss context menu WITHOUT replacing History popup.
    assert_eq!(state.preview_mode, PreviewMode::SeparateWindow);
    state.open_preview_for(ClipId(1));
    assert!(!state.show_actions);
    assert!(!state.show_transforms);
    assert!(!state.show_preview);

    // Embedded mode sets show_preview = true.
    state.preview_mode = PreviewMode::Embedded;
    state.open_preview_for(ClipId(1));
    assert!(state.show_preview);

    // Up to MAX_PREVIEW_TABS (5) simultaneous tabs; 6th evicts oldest.
    state.open_preview_for(ClipId(2));
    state.open_preview_for(ClipId(3));
    state.open_preview_for(ClipId(4));
    state.open_preview_for(ClipId(5));
    state.open_preview_for(ClipId(6));
    assert_eq!(state.preview_tabs.len(), MAX_PREVIEW_TABS);
    assert_eq!(state.preview_tabs[0].clip_id, ClipId(2));

    // Closing all tabs returns to History view.
    for _ in 0..MAX_PREVIEW_TABS {
        state.close_preview_tab(0);
    }
    assert!(!state.show_preview);
    assert!(state.preview_tabs.is_empty());
}
