use crate::core::content_intel::CodeLanguage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Keyword,
    Function,
    TypeName,
    StringLit,
    Number,
    Comment,
    JsonKey,
    BoolNull,
    Operator,
    Plain,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxToken {
    pub kind: TokenKind,
    pub text: String,
}

/// Tokenizes a single line of code or JSON into colored spans.
/// Pure zero-dependency lexer; preserves all whitespace and punctuation verbatim.
pub fn tokenize_line(line: &str, lang: CodeLanguage) -> Vec<SyntaxToken> {
    if lang == CodeLanguage::Json {
        return tokenize_json_line(line);
    }

    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];

        // Line comments: // or # (Python/Bash/PowerShell) or -- (SQL)
        if (b == b'/' && bytes.get(i + 1) == Some(&b'/'))
            || (b == b'#' && matches!(lang, CodeLanguage::Python | CodeLanguage::Bash | CodeLanguage::PowerShell))
            || (b == b'-' && bytes.get(i + 1) == Some(&b'-') && lang == CodeLanguage::Sql)
        {
            out.push(SyntaxToken {
                kind: TokenKind::Comment,
                text: line[i..].to_string(),
            });
            break;
        }

        // String literal ("..." or '...')
        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push(SyntaxToken {
                kind: TokenKind::StringLit,
                text: line[start..i].to_string(),
            });
            continue;
        }

        // Number literal
        if b.is_ascii_digit() {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            out.push(SyntaxToken {
                kind: TokenKind::Number,
                text: line[start..i].to_string(),
            });
            continue;
        }

        // Identifier / keyword / type / function call
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &line[start..i];
            let next_non_ws = bytes[i..].iter().copied().find(|c| *c != b' ');
            let kind = if is_bool_or_null(ident) {
                TokenKind::BoolNull
            } else if is_keyword(ident, lang) {
                TokenKind::Keyword
            } else if next_non_ws == Some(b'(') {
                TokenKind::Function
            } else if ident.bytes().next().is_some_and(|c| c.is_ascii_uppercase()) {
                TokenKind::TypeName
            } else {
                TokenKind::Plain
            };
            out.push(SyntaxToken {
                kind,
                text: ident.to_string(),
            });
            continue;
        }

        // Operators
        if matches!(b, b'=' | b'-' | b'>' | b'<' | b'&' | b'|' | b'!' | b'+' | b'*' | b':' | b'?') {
            let start = i;
            i += 1;
            out.push(SyntaxToken {
                kind: TokenKind::Operator,
                text: line[start..i].to_string(),
            });
            continue;
        }

        // Single UTF-8 char fallback (whitespace, brackets, Vietnamese text, etc.)
        let ch_len = line[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push(SyntaxToken {
            kind: TokenKind::Plain,
            text: line[i..i + ch_len].to_string(),
        });
        i += ch_len;
    }

    out
}

fn tokenize_json_line(line: &str) -> Vec<SyntaxToken> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            let next_non_ws = bytes[i..].iter().copied().find(|c| *c != b' ');
            let kind = if next_non_ws == Some(b':') {
                TokenKind::JsonKey
            } else {
                TokenKind::StringLit
            };
            out.push(SyntaxToken {
                kind,
                text: line[start..i].to_string(),
            });
            continue;
        }
        if b == b'-' || b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < bytes.len() && matches!(bytes[i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-') {
                i += 1;
            }
            out.push(SyntaxToken {
                kind: TokenKind::Number,
                text: line[start..i].to_string(),
            });
            continue;
        }
        if b.is_ascii_alphabetic() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            let word = &line[start..i];
            let kind = if matches!(word, "true" | "false" | "null") {
                TokenKind::BoolNull
            } else {
                TokenKind::Plain
            };
            out.push(SyntaxToken {
                kind,
                text: word.to_string(),
            });
            continue;
        }
        let ch_len = line[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push(SyntaxToken {
            kind: TokenKind::Plain,
            text: line[i..i + ch_len].to_string(),
        });
        i += ch_len;
    }

    out
}

fn is_bool_or_null(ident: &str) -> bool {
    matches!(ident, "true" | "false" | "null" | "None" | "True" | "False" | "nil" | "undefined")
}

fn is_keyword(ident: &str, lang: CodeLanguage) -> bool {
    match lang {
        CodeLanguage::Rust => matches!(
            ident,
            "pub" | "fn" | "let" | "mut" | "const" | "struct" | "enum" | "impl" | "trait"
                | "use" | "mod" | "if" | "else" | "match" | "for" | "in" | "while" | "loop"
                | "return" | "async" | "await" | "where" | "type" | "ref" | "self" | "Self"
                | "move" | "unsafe" | "crate"
        ),
        CodeLanguage::Python => matches!(
            ident,
            "def" | "class" | "import" | "from" | "return" | "if" | "elif" | "else" | "for"
                | "in" | "while" | "try" | "except" | "with" | "as" | "pass" | "lambda" | "async"
                | "await" | "and" | "or" | "not" | "is"
        ),
        CodeLanguage::TypeScript | CodeLanguage::JavaScript => matches!(
            ident,
            "const" | "let" | "var" | "function" | "return" | "if" | "else" | "for" | "of"
                | "while" | "class" | "interface" | "type" | "import" | "export" | "from"
                | "async" | "await" | "new" | "try" | "catch"
        ),
        CodeLanguage::Sql => matches!(
            ident.to_ascii_uppercase().as_str(),
            "SELECT" | "FROM" | "WHERE" | "INSERT" | "INTO" | "VALUES" | "UPDATE" | "SET"
                | "DELETE" | "CREATE" | "TABLE" | "INDEX" | "JOIN" | "ON" | "AND" | "OR"
                | "ORDER" | "BY" | "LIMIT" | "GROUP"
        ),
        _ => matches!(ident, "if" | "else" | "for" | "while" | "return" | "function" | "def"),
    }
}
