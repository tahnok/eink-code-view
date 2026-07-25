//! The diff viewer, in unified and side-by-side modes.
//!
//! There is no color on e-ink, so added and removed lines are distinguished
//! by a gutter sign *and* a background shade, which stays legible under the
//! 16-level grayscale panel.

use plato_core::device::CURRENT_DEVICE;
use plato_core::font::{Fonts, font_from_style};
use plato_core::geom::{Rectangle, CycleDir, Dir};
use plato_core::view::{View, Event, Hub, Bus, Id, ID_FEEDER, RenderQueue, RenderData};
use plato_core::framebuffer::{Framebuffer, UpdateMode};
use plato_core::color::{BLACK, WHITE, GRAY07, GRAY12, GRAY14};
use plato_core::gesture::GestureEvent;
use plato_core::context::Context;
use plato_core::{pt, rect};

use crate::git::{FileDiff, DiffLine, LineKind};
use crate::git::diff::side_by_side_rows;
use super::bars::{self, boxed};
use super::file::draw_code_text;
use super::highlight::{Highlighter, Span};
use super::textpage::{CodeGrid, code_style, wrap_line, DEFAULT_FONT_SIZE_INDEX, CODE_FONT_SIZES};

/// Columns left blank at the end of each side-by-side column.
const COLUMN_GAP: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffMode {
    Unified,
    SideBySide,
}

impl DiffMode {
    fn toggled(self) -> DiffMode {
        match self {
            DiffMode::Unified => DiffMode::SideBySide,
            DiffMode::SideBySide => DiffMode::Unified,
        }
    }

    fn label(self) -> &'static str {
        match self {
            DiffMode::Unified => "unified",
            DiffMode::SideBySide => "side by side",
        }
    }
}

/// A row ready to draw: either a hunk header or a line of one or two columns.
#[derive(Debug, Clone)]
enum Row {
    Header(String),
    /// Unified: one line across the full width.
    Single(Cell),
    /// Side by side: the old line on the left, the new one on the right.
    Pair {
        left: Option<Cell>,
        right: Option<Cell>,
    },
}

#[derive(Debug, Clone)]
struct Cell {
    kind: LineKind,
    number: Option<u32>,
    text: String,
    indent: usize,
    is_first: bool,
    /// Where this cell starts within its logical line, for highlighting.
    char_offset: usize,
    /// Highlight spans of the whole logical line this cell came from.
    spans: Vec<Span>,
}

pub struct DiffView {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    repo: String,
    diff: FileDiff,
    mode: DiffMode,
    size_index: usize,
    rows: Vec<Row>,
    pages: Vec<std::ops::Range<usize>>,
    page: usize,
    /// Columns of the line-number gutter.
    gutter: usize,
}

impl DiffView {
    pub fn new(rect: Rectangle, repo: String, diff: FileDiff,
               rq: &mut RenderQueue, context: &mut Context) -> DiffView {
        let id = ID_FEEDER.next();
        let (top_rect, _, _) = bars::split(rect);
        let children = vec![boxed(bars::back_icon(top_rect))];

        rq.add(RenderData::new(id, rect, UpdateMode::Full));

        let mut view = DiffView {
            id,
            rect,
            children,
            repo,
            diff,
            mode: DiffMode::Unified,
            size_index: DEFAULT_FONT_SIZE_INDEX,
            rows: Vec::new(),
            pages: vec![0..0],
            page: 0,
            gutter: 1,
        };
        view.relayout(&mut context.fonts);
        view
    }

    /// The widest line number in the diff decides the gutter width.
    fn compute_gutter(&self) -> usize {
        let widest = self.diff.hunks.iter()
            .flat_map(|h| h.lines.iter())
            .filter_map(|l| l.new_number.or(l.old_number))
            .max()
            .unwrap_or(1);
        widest.to_string().len() + 1
    }

    fn relayout(&mut self, fonts: &mut Fonts) {
        let (_, content, _) = bars::split(self.rect);
        let grid = CodeGrid::new(content, fonts, self.size_index);
        self.gutter = self.compute_gutter();

        // Built once per layout: finding a syntax scans the syntax set, which
        // is far too costly to repeat per line.
        let mut highlighter = Highlighter::for_path(&self.diff.path);

        self.rows = match self.mode {
            DiffMode::Unified => self.unified_rows(grid.columns, &mut highlighter),
            DiffMode::SideBySide => self.side_by_side_rows(grid.columns, &mut highlighter),
        };

        self.pages = super::textpage::paginate_len(self.rows.len(), grid.rows);
        self.page = self.page.min(self.pages.len() - 1);
    }

    /// Unified: sign column, line number, then the text.
    fn unified_rows(&self, columns: usize, highlighter: &mut Option<Highlighter>) -> Vec<Row> {
        // One column for the +/- sign, plus the number gutter.
        let text_columns = columns.saturating_sub(self.gutter + 2).max(1);
        let mut rows = Vec::new();

        for hunk in &self.diff.hunks {
            rows.push(Row::Header(hunk.header()));
            for line in &hunk.lines {
                let number = line.new_number.or(line.old_number);
                let spans = spans_for(highlighter, &line.text);
                for wrapped in wrap_line(0, &line.text, text_columns) {
                    rows.push(Row::Single(Cell {
                        kind: line.kind,
                        number,
                        text: wrapped.text,
                        indent: wrapped.indent,
                        is_first: wrapped.is_first,
                        char_offset: wrapped.char_offset,
                        spans: spans.clone(),
                    }));
                }
            }
        }

        rows
    }

    /// Side by side: two independent columns, wrapped within their own width.
    fn side_by_side_rows(&self, columns: usize, highlighter: &mut Option<Highlighter>) -> Vec<Row> {
        let column_width = columns / 2;
        // Leave a gap so neither column's text touches the divider or the
        // screen edge.
        let text_columns = column_width.saturating_sub(self.gutter + 2 + COLUMN_GAP).max(1);
        let mut rows = Vec::new();

        for hunk in &self.diff.hunks {
            rows.push(Row::Header(hunk.header()));
            for (left, right) in side_by_side_rows(hunk) {
                let left_rows = self.cells(left.as_ref(), text_columns, true, highlighter);
                let right_rows = self.cells(right.as_ref(), text_columns, false, highlighter);
                // A wrapped line on one side must not shift the other; pad
                // the shorter side with blanks so the two stay aligned.
                for index in 0..left_rows.len().max(right_rows.len()) {
                    rows.push(Row::Pair {
                        left: left_rows.get(index).cloned(),
                        right: right_rows.get(index).cloned(),
                    });
                }
            }
        }

        rows
    }

    fn turn(&mut self, dir: CycleDir, rq: &mut RenderQueue) -> bool {
        let page = bars::turn_page(self.page, self.pages.len(), dir);
        if page != self.page {
            self.page = page;
            rq.add(RenderData::new(self.id, self.rect, UpdateMode::Partial));
        }
        true
    }

    fn toggle_mode(&mut self, rq: &mut RenderQueue, context: &mut Context) -> bool {
        self.mode = self.mode.toggled();
        // Landing back at the top avoids a confusing jump: the two modes
        // don't paginate the same way.
        self.page = 0;
        self.relayout(&mut context.fonts);
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Full));
        true
    }

    fn change_font_size(&mut self, larger: bool, rq: &mut RenderQueue,
                        context: &mut Context) -> bool {
        let next = if larger {
            (self.size_index + 1).min(CODE_FONT_SIZES.len() - 1)
        } else {
            self.size_index.saturating_sub(1)
        };
        if next != self.size_index {
            self.size_index = next;
            self.relayout(&mut context.fonts);
            rq.add(RenderData::new(self.id, self.rect, UpdateMode::Full));
        }
        true
    }

    /// Wraps one side of a side-by-side row into cells.
    fn cells(&self, line: Option<&DiffLine>, text_columns: usize, is_left: bool,
             highlighter: &mut Option<Highlighter>) -> Vec<Cell> {
        let Some(line) = line else { return Vec::new() };
        let number = if is_left { line.old_number } else { line.new_number };
        let spans = spans_for(highlighter, &line.text);
        wrap_line(0, &line.text, text_columns).into_iter().map(|wrapped| Cell {
            kind: line.kind,
            number,
            text: wrapped.text,
            indent: wrapped.indent,
            is_first: wrapped.is_first,
            char_offset: wrapped.char_offset,
            spans: spans.clone(),
        }).collect()
    }

    fn draw_cell(&self, fb: &mut dyn Framebuffer, fonts: &mut Fonts, grid: &CodeGrid,
                 cell: &Cell, baseline: i32, column_offset: usize, width_columns: usize) {
        let dpi = CURRENT_DEVICE.dpi;
        let style = code_style(self.size_index);

        // Shade the whole cell so the change is visible at a glance.
        if let Some(background) = background_of(cell.kind) {
            let top = baseline - grid.line_height + grid.line_height / 5;
            let rect = rect![grid.x_for_column(column_offset), top,
                             grid.x_for_column(column_offset + width_columns),
                             top + grid.line_height];
            fb.draw_rectangle(&rect, background);
        }

        if cell.is_first {
            if let Some(number) = cell.number {
                let text = number.to_string();
                let font = font_from_style(fonts, &style, dpi);
                let plan = font.plan(&text, None, None);
                let column = column_offset + self.gutter.saturating_sub(1 + text.len());
                font.render(fb, GRAY07, &plan, pt!(grid.x_for_column(column), baseline));
            }

            let sign = match cell.kind {
                LineKind::Added => "+",
                LineKind::Removed => "-",
                LineKind::Context => " ",
            };
            let font = font_from_style(fonts, &style, dpi);
            let plan = font.plan(sign, None, None);
            font.render(fb, BLACK, &plan,
                        pt!(grid.x_for_column(column_offset + self.gutter), baseline));
        }

        draw_code_text(fb, fonts, grid, style.size, &cell.text, &cell.spans,
                       cell.char_offset,
                       column_offset + self.gutter + 2 + cell.indent, baseline);
    }
}



/// Highlights one diff line in isolation.
///
/// A diff is not a contiguous file — hunks skip material, and the two sides
/// interleave — so the parser cannot carry state across lines the way the
/// file viewer does. Each line is highlighted on its own, which is right for
/// ordinary code and only loses fidelity inside multi-line strings and block
/// comments.
fn spans_for(highlighter: &mut Option<Highlighter>, text: &str) -> Vec<Span> {
    match highlighter {
        Some(highlighter) => {
            highlighter.reset();
            highlighter.highlight_line(text)
        },
        None => Vec::new(),
    }
}

/// Added lines get a light wash, removed ones a slightly darker one, so the
/// two are distinguishable without color.
fn background_of(kind: LineKind) -> Option<plato_core::color::Color> {
    match kind {
        LineKind::Added => Some(GRAY14),
        LineKind::Removed => Some(GRAY12),
        LineKind::Context => None,
    }
}

impl View for DiffView {
    fn handle_event(&mut self, evt: &Event, _hub: &Hub, _bus: &mut Bus,
                    rq: &mut RenderQueue, context: &mut Context) -> bool {
        match *evt {
            Event::Page(dir) => self.turn(dir, rq),
            Event::Gesture(GestureEvent::Swipe { dir, .. }) => {
                match dir {
                    Dir::West => self.turn(CycleDir::Next, rq),
                    Dir::East => self.turn(CycleDir::Previous, rq),
                    // A vertical swipe switches between the two layouts.
                    Dir::North | Dir::South => self.toggle_mode(rq, context),
                }
            },
            Event::Gesture(GestureEvent::Tap(point)) => {
                let (_, content, _) = bars::split(self.rect);
                if !content.includes(point) {
                    return false;
                }
                let third = content.width() as i32 / 3;
                if point.x < content.min.x + third {
                    self.turn(CycleDir::Previous, rq)
                } else if point.x > content.max.x - third {
                    self.turn(CycleDir::Next, rq)
                } else {
                    // The middle band toggles the layout, matching the
                    // hint shown in the bottom bar.
                    self.toggle_mode(rq, context)
                }
            },
            Event::Gesture(GestureEvent::Spread { .. }) => self.change_font_size(true, rq, context),
            Event::Gesture(GestureEvent::Pinch { .. }) => self.change_font_size(false, rq, context),
            _ => false,
        }
    }

    fn render(&self, fb: &mut dyn Framebuffer, _rect: Rectangle, fonts: &mut Fonts) {
        fb.draw_rectangle(&self.rect, WHITE);
        let (top_rect, content, bottom_rect) = bars::split(self.rect);

        let counts = if self.diff.is_binary {
            "binary".to_string()
        } else {
            format!("+{} -{}", self.diff.additions, self.diff.deletions)
        };
        bars::draw_top_bar(fb, fonts, top_rect, &self.diff.display_path(),
                           Some(&format!("{} · {}", self.repo, counts)), true);

        let grid = CodeGrid::new(content, fonts, self.size_index);
        let dpi = CURRENT_DEVICE.dpi;
        let style = code_style(self.size_index);
        let half = grid.columns / 2;

        if self.diff.is_binary {
            let font = font_from_style(fonts, &style, dpi);
            let plan = font.plan("Binary file — no diff to show", None, None);
            font.render(fb, GRAY07, &plan, pt!(grid.x_for_column(0), grid.baseline(0)));
        }

        let range = self.pages.get(self.page).cloned().unwrap_or(0..0);
        for (row_index, row) in self.rows[range].iter().enumerate() {
            let baseline = grid.baseline(row_index);
            if baseline > content.max.y {
                break;
            }

            match row {
                Row::Header(text) => {
                    let font = font_from_style(fonts, &style, dpi);
                    let plan = font.plan(text, None, None);
                    font.render(fb, GRAY07, &plan, pt!(grid.x_for_column(0), baseline));
                },
                Row::Single(cell) => {
                    self.draw_cell(fb, fonts, &grid, cell, baseline, 0, grid.columns);
                },
                Row::Pair { left, right } => {
                    if let Some(cell) = left {
                        self.draw_cell(fb, fonts, &grid, cell, baseline, 0, half);
                    }
                    if let Some(cell) = right {
                        self.draw_cell(fb, fonts, &grid, cell, baseline, half, half);
                    }
                },
            }
        }

        // The divider between the two columns.
        if self.mode == DiffMode::SideBySide {
            let x = grid.x_for_column(half) - grid.char_width / 2;
            fb.draw_rectangle(&rect![x, content.min.y, x + 1, content.max.y], GRAY12);
        }

        bars::draw_bottom_bar(fb, fonts, bottom_rect, self.page, self.pages.len(),
                              Some(self.mode.label()));
    }

    fn resize(&mut self, rect: Rectangle, hub: &Hub, rq: &mut RenderQueue, context: &mut Context) {
        let (top_rect, _, _) = bars::split(rect);
        let side = top_rect.height() as i32;
        self.children[0].resize(rect![top_rect.min, top_rect.min + side], hub, rq, context);

        self.rect = rect;
        self.relayout(&mut context.fonts);
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Full));
    }

    fn is_background(&self) -> bool {
        true
    }

    fn rect(&self) -> &Rectangle {
        &self.rect
    }

    fn rect_mut(&mut self) -> &mut Rectangle {
        &mut self.rect
    }

    fn children(&self) -> &Vec<Box<dyn View>> {
        &self.children
    }

    fn children_mut(&mut self) -> &mut Vec<Box<dyn View>> {
        &mut self.children
    }

    fn id(&self) -> Id {
        self.id
    }
}
