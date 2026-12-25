/// Opt-in Windows Run registry entry configuration.
/// Default is disabled. Tests and default startup MUST NOT modify the registry.
pub const RUN_KEY_PATH: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE_NAME: &str = "GLYPH";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutostartSpec {
    pub enabled: bool,
    pub exe_path: String,
}

impl AutostartSpec {
    pub fn command_value(&self) -> String {
        format!("\"{}\" --background", self.exe_path)
    }
}
