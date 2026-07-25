//! The on-screen keyboard prompt used to add a repository by URL.
//!
//! Screens here are full-screen and don't reflow, so the prompt and keyboard
//! are simply overlaid as floating children rather than resizing the page.

use plato_core::device::CURRENT_DEVICE;
use plato_core::geom::Rectangle;
use plato_core::view::{View, Event, ViewId, RenderQueue, RenderData, THICKNESS_MEDIUM};
use plato_core::view::{SMALL_BAR_HEIGHT, BIG_BAR_HEIGHT};
use plato_core::view::common::{locate, locate_by_id};
use plato_core::view::filler::Filler;
use plato_core::view::keyboard::Keyboard;
use plato_core::view::named_input::NamedInput;
use plato_core::framebuffer::UpdateMode;
use plato_core::color::SEPARATOR_NORMAL;
use plato_core::unit::scale_by_dpi;
use plato_core::context::Context;
use plato_core::rect;

/// Opens a prompt asking for a repository URL, with the keyboard beneath it.
pub fn open_url_prompt(view: &mut dyn View, rq: &mut RenderQueue, context: &mut Context) {
    if locate::<Keyboard>(view).is_some() {
        return;
    }

    let dpi = CURRENT_DEVICE.dpi;
    let screen = *view.rect();
    let small_height = scale_by_dpi(SMALL_BAR_HEIGHT, dpi) as i32;
    let big_height = scale_by_dpi(BIG_BAR_HEIGHT, dpi) as i32;
    let thickness = scale_by_dpi(THICKNESS_MEDIUM, dpi) as i32;

    let mut kb_rect = rect![screen.min.x,
                            screen.max.y - 3 * big_height,
                            screen.max.x,
                            screen.max.y - small_height];

    let keyboard = Keyboard::new(&mut kb_rect, false, context);

    // A rule above the keyboard, so it reads as a separate surface.
    let separator = Filler::new(rect![screen.min.x, kb_rect.min.y - thickness,
                                      screen.max.x, kb_rect.min.y],
                                SEPARATOR_NORMAL);

    let prompt = NamedInput::new("Repository URL".to_string(),
                                 ViewId::AddressBar,
                                 ViewId::AddressBarInput,
                                 // Wide enough for a typical clone URL.
                                 48,
                                 context);

    rq.add(RenderData::new(prompt.id(), *prompt.rect(), UpdateMode::Gui));
    rq.add(RenderData::new(keyboard.id(), kb_rect, UpdateMode::Gui));

    context.kb_rect = kb_rect;
    view.children_mut().push(Box::new(prompt) as Box<dyn View>);
    view.children_mut().push(Box::new(separator) as Box<dyn View>);
    view.children_mut().push(Box::new(keyboard) as Box<dyn View>);
}

/// Dismisses the prompt and keyboard, exposing what they covered.
pub fn close_url_prompt(view: &mut dyn View, rq: &mut RenderQueue, context: &mut Context) {
    let mut covered: Option<Rectangle> = None;

    // Remove from the back so the earlier indices stay valid.
    for index in (0..view.len()).rev() {
        let child = view.child(index);
        let is_prompt = child.is::<Keyboard>() || child.is::<Filler>()
                     || child.view_id() == Some(ViewId::AddressBar);
        if is_prompt {
            let rect = *child.rect();
            covered = Some(match covered {
                Some(mut acc) => { acc.absorb(&rect); acc },
                None => rect,
            });
            view.children_mut().remove(index);
        }
    }

    if let Some(rect) = covered {
        rq.add(RenderData::expose(rect, UpdateMode::Gui));
    }
    context.kb_rect = Rectangle::default();
}

/// True when the prompt is currently open.
pub fn url_prompt_is_open(view: &dyn View) -> bool {
    locate_by_id(view, ViewId::AddressBar).is_some()
}

/// Normalizes what the user typed into something clonable, so a pasted
/// browser URL or a bare `owner/repo` both work.
pub fn normalize_repo_url(input: &str) -> Option<String> {
    let text = input.trim();
    if text.is_empty() {
        return None;
    }

    // A full URL is taken as-is, minus a trailing slash.
    if text.starts_with("http://") || text.starts_with("https://") {
        return Some(text.trim_end_matches('/').to_string());
    }

    // SSH remotes aren't supported yet; say so rather than failing obscurely.
    if text.starts_with("git@") || text.starts_with("ssh://") {
        return None;
    }

    // `owner/repo` is assumed to be GitHub, which is the common case.
    let parts: Vec<&str> = text.trim_matches('/').split('/').collect();
    if parts.len() == 2 && !parts[0].is_empty() && !parts[1].is_empty() {
        return Some(format!("https://github.com/{}/{}", parts[0], parts[1]));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_urls_pass_through() {
        assert_eq!(normalize_repo_url("https://github.com/tahnok/eink-code-view.git").as_deref(),
                   Some("https://github.com/tahnok/eink-code-view.git"));
        assert_eq!(normalize_repo_url("  https://example.com/a/b/  ").as_deref(),
                   Some("https://example.com/a/b"));
    }

    #[test]
    fn owner_slash_repo_expands_to_github() {
        assert_eq!(normalize_repo_url("tahnok/eink-code-view").as_deref(),
                   Some("https://github.com/tahnok/eink-code-view"));
    }

    #[test]
    fn ssh_remotes_are_rejected_for_now() {
        assert_eq!(normalize_repo_url("git@github.com:tahnok/eink-code-view.git"), None);
        assert_eq!(normalize_repo_url("ssh://git@example.com/a/b"), None);
    }

    #[test]
    fn empty_and_unparseable_input_is_rejected() {
        assert_eq!(normalize_repo_url(""), None);
        assert_eq!(normalize_repo_url("   "), None);
        assert_eq!(normalize_repo_url("just-a-name"), None);
    }
}
