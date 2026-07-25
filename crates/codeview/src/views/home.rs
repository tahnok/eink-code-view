use plato_core::device::CURRENT_DEVICE;
use plato_core::font::{Fonts, font_from_style, DISPLAY_STYLE, NORMAL_STYLE};
use plato_core::geom::Rectangle;
use plato_core::view::{View, Event, Hub, Bus, Id, ID_FEEDER, RenderQueue, RenderData};
use plato_core::framebuffer::{Framebuffer, UpdateMode};
use plato_core::color::{BLACK, WHITE};
use plato_core::context::Context;
use plato_core::pt;
use crate::APP_NAME;

pub struct Home {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
}

impl Home {
    pub fn new(rect: Rectangle, _hub: &Hub, rq: &mut RenderQueue, _context: &mut Context) -> Home {
        let id = ID_FEEDER.next();
        rq.add(RenderData::new(id, rect, UpdateMode::Full));
        Home {
            id,
            rect,
            children: Vec::new(),
        }
    }
}

impl View for Home {
    fn handle_event(&mut self, _evt: &Event, _hub: &Hub, _bus: &mut Bus, _rq: &mut RenderQueue, _context: &mut Context) -> bool {
        false
    }

    fn render(&self, fb: &mut dyn Framebuffer, rect: Rectangle, fonts: &mut Fonts) {
        fb.draw_rectangle(&rect, WHITE);

        let dpi = CURRENT_DEVICE.dpi;
        let font = font_from_style(fonts, &DISPLAY_STYLE, dpi);
        let plan = font.plan(APP_NAME, None, None);
        let dx = (self.rect.width() as i32 - plan.width) / 2;
        let dy = self.rect.height() as i32 / 2;
        font.render(fb, BLACK, &plan, self.rect.min + pt!(dx, dy));

        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
        let plan = font.plan("Hello from the git skeleton.", None, None);
        let dx = (self.rect.width() as i32 - plan.width) / 2;
        font.render(fb, BLACK, &plan, self.rect.min + pt!(dx, dy + 2 * font.x_heights.0 as i32 * 3));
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
