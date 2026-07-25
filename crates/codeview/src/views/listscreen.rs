//! A paginated list screen whose rows each carry the navigation event they
//! trigger. The branch picker, file browser, commit log, and changed-file
//! lists are all instances of this, differing only in the data they hold.

use plato_core::font::Fonts;
use plato_core::geom::{Rectangle, CycleDir, Dir};
use plato_core::view::{View, Event, Hub, Bus, Id, ID_FEEDER, RenderQueue, RenderData};
use plato_core::framebuffer::{Framebuffer, UpdateMode};
use plato_core::color::WHITE;
use plato_core::gesture::GestureEvent;
use plato_core::context::Context;
use plato_core::rect;

use crate::nav::{NavEvent, NavHub};
use super::bars::{self, boxed};
use super::list::{ListItem, RowLayout, draw_row};

/// A row and what tapping it does. `event` is `None` for rows that only
/// convey information, such as an empty-list placeholder.
pub struct Row {
    pub item: ListItem,
    pub event: Option<NavEvent>,
}

impl Row {
    pub fn new(item: ListItem, event: NavEvent) -> Row {
        Row { item, event: Some(event) }
    }

    pub fn inert(item: ListItem) -> Row {
        Row { item, event: None }
    }
}

pub struct ListScreen {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    nav: NavHub,
    title: String,
    subtitle: Option<String>,
    rows: Vec<Row>,
    layout: RowLayout,
    page: usize,
}

impl ListScreen {
    pub fn new(rect: Rectangle, title: String, subtitle: Option<String>,
               rows: Vec<Row>, nav: NavHub, rq: &mut RenderQueue) -> ListScreen {
        let id = ID_FEEDER.next();
        let (top_rect, content, bottom_rect) = bars::split(rect);

        let mut children = vec![boxed(bars::back_icon(top_rect))];
        let (previous, next) = bars::page_icons(bottom_rect);
        children.push(boxed(previous));
        children.push(boxed(next));

        rq.add(RenderData::new(id, rect, UpdateMode::Full));

        ListScreen {
            id,
            rect,
            children,
            nav,
            title,
            subtitle,
            rows,
            layout: RowLayout::new(content),
            page: 0,
        }
    }

    fn pages(&self) -> usize {
        self.layout.pages(self.rows.len())
    }

    fn turn(&mut self, dir: CycleDir, rq: &mut RenderQueue) -> bool {
        let page = bars::turn_page(self.page, self.pages(), dir);
        if page != self.page {
            self.page = page;
            rq.add(RenderData::new(self.id, self.rect, UpdateMode::Partial));
        }
        true
    }
}

impl View for ListScreen {
    fn handle_event(&mut self, evt: &Event, _hub: &Hub, _bus: &mut Bus,
                    rq: &mut RenderQueue, _context: &mut Context) -> bool {
        match *evt {
            Event::Gesture(GestureEvent::Tap(point)) => {
                let range = self.layout.page_range(self.rows.len(), self.page);
                match self.layout.hit_test(point, range.len()) {
                    Some(row) => {
                        if let Some(event) = self.rows[range.start + row].event.clone() {
                            self.nav.send(event).ok();
                        }
                        true
                    },
                    None => false,
                }
            },
            Event::Page(dir) => self.turn(dir, rq),
            Event::Gesture(GestureEvent::Swipe { dir, .. }) => {
                match dir {
                    Dir::West => self.turn(CycleDir::Next, rq),
                    Dir::East => self.turn(CycleDir::Previous, rq),
                    _ => false,
                }
            },
            _ => false,
        }
    }

    fn render(&self, fb: &mut dyn Framebuffer, _rect: Rectangle, fonts: &mut Fonts) {
        fb.draw_rectangle(&self.rect, WHITE);
        let (top_rect, _, bottom_rect) = bars::split(self.rect);

        bars::draw_top_bar(fb, fonts, top_rect, &self.title, self.subtitle.as_deref(), true);

        let range = self.layout.page_range(self.rows.len(), self.page);
        for (offset, row) in self.rows[range].iter().enumerate() {
            draw_row(fb, fonts, self.layout.row_rect(offset), &row.item);
        }

        bars::draw_bottom_bar(fb, fonts, bottom_rect, self.page, self.pages(), None);
    }

    fn resize(&mut self, rect: Rectangle, hub: &Hub, rq: &mut RenderQueue, context: &mut Context) {
        let (top_rect, content, bottom_rect) = bars::split(rect);
        let side = top_rect.height() as i32;
        self.children[0].resize(rect![top_rect.min, top_rect.min + side], hub, rq, context);
        let side = bottom_rect.height() as i32;
        self.children[1].resize(rect![bottom_rect.min, bottom_rect.min + side], hub, rq, context);
        self.children[2].resize(rect![bottom_rect.max - plato_core::pt!(side, side), bottom_rect.max],
                                hub, rq, context);

        self.layout = RowLayout::new(content);
        self.page = self.page.min(self.pages() - 1);
        self.rect = rect;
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
