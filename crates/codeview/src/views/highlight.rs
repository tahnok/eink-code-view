//! Syntax highlighting mapped onto grayscale.
//!
//! There is no color on e-ink, so syntect's color output is collapsed onto a
//! small set of gray levels plus bold and italic. Anything darker than the
//! surrounding text reads as emphasis; comments recede.

use std::sync::OnceLock;
use plato_core::color::Color;
use plato_core::font::Variant;
use syntect::parsing::{SyntaxSet, SyntaxReference, ParseState, ScopeStack};
use syntect::highlighting::ScopeSelectors;

/// How one run of characters should be drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Face {
    pub color: Color,
    pub variant: Variant,
}

impl Default for Face {
    fn default() -> Face {
        Face { color: plato_core::color::BLACK, variant: Variant::REGULAR }
    }
}

/// A styled slice of a line, as a character range so callers can align it to
/// the monospace grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub face: Face,
}

/// The grayscale roles a token can take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Plain,
    Keyword,
    Comment,
    StringLiteral,
    Literal,
    Type,
    Function,
    Punctuation,
}

impl Role {
    fn face(self) -> Face {
        use plato_core::color::{BLACK, GRAY03, GRAY05, GRAY07};
        match self {
            // Keywords carry the most weight; comments the least.
            Role::Keyword => Face { color: BLACK, variant: Variant::BOLD },
            Role::Comment => Face { color: GRAY07, variant: Variant::ITALIC },
            Role::StringLiteral => Face { color: GRAY05, variant: Variant::REGULAR },
            Role::Literal => Face { color: GRAY03, variant: Variant::REGULAR },
            Role::Type => Face { color: BLACK, variant: Variant::REGULAR },
            Role::Function => Face { color: GRAY03, variant: Variant::BOLD },
            Role::Punctuation => Face { color: GRAY05, variant: Variant::REGULAR },
            Role::Plain => Face::default(),
        }
    }
}

/// Maps a syntect scope to a role. Scopes are dotted and hierarchical, e.g.
/// `keyword.control.rust`, so matching on the leading components is enough.
fn role_for_scope(scope: &str) -> Role {
    // Most specific first: `string.comment` shouldn't read as a comment.
    if scope.starts_with("comment") {
        Role::Comment
    } else if scope.starts_with("string") || scope.starts_with("constant.character.escape") {
        Role::StringLiteral
    } else if scope.starts_with("keyword") || scope.starts_with("storage") {
        Role::Keyword
    } else if scope.starts_with("constant") || scope.starts_with("variable.other.constant") {
        Role::Literal
    } else if scope.starts_with("entity.name.function") || scope.starts_with("support.function")
              || scope.starts_with("meta.function-call") {
        Role::Function
    } else if scope.starts_with("entity.name") || scope.starts_with("support.type")
              || scope.starts_with("support.class") || scope.starts_with("storage.type") {
        Role::Type
    } else if scope.starts_with("punctuation") {
        Role::Punctuation
    } else {
        Role::Plain
    }
}

fn syntax_set() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

/// Highlights a whole file, one span list per line.
///
/// Highlighting is line-stateful — a string or block comment can span lines —
/// so the whole file is parsed in order. Returns `None` when the file's
/// extension has no known syntax, letting callers draw it as plain text.
pub struct Highlighter {
    syntax: &'static SyntaxReference,
    state: ParseState,
    stack: ScopeStack,
}

impl Highlighter {
    /// Picks a syntax from the file's path, by extension and then by name.
    pub fn for_path(path: &str) -> Option<Highlighter> {
        let set = syntax_set();
        let file_name = path.rsplit('/').next().unwrap_or(path);
        let extension = file_name.rsplit('.').next().unwrap_or("");

        let syntax = set.find_syntax_by_extension(extension)
            .or_else(|| set.find_syntax_by_extension(file_name))
            .or_else(|| set.find_syntax_by_name(file_name))?;

        Some(Highlighter {
            syntax,
            state: ParseState::new(syntax),
            stack: ScopeStack::new(),
        })
    }

    pub fn syntax_name(&self) -> &str {
        &self.syntax.name
    }

    /// Forgets multi-line state, so the next line is parsed on its own.
    /// Diffs need this: their lines are not contiguous.
    pub fn reset(&mut self) {
        self.state = ParseState::new(self.syntax);
        self.stack = ScopeStack::new();
    }

    /// Highlights the next line, advancing the parser state. Lines must be
    /// fed in order for multi-line constructs to be tracked correctly.
    ///
    /// `line` should not include its newline.
    pub fn highlight_line(&mut self, line: &str) -> Vec<Span> {
        // syntect's parser expects the trailing newline.
        let with_newline = format!("{}\n", line);
        let set = syntax_set();

        let Ok(operations) = self.state.parse_line(&with_newline, set) else {
            return Vec::new();
        };

        let mut spans: Vec<Span> = Vec::new();
        let mut cursor = 0usize;
        let mut byte_cursor = 0usize;
        // Never emit the newline we appended for the parser's benefit.
        let limit = line.len();

        for (offset, operation) in operations {
            let offset = offset.min(limit);
            // Emit the run before this scope change under the current stack.
            if offset > byte_cursor {
                push_span(&mut spans, &mut cursor, &with_newline[byte_cursor..offset],
                          self.current_face());
                byte_cursor = offset;
            }
            self.stack.apply(&operation).ok();
        }

        if byte_cursor < limit {
            push_span(&mut spans, &mut cursor, &with_newline[byte_cursor..limit],
                      self.current_face());
        }

        spans
    }

    fn current_face(&self) -> Face {
        let roles = self.stack.scopes.iter()
            .map(|scope| role_for_scope(&scope.build_string()));

        // Comments and strings are containers: the punctuation that opens
        // them belongs to them, so they outrank whatever sits innermost.
        let mut innermost = Role::Plain;
        for role in roles {
            match role {
                Role::Comment => return Role::Comment.face(),
                Role::StringLiteral => return Role::StringLiteral.face(),
                Role::Plain => (),
                other => innermost = other,
            }
        }
        innermost.face()
    }
}

fn push_span(spans: &mut Vec<Span>, cursor: &mut usize, text: &str, face: Face) {
    let length = text.chars().count();
    if length == 0 {
        return;
    }
    // Merge with the previous span when the face is unchanged, so the
    // renderer draws fewer runs.
    match spans.last_mut() {
        Some(last) if last.face == face && last.end == *cursor => {
            last.end += length;
        },
        _ => spans.push(Span { start: *cursor, end: *cursor + length, face }),
    }
    *cursor += length;
}

/// The face covering character `index`, for callers that walk a line
/// character by character.
pub fn face_at(spans: &[Span], index: usize) -> Face {
    spans.iter()
        .find(|span| index >= span.start && index < span.end)
        .map(|span| span.face)
        .unwrap_or_default()
}

/// Silences an unused-import warning while keeping the dependency explicit.
#[allow(dead_code)]
fn _assert_selectors_available(_: Option<ScopeSelectors>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_a_syntax_from_the_extension() {
        let rust = Highlighter::for_path("src/main.rs").expect("Rust is a known syntax");
        assert_eq!(rust.syntax_name(), "Rust");

        let python = Highlighter::for_path("scripts/build.py").expect("Python is a known syntax");
        assert_eq!(python.syntax_name(), "Python");
    }

    #[test]
    fn unknown_extensions_have_no_syntax() {
        assert!(Highlighter::for_path("data.zzzz").is_none());
    }

    #[test]
    fn spans_cover_the_whole_line_without_gaps() {
        let mut highlighter = Highlighter::for_path("a.rs").unwrap();
        let line = "let x = 42; // note";
        let spans = highlighter.highlight_line(line);

        assert!(!spans.is_empty());
        assert_eq!(spans[0].start, 0);
        assert_eq!(spans.last().unwrap().end, line.chars().count());
        for pair in spans.windows(2) {
            assert_eq!(pair[0].end, pair[1].start, "spans must be contiguous");
        }
    }

    #[test]
    fn keywords_and_comments_get_distinct_faces() {
        let mut highlighter = Highlighter::for_path("a.rs").unwrap();
        let line = "let x = 42; // note";
        let spans = highlighter.highlight_line(line);

        // `let` is a keyword: bold.
        assert_eq!(face_at(&spans, 0).variant, Variant::BOLD);
        // The comment is italic and lighter than the code.
        let comment_index = line.find("//").unwrap();
        let comment = face_at(&spans, comment_index);
        assert_eq!(comment.variant, Variant::ITALIC);
        assert_ne!(comment.color, plato_core::color::BLACK);
    }

    #[test]
    fn block_comments_carry_across_lines() {
        let mut highlighter = Highlighter::for_path("a.rs").unwrap();
        highlighter.highlight_line("/* opening");
        let spans = highlighter.highlight_line("still inside the comment");

        // The whole second line is still a comment.
        assert_eq!(face_at(&spans, 0).variant, Variant::ITALIC);
    }

    #[test]
    fn strings_are_distinguishable_from_plain_code() {
        let mut highlighter = Highlighter::for_path("a.rs").unwrap();
        let line = r#"let s = "hello";"#;
        let spans = highlighter.highlight_line(line);

        let quote = line.find('"').unwrap();
        assert_ne!(face_at(&spans, quote + 1), Face::default(),
                   "string contents should not use the plain face");
    }

    #[test]
    fn empty_lines_produce_no_spans() {
        let mut highlighter = Highlighter::for_path("a.rs").unwrap();
        assert!(highlighter.highlight_line("").is_empty());
    }

    #[test]
    fn multibyte_characters_are_counted_as_characters() {
        let mut highlighter = Highlighter::for_path("a.rs").unwrap();
        let line = r#"let s = "héllo wörld";"#;
        let spans = highlighter.highlight_line(line);
        // Character count, not byte count, so grid alignment holds.
        assert_eq!(spans.last().unwrap().end, line.chars().count());
    }
}
