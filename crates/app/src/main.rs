//! The Kobo binary: real framebuffer, real touch input.
//!
//! Launched by KFMon or NickelMenu after Nickel is stopped (see
//! `dist/codeview.sh`). Everything about screens and navigation lives in
//! `codeview::runtime`; this file is the platform shell around it.

use std::thread;
use std::path::Path;
use std::sync::mpsc;
use std::collections::VecDeque;
use std::time::Duration;

use plato_core::anyhow::{Error, Context as ResultExt};
use plato_core::framebuffer::{Framebuffer, KoboFramebuffer1, KoboFramebuffer2, UpdateMode};
use plato_core::view::{View, Event, EntryId, ViewId, RenderQueue, RenderData};
use plato_core::view::{handle_event, process_render_queue, wait_for_all};
use plato_core::view::common::{locate, locate_by_id, overlapping_rectangle};
use plato_core::view::common::{toggle_input_history_menu, toggle_keyboard_layout_menu};
use plato_core::view::frontlight::FrontlightWindow;
use plato_core::view::notification::Notification;
use plato_core::view::dialog::Dialog;
use plato_core::input::{DeviceEvent, ButtonCode, ButtonStatus, PowerSource};
use plato_core::input::{raw_events, device_events, usb_events};
use plato_core::gesture::gesture_events;
use plato_core::helpers::{load_toml, save_toml};
use plato_core::settings::{Settings, SETTINGS_PATH};
use plato_core::frontlight::{Frontlight, StandardFrontlight, NaturalFrontlight, PremixedFrontlight};
use plato_core::lightsensor::{LightSensor, KoboLightSensor};
use plato_core::battery::{Battery, KoboBattery};
use plato_core::device::{CURRENT_DEVICE, FrontlightKind};
use plato_core::geom::Rectangle;
use plato_core::font::Fonts;
use plato_core::rtc::Rtc;
use plato_core::context::Context;

use codeview::app::Store;
use codeview::runtime::Runtime;
use codeview::APP_NAME;

const FB_DEVICE: &str = "/dev/fb0";
const RTC_DEVICE: &str = "/dev/rtc0";

const TOUCH_INPUTS: [&str; 5] = ["/dev/input/by-path/platform-2-0010-event",
                                 "/dev/input/by-path/platform-1-0038-event",
                                 "/dev/input/by-path/platform-1-0010-event",
                                 "/dev/input/by-path/platform-0-0010-event",
                                 "/dev/input/event1"];
const BUTTON_INPUTS: [&str; 4] = ["/dev/input/by-path/platform-gpio-keys-event",
                                  "/dev/input/by-path/platform-ntx_event0-event",
                                  "/dev/input/by-path/platform-mxckpd-event",
                                  "/dev/input/event0"];
const POWER_INPUTS: [&str; 3] = ["/dev/input/by-path/platform-bd71828-pwrkey.6.auto-event",
                                 "/dev/input/by-path/platform-bd71828-pwrkey.4.auto-event",
                                 "/dev/input/by-path/platform-bd71828-pwrkey-event"];

const CLOCK_REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const BATTERY_REFRESH_INTERVAL: Duration = Duration::from_secs(299);

fn build_context(fb: Box<dyn Framebuffer>) -> Result<Context, Error> {
    let rtc = Rtc::new(RTC_DEVICE)
                  .map_err(|e| eprintln!("Can't open RTC device: {:#}.", e))
                  .ok();

    let path = Path::new(SETTINGS_PATH);
    let settings = if path.exists() {
        load_toml::<Settings, _>(path).context("can't load settings")?
    } else {
        Default::default()
    };

    let fonts = Fonts::load().context("can't load fonts")?;
    let battery = Box::new(KoboBattery::new().context("can't create battery")?) as Box<dyn Battery>;

    let lightsensor = if CURRENT_DEVICE.has_lightsensor() {
        Box::new(KoboLightSensor::new().context("can't create light sensor")?) as Box<dyn LightSensor>
    } else {
        Box::new(0u16) as Box<dyn LightSensor>
    };

    let levels = settings.frontlight_levels;
    let frontlight = match CURRENT_DEVICE.frontlight_kind() {
        FrontlightKind::Standard => Box::new(StandardFrontlight::new(levels.intensity)
                                        .context("can't create standard frontlight")?) as Box<dyn Frontlight>,
        FrontlightKind::Natural => Box::new(NaturalFrontlight::new(levels.intensity, levels.warmth)
                                        .context("can't create natural frontlight")?) as Box<dyn Frontlight>,
        FrontlightKind::Premixed => Box::new(PremixedFrontlight::new(levels.intensity, levels.warmth)
                                        .context("can't create premixed frontlight")?) as Box<dyn Frontlight>,
    };

    Ok(Context::new(fb, rtc, settings, fonts, battery, frontlight, lightsensor))
}

/// Collects the first input device of each kind that exists on this model.
fn input_paths() -> Vec<String> {
    let mut paths = Vec::new();
    for group in [&TOUCH_INPUTS[..], &BUTTON_INPUTS[..], &POWER_INPUTS[..]] {
        if let Some(path) = group.iter().find(|p| Path::new(p).exists()) {
            paths.push(path.to_string());
        }
    }
    paths
}

fn set_wifi(enable: bool, context: &mut Context) {
    if context.settings.wifi == enable {
        return;
    }
    context.settings.wifi = enable;
    let script = if enable { "scripts/wifi-enable.sh" } else { "scripts/wifi-disable.sh" };
    if Path::new(script).exists() {
        std::process::Command::new(script).status().ok();
    }
    if !enable {
        context.online = false;
    }
}

fn main() -> Result<(), Error> {
    let mut fb: Box<dyn Framebuffer> = if CURRENT_DEVICE.mark() != 8 {
        Box::new(KoboFramebuffer1::new(FB_DEVICE).context("can't create framebuffer")?)
    } else {
        Box::new(KoboFramebuffer2::new(FB_DEVICE).context("can't create framebuffer")?)
    };

    let initial_rotation = CURRENT_DEVICE.transformed_rotation(fb.rotation());
    let startup_rotation = CURRENT_DEVICE.startup_rotation();
    if !CURRENT_DEVICE.has_gyroscope() && initial_rotation != startup_rotation {
        fb.set_rotation(startup_rotation).ok();
    }

    let mut context = build_context(fb).context("can't build context")?;
    context.plugged = context.battery.status().is_ok_and(|v| v[0].is_wired());
    context.load_keyboard_layouts();

    let (raw_sender, raw_receiver) = raw_events(input_paths());
    let touch_screen = gesture_events(device_events(raw_receiver, context.display,
                                                    context.settings.button_scheme));
    let usb_port = usb_events();

    let (tx, rx) = mpsc::channel();

    let tx2 = tx.clone();
    thread::spawn(move || {
        while let Ok(evt) = touch_screen.recv() {
            tx2.send(evt).ok();
        }
    });

    let tx3 = tx.clone();
    thread::spawn(move || {
        while let Ok(evt) = usb_port.recv() {
            tx3.send(Event::Device(evt)).ok();
        }
    });

    let tx4 = tx.clone();
    thread::spawn(move || {
        loop {
            thread::sleep(CLOCK_REFRESH_INTERVAL);
            tx4.send(Event::ClockTick).ok();
        }
    });

    let tx5 = tx.clone();
    thread::spawn(move || {
        loop {
            thread::sleep(BATTERY_REFRESH_INTERVAL);
            tx5.send(Event::BatteryTick).ok();
        }
    });

    context.fb.set_inverted(context.settings.inverted);

    if context.settings.frontlight {
        let levels = context.settings.frontlight_levels;
        context.frontlight.set_intensity(levels.intensity);
        context.frontlight.set_warmth(levels.warmth);
    } else {
        context.frontlight.set_warmth(0.0);
        context.frontlight.set_intensity(0.0);
    }

    let mut rq = RenderQueue::new();
    let store = Store::load(".").context("can't load the repository list")?;
    let mut runtime = Runtime::new(store, context.fb.rect(), &mut rq);

    let mut updating = Vec::new();
    let mut bus = VecDeque::with_capacity(4);

    println!("{} is running on a Kobo {}.", APP_NAME, CURRENT_DEVICE.model);
    println!("The framebuffer resolution is {} by {}.",
             context.fb.rect().width(), context.fb.rect().height());

    'outer: while let Ok(evt) = rx.recv() {
        let rect = context.fb.rect();

        if runtime.handle_app_event(&evt, &mut rq, &mut context) {
            // Consumed by the app layer.
        } else {
            match evt {
                Event::Device(DeviceEvent::Button { code: ButtonCode::Power,
                                                    status: ButtonStatus::Pressed, .. }) => {
                    break 'outer;
                },
                Event::Device(DeviceEvent::Plug(source)) => {
                    context.plugged = true;
                    if source == PowerSource::Host {
                        // A USB session may rewrite repos.toml from the host.
                        context.shared = true;
                    }
                },
                Event::Device(DeviceEvent::Unplug(..)) => {
                    context.plugged = false;
                    context.shared = false;
                },
                Event::Device(DeviceEvent::NetUp) => {
                    context.online = true;
                },
                Event::Device(DeviceEvent::RotateScreen(n)) => {
                    tx.send(Event::Select(EntryId::Rotate(n))).ok();
                },
                Event::Select(EntryId::Rotate(n)) if n != context.display.rotation
                                                  && runtime.view.might_rotate() => {
                    wait_for_all(&mut updating, &mut context);
                    if let Ok(dims) = context.fb.set_rotation(n) {
                        context.display.rotation = n;
                        if context.display.dims != dims {
                            context.display.dims = dims;
                            runtime.resize(Rectangle::from(dims), &tx, &mut rq, &mut context);
                        }
                    }
                },
                Event::Select(EntryId::ToggleInverted) => {
                    context.fb.toggle_inverted();
                    context.settings.inverted = context.fb.inverted();
                    rq.add(RenderData::new(runtime.view.id(), context.fb.rect(), UpdateMode::Gui));
                },
                Event::Select(EntryId::TakeScreenshot) => {
                    let name = plato_core::chrono::Local::now()
                        .format("screenshot-%Y%m%d_%H%M%S.png");
                    let message = match context.fb.save(&name.to_string()) {
                        Err(e) => format!("Couldn't take screenshot: {}.", e),
                        Ok(_) => format!("Saved {}.", name),
                    };
                    let notif = Notification::new(message, &tx, &mut rq, &mut context);
                    runtime.view.children_mut().push(Box::new(notif) as Box<dyn View>);
                },
                Event::Select(EntryId::About) => {
                    let dialog = Dialog::new(ViewId::AboutDialog, None,
                                             format!("{} {}", APP_NAME, env!("CARGO_PKG_VERSION")),
                                             &mut context);
                    rq.add(RenderData::new(dialog.id(), *dialog.rect(), UpdateMode::Gui));
                    runtime.view.children_mut().push(Box::new(dialog) as Box<dyn View>);
                },
                Event::Show(ViewId::Frontlight) => {
                    if !context.settings.frontlight {
                        context.set_frontlight(true);
                    }
                    let window = FrontlightWindow::new(&mut context);
                    rq.add(RenderData::new(window.id(), *window.rect(), UpdateMode::Gui));
                    runtime.view.children_mut().push(Box::new(window) as Box<dyn View>);
                },
                Event::Close(ViewId::Frontlight) => {
                    if let Some(index) = locate::<FrontlightWindow>(runtime.view.as_ref()) {
                        let rect = *runtime.view.child(index).rect();
                        runtime.view.children_mut().remove(index);
                        rq.add(RenderData::expose(rect, UpdateMode::Gui));
                    }
                },
                Event::ToggleFrontlight => {
                    context.set_frontlight(!context.settings.frontlight);
                    runtime.view.handle_event(&Event::ToggleFrontlight, &tx, &mut bus,
                                              &mut rq, &mut context);
                },
                Event::ToggleInputHistoryMenu(id, rect) => {
                    toggle_input_history_menu(runtime.view.as_mut(), id, rect, None,
                                              &mut rq, &mut context);
                },
                Event::ToggleNear(ViewId::KeyboardLayoutMenu, rect) => {
                    toggle_keyboard_layout_menu(runtime.view.as_mut(), rect, None,
                                                &mut rq, &mut context);
                },
                Event::Close(id) => {
                    if let Some(index) = locate_by_id(runtime.view.as_ref(), id) {
                        let rect = overlapping_rectangle(runtime.view.child(index));
                        rq.add(RenderData::expose(rect, UpdateMode::Gui));
                        runtime.view.children_mut().remove(index);
                    }
                },
                Event::SetWifi(enable) => set_wifi(enable, &mut context),
                Event::Notify(message) => {
                    let notif = Notification::new(message, &tx, &mut rq, &mut context);
                    runtime.view.children_mut().push(Box::new(notif) as Box<dyn View>);
                },
                Event::Select(EntryId::Quit) => break 'outer,
                _ => {
                    handle_event(runtime.view.as_mut(), &evt, &tx, &mut bus,
                                 &mut rq, &mut context);
                },
            }
        }

        runtime.drain_nav(rect, &tx, &mut rq, &mut context);
        process_render_queue(runtime.view.as_ref(), &mut rq, &mut context, &mut updating);

        while let Some(event) = bus.pop_front() {
            tx.send(event).ok();
        }
    }

    runtime.shutdown(&mut context);

    if context.settings.frontlight {
        context.settings.frontlight_levels = context.frontlight.levels();
    }
    save_toml(&context.settings, Path::new(SETTINGS_PATH))
        .context("can't save settings")?;

    drop(raw_sender);
    Ok(())
}
