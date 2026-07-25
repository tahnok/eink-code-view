//! Paginated source file viewer.

use plato_core::device::CURRENT_DEVICE;
use plato_core::font::{Fonts, font_from_style, Family, Variant};
use plato_core::geom::{Rectangle, CycleDir, Dir};
use plato_core::view::{View, Event, Hub, Bus, Id, ID_FEEDER, RenderQueue, RenderData};
use plato_core::framebuffer::{Framebuffer, UpdateMode};
use plato_core::color::{BLACK, WHITE, GRAY07};
use plato_core::gesture::GestureEvent;
use plato_core::context::Context;
use plato_core::{pt, rect};

use super::bars::{self, boxed};
use super::highlight::{Highlighter, Span, face_at};
use super::textpage::{CodeGrid, VisualRow, code_style, wrap_line, paginate,
                      DEFAULT_FONT_SIZE_INDEX, CODE_FONT_SIZES};

/// Draws one visual row's text, switching face at each highlight span.
/// `char_offset` is the row's start within its logical line, so wrapped
/// continuations pick up the right spans.
pub fn draw_code_text(fb: &mut dyn Framebuffer, fonts: &mut Fonts, grid: &CodeGrid,
                      size: u32, text: &str, spans: &[Span], char_offset: usize,
                      column: usize, baseline: i32) {
    let dpi = CURRENT_DEVICE.dpi;

    if spans.is_empty() {
        let style = plato_core::font::Style::new(Family::Monospace, Variant::REGULAR, size);
        let font = font_from_style(fonts, &style, dpi);
        let plan = font.plan(text, None, None);
        font.render(fb, BLACK, &plan, pt!(grid.x_for_column(column), baseline));
        return;
    }

    // Group consecutive characters sharing a face into one run, so each run
    // is a single shaping and draw call.
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let face = face_at(spans, char_offset + index);
        let mut end = index + 1;
        while end < chars.len() && face_at(spans, char_offset + end) == face {
            end += 1;
        }
        let run: String = chars[index..end].iter().collect();
        let style = plato_core::font::Style::new(Family::Monospace, face.variant, size);
        let font = font_from_style(fonts, &style, dpi);
        let plan = font.plan(&run, None, None);
        font.render(fb, face.color, &plan,
                    pt!(grid.x_for_column(column + index), baseline));
        index = end;
    }
}

/// Columns reserved for the line-number gutter, including its trailing space.
fn gutter_width(line_count: usize) -> usize {
    let digits = line_count.max(1).to_string().len();
    digits + 1
}

pub struct FileView {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    repo: String,
    rev: String,
    path: String,
    lines: Vec<String>,
    /// Highlight spans per logical line; empty when the file has no known
    /// syntax, in which case everything draws in the plain face.
    spans: Vec<Vec<Span>>,
    rows: Vec<VisualRow>,
    pages: Vec<std::ops::Range<usize>>,
    page: usize,
    size_index: usize,
    /// Recomputed on resize and font-size changes; needs a `Fonts` to measure.
    grid: Option<CodeGrid>,
}

impl FileView {
    pub fn new(rect: Rectangle, repo: String, rev: String, path: String, content: String,
               rq: &mut RenderQueue, context: &mut Context) -> FileView {
        let id = ID_FEEDER.next();
        let (top_rect, _, _) = bars::split(rect);
        let children = vec![boxed(bars::back_icon(top_rect))];

        let lines: Vec<String> = content.lines().map(|l| l.to_string()).collect();

        // Highlighting is line-stateful, so the whole file is parsed in order
        // once, up front, rather than per page.
        let spans = match Highlighter::for_path(&path) {
            Some(mut highlighter) =>
                lines.iter().map(|line| highlighter.highlight_line(line)).collect(),
            None => Vec::new(),
        };

        rq.add(RenderData::new(id, rect, UpdateMode::Full));

        let mut view = FileView {
            id,
            rect,
            children,
            repo,
            rev,
            path,
            lines,
            spans,
            rows: Vec::new(),
            pages: vec![0..0],
            page: 0,
            size_index: DEFAULT_FONT_SIZE_INDEX,
            grid: None,
        };
        view.relayout(&mut context.fonts);
        view
    }

    /// Rewraps the file for the current rectangle and font size. Called
    /// lazily at render time, when a `Fonts` is available to measure with.
    fn relayout(&mut self, fonts: &mut Fonts) {
        let (_, content, _) = bars::split(self.rect);
        let grid = CodeGrid::new(content, fonts, self.size_index);

        let gutter = gutter_width(self.lines.len());
        let text_columns = grid.columns.saturating_sub(gutter).max(1);

        self.rows = self.lines.iter().enumerate()
            .flat_map(|(index, line)| wrap_line(index, line, text_columns))
            .collect();
        self.pages = paginate(&self.rows, grid.rows);
        self.page = self.page.min(self.pages.len() - 1);
        self.grid = Some(grid);
    }

    fn turn(&mut self, dir: CycleDir, rq: &mut RenderQueue) -> bool {
        let page = bars::turn_page(self.page, self.pages.len(), dir);
        if page != self.page {
            self.page = page;
            rq.add(RenderData::new(self.id, self.rect, UpdateMode::Partial));
        }
        true
    }

    /// Steps the font size and rewraps at the new size.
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
}

impl View for FileView {
    fn handle_event(&mut self, evt: &Event, _hub: &Hub, _bus: &mut Bus,
                    rq: &mut RenderQueue, context: &mut Context) -> bool {
        match *evt {
            Event::Page(dir) => self.turn(dir, rq),
            Event::Gesture(GestureEvent::Swipe { dir, .. }) => {
                match dir {
                    Dir::West => self.turn(CycleDir::Next, rq),
                    Dir::East => self.turn(CycleDir::Previous, rq),
                    _ => false,
                }
            },
            // Tapping the left or right third of the page turns it, as in a
            // reader; the middle is left free for future actions.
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
                    false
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

        bars::draw_top_bar(fb, fonts, top_rect, &self.path,
                           Some(&format!("{} · {}", self.repo, self.rev)), true);

        // Lay out against the current rectangle even if `relayout` hasn't run
        // for it yet; `render` only has shared access to self.
        let grid = CodeGrid::new(content, fonts, self.size_index);
        let gutter = gutter_width(self.lines.len());
        let dpi = CURRENT_DEVICE.dpi;
        let style = code_style(self.size_index);

        let range = self.pages.get(self.page).cloned().unwrap_or(0..0);
        for (row_index, row) in self.rows[range].iter().enumerate() {
            let baseline = grid.baseline(row_index);
            if baseline > content.max.y {
                break;
            }

            if row.is_first {
                let number = (row.line + 1).to_string();
                let font = font_from_style(fonts, &style, dpi);
                let plan = font.plan(&number, None, None);
                // Right-align the number within the gutter.
                let x = grid.x_for_column(gutter.saturating_sub(1 + number.len()));
                font.render(fb, GRAY07, &plan, pt!(x, baseline));
            }

            draw_code_text(fb, fonts, &grid, style.size, &row.text,
                           self.spans.get(row.line).map(Vec::as_slice).unwrap_or(&[]),
                           row.char_offset, gutter + row.indent, baseline);
        }

        let status = format!("{} lines", self.lines.len());
        bars::draw_bottom_bar(fb, fonts, bottom_rect, self.page, self.pages.len(), Some(&status));
    }

    fn resize(&mut self, rect: Rectangle, hub: &Hub, rq: &mut RenderQueue, context: &mut Context) {
        let (top_rect, _, _) = bars::split(rect);
        let side = top_rect.height() as i32;
        self.children[0].resize(rect![top_rect.min, top_rect.min + side], hub, rq, context);

        self.rect = rect;
        // Rewrap for the new width before the next render.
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
