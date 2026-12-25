use crate::core::classify::classify_text;
use crate::core::config::GlyphSettings;
use crate::core::domain::{ClipId, FormatKind, RetentionClass, SemanticKind};
use crate::core::privacy::{evaluate_text_sensitivity, is_app_denied};
use crate::platform::clipboard::CapturedClipboardEvent;
use crate::storage::GlyphStore;

/// Result of processing one captured clipboard event through privacy gates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureOutcome {
    Saved,
    SkippedPaused,
    SkippedOsExcluded,
    SkippedDeniedApp,
    SkippedSecret,
    SkippedEmpty,
}

/// Deterministic capture pipeline shared by the background worker and unit tests.
pub fn process_captured_event(
    store: &mut GlyphStore,
    settings: &GlyphSettings,
    event: &CapturedClipboardEvent,
    now_ms: i64,
) -> CaptureOutcome {
    process_captured_event_with_id(store, settings, event, now_ms).0
}

/// Same as `process_captured_event`, returning the persisted `ClipId` when saved
/// so the background worker can push live updates directly into the UI.
pub fn process_captured_event_with_id(
    store: &mut GlyphStore,
    settings: &GlyphSettings,
    event: &CapturedClipboardEvent,
    now_ms: i64,
) -> (CaptureOutcome, Option<ClipId>) {
    if !settings.monitoring_enabled {
        return (CaptureOutcome::SkippedPaused, None);
    }
    if settings.respect_os_exclusions && event.os_excluded {
        return (CaptureOutcome::SkippedOsExcluded, None);
    }
    if let Some(ref src) = event.source {
        if is_app_denied(&src.exe_name, &settings.excluded_apps) {
            return (CaptureOutcome::SkippedDeniedApp, None);
        }
    }
    if event.variants.is_empty() {
        return (CaptureOutcome::SkippedEmpty, None);
    }

    let primary_text = event
        .variants
        .iter()
        .find(|v| v.kind == FormatKind::UnicodeText)
        .and_then(|v| std::str::from_utf8(&v.bytes).ok());

    if settings.secret_detection_enabled {
        if let Some(text) = primary_text {
            let decision = evaluate_text_sensitivity(text, event.os_excluded);
            if !decision.allow_persist {
                return (CaptureOutcome::SkippedSecret, None);
            }
        }
    }

    let semantic = if let Some(text) = primary_text {
        classify_text(text)
    } else if event
        .variants
        .iter()
        .any(|v| v.kind == FormatKind::ImagePng || v.kind == FormatKind::ImageThumbnailPng)
    {
        SemanticKind::Image
    } else if event.variants.iter().any(|v| v.kind == FormatKind::FileList) {
        SemanticKind::Files
    } else {
        SemanticKind::Unknown
    };

    match store.save_clip_with_class(
        semantic,
        event.source.as_ref(),
        &event.variants,
        RetentionClass::History,
        now_ms,
    ) {
        Ok(res) => (CaptureOutcome::Saved, Some(res.id)),
        Err(_) => (CaptureOutcome::SkippedEmpty, None),
    }
}
