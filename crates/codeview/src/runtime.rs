//! The parts of the event loop that don't depend on the platform.
//!
//! The device binary and the emulator each own their framebuffer, input
//! sources, and power handling; everything about screens and navigation
//! lives here so the two stay in step.

use std::sync::mpsc::{self, Receiver};

use plato_core::view::{View, Event, ViewId, RenderQueue, RenderData};
use plato_core::view::notification::Notification;
use plato_core::view::common::transfer_notifications;
use plato_core::framebuffer::{Framebuffer, UpdateMode};
use plato_core::geom::Rectangle;
use plato_core::context::Context;
use plato_core::view::Hub;

use crate::app::{self, Store, Transition};
use crate::nav::{NavEvent, NavHub};
use crate::views::home::Home;
use crate::views::input::{open_url_prompt, close_url_prompt, normalize_repo_url};

/// Owns the screen stack and the repository store.
pub struct Runtime {
    pub store: Store,
    pub nav_tx: NavHub,
    nav_rx: Receiver<NavEvent>,
    pub view: Box<dyn View>,
    pub history: Vec<Box<dyn View>>,
}

impl Runtime {
    pub fn new(store: Store, rect: Rectangle, rq: &mut RenderQueue) -> Runtime {
        let (nav_tx, nav_rx) = mpsc::channel();
        let view: Box<dyn View> = Box::new(app::home(rect, &store, &nav_tx, rq));
        Runtime { store, nav_tx, nav_rx, view, history: Vec::new() }
    }

    /// Handles the events this app defines on top of core's. Returns true
    /// when the event was consumed and should not be dispatched further.
    pub fn handle_app_event(&mut self, evt: &Event, rq: &mut RenderQueue,
                            context: &mut Context) -> bool {
        match evt {
            Event::Show(ViewId::AddressBar) => {
                open_url_prompt(self.view.as_mut(), rq, context);
                true
            },
            Event::Close(ViewId::AddressBar) => {
                close_url_prompt(self.view.as_mut(), rq, context);
                true
            },
            Event::Submit(ViewId::AddressBarInput, text) => {
                context.record_input(text, ViewId::AddressBarInput);
                close_url_prompt(self.view.as_mut(), rq, context);
                match normalize_repo_url(text) {
                    Some(url) => { self.nav_tx.send(NavEvent::AddRepo(url)).ok(); },
                    None => {
                        self.nav_tx.send(NavEvent::Notify(
                            "Enter an https:// URL or owner/repo".to_string())).ok();
                    },
                }
                true
            },
            Event::Back => {
                self.pop(rq);
                true
            },
            _ => false,
        }
    }

    fn pop(&mut self, rq: &mut RenderQueue) {
        if let Some(previous) = self.history.pop() {
            self.view = previous;
            // A repository may have been cloned while the list sat underneath.
            self.refresh_home(rq);
            rq.add(RenderData::new(self.view.id(), *self.view.rect(), UpdateMode::Full));
        }
    }

    /// Rebuilds the repository list, when it is the screen on top, from what
    /// is actually in the config and on disk.
    fn refresh_home(&mut self, rq: &mut RenderQueue) {
        let repos = self.store.config.repos.clone();
        let cloned = self.store.cloned_flags();
        if let Some(home) = self.view.downcast_mut::<Home>() {
            home.update_entries(repos, cloned, rq);
        }
    }

    /// Applies every pending navigation event. Returns messages to show the
    /// user, so the caller can render them with its own notification style.
    pub fn drain_nav(&mut self, rect: Rectangle, hub: &Hub, rq: &mut RenderQueue,
                     context: &mut Context) {
        while let Ok(event) = self.nav_rx.try_recv() {
            let nav_tx = self.nav_tx.clone();
            match app::handle_nav(event, rect, &mut self.store, &nav_tx, rq, context) {
                Transition::Push(mut next) => {
                    transfer_notifications(self.view.as_mut(), next.as_mut(), rq, context);
                    let previous = std::mem::replace(&mut self.view, next);
                    self.history.push(previous);
                },
                Transition::Replace(mut next) => {
                    transfer_notifications(self.view.as_mut(), next.as_mut(), rq, context);
                    self.view = next;
                },
                Transition::Back => self.pop(rq),
                Transition::Notify(message) => {
                    // The repository list may have changed underneath the
                    // home screen: added, cloned, or removed.
                    self.refresh_home(rq);
                    let notif = Notification::new(message, hub, rq, context);
                    self.view.children_mut().push(Box::new(notif) as Box<dyn View>);
                },
                Transition::Nothing => (),
            }
        }
    }

    /// Sends `Back` to every screen on the way out, so each can save state.
    pub fn shutdown(&mut self, context: &mut Context) {
        let (tx, _rx) = mpsc::channel();
        let mut bus = std::collections::VecDeque::new();
        self.view.handle_event(&Event::Back, &tx, &mut bus, &mut RenderQueue::new(), context);
        while let Some(mut screen) = self.history.pop() {
            screen.handle_event(&Event::Back, &tx, &mut bus, &mut RenderQueue::new(), context);
        }
    }

    pub fn resize(&mut self, rect: Rectangle, hub: &Hub, rq: &mut RenderQueue,
                  context: &mut Context) {
        self.view.resize(rect, hub, rq, context);
        for screen in &mut self.history {
            screen.resize(rect, hub, rq, context);
        }
    }
}

/// True when the device has an interface that looks connected. Fetching over
/// a down interface would otherwise block until a long timeout.
pub fn is_online(context: &Context) -> bool {
    context.online || context.settings.wifi
}

/// Wraps a framebuffer's rectangle, for callers that only have a `&dyn`.
pub fn screen_rect(fb: &dyn Framebuffer) -> Rectangle {
    fb.rect()
}
