//! Whether the person uses a finger. A finger cannot hover and drags to scroll, so rows then leave the drag to the
//! list, buttons that wait for the pointer are always there, and one tap plays.
//!
//! The newest input decides, and a finger is assumed until a mouse moves: this build is for a tablet.

use egui::{Context, Event, Sense};

pub mod axis;

std::thread_local! {
    static TABLET: std::cell::Cell<bool> = const { std::cell::Cell::new(!cfg!(test)) };
}

/// Whether the interface has the shape for a tablet: larger controls, one pane below 900 points with a bar of
/// sections at the bottom. Always, except in the tests that were written for the desktop's sizes.
pub fn tablet() -> bool {
    TABLET.get()
}

/// The tests of the tablet's shape turn it on for their thread.
#[cfg(test)]
pub(crate) fn set_tablet(on: bool) {
    TABLET.set(on);
}

/// The smallest control a finger hits reliably, in points.
pub const TARGET: f32 = 48.0;

/// `size` made large enough for a finger on the tablet.
pub fn target(size: f32) -> f32 {
    if tablet() { size.max(TARGET) } else { size }
}

fn id() -> egui::Id {
    egui::Id::unique("last-input-was-touch")
}

/// Call once for each pass, before anything is drawn.
pub fn note(ctx: &Context) {
    let mouse = ctx.input(|input| {
        let touch = input
            .events
            .iter()
            .any(|event| matches!(event, Event::Touch { .. }));
        // egui repeats a touch as pointer events, so only those without a touch are a mouse.
        let pointer = input.events.iter().any(|event| {
            matches!(
                event,
                Event::PointerMoved(_) | Event::PointerButton { .. } | Event::MouseWheel { .. }
            )
        });
        if touch {
            Some(false)
        } else {
            (pointer && !input.any_touches()).then_some(true)
        }
    });
    if let Some(mouse) = mouse {
        ctx.data_mut(|data| data.insert_temp(id(), !mouse));
    }
    axis::note(ctx);
}

/// Say that there is a touch screen before anybody touches it, once. egui lets a finger scroll only after it
/// has seen a touch, so the first swipe after the start moved nothing.
pub fn announce(ctx: &Context, input: &mut egui::RawInput) {
    let told = egui::Id::unique("touch-screen-announced");
    if ctx.data_mut(|data| std::mem::replace(data.get_temp_mut_or_default::<bool>(told), true)) {
        return;
    }
    input.events.push(Event::Touch {
        device_id: egui::TouchDeviceId(u64::MAX),
        id: egui::TouchId(u64::MAX),
        phase: egui::TouchPhase::Cancel,
        pos: egui::Pos2::ZERO,
        force: None,
    });
}

/// The tablet's back gesture, which arrives as Alt+Left, closes what Escape closes: the menu, the dialog, the picture,
/// the panel, the chat, in that order.
pub fn back(input: &mut egui::RawInput) {
    for event in &mut input.events {
        if let Event::Key {
            key,
            physical_key,
            modifiers,
            ..
        } = event
            && *key == egui::Key::ArrowLeft
            && modifiers.alt
            && !modifiers.shift
            && !modifiers.ctrl
        {
            *key = egui::Key::Escape;
            *physical_key = None;
            *modifiers = egui::Modifiers::NONE;
        }
    }
}

/// Whether the last input came from a finger.
pub fn active(ctx: &Context) -> bool {
    // The tests written for a mouse start as a mouse; the ones for a finger say so.
    ctx.data(|data| data.get_temp(id())).unwrap_or(!cfg!(test))
}

/// What a row, a card or a text senses. A mouse can drag it; under a finger the drag scrolls the list.
pub fn row_sense(ctx: &Context) -> Sense {
    if active(ctx) {
        Sense::click()
    } else {
        Sense::click_and_drag()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass(ctx: &Context, events: Vec<Event>) {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| note(ui.ctx()));
    }

    #[test]
    fn the_first_swipe_can_scroll() {
        let ctx = Context::default();
        let mut input = egui::RawInput::default();
        announce(&ctx, &mut input);
        let _ = ctx.run_ui(input, |ui| note(ui.ctx()));
        assert!(ctx.input(|input| input.has_touch_screen() && !input.any_touches()));
        assert!(active(&ctx));
        let mut again = egui::RawInput::default();
        announce(&ctx, &mut again);
        assert!(again.events.is_empty(), "said once");
    }

    #[test]
    fn the_newest_input_decides() {
        let ctx = Context::default();
        ctx.data_mut(|data| data.insert_temp(id(), true));
        assert!(active(&ctx), "a finger until a mouse moves");
        assert!(!row_sense(&ctx).senses_drag());
        pass(&ctx, vec![Event::PointerMoved(egui::pos2(5.0, 5.0))]);
        assert!(!active(&ctx));
        assert!(row_sense(&ctx).senses_drag());
        let touch = |phase| Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(0),
            phase,
            pos: egui::pos2(9.0, 9.0),
            force: None,
        };
        // As the window system layer sends it: the touch and its pointer events together.
        pass(
            &ctx,
            vec![
                touch(egui::TouchPhase::Start),
                Event::PointerMoved(egui::pos2(9.0, 9.0)),
            ],
        );
        assert!(active(&ctx));
        pass(&ctx, vec![touch(egui::TouchPhase::End), Event::PointerGone]);
        assert!(active(&ctx), "lifting the finger changes nothing");
    }
}
