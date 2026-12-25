use std::fs;
use std::path::Path;

pub const SETTINGS_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphSettings {
    pub version: u32,
    // General
    pub autostart_enabled: bool,
    pub minimize_to_tray: bool,
    // Appearance
    pub theme_mode: String, // "system" | "dark" | "light" | "high_contrast"
    pub density: String,    // "compact" | "comfortable"
    pub reduced_motion: bool,
    // Shortcuts
    pub primary_hotkey: String,
    pub fallback_hotkey: String,
    pub persistent_takeover_enabled: bool, // strictly opt-in; default false
    // History & Privacy
    pub monitoring_enabled: bool,
    pub secret_detection_enabled: bool,
    pub respect_os_exclusions: bool,
    pub auto_clear_sensitive_seconds: u64,
    pub retention_days: u32,
    pub max_unpinned_items: usize,
    pub excluded_apps: Vec<String>,
    // Vault
    pub vault_auto_lock_seconds: u64,
    pub hide_private_previews: bool,
    // Sorting & Preview Workspace
    pub history_sort_mode: String, // "recently_copied" | "recently_used" | "oldest_first" | "manual" | "content_type"
    pub pinned_sort_mode: String,
    pub preview_mode: String,      // "separate_window" | "embedded"
    pub preview_x: Option<i32>,
    pub preview_y: Option<i32>,
    pub preview_w: u32,
    pub preview_h: u32,
    pub preview_always_on_top: bool,
    pub view_layout: String, // "list" | "grid"
}

impl Default for GlyphSettings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            autostart_enabled: false,
            minimize_to_tray: true,
            theme_mode: "system".into(),
            density: "compact".into(),
            reduced_motion: false,
            primary_hotkey: "Win+V".into(),
            fallback_hotkey: "Ctrl+Shift+V".into(),
            persistent_takeover_enabled: false,
            monitoring_enabled: true,
            secret_detection_enabled: true,
            respect_os_exclusions: true,
            auto_clear_sensitive_seconds: 30,
            retention_days: 90,
            max_unpinned_items: 10_000,
            excluded_apps: Vec::new(),
            vault_auto_lock_seconds: 300,
            hide_private_previews: true,
            history_sort_mode: "recently_copied".into(),
            pinned_sort_mode: "manual".into(),
            preview_mode: "separate_window".into(),
            preview_x: None,
            preview_y: None,
            preview_w: 800,
            preview_h: 600,
            preview_always_on_top: false,
            view_layout: "list".into(),
        }
    }
}

impl GlyphSettings {
    pub fn sanitized(mut self) -> Self {
        self.version = SETTINGS_VERSION;
        if !matches!(
            self.theme_mode.as_str(),
            "system" | "dark" | "light" | "high_contrast"
        ) {
            self.theme_mode = "system".into();
        }
        if !matches!(self.density.as_str(), "compact" | "comfortable") {
            self.density = "compact".into();
        }
        if !matches!(
            self.history_sort_mode.as_str(),
            "recently_copied" | "recently_used" | "oldest_first" | "manual" | "content_type"
        ) {
            self.history_sort_mode = "recently_copied".into();
        }
        if !matches!(
            self.pinned_sort_mode.as_str(),
            "recently_copied" | "recently_used" | "oldest_first" | "manual" | "content_type"
        ) {
            self.pinned_sort_mode = "manual".into();
        }
        if !matches!(self.preview_mode.as_str(), "separate_window" | "embedded") {
            self.preview_mode = "separate_window".into();
        }
        if !matches!(self.view_layout.as_str(), "list" | "grid") {
            self.view_layout = "list".into();
        }
        self.preview_w = self.preview_w.clamp(420, 3840);
        self.preview_h = self.preview_h.clamp(320, 2160);
        self.retention_days = self.retention_days.clamp(1, 3650);
        self.max_unpinned_items = self.max_unpinned_items.clamp(100, 100_000);
        self.vault_auto_lock_seconds = self.vault_auto_lock_seconds.clamp(15, 86_400);
        self.auto_clear_sensitive_seconds = self.auto_clear_sensitive_seconds.clamp(0, 3600);
        self
    }

    pub fn serialize(&self) -> String {
        let excluded = self.excluded_apps.join(",");
        format!(
            "version={}\n\
             autostart_enabled={}\n\
             minimize_to_tray={}\n\
             theme_mode={}\n\
             density={}\n\
             reduced_motion={}\n\
             primary_hotkey={}\n\
             fallback_hotkey={}\n\
             persistent_takeover_enabled={}\n\
             monitoring_enabled={}\n\
             secret_detection_enabled={}\n\
             respect_os_exclusions={}\n\
             auto_clear_sensitive_seconds={}\n\
             retention_days={}\n\
             max_unpinned_items={}\n\
             excluded_apps={}\n\
             vault_auto_lock_seconds={}\n\
             hide_private_previews={}\n\
             history_sort_mode={}\n\
             pinned_sort_mode={}\n\
             preview_mode={}\n\
             preview_x={}\n\
             preview_y={}\n\
             preview_w={}\n\
             preview_h={}\n\
             preview_always_on_top={}\n\
             view_layout={}\n",
            self.version,
            self.autostart_enabled,
            self.minimize_to_tray,
            self.theme_mode,
            self.density,
            self.reduced_motion,
            self.primary_hotkey,
            self.fallback_hotkey,
            self.persistent_takeover_enabled,
            self.monitoring_enabled,
            self.secret_detection_enabled,
            self.respect_os_exclusions,
            self.auto_clear_sensitive_seconds,
            self.retention_days,
            self.max_unpinned_items,
            excluded,
            self.vault_auto_lock_seconds,
            self.hide_private_previews,
            self.history_sort_mode,
            self.pinned_sort_mode,
            self.preview_mode,
            self.preview_x.map(|v| v.to_string()).unwrap_or_default(),
            self.preview_y.map(|v| v.to_string()).unwrap_or_default(),
            self.preview_w,
            self.preview_h,
            self.preview_always_on_top,
            self.view_layout,
        )
    }

    pub fn deserialize(raw: &str) -> Result<Self, String> {
        let mut s = Self::default();
        let mut saw_version = false;
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some((k, v)) = trimmed.split_once('=') else {
                return Err(format!("invalid settings line: {trimmed}"));
            };
            match k {
                "version" => {
                    s.version = v.parse().map_err(|_| "bad version")?;
                    saw_version = true;
                }
                "autostart_enabled" => s.autostart_enabled = parse_bool(v)?,
                "minimize_to_tray" => s.minimize_to_tray = parse_bool(v)?,
                "theme_mode" => s.theme_mode = v.to_string(),
                "density" => s.density = v.to_string(),
                "reduced_motion" => s.reduced_motion = parse_bool(v)?,
                "primary_hotkey" => s.primary_hotkey = v.to_string(),
                "fallback_hotkey" => s.fallback_hotkey = v.to_string(),
                "persistent_takeover_enabled" => s.persistent_takeover_enabled = parse_bool(v)?,
                "monitoring_enabled" => s.monitoring_enabled = parse_bool(v)?,
                "secret_detection_enabled" => s.secret_detection_enabled = parse_bool(v)?,
                "respect_os_exclusions" => s.respect_os_exclusions = parse_bool(v)?,
                "auto_clear_sensitive_seconds" => {
                    s.auto_clear_sensitive_seconds = v.parse().map_err(|_| "bad u64")?
                }
                "retention_days" => s.retention_days = v.parse().map_err(|_| "bad u32")?,
                "max_unpinned_items" => {
                    s.max_unpinned_items = v.parse().map_err(|_| "bad usize")?
                }
                "excluded_apps" => {
                    s.excluded_apps = if v.is_empty() {
                        Vec::new()
                    } else {
                        v.split(',').map(|x| x.trim().to_string()).collect()
                    }
                }
                "vault_auto_lock_seconds" => {
                    s.vault_auto_lock_seconds = v.parse().map_err(|_| "bad u64")?
                }
                "hide_private_previews" => s.hide_private_previews = parse_bool(v)?,
                "history_sort_mode" => s.history_sort_mode = v.to_string(),
                "pinned_sort_mode" => s.pinned_sort_mode = v.to_string(),
                "preview_mode" => s.preview_mode = v.to_string(),
                "preview_x" => s.preview_x = if v.is_empty() { None } else { v.parse().ok() },
                "preview_y" => s.preview_y = if v.is_empty() { None } else { v.parse().ok() },
                "preview_w" => s.preview_w = v.parse().map_err(|_| "bad u32")?,
                "preview_h" => s.preview_h = v.parse().map_err(|_| "bad u32")?,
                "preview_always_on_top" => s.preview_always_on_top = parse_bool(v)?,
                "view_layout" => s.view_layout = v.to_string(),
                _ => {}
            }
        }
        if !saw_version {
            return Err("missing settings version".into());
        }
        Ok(s.sanitized())
    }

    pub fn save_atomic(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, self.clone().sanitized().serialize())?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Loads settings; returns safe defaults on missing/corrupt config without crashing.
    pub fn load_or_default(path: &Path) -> (Self, bool) {
        match fs::read_to_string(path) {
            Ok(raw) => match Self::deserialize(&raw) {
                Ok(s) => (s, false),
                Err(_) => (Self::default(), true),
            },
            Err(_) => (Self::default(), false),
        }
    }
}

fn parse_bool(v: &str) -> Result<bool, String> {
    match v {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(format!("invalid bool: {v}")),
    }
}
