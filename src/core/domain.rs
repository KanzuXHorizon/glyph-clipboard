use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ClipId(pub i64);

impl fmt::Display for ClipId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DedupHash(pub [u8; 32]);

/// Four retention and security classes for clipboard entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RetentionClass {
    /// Encrypted under History key; subject to configurable age/count/size expiry.
    History,
    /// Indefinite retention under History key, subject to explicit hard storage cap.
    Pinned,
    /// Separately encrypted under independent Vault key; excluded from normal search/preview/export.
    Vault,
    /// RAM-only with automatic TTL expiration; never persisted to disk.
    Ephemeral,
}

impl RetentionClass {
    pub fn as_str(self) -> &'static str {
        match self {
            RetentionClass::History => "history",
            RetentionClass::Pinned => "pinned",
            RetentionClass::Vault => "vault",
            RetentionClass::Ephemeral => "ephemeral",
        }
    }

    pub fn from_str_id(s: &str) -> Self {
        match s {
            "pinned" => RetentionClass::Pinned,
            "vault" => RetentionClass::Vault,
            "ephemeral" => RetentionClass::Ephemeral,
            _ => RetentionClass::History,
        }
    }
}

/// Simultaneous format representations preserved for a single clipboard copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormatKind {
    UnicodeText,
    Html,
    Rtf,
    ImagePng,
    ImageThumbnailPng,
    FileList,
}

impl FormatKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FormatKind::UnicodeText => "unicode",
            FormatKind::Html => "html",
            FormatKind::Rtf => "rtf",
            FormatKind::ImagePng => "image_png",
            FormatKind::ImageThumbnailPng => "image_thumb_png",
            FormatKind::FileList => "file_list",
        }
    }

    pub fn from_str_id(s: &str) -> Option<Self> {
        match s {
            "unicode" => Some(FormatKind::UnicodeText),
            "html" => Some(FormatKind::Html),
            "rtf" => Some(FormatKind::Rtf),
            "image_png" => Some(FormatKind::ImagePng),
            "image_thumb_png" => Some(FormatKind::ImageThumbnailPng),
            "file_list" => Some(FormatKind::FileList),
            _ => None,
        }
    }

    pub fn richness_rank(self) -> u8 {
        match self {
            FormatKind::FileList => 5,
            FormatKind::ImagePng => 4,
            FormatKind::Rtf => 3,
            FormatKind::Html => 2,
            FormatKind::UnicodeText => 1,
            FormatKind::ImageThumbnailPng => 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FormatVariantInput {
    pub kind: FormatKind,
    pub bytes: Vec<u8>,
    pub mime: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FormatVariantMeta {
    pub id: i64,
    pub kind: FormatKind,
    pub byte_len: u64,
    pub blob_rel_path: Option<String>,
    pub is_inline: bool,
    pub mime: Option<String>,
    pub format_hash: DedupHash,
}

/// Independent semantic classification (a hex color or URL is still text payload).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SemanticKind {
    PlainText,
    Url,
    Email,
    Color,
    Code,
    Json,
    Path,
    Image,
    Files,
    Unknown,
}

impl SemanticKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SemanticKind::PlainText => "text",
            SemanticKind::Url => "url",
            SemanticKind::Email => "email",
            SemanticKind::Color => "color",
            SemanticKind::Code => "code",
            SemanticKind::Json => "json",
            SemanticKind::Path => "path",
            SemanticKind::Image => "image",
            SemanticKind::Files => "files",
            SemanticKind::Unknown => "unknown",
        }
    }

    pub fn from_str_id(s: &str) -> Self {
        match s {
            "text" => SemanticKind::PlainText,
            "url" => SemanticKind::Url,
            "email" => SemanticKind::Email,
            "color" => SemanticKind::Color,
            "code" => SemanticKind::Code,
            "json" => SemanticKind::Json,
            "path" => SemanticKind::Path,
            "image" => SemanticKind::Image,
            "files" => SemanticKind::Files,
            _ => SemanticKind::Unknown,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SourceApp {
    pub exe_name: String,
    pub display_name: String,
    pub window_title: Option<String>, // always encrypted at rest if stored
}

#[derive(Debug, Clone)]
pub struct ClipItemMeta {
    pub id: ClipId,
    pub semantic_kind: SemanticKind,
    pub content_hash: DedupHash,
    pub copy_count: u32,
    pub primary_byte_len: u64,
    pub source_exe: Option<String>, // encrypted at rest
    pub source_title: Option<String>, // encrypted at rest
    pub created_at: i64,          // immutable unix epoch ms
    pub last_copied_at: i64,
    pub last_used_at: Option<i64>,
    pub pinned: bool,
    pub retention_class: RetentionClass,
    pub formats: Vec<FormatVariantMeta>,
}

/// Bounded command/event overflow policy for concurrency queues.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverflowPolicy {
    DropOldest,
    DropNewest,
    CoalesceLatest,
}

pub struct BoundedQueueConfig {
    pub capture_capacity: usize,
    pub db_command_capacity: usize,
    pub capture_overflow: OverflowPolicy,
    pub db_overflow: OverflowPolicy,
}

impl Default for BoundedQueueConfig {
    fn default() -> Self {
        Self {
            capture_capacity: 128,
            db_command_capacity: 256,
            capture_overflow: OverflowPolicy::DropOldest,
            db_overflow: OverflowPolicy::DropNewest,
        }
    }
}
