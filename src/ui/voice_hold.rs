//! Hold the microphone to record a voice message, as on the phone: letting go sends it, sliding to the left throws it
//! away, and sliding up keeps the recording going without the finger. A short tap still starts a recording that
//! stays until it is sent or discarded.

use egui::{Pos2, Rect, Sense, Vec2, pos2, vec2};

use crate::app::App;
use crate::model::Action;
use crate::theme::{self, Icon};

/// How long the finger stays on the button before it records, in seconds.
const HOLD: f64 = 0.25;
/// How far to the left cancels, and how far up locks, in points.
const CANCEL: f32 = 110.0;
const LOCK: f32 = 80.0;
/// A recording shorter than this is a tap that took too long, in seconds.
const SHORTEST: f32 = 0.7;

/// What the finger that records has come to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    Recording,
    Cancelled,
    Locked,
    TooShort,
    Sent,
}

fn held(moved: Vec2, down: bool, seconds: f32) -> Held {
    if moved.x <= -CANCEL && moved.x.abs() >= moved.y.abs() {
        Held::Cancelled
    } else if moved.y <= -LOCK {
        Held::Locked
    } else if down {
        Held::Recording
    } else if seconds < SHORTEST {
        Held::TooShort
    } else {
        Held::Sent
    }
}

/// Whether a finger has now been on the microphone's button long enough.
pub(super) fn started(ui: &egui::Ui, button: &egui::Response) -> bool {
    if !crate::touch::tablet()
        || !crate::touch::active(ui.ctx())
        || !button.is_pointer_button_down_on()
    {
        return false;
    }
    let (now, since) = ui.input(|input| (input.time, input.pointer.press_start_time()));
    let left = since.map_or(HOLD, |since| HOLD - (now - since));
    if left > 0.0 {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
    left <= 0.0
}

/// The composer while a finger records: the light and the time, the way out to the left, and the microphone under
/// the finger with the lock above it.
pub(super) fn strip(
    app: &mut App,
    ui: &mut egui::Ui,
    origin: Pos2,
    height: f32,
    elapsed: std::time::Duration,
    listening: bool,
) {
    let palette = app.palette;
    let (down, at) = ui.input(|input| {
        (
            input.pointer.any_down(),
            input.pointer.latest_pos().unwrap_or(origin),
        )
    });
    let moved = at - origin;
    let state = held(moved, down, elapsed.as_secs_f32());
    if state != Held::Recording {
        app.voice_hold = None;
        ui.ctx().request_repaint();
    }
    match state {
        Held::Recording | Held::Locked => {}
        Held::Cancelled => app.actions.push(Action::CancelRecording),
        Held::TooShort => {
            app.actions.push(Action::CancelRecording);
            let hint = crate::i18n::gettext(app.locale, "Hold to record, release to send");
            app.toast(hint);
        }
        Held::Sent => app.actions.push(Action::SendRecording),
    }
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let middle = rect.center().y;
    let light = palette
        .danger
        .gamma_multiply(if listening { 1.0 } else { 0.4 });
    ui.painter()
        .circle_filled(pos2(rect.left() + 24.0, middle), 5.0, light);
    ui.painter().text(
        pos2(rect.left() + 42.0, middle),
        egui::Align2::LEFT_CENTER,
        crate::util::duration(elapsed.as_secs() as u32),
        theme::tabular(fastframe_fonts::Weight::Medium, 15.0),
        palette.text,
    );
    let slid = (-moved.x).clamp(0.0, CANCEL);
    let label = crate::i18n::gettext(app.locale, "Slide to cancel");
    let ink = palette.secondary.gamma_multiply(1.0 - 0.7 * slid / CANCEL);
    let words = ui.painter().text(
        pos2(rect.center().x - 0.6 * slid + 10.0, middle),
        egui::Align2::CENTER_CENTER,
        label,
        theme::regular(14.0),
        ink,
    );
    theme::paint_icon(
        ui,
        Icon::ChevronLeft,
        Rect::from_center_size(pos2(words.left() - 14.0, middle), Vec2::splat(18.0)),
        18.0,
        ink,
    );
    // Over the messages: larger than the button, so it shows around the finger.
    let up = (-moved.y).clamp(0.0, LOCK);
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("voice-hold"),
    ));
    let over = egui::UiBuilder::new().layer_id(painter.layer_id());
    let mic = pos2(origin.x - slid, middle);
    painter.circle_filled(mic, 38.0, palette.accent);
    let lock = Rect::from_center_size(pos2(origin.x, middle - 96.0 - 0.2 * up), vec2(44.0, 64.0));
    painter.rect_filled(lock, 22.0, palette.overlay);
    let mut above = ui.new_child(over);
    above.set_clip_rect(ui.ctx().content_rect());
    let icon = |at: Pos2, size: f32| Rect::from_center_size(at, Vec2::splat(size));
    theme::paint_icon(&above, Icon::Mic, icon(mic, 28.0), 28.0, palette.on_accent);
    theme::paint_icon(
        &above,
        Icon::Lock,
        icon(lock.center() - vec2(0.0, 12.0), 18.0),
        18.0,
        palette.text,
    );
    theme::paint_icon(
        &above,
        Icon::ChevronUp,
        icon(lock.center() + vec2(0.0, 14.0), 18.0),
        18.0,
        palette.secondary,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_finger_that_records_sends_cancels_or_locks() {
        let still = vec2(3.0, -4.0);
        assert_eq!(held(still, true, 5.0), Held::Recording);
        assert_eq!(held(still, false, 5.0), Held::Sent);
        assert_eq!(held(still, false, 0.4), Held::TooShort);
        assert_eq!(held(vec2(-60.0, 0.0), true, 5.0), Held::Recording);
        assert_eq!(held(vec2(-60.0, 0.0), false, 5.0), Held::Sent);
        assert_eq!(held(vec2(-111.0, -20.0), true, 5.0), Held::Cancelled);
        assert_eq!(held(vec2(-20.0, -81.0), true, 5.0), Held::Locked);
        assert_eq!(held(vec2(-20.0, -81.0), false, 0.1), Held::Locked);
    }
}
