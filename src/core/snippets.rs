use chrono::Local;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetTemplate {
    pub id: i64,
    pub alias: String,
    pub title: String,
    pub template: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpandedSnippet {
    pub text: String,
    /// Optional byte offset where the cursor should sit (if target app supports positioning).
    pub cursor_offset: Option<usize>,
}

/// Expands `{{date}}`, `{{time}}`, `{{clipboard}}`, and `{{cursor}}` markers.
pub fn expand_snippet(template: &str, clipboard_text: &str) -> ExpandedSnippet {
    let now = Local::now();
    let date = now.format("%Y-%m-%d").to_string();
    let time = now.format("%H:%M").to_string();

    let mut out = template
        .replace("{{date}}", &date)
        .replace("{{time}}", &time)
        .replace("{{clipboard}}", clipboard_text);

    let cursor_offset = if let Some(pos) = out.find("{{cursor}}") {
        out.replace_range(pos..pos + "{{cursor}}".len(), "");
        Some(pos)
    } else {
        None
    };

    ExpandedSnippet {
        text: out,
        cursor_offset,
    }
}

pub fn starter_snippets() -> Vec<SnippetTemplate> {
    vec![
        SnippetTemplate {
            id: 1,
            alias: ";date".into(),
            title: "Today's date".into(),
            template: "{{date}}".into(),
        },
        SnippetTemplate {
            id: 2,
            alias: ";now".into(),
            title: "Date and time".into(),
            template: "{{date}} {{time}}".into(),
        },
        SnippetTemplate {
            id: 3,
            alias: ";md".into(),
            title: "Markdown link from clipboard".into(),
            template: "[{{cursor}}]({{clipboard}})".into(),
        },
        SnippetTemplate {
            id: 4,
            alias: ";todo".into(),
            title: "Dated TODO note".into(),
            template: "TODO({{date}}): {{cursor}}".into(),
        },
    ]
}
