//! The title and pagination bars shared by every screen.

use plato_core::device::CURRENT_DEVICE;
use plato_core::font::{Fonts, font_from_style, NORMAL_STYLE, MD_SIZE};
use plato_core::framebuffer::Framebuffer;
use plato_core::geom::{Rectangle, CycleDir};
use plato_core::color::{BLACK, WHITE, GRAY07, GRAY12};
use plato_core::view::{Event, Align};
use plato_core::view::icon::Icon;
use plato_core::view::{View, SMALL_BAR_HEIGHT, BIG_BAR_HEIGHT};
use plato_core::unit::scale_by_dpi;
use plato_core::{pt, rect};

pub fn top_bar_height() -> i32 {
    scale_by_dpi(BIG_BAR_HEIGHT, CURRENT_DEVICE.dpi) as i32
}

pub fn bottom_bar_height() -> i32 {
    scale_by_dpi(SMALL_BAR_HEIGHT, CURRENT_DEVICE.dpi) as i32
}

/// Splits a screen rectangle into the top bar, the content area, and the
/// bottom bar.
pub fn split(rect: Rectangle) -> (Rectangle, Rectangle, Rectangle) {
    let top = top_bar_height();
    let bottom = bottom_bar_height();
    let top_rect = rect![rect.min.x, rect.min.y, rect.max.x, rect.min.y + top];
    let content = rect![rect.min.x, rect.min.y + top, rect.max.x, rect.max.y - bottom];
    let bottom_rect = rect![rect.min.x, rect.max.y - bottom, rect.max.x, rect.max.y];
    (top_rect, content, bottom_rect)
}

/// The back icon that every screen but the first one shows.
pub fn back_icon(top_rect: Rectangle) -> Icon {
    let side = top_rect.height() as i32;
    Icon::new("back", rect![top_rect.min, top_rect.min + side], Event::Back)
}

/// Draws a title bar: title on the left (after the back icon's slot when
/// `has_back`), optional subtitle underneath.
pub fn draw_top_bar(fb: &mut dyn Framebuffer, fonts: &mut Fonts, rect: Rectangle,
                    title: &str, subtitle: Option<&str>, has_back: bool) {
    let dpi = CURRENT_DEVICE.dpi;
    fb.draw_rectangle(&rect, WHITE);

    let side = rect.height() as i32;
    let x = rect.min.x + if has_back { side } else { scale_by_dpi(24.0, dpi) as i32 };
    let available = rect.max.x - scale_by_dpi(24.0, dpi) as i32 - x;

    match subtitle {
        Some(subtitle) => {
            let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
            let plan = font.plan(title, Some(available), None);
            let y = rect.min.y + side / 2 - font.x_heights.0 as i32 / 2;
            font.render(fb, BLACK, &plan, pt!(x, y));

            let font = font_from_style(fonts, &MD_SIZE, dpi);
            let plan = font.plan(subtitle, Some(available), None);
            let y = rect.min.y + side * 3 / 4;
            font.render(fb, GRAY07, &plan, pt!(x, y));
        },
        None => {
            let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
            let plan = font.plan(title, Some(available), None);
            let y = rect.min.y + side / 2 + font.x_heights.0 as i32 / 2;
            font.render(fb, BLACK, &plan, pt!(x, y));
        },
    }

    let separator = rect![rect.min.x, rect.max.y - 1, rect.max.x, rect.max.y];
    fb.draw_rectangle(&separator, GRAY12);
}

/// The previous/next page icons flanking the bottom bar.
pub fn page_icons(bottom_rect: Rectangle) -> (Icon, Icon) {
    let side = bottom_rect.height() as i32;
    let previous = Icon::new("angle-left",
                             rect![bottom_rect.min, bottom_rect.min + side],
                             Event::Page(CycleDir::Previous));
    let next = Icon::new("angle-right",
                         rect![bottom_rect.max - pt!(side, side), bottom_rect.max],
                         Event::Page(CycleDir::Next));
    (previous, next)
}

/// Draws `Page m of n` centered in the bottom bar, plus an optional status
/// line on the left.
pub fn draw_bottom_bar(fb: &mut dyn Framebuffer, fonts: &mut Fonts, rect: Rectangle,
                       page: usize, pages: usize, status: Option<&str>) {
    let dpi = CURRENT_DEVICE.dpi;
    fb.draw_rectangle(&rect, WHITE);

    let separator = rect![rect.min.x, rect.min.y, rect.max.x, rect.min.y + 1];
    fb.draw_rectangle(&separator, GRAY12);

    let baseline = rect.min.y + rect.height() as i32 / 2
                 + font_from_style(fonts, &MD_SIZE, dpi).x_heights.0 as i32 / 2;

    if pages > 1 {
        let text = format!("Page {} of {}", page + 1, pages);
        let font = font_from_style(fonts, &MD_SIZE, dpi);
        let plan = font.plan(&text, None, None);
        let x = rect.min.x + (rect.width() as i32 - plan.width) / 2;
        font.render(fb, BLACK, &plan, pt!(x, baseline));
    }

    if let Some(status) = status {
        let side = rect.height() as i32;
        let font = font_from_style(fonts, &MD_SIZE, dpi);
        let plan = font.plan(status, Some(rect.width() as i32 / 2 - side), None);
        font.render(fb, GRAY07, &plan, pt!(rect.min.x + side, baseline));
    }
}

/// Applies a page turn, clamped to the available pages.
pub fn turn_page(page: usize, pages: usize, dir: CycleDir) -> usize {
    match dir {
        CycleDir::Previous => page.saturating_sub(1),
        CycleDir::Next => (page + 1).min(pages.saturating_sub(1)),
    }
}

/// Boxes a widget for the children list.
pub fn boxed<V: View + 'static>(view: V) -> Box<dyn View> {
    Box::new(view) as Box<dyn View>
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_turns_clamp_at_both_ends() {
        assert_eq!(turn_page(0, 3, CycleDir::Previous), 0);
        assert_eq!(turn_page(0, 3, CycleDir::Next), 1);
        assert_eq!(turn_page(2, 3, CycleDir::Next), 2);
        assert_eq!(turn_page(1, 3, CycleDir::Previous), 0);
    }

    #[test]
    fn page_turns_are_safe_on_an_empty_list() {
        assert_eq!(turn_page(0, 0, CycleDir::Next), 0);
        assert_eq!(turn_page(0, 1, CycleDir::Next), 0);
    }
}
