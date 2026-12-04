//! Shared layout and drawing for the app's list screens.
//!
//! Lists are paginated rather than scrolled: e-ink redraws a whole page about
//! as cheaply as a partial scroll, and page turns avoid ghosting.

use plato_core::device::CURRENT_DEVICE;
use plato_core::font::{Fonts, font_from_style, NORMAL_STYLE, MD_SIZE};
use plato_core::framebuffer::Framebuffer;
use plato_core::geom::{Rectangle, Point};
use plato_core::color::{BLACK, WHITE, GRAY07, GRAY12};
use plato_core::unit::scale_by_dpi;
use plato_core::{pt, rect};

/// Row height in pixels at 300 DPI; comfortably tappable.
const ROW_HEIGHT: f32 = 84.0;
const ROW_PADDING: f32 = 24.0;

/// One row of a list screen.
#[derive(Debug, Clone)]
pub struct ListItem {
    /// Left-aligned main text.
    pub primary: String,
    /// Right-aligned detail, e.g. a commit date or a change count.
    pub secondary: Option<String>,
    /// A short marker drawn in a fixed-width gutter, e.g. a diff status letter.
    pub marker: Option<String>,
    /// Draws the row in a lighter shade, for entries that aren't actionable.
    pub dimmed: bool,
}

impl ListItem {
    pub fn new<S: Into<String>>(primary: S) -> ListItem {
        ListItem {
            primary: primary.into(),
            secondary: None,
            marker: None,
            dimmed: false,
        }
    }

    pub fn secondary<S: Into<String>>(mut self, text: S) -> ListItem {
        self.secondary = Some(text.into());
        self
    }

    pub fn marker<S: Into<String>>(mut self, text: S) -> ListItem {
        self.marker = Some(text.into());
        self
    }

    pub fn dimmed(mut self, dimmed: bool) -> ListItem {
        self.dimmed = dimmed;
        self
    }
}

/// Maps rows onto a rectangle and back, and tracks which page is shown.
#[derive(Debug, Clone)]
pub struct RowLayout {
    pub rect: Rectangle,
    pub row_height: i32,
    pub rows_per_page: usize,
}

impl RowLayout {
    pub fn new(rect: Rectangle) -> RowLayout {
        let row_height = scale_by_dpi(ROW_HEIGHT, CURRENT_DEVICE.dpi) as i32;
        let rows_per_page = (rect.height() as i32 / row_height).max(1) as usize;
        RowLayout { rect, row_height, rows_per_page }
    }

    pub fn pages(&self, item_count: usize) -> usize {
        // An empty list still has one (blank) page.
        item_count.div_ceil(self.rows_per_page).max(1)
    }

    /// The slice of `items` shown on `page`, zero-based.
    pub fn page_range(&self, item_count: usize, page: usize) -> std::ops::Range<usize> {
        let start = (page * self.rows_per_page).min(item_count);
        let end = (start + self.rows_per_page).min(item_count);
        start..end
    }

    pub fn row_rect(&self, index_in_page: usize) -> Rectangle {
        let top = self.rect.min.y + (index_in_page as i32) * self.row_height;
        rect![self.rect.min.x, top,
              self.rect.max.x, top + self.row_height]
    }

    /// The index within the page of the row at `point`, if any.
    pub fn hit_test(&self, point: Point, rows_on_page: usize) -> Option<usize> {
        if !self.rect.includes(point) {
            return None;
        }
        let offset = point.y - self.rect.min.y;
        let index = (offset / self.row_height) as usize;
        (index < rows_on_page).then_some(index)
    }
}

/// Draws one row: marker gutter, primary text, right-aligned secondary text,
/// and a hairline separator beneath.
pub fn draw_row(fb: &mut dyn Framebuffer, fonts: &mut Fonts, rect: Rectangle, item: &ListItem) {
    let dpi = CURRENT_DEVICE.dpi;
    let padding = scale_by_dpi(ROW_PADDING, dpi) as i32;
    let color = if item.dimmed { GRAY07 } else { BLACK };

    fb.draw_rectangle(&rect, WHITE);

    let baseline = rect.min.y + rect.height() as i32 / 2
                 + font_from_style(fonts, &NORMAL_STYLE, dpi).x_heights.0 as i32 / 2;
    let mut x = rect.min.x + padding;

    if let Some(marker) = &item.marker {
        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
        let plan = font.plan(marker, None, None);
        font.render(fb, color, &plan, pt!(x, baseline));
        // Fixed gutter so the primary text lines up across rows.
        x += scale_by_dpi(48.0, dpi) as i32;
    }

    // Reserve room for the secondary text so the two can't overlap.
    let mut available = rect.max.x - padding - x;
    if let Some(secondary) = &item.secondary {
        let font = font_from_style(fonts, &MD_SIZE, dpi);
        let plan = font.plan(secondary, None, None);
        let sx = rect.max.x - padding - plan.width;
        font.render(fb, GRAY07, &plan, pt!(sx, baseline));
        available = sx - padding - x;
    }

    let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
    let plan = font.plan(&item.primary, Some(available.max(0)), None);
    font.render(fb, color, &plan, pt!(x, baseline));

    let separator = rect![rect.min.x, rect.max.y - 1, rect.max.x, rect.max.y];
    fb.draw_rectangle(&separator, GRAY12);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> RowLayout {
        RowLayout {
            rect: rect![0, 0, 1000, 1000],
            row_height: 100,
            rows_per_page: 10,
        }
    }

    #[test]
    fn paginates_evenly_and_unevenly_sized_lists() {
        let layout = layout();
        assert_eq!(layout.pages(0), 1);
        assert_eq!(layout.pages(10), 1);
        assert_eq!(layout.pages(11), 2);
        assert_eq!(layout.pages(20), 2);
    }

    #[test]
    fn page_ranges_stay_inside_the_list() {
        let layout = layout();
        assert_eq!(layout.page_range(25, 0), 0..10);
        assert_eq!(layout.page_range(25, 2), 20..25);
        // A page past the end yields nothing rather than panicking.
        assert_eq!(layout.page_range(25, 9), 25..25);
    }

    #[test]
    fn hit_test_maps_taps_to_rows() {
        let layout = layout();
        assert_eq!(layout.hit_test(pt!(5, 0), 10), Some(0));
        assert_eq!(layout.hit_test(pt!(5, 150), 10), Some(1));
        assert_eq!(layout.hit_test(pt!(5, 999), 10), Some(9));
        // Below the last row of a short page.
        assert_eq!(layout.hit_test(pt!(5, 550), 3), None);
        // Outside the list rectangle.
        assert_eq!(layout.hit_test(pt!(5, 1200), 10), None);
    }
}
