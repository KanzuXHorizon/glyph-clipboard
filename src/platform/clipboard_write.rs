use crate::platform::clipboard::mark_self_write_sequence;
use std::ptr;
use std::time::Duration;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

const CF_UNICODETEXT_ID: u32 = 13;
const CF_DIB_ID: u32 = 8;
const MAX_OPEN_RETRIES: u32 = 5;

fn open_clipboard_with_retry() -> Result<(), String> {
    for attempt in 0..MAX_OPEN_RETRIES {
        if unsafe { OpenClipboard(HWND::default()) }.is_ok() {
            return Ok(());
        }
        let backoff_ms = 5u64 * (1u64 << attempt.min(3));
        std::thread::sleep(Duration::from_millis(backoff_ms));
    }
    Err(format!("OpenClipboard busy after {MAX_OPEN_RETRIES} retries"))
}

/// Writes UTF-8 text to the Windows clipboard as `CF_UNICODETEXT` and records the
/// resulting sequence number so GLYPH does not re-capture its own write.
pub fn write_unicode_text_to_clipboard(text: &str) -> Result<u32, String> {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let byte_len = wide.len() * 2;

    open_clipboard_with_retry()?;

    let res = (|| -> Result<u32, String> {
        unsafe { EmptyClipboard() }.map_err(|e| format!("EmptyClipboard failed: {e}"))?;
        let hmem: HGLOBAL = unsafe { GlobalAlloc(GMEM_MOVEABLE, byte_len) }
            .map_err(|e| format!("GlobalAlloc failed: {e}"))?;
        let ptr = unsafe { GlobalLock(hmem) };
        if ptr.is_null() {
            unsafe {
                let _ = GlobalFree(hmem);
            }
            return Err("GlobalLock failed".into());
        }
        unsafe {
            ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr as *mut u8, byte_len);
            let _ = GlobalUnlock(hmem);
        }
        if unsafe { SetClipboardData(CF_UNICODETEXT_ID, HANDLE(hmem.0)) }.is_err() {
            unsafe {
                let _ = GlobalFree(hmem);
            }
            return Err("SetClipboardData failed".into());
        }
        let seq = unsafe { GetClipboardSequenceNumber() };
        mark_self_write_sequence(seq);
        Ok(seq)
    })();

    unsafe {
        let _ = CloseClipboard();
    }
    res
}

/// Writes raw `CF_DIB` bytes to the Windows clipboard and marks the sequence number
/// so GLYPH does not re-capture its own copy.
pub fn write_dib_to_clipboard(dib_bytes: &[u8]) -> Result<u32, String> {
    if dib_bytes.len() < 40 {
        return Err("invalid DIB payload".into());
    }
    open_clipboard_with_retry()?;

    let res = (|| -> Result<u32, String> {
        unsafe { EmptyClipboard() }.map_err(|e| format!("EmptyClipboard failed: {e}"))?;
        let hmem: HGLOBAL = unsafe { GlobalAlloc(GMEM_MOVEABLE, dib_bytes.len()) }
            .map_err(|e| format!("GlobalAlloc failed: {e}"))?;
        let ptr = unsafe { GlobalLock(hmem) };
        if ptr.is_null() {
            unsafe {
                let _ = GlobalFree(hmem);
            }
            return Err("GlobalLock failed".into());
        }
        unsafe {
            ptr::copy_nonoverlapping(dib_bytes.as_ptr(), ptr as *mut u8, dib_bytes.len());
            let _ = GlobalUnlock(hmem);
        }
        if unsafe { SetClipboardData(CF_DIB_ID, HANDLE(hmem.0)) }.is_err() {
            unsafe {
                let _ = GlobalFree(hmem);
            }
            return Err("SetClipboardData failed".into());
        }
        let seq = unsafe { GetClipboardSequenceNumber() };
        mark_self_write_sequence(seq);
        Ok(seq)
    })();

    unsafe {
        let _ = CloseClipboard();
    }
    res
}
