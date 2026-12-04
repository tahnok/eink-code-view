//! The per-repository screen: what you can do with the checked-out branch.

use plato_core::font::Fonts;
use plato_core::geom::Rectangle;
use plato_core::view::{View, Event, Hub, Bus, Id, ID_FEEDER, RenderQueue, RenderData};
use plato_core::framebuffer::{Framebuffer, UpdateMode};
use plato_core::color::WHITE;
use plato_core::gesture::GestureEvent;
use plato_core::context::Context;
use plato_core::rect;

use crate::nav::{NavEvent, NavHub, BranchPurpose, DiffSpec};
use super::bars::{self, boxed};
use super::list::{ListItem, RowLayout, draw_row};

/// The actions offered for a repository, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    DiffAgainstBranch,
    CommitLog,
    BrowseFiles,
    SwitchBranch,
    Fetch,
}

const ACTIONS: [Action; 5] = [
    Action::DiffAgainstBranch,
    Action::CommitLog,
    Action::BrowseFiles,
    Action::SwitchBranch,
    Action::Fetch,
];

impl Action {
    fn label(self) -> &'static str {
        match self {
            Action::DiffAgainstBranch => "Review changes against…",
            Action::CommitLog => "Commit log",
            Action::BrowseFiles => "Browse files",
            Action::SwitchBranch => "Switch branch",
            Action::Fetch => "Fetch from remote",
        }
    }
}

pub struct RepoScreen {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    nav: NavHub,
    repo: String,
    branch: String,
    /// The base a review defaults to, from repos.toml.
    default_base: Option<String>,
    items: Vec<ListItem>,
    layout: RowLayout,
}

impl RepoScreen {
    pub fn new(rect: Rectangle, repo: String, branch: String, default_base: Option<String>,
               nav: NavHub, rq: &mut RenderQueue) -> RepoScreen {
        let id = ID_FEEDER.next();
        let (top_rect, content, _) = bars::split(rect);

        let children = vec![boxed(bars::back_icon(top_rect))];
        let items = ACTIONS.iter().map(|action| {
            let item = ListItem::new(action.label());
            match action {
                Action::DiffAgainstBranch => match &default_base {
                    Some(base) => item.secondary(base.clone()),
                    None => item,
                },
                _ => item,
            }
        }).collect();

        rq.add(RenderData::new(id, rect, UpdateMode::Full));

        RepoScreen {
            id,
            rect,
            children,
            nav,
            repo,
            branch,
            default_base,
            items,
            layout: RowLayout::new(content),
        }
    }

    fn activate(&self, index: usize) {
        let Some(action) = ACTIONS.get(index) else { return };
        let event = match action {
            // With a configured base, go straight to the diff; otherwise ask
            // which branch to review against.
            Action::DiffAgainstBranch => match &self.default_base {
                Some(base) if *base != self.branch => NavEvent::ShowDiff {
                    repo: self.repo.clone(),
                    spec: DiffSpec::Branch {
                        base: base.clone(),
                        branch: self.branch.clone(),
                    },
                },
                _ => NavEvent::ShowBranches {
                    repo: self.repo.clone(),
                    purpose: BranchPurpose::DiffBase,
                },
            },
            Action::CommitLog => NavEvent::ShowLog {
                repo: self.repo.clone(),
                rev: self.branch.clone(),
            },
            Action::BrowseFiles => NavEvent::Browse {
                repo: self.repo.clone(),
                rev: self.branch.clone(),
                path: String::new(),
            },
            Action::SwitchBranch => NavEvent::ShowBranches {
                repo: self.repo.clone(),
                purpose: BranchPurpose::Checkout,
            },
            Action::Fetch => NavEvent::Fetch(self.repo.clone()),
        };
        self.nav.send(event).ok();
    }
}

impl View for RepoScreen {
    fn handle_event(&mut self, evt: &Event, _hub: &Hub, _bus: &mut Bus,
                    _rq: &mut RenderQueue, _context: &mut Context) -> bool {
        match *evt {
            Event::Gesture(GestureEvent::Tap(point)) => {
                match self.layout.hit_test(point, self.items.len()) {
                    Some(row) => {
                        self.activate(row);
                        true
                    },
                    None => false,
                }
            },
            _ => false,
        }
    }

    fn render(&self, fb: &mut dyn Framebuffer, _rect: Rectangle, fonts: &mut Fonts) {
        fb.draw_rectangle(&self.rect, WHITE);
        let (top_rect, _, bottom_rect) = bars::split(self.rect);

        bars::draw_top_bar(fb, fonts, top_rect, &self.repo,
                           Some(&format!("on {}", self.branch)), true);

        for (index, item) in self.items.iter().enumerate() {
            draw_row(fb, fonts, self.layout.row_rect(index), item);
        }

        bars::draw_bottom_bar(fb, fonts, bottom_rect, 0, 1, None);
    }

    fn resize(&mut self, rect: Rectangle, hub: &Hub, rq: &mut RenderQueue, context: &mut Context) {
        let (top_rect, content, _) = bars::split(rect);
        let side = top_rect.height() as i32;
        self.children[0].resize(rect![top_rect.min, top_rect.min + side], hub, rq, context);
        self.layout = RowLayout::new(content);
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
