use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;

/// Enforces a single running instance of GLYPH per Windows session.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    /// Returns `Ok(Some(guard))` for the primary instance, `Ok(None)` if already running.
    pub fn acquire() -> Result<Option<Self>, String> {
        let handle = unsafe { CreateMutexW(None, false, w!("Local\\GLYPH_SINGLE_INSTANCE_V1")) }
            .map_err(|e| format!("CreateMutexW failed: {e}"))?;
        let last = unsafe { GetLastError() };
        if last == ERROR_ALREADY_EXISTS {
            unsafe {
                let _ = CloseHandle(handle);
            }
            return Ok(None);
        }
        Ok(Some(Self { handle }))
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}
