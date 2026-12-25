use crate::core::domain::{FormatKind, FormatVariantInput, SourceApp};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::SyncSender;
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, HANDLE, HMODULE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, GetClipboardData, GetClipboardOwner,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, RemoveClipboardFormatListener,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
    GetMessageW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
    RegisterClassW, TranslateMessage, HWND_MESSAGE, MSG, WM_CLIPBOARDUPDATE, WNDCLASSW,
};

/// Explicit size limits to guard against pathological clipboard payloads.
pub const MAX_TEXT_BYTES: usize = 16 * 1024 * 1024; // 16 MiB
pub const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024; // 32 MiB
pub const MAX_OPEN_RETRIES: u32 = 5;

const CF_UNICODETEXT_ID: u32 = 13;
const CF_DIB_ID: u32 = 8;
const CF_HDROP_ID: u32 = 15;

/// Self-paste suppression state: stores the exact sequence number written by GLYPH.
static SELF_WRITE_SEQUENCE: AtomicU32 = AtomicU32::new(0);

pub fn mark_self_write_sequence(seq: u32) {
    SELF_WRITE_SEQUENCE.store(seq, Ordering::Relaxed);
}

pub fn should_suppress_self_capture(current_seq: u32) -> bool {
    let self_seq = SELF_WRITE_SEQUENCE.load(Ordering::Relaxed);
    self_seq != 0 && self_seq == current_seq
}

#[derive(Debug)]
pub struct CapturedClipboardEvent {
    pub sequence: u32,
    pub os_excluded: bool,
    pub source: Option<SourceApp>,
    pub variants: Vec<FormatVariantInput>,
}

/// Pure helper evaluating Windows `ExcludeClipboardContentFromMonitorProcessing`
/// and `CanIncludeInClipboardHistory` DWORD semantics.
pub fn is_excluded_by_os_flags(has_exclude_monitor_format: bool, can_include_history: Option<u32>) -> bool {
    has_exclude_monitor_format || can_include_history == Some(0)
}

/// Reads the live clipboard with sequence validation and bounded retry.
/// Returns `Ok(None)` if suppressed (self-capture or empty) or changed mid-read.
pub fn read_live_clipboard() -> Result<Option<CapturedClipboardEvent>, String> {
    let seq_before = unsafe { GetClipboardSequenceNumber() };
    if should_suppress_self_capture(seq_before) {
        return Ok(None);
    }

    // Bounded retry when another application temporarily holds the clipboard lock.
    let mut opened = false;
    for attempt in 0..MAX_OPEN_RETRIES {
        if unsafe { OpenClipboard(HWND::default()) }.is_ok() {
            opened = true;
            break;
        }
        let backoff_ms = 5u64 * (1u64 << attempt.min(4));
        std::thread::sleep(Duration::from_millis(backoff_ms));
    }
    if !opened {
        let err = unsafe { GetLastError() };
        return Err(format!("OpenClipboard busy after {MAX_OPEN_RETRIES} retries: {err:?}"));
    }

    let result = read_open_clipboard_inner(seq_before);
    unsafe {
        let _ = CloseClipboard();
    }

    let seq_after = unsafe { GetClipboardSequenceNumber() };
    if seq_after != seq_before {
        // Clipboard changed mid-read; discard to avoid mixing formats from two copies.
        return Ok(None);
    }

    result
}

fn read_open_clipboard_inner(seq: u32) -> Result<Option<CapturedClipboardEvent>, String> {
    let exclude_fmt = unsafe { RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")) };
    let can_hist_fmt = unsafe { RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")) };
    let html_fmt = unsafe { RegisterClipboardFormatW(w!("HTML Format")) };
    let rtf_fmt = unsafe { RegisterClipboardFormatW(w!("Rich Text Format")) };

    let has_exclude = exclude_fmt != 0 && unsafe { IsClipboardFormatAvailable(exclude_fmt) }.is_ok();
    let can_include_history = if can_hist_fmt != 0 && unsafe { IsClipboardFormatAvailable(can_hist_fmt) }.is_ok() {
        read_dword_format(can_hist_fmt)
    } else {
        None
    };

    let os_excluded = is_excluded_by_os_flags(has_exclude, can_include_history);
    let source = resolve_source_app();

    // Respect OS privacy flags before copying heavy payload bytes.
    if os_excluded {
        return Ok(Some(CapturedClipboardEvent {
            sequence: seq,
            os_excluded: true,
            source,
            variants: Vec::new(),
        }));
    }

    let mut variants = Vec::new();

    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT_ID) }.is_ok() {
        if let Some(text) = read_unicode_text(MAX_TEXT_BYTES) {
            if !text.is_empty() {
                variants.push(FormatVariantInput {
                    kind: FormatKind::UnicodeText,
                    bytes: text.into_bytes(),
                    mime: Some("text/plain; charset=utf-8".into()),
                });
            }
        }
    }

    if html_fmt != 0 && unsafe { IsClipboardFormatAvailable(html_fmt) }.is_ok() {
        if let Some(bytes) = read_raw_format(html_fmt, MAX_TEXT_BYTES) {
            variants.push(FormatVariantInput {
                kind: FormatKind::Html,
                bytes,
                mime: Some("text/html".into()),
            });
        }
    }

    if rtf_fmt != 0 && unsafe { IsClipboardFormatAvailable(rtf_fmt) }.is_ok() {
        if let Some(bytes) = read_raw_format(rtf_fmt, MAX_TEXT_BYTES) {
            variants.push(FormatVariantInput {
                kind: FormatKind::Rtf,
                bytes,
                mime: Some("text/rtf".into()),
            });
        }
    }

    if unsafe { IsClipboardFormatAvailable(CF_HDROP_ID) }.is_ok() {
        if let Some(paths) = read_file_list() {
            let joined = paths.join("\n");
            variants.push(FormatVariantInput {
                kind: FormatKind::FileList,
                bytes: joined.into_bytes(),
                mime: Some("text/uri-list".into()),
            });
        }
    }

    if unsafe { IsClipboardFormatAvailable(CF_DIB_ID) }.is_ok() {
        if let Some(dib_bytes) = read_raw_format(CF_DIB_ID, MAX_IMAGE_BYTES) {
            variants.push(FormatVariantInput {
                kind: FormatKind::ImagePng,
                bytes: dib_bytes,
                mime: Some("image/x-win-dib".into()),
            });
        }
    }

    if variants.is_empty() {
        return Ok(None);
    }

    Ok(Some(CapturedClipboardEvent {
        sequence: seq,
        os_excluded: false,
        source,
        variants,
    }))
}

fn read_dword_format(format: u32) -> Option<u32> {
    let h = unsafe { GetClipboardData(format).ok()? };
    let hglobal = windows::Win32::Foundation::HGLOBAL(h.0);
    let size = unsafe { GlobalSize(hglobal) };
    if size < 4 {
        return None;
    }
    let ptr = unsafe { GlobalLock(hglobal) };
    if ptr.is_null() {
        return None;
    }
    let val = unsafe { *(ptr as *const u32) };
    let _ = unsafe { GlobalUnlock(hglobal) };
    Some(val)
}

fn read_raw_format(format: u32, max_bytes: usize) -> Option<Vec<u8>> {
    let h = unsafe { GetClipboardData(format).ok()? };
    let hglobal = windows::Win32::Foundation::HGLOBAL(h.0);
    let size = unsafe { GlobalSize(hglobal) };
    if size == 0 || size > max_bytes {
        return None;
    }
    let ptr = unsafe { GlobalLock(hglobal) };
    if ptr.is_null() {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, size).to_vec() };
    let _ = unsafe { GlobalUnlock(hglobal) };
    Some(bytes)
}

fn read_unicode_text(max_bytes: usize) -> Option<String> {
    let h = unsafe { GetClipboardData(CF_UNICODETEXT_ID).ok()? };
    let hglobal = windows::Win32::Foundation::HGLOBAL(h.0);
    let byte_size = unsafe { GlobalSize(hglobal) };
    if byte_size < 2 || byte_size > max_bytes {
        return None;
    }
    let ptr = unsafe { GlobalLock(hglobal) };
    if ptr.is_null() {
        return None;
    }
    let u16_len = byte_size / 2;
    let slice = unsafe { std::slice::from_raw_parts(ptr as *const u16, u16_len) };
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let text = String::from_utf16_lossy(&slice[..end]);
    let _ = unsafe { GlobalUnlock(hglobal) };
    Some(text)
}

fn read_file_list() -> Option<Vec<String>> {
    let h = unsafe { GetClipboardData(CF_HDROP_ID).ok()? };
    let hdrop = HDROP(h.0);
    let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
    if count == 0 {
        return None;
    }
    let mut paths = Vec::with_capacity(count as usize);
    for i in 0..count {
        let len = unsafe { DragQueryFileW(hdrop, i, None) };
        if len == 0 {
            continue;
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)) };
        if copied > 0 {
            paths.push(String::from_utf16_lossy(&buf[..copied as usize]));
        }
    }
    if paths.is_empty() {
        None
    } else {
        Some(paths)
    }
}

/// Resolves clipboard source app from owner or foreground window with Unknown fallback.
pub fn resolve_source_app() -> Option<SourceApp> {
    let hwnd = {
        let owner = unsafe { GetClipboardOwner().unwrap_or_default() };
        if owner.0.is_null() {
            unsafe { GetForegroundWindow() }
        } else {
            owner
        }
    };
    if hwnd.0.is_null() {
        return None;
    }

    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }

    let handle: HANDLE = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()? };
    let mut buf = vec![0u16; 1024];
    let mut size = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
    };
    let _ = unsafe { windows::Win32::Foundation::CloseHandle(handle) };
    if ok.is_err() || size == 0 {
        return None;
    }

    let full_path = String::from_utf16_lossy(&buf[..size as usize]);
    let exe_name = PathBuf::from(&full_path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "Unknown".into());

    let title_len = unsafe { GetWindowTextLengthW(hwnd) };
    let window_title = if title_len > 0 && title_len < 512 {
        let mut tbuf = vec![0u16; (title_len + 1) as usize];
        let copied = unsafe { GetWindowTextW(hwnd, &mut tbuf) };
        if copied > 0 {
            Some(String::from_utf16_lossy(&tbuf[..copied as usize]))
        } else {
            None
        }
    } else {
        None
    };

    Some(SourceApp {
        display_name: exe_name.clone(),
        exe_name,
        window_title,
    })
}

static mut LISTENER_TX: Option<SyncSender<CapturedClipboardEvent>> = None;

unsafe extern "system" fn listener_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        if let Ok(Some(ev)) = read_live_clipboard() {
            if let Some(ref tx) = *std::ptr::addr_of!(LISTENER_TX) {
                // Non-blocking send on bounded channel (never stall message loop).
                let _ = tx.try_send(ev);
            }
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Runs an event-driven `HWND_MESSAGE` clipboard listener on the current thread.
pub fn run_clipboard_listener_loop(tx: SyncSender<CapturedClipboardEvent>) -> Result<(), String> {
    let class_name = w!("GLYPH_CLIPBOARD_LISTENER");
    let hinstance: HMODULE = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
    let wc = WNDCLASSW {
        lpfnWndProc: Some(listener_wndproc),
        hInstance: hinstance.into(),
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassW(&wc);
        LISTENER_TX = Some(tx);
    }

    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            class_name,
            w!("GLYPH Listener"),
            Default::default(),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            hinstance,
            None,
        )
    }
    .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

    if let Err(e) = unsafe { AddClipboardFormatListener(hwnd) } {
        unsafe {
            let _ = DestroyWindow(hwnd);
            LISTENER_TX = None;
        }
        return Err(format!("AddClipboardFormatListener failed: {e}"));
    }

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = RemoveClipboardFormatListener(hwnd);
        let _ = DestroyWindow(hwnd);
        LISTENER_TX = None;
    }
    Ok(())
}
