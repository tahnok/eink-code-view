//! The repository list: the app's first screen.

use plato_core::font::Fonts;
use plato_core::geom::{Rectangle, CycleDir};
use plato_core::view::{View, Event, Hub, Bus, Id, ID_FEEDER, RenderQueue, RenderData, ViewId};
use plato_core::view::icon::Icon;
use plato_core::framebuffer::{Framebuffer, UpdateMode};
use plato_core::color::WHITE;
use plato_core::gesture::GestureEvent;
use plato_core::context::Context;
use plato_core::{pt, rect};

use crate::APP_NAME;
use crate::git::RepoEntry;
use crate::nav::{NavEvent, NavHub};
use super::bars::{self, boxed};
use super::list::{ListItem, RowLayout, draw_row};

pub struct Home {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    nav: NavHub,
    entries: Vec<RepoEntry>,
    /// Whether each repository has been cloned to disk yet.
    cloned: Vec<bool>,
    items: Vec<ListItem>,
    layout: RowLayout,
    page: usize,
}

impl Home {
    pub fn new(rect: Rectangle, entries: Vec<RepoEntry>, cloned: Vec<bool>,
               nav: NavHub, rq: &mut RenderQueue) -> Home {
        let id = ID_FEEDER.next();
        let (top_rect, content, bottom_rect) = bars::split(rect);

        let mut children = Vec::new();
        // The add button sits where other screens put the back icon.
        let side = top_rect.height() as i32;
        children.push(boxed(Icon::new("plus",
                                      rect![top_rect.max - pt!(side, side), top_rect.max],
                                      Event::Show(ViewId::AddressBar))));
        let (previous, next) = bars::page_icons(bottom_rect);
        children.push(boxed(previous));
        children.push(boxed(next));

        rq.add(RenderData::new(id, rect, UpdateMode::Full));

        let mut home = Home {
            id,
            rect,
            children,
            nav,
            entries,
            cloned,
            items: Vec::new(),
            layout: RowLayout::new(content),
            page: 0,
        };
        home.rebuild_items();
        home
    }

    /// Replaces the list contents, e.g. after a repository is added or removed.
    pub fn update_entries(&mut self, entries: Vec<RepoEntry>, cloned: Vec<bool>,
                          rq: &mut RenderQueue) {
        self.entries = entries;
        self.cloned = cloned;
        self.rebuild_items();
        self.page = self.page.min(self.layout.pages(self.items.len()) - 1);
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Full));
    }

    fn rebuild_items(&mut self) {
        self.items = self.entries.iter().enumerate().map(|(index, entry)| {
            let cloned = self.cloned.get(index).copied().unwrap_or(false);
            ListItem::new(entry.name.clone())
                .secondary(if cloned { "".to_string() } else { "not cloned".to_string() })
        }).collect();
    }

    fn open(&self, index: usize) {
        if let Some(entry) = self.entries.get(index) {
            self.nav.send(NavEvent::OpenRepo(entry.name.clone())).ok();
        }
    }
}

impl View for Home {
    fn handle_event(&mut self, evt: &Event, _hub: &Hub, _bus: &mut Bus,
                    rq: &mut RenderQueue, _context: &mut Context) -> bool {
        match *evt {
            Event::Gesture(GestureEvent::Tap(point)) => {
                let range = self.layout.page_range(self.items.len(), self.page);
                let rows = range.len();
                match self.layout.hit_test(point, rows) {
                    Some(row) => {
                        self.open(range.start + row);
                        true
                    },
                    None => false,
                }
            },
            Event::Page(dir) => {
                let pages = self.layout.pages(self.items.len());
                let page = bars::turn_page(self.page, pages, dir);
                if page != self.page {
                    self.page = page;
                    rq.add(RenderData::new(self.id, self.rect, UpdateMode::Partial));
                }
                true
            },
            Event::Gesture(GestureEvent::Swipe { dir, .. }) => {
                let dir = match dir {
                    plato_core::geom::Dir::West => CycleDir::Next,
                    plato_core::geom::Dir::East => CycleDir::Previous,
                    _ => return false,
                };
                let pages = self.layout.pages(self.items.len());
                let page = bars::turn_page(self.page, pages, dir);
                if page != self.page {
                    self.page = page;
                    rq.add(RenderData::new(self.id, self.rect, UpdateMode::Partial));
                }
                true
            },
            _ => false,
        }
    }

    fn render(&self, fb: &mut dyn Framebuffer, _rect: Rectangle, fonts: &mut Fonts) {
        fb.draw_rectangle(&self.rect, WHITE);
        let (top_rect, _, bottom_rect) = bars::split(self.rect);

        let subtitle = if self.entries.is_empty() {
            Some("Tap + to add a repository, or edit repos.toml over USB")
        } else {
            None
        };
        bars::draw_top_bar(fb, fonts, top_rect, APP_NAME, subtitle, false);

        let range = self.layout.page_range(self.items.len(), self.page);
        for (offset, item) in self.items[range].iter().enumerate() {
            draw_row(fb, fonts, self.layout.row_rect(offset), item);
        }

        let pages = self.layout.pages(self.items.len());
        bars::draw_bottom_bar(fb, fonts, bottom_rect, self.page, pages, None);
    }

    fn resize(&mut self, rect: Rectangle, hub: &Hub, rq: &mut RenderQueue, context: &mut Context) {
        let (top_rect, content, bottom_rect) = bars::split(rect);
        let side = top_rect.height() as i32;
        self.children[0].resize(rect![top_rect.max - pt!(side, side), top_rect.max],
                                hub, rq, context);
        let side = bottom_rect.height() as i32;
        self.children[1].resize(rect![bottom_rect.min, bottom_rect.min + side], hub, rq, context);
        self.children[2].resize(rect![bottom_rect.max - pt!(side, side), bottom_rect.max],
                                hub, rq, context);

        self.layout = RowLayout::new(content);
        self.page = self.page.min(self.layout.pages(self.items.len()) - 1);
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
