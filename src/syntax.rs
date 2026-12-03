use crate::paint::{mono, CYAN, GREEN, MUTED};
use eframe::egui::{text::LayoutJob, Color32, TextFormat};
use std::path::Path;

pub const ROW_HEIGHT: f32 = 16.;
const KEYWORD: Color32 = Color32::from_rgb(103, 155, 209);
const STRING: Color32 = Color32::from_rgb(197, 148, 124);
const BRACKETS: [Color32; 3] = [
    Color32::from_rgb(249, 217, 73),
    Color32::from_rgb(204, 118, 209),
    Color32::from_rgb(54, 156, 249),
];

#[derive(Clone, Copy)]
pub struct Language {
    code: bool,
    rust: bool,
    hash_comments: bool,
    slash_comments: bool,
    markup: bool,
    templates: bool,
}

impl Language {
    pub fn for_path(path: &Path) -> Self {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let hash_comments = matches!(
            ext.as_str(),
            "py" | "rb" | "sh" | "bash" | "zsh" | "yml" | "yaml" | "toml" | "pl" | "r" | "ini"
        ) || matches!(
            path.file_name().and_then(|s| s.to_str()),
            Some("Dockerfile" | "Makefile")
        );
        let markup = matches!(
            ext.as_str(),
            "html" | "htm" | "xml" | "svg" | "vue" | "svelte" | "jsx" | "tsx"
        );
        let templates = matches!(
            ext.as_str(),
            "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "vue" | "svelte"
        );
        let code = hash_comments
            || markup
            || templates
            || matches!(
                ext.as_str(),
                "rs" | "c"
                    | "h"
                    | "cc"
                    | "cpp"
                    | "cxx"
                    | "hpp"
                    | "cs"
                    | "swift"
                    | "java"
                    | "kt"
                    | "kts"
                    | "go"
                    | "dart"
                    | "php"
                    | "scala"
                    | "css"
                    | "scss"
                    | "less"
                    | "json"
                    | "jsonc"
                    | "sql"
                    | "lua"
            );
        Self {
            code,
            rust: ext == "rs",
            hash_comments,
            slash_comments: code && !hash_comments,
            markup,
            templates,
        }
    }

    pub fn layout(self, text: &str) -> LayoutJob {
        let mut job = LayoutJob::default();
        let mut lexer = Lexer::default();
        for line in text.split_inclusive('\n') {
            lexer.line(&mut job, self, line);
        }
        if text.is_empty() {
            append(&mut job, "", Color32::WHITE);
        }
        job
    }

    pub fn lines(self, text: &str) -> impl Iterator<Item = LayoutJob> + '_ {
        let mut lexer = Lexer::default();
        text.split_inclusive('\n').map(move |line| {
            let mut job = LayoutJob::default();
            lexer.line(&mut job, self, line.trim_end_matches(['\r', '\n']));
            job
        })
    }

    fn lifetime(self, text: &str) -> Option<usize> {
        if !self.rust {
            return None;
        }
        let name = text.strip_prefix('\'')?;
        let end = name
            .find(|c: char| !c.is_alphanumeric() && c != '_')
            .unwrap_or(name.len());
        (end > 0 && !name[end..].starts_with('\'')).then_some(1 + end)
    }
}

fn append(job: &mut LayoutJob, text: &str, color: Color32) {
    if let Some(last) = job.sections.last_mut().filter(|s| s.format.color == color) {
        job.text.push_str(text);
        last.byte_range.end = job.text.len();
    } else {
        job.append(
            text,
            0.,
            TextFormat {
                font_id: mono(12.),
                color,
                line_height: Some(ROW_HEIGHT),
                ..Default::default()
            },
        );
    }
}

#[derive(Default)]
struct Lexer {
    comment_end: Option<&'static str>,
    quote: Option<char>,
    depth: usize,
    template_expressions: Vec<usize>,
}

impl Lexer {
    fn line(&mut self, job: &mut LayoutJob, lang: Language, mut s: &str) {
        if !lang.code || s.is_empty() {
            append(job, s, Color32::WHITE);
            return;
        }
        while !s.is_empty() {
            let c = s.chars().next().unwrap();
            let (len, color) = if let Some(end) = self.comment_end {
                let len = if let Some(at) = s.find(end) {
                    self.comment_end = None;
                    at + end.len()
                } else {
                    s.len()
                };
                (len, MUTED)
            } else if let Some(quote) = self.quote {
                let mut len = s.len();
                let mut escaped = false;
                for (at, ch) in s.char_indices() {
                    if escaped {
                        escaped = false;
                    } else if ch == '\\' {
                        escaped = true;
                    } else if ch == quote {
                        self.quote = None;
                        len = at + ch.len_utf8();
                        break;
                    } else if quote == '`' && s[at..].starts_with("${") {
                        self.quote = None;
                        self.template_expressions.push(self.depth);
                        len = at + 1;
                        break;
                    }
                }
                (len, STRING)
            } else if lang.slash_comments && s.starts_with("//") || lang.hash_comments && c == '#' {
                (s.len(), MUTED)
            } else if lang.slash_comments && s.starts_with("/*") {
                self.comment_end = Some("*/");
                (2, MUTED)
            } else if lang.markup && s.starts_with("<!--") {
                self.comment_end = Some("-->");
                (4, MUTED)
            } else if let Some(len) = lang.lifetime(s) {
                (len, KEYWORD)
            } else if matches!(c, '\'' | '"') || lang.templates && c == '`' {
                self.quote = Some(c);
                (1, STRING)
            } else if matches!(c, '{' | '(' | '[') {
                let color = BRACKETS[self.depth % BRACKETS.len()];
                self.depth += 1;
                (1, color)
            } else if matches!(c, '}' | ')' | ']') {
                self.depth = self.depth.saturating_sub(1);
                if c == '}' && self.template_expressions.last() == Some(&self.depth) {
                    self.template_expressions.pop();
                    self.quote = Some('`');
                }
                (1, BRACKETS[self.depth % BRACKETS.len()])
            } else if c.is_alphanumeric() || c == '_' {
                let len = s
                    .find(|ch: char| !ch.is_alphanumeric() && ch != '_')
                    .unwrap_or(s.len());
                let word = &s[..len];
                let color = match word {
                    _ if c.is_ascii_digit() => GREEN,
                    "as" | "async" | "await" | "break" | "case" | "catch" | "class" | "const"
                    | "continue" | "def" | "do" | "else" | "enum" | "export" | "extends"
                    | "false" | "fn" | "for" | "from" | "func" | "function" | "if" | "impl"
                    | "import" | "in" | "interface" | "let" | "match" | "mod" | "mut" | "new"
                    | "None" | "null" | "package" | "pub" | "public" | "return" | "self"
                    | "static" | "struct" | "switch" | "this" | "throw" | "trait" | "true"
                    | "try" | "type" | "undefined" | "use" | "var" | "void" | "while" | "yield" => {
                        KEYWORD
                    }
                    _ if lang.markup && s[len..].trim_start().starts_with('=') => KEYWORD,
                    _ if c.is_uppercase() => CYAN,
                    _ => Color32::WHITE,
                };
                (len, color)
            } else {
                (c.len_utf8(), Color32::WHITE)
            };
            append(job, &s[..len], color);
            s = &s[len..];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format_at<'a>(job: &'a LayoutJob, needle: &str) -> &'a TextFormat {
        let index = job.text.find(needle).unwrap();
        &job.sections
            .iter()
            .find(|part| part.byte_range.contains(&index))
            .unwrap()
            .format
    }

    #[test]
    fn jsx_attributes_strings_templates_and_comments_keep_their_colors() {
        let source = "const title = `Track ${state.name}`; /*\n comment */\n<button\n type=\"button\">{title}</button>";
        let lang = Language::for_path(Path::new("Playlist.tsx"));
        let job = lang.layout(source);
        assert_eq!(job.text, source);
        for (word, color) in [
            ("const", KEYWORD),
            ("Track", STRING),
            ("state", Color32::WHITE),
            ("name", Color32::WHITE),
            ("comment", MUTED),
            ("button", Color32::WHITE),
            ("type", KEYWORD),
            ("\"button\"", STRING),
        ] {
            assert_eq!(format_at(&job, word).color, color, "{word}");
        }
        assert!(!format_at(&job, "comment").italics);
        assert_eq!(
            lang.lines(source).nth(1).unwrap().sections[0].format.color,
            MUTED
        );
    }

    #[test]
    fn typescript_uses_the_same_colors_in_file_and_diff_views() {
        let source = "async function connect(write: boolean = false) {\n    busy.value = true;\n    error.value = '';\n    return retry(3);\n}";
        let lang = Language::for_path(Path::new("connect.ts"));
        let whole = lang.layout(source);
        assert_eq!(whole.text, source);
        for (row, expected) in lang.lines(source).zip([
            &[
                ("async", KEYWORD),
                ("connect", Color32::WHITE),
                ("boolean", Color32::WHITE),
                ("false", KEYWORD),
            ][..],
            &[
                ("busy", Color32::WHITE),
                ("value", Color32::WHITE),
                ("true", KEYWORD),
            ],
            &[
                ("error", Color32::WHITE),
                ("value", Color32::WHITE),
                ("''", STRING),
            ],
            &[("return", KEYWORD), ("retry", Color32::WHITE), ("3", GREEN)],
            &[("}", BRACKETS[0])],
        ]) {
            for &(token, color) in expected {
                assert_eq!(format_at(&row, token).color, color, "{token}");
                assert_eq!(format_at(&whole, token).color, color, "{token}");
            }
        }
    }
}
