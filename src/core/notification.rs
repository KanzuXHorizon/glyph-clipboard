/// Latest-action-wins notification state machine with stale-timer rejection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveToast {
    pub generation: u64,
    pub message: String,
    pub is_error: bool,
    pub has_undo: bool,
}

#[derive(Debug, Clone, Default)]
pub struct NotificationManager {
    next_gen: u64,
    active: Option<ActiveToast>,
}

impl NotificationManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces any active toast and returns the new generation ID.
    /// Any previously scheduled timer with an older generation becomes stale.
    pub fn show(&mut self, message: impl Into<String>, is_error: bool, has_undo: bool) -> u64 {
        self.next_gen = self.next_gen.wrapping_add(1).max(1);
        let gen = self.next_gen;
        self.active = Some(ActiveToast {
            generation: gen,
            message: message.into(),
            is_error,
            has_undo,
        });
        gen
    }

    /// Expires the toast ONLY if `gen` matches the currently active toast.
    /// Returns `true` if a toast was dismissed, `false` if stale/ignored.
    pub fn expire(&mut self, gen: u64) -> bool {
        if let Some(ref toast) = self.active {
            if toast.generation == gen {
                self.active = None;
                return true;
            }
        }
        false
    }

    pub fn dismiss(&mut self) {
        self.active = None;
    }

    pub fn current(&self) -> Option<&ActiveToast> {
        self.active.as_ref()
    }
}
