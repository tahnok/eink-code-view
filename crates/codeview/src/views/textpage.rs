//! Layout for paginated monospace text, shared by the file and diff views.
//!
//! Code is laid out on a fixed character grid: long lines wrap with a hanging
//! indent so wrapped continuations stay visually subordinate to real lines.

use plato_core::device::CURRENT_DEVICE;
use plato_core::font::{Fonts, font_from_style, Style, Family, Variant};
use plato_core::geom::Rectangle;
use plato_core::unit::scale_by_dpi;

/// Monospace sizes the reader can cycle through, in 26.6 fixed-point units
/// like core's `FONT_SIZES`. The default fits ~80 columns across the
/// Elipsa 2E's 1404 px width.
pub const CODE_FONT_SIZES: [u32; 5] = [288, 336, 384, 448, 512];
pub const DEFAULT_FONT_SIZE_INDEX: usize = 2;

const LINE_SPACING: f32 = 1.35;
const PADDING: f32 = 16.0;
/// Columns a wrapped continuation line is indented by.
const HANGING_INDENT: usize = 2;

pub fn code_style(size_index: usize) -> Style {
    Style::new(Family::Monospace, Variant::REGULAR,
               CODE_FONT_SIZES[size_index.min(CODE_FONT_SIZES.len() - 1)])
}

/// The character grid a rectangle affords at a given font size.
#[derive(Debug, Clone)]
pub struct CodeGrid {
    pub rect: Rectangle,
    /// Width of one character cell in pixels.
    pub char_width: i32,
    pub line_height: i32,
    pub columns: usize,
    pub rows: usize,
}

impl CodeGrid {
    pub fn new(rect: Rectangle, fonts: &mut Fonts, size_index: usize) -> CodeGrid {
        let dpi = CURRENT_DEVICE.dpi;
        let style = code_style(size_index);
        let font = font_from_style(fonts, &style, dpi);
        // Monospace: every character advances the same width.
        let char_width = font.plan("M", None, None).width.max(1);
        let line_height = (font.line_height() as f32 * LINE_SPACING) as i32;

        let padding = scale_by_dpi(PADDING, dpi) as i32;
        let usable_width = (rect.width() as i32 - 2 * padding).max(char_width);
        let usable_height = (rect.height() as i32 - 2 * padding).max(line_height);

        CodeGrid {
            rect,
            char_width,
            line_height,
            columns: (usable_width / char_width).max(1) as usize,
            rows: (usable_height / line_height).max(1) as usize,
        }
    }

    pub fn padding(&self) -> i32 {
        scale_by_dpi(PADDING, CURRENT_DEVICE.dpi) as i32
    }

    /// The y baseline of the n-th visual row on a page.
    pub fn baseline(&self, row: usize) -> i32 {
        self.rect.min.y + self.padding() + (row as i32 + 1) * self.line_height
    }

    pub fn x_for_column(&self, column: usize) -> i32 {
        self.rect.min.x + self.padding() + column as i32 * self.char_width
    }
}

/// One visual row: a slice of a logical line, after wrapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisualRow {
    /// Index of the logical line this row came from.
    pub line: usize,
    pub text: String,
    /// Column the text starts at, non-zero for wrapped continuations.
    pub indent: usize,
    /// False for the continuation rows of a wrapped line, so callers can skip
    /// repeating a line number or a change marker.
    pub is_first: bool,
    /// Where this row starts within its logical line, in characters, so
    /// callers can line it up with per-character data such as highlighting.
    pub char_offset: usize,
}

/// Wraps one logical line into visual rows. Returns a single empty row for an
/// empty line so blank lines still occupy space.
pub fn wrap_line(line: usize, text: &str, columns: usize) -> Vec<VisualRow> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return vec![VisualRow { line, text: String::new(), indent: 0, is_first: true,
                                char_offset: 0 }];
    }
    if chars.len() <= columns {
        return vec![VisualRow { line, text: text.to_string(), indent: 0, is_first: true,
                                char_offset: 0 }];
    }

    let mut rows = Vec::new();
    let mut start = 0;
    let mut is_first = true;

    while start < chars.len() {
        let indent = if is_first { 0 } else { HANGING_INDENT.min(columns.saturating_sub(1)) };
        let width = columns.saturating_sub(indent).max(1);
        let end = (start + width).min(chars.len());
        rows.push(VisualRow {
            line,
            text: chars[start..end].iter().collect(),
            indent,
            is_first,
            char_offset: start,
        });
        start = end;
        is_first = false;
    }

    rows
}

/// Splits already-wrapped rows into pages of `rows_per_page`.
pub fn paginate(rows: &[VisualRow], rows_per_page: usize) -> Vec<std::ops::Range<usize>> {
    paginate_len(rows.len(), rows_per_page)
}

/// Splits `count` rows into pages of `rows_per_page`, for callers that
/// track their own row type.
pub fn paginate_len(count: usize, rows_per_page: usize) -> Vec<std::ops::Range<usize>> {
    if count == 0 {
        return vec![0..0];
    }
    let rows_per_page = rows_per_page.max(1);
    (0..count)
        .step_by(rows_per_page)
        .map(|start| start..(start + rows_per_page).min(count))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_lines_are_not_wrapped() {
        let rows = wrap_line(0, "fn main() {}", 40);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].text, "fn main() {}");
        assert_eq!(rows[0].indent, 0);
        assert!(rows[0].is_first);
    }

    #[test]
    fn empty_lines_keep_one_row() {
        let rows = wrap_line(3, "", 40);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].text.is_empty());
        assert_eq!(rows[0].line, 3);
    }

    #[test]
    fn long_lines_wrap_with_a_hanging_indent() {
        let text: String = std::iter::repeat('x').take(100).collect();
        let rows = wrap_line(7, &text, 40);

        assert!(rows.len() > 1);
        assert_eq!(rows[0].indent, 0);
        assert!(rows[0].is_first);
        // Continuations are indented and marked.
        assert!(rows[1..].iter().all(|r| r.indent == HANGING_INDENT && !r.is_first));
        // Every row belongs to the same logical line.
        assert!(rows.iter().all(|r| r.line == 7));

        // No character is lost or duplicated.
        let joined: String = rows.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(joined, text);

        // Offsets point at where each row starts in the logical line.
        let mut expected = 0;
        for row in &rows {
            assert_eq!(row.char_offset, expected);
            expected += row.text.chars().count();
        }
    }

    #[test]
    fn wrapping_respects_the_narrowed_width_of_continuations() {
        let text: String = std::iter::repeat('y').take(30).collect();
        let rows = wrap_line(0, &text, 10);
        assert_eq!(rows[0].text.chars().count(), 10);
        // Continuations lose HANGING_INDENT columns to the indent.
        assert_eq!(rows[1].text.chars().count(), 8);
    }

    #[test]
    fn wrapping_handles_multibyte_characters() {
        let text = "héllo wörld ünicode";
        let rows = wrap_line(0, text, 6);
        let joined: String = rows.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(joined, text);
    }

    #[test]
    fn pagination_covers_every_row_exactly_once() {
        let rows: Vec<VisualRow> = (0..25).map(|i| VisualRow {
            line: i, text: String::new(), indent: 0, is_first: true, char_offset: 0,
        }).collect();

        let pages = paginate(&rows, 10);
        assert_eq!(pages.len(), 3);
        assert_eq!(pages[0], 0..10);
        assert_eq!(pages[2], 20..25);

        let covered: usize = pages.iter().map(|p| p.len()).sum();
        assert_eq!(covered, rows.len());
    }

    #[test]
    fn empty_content_still_has_one_page() {
        assert_eq!(paginate(&[], 10), vec![0..0]);
    }
}
