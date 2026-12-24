//! One finger gesture, one axis. A row that scrolls sideways inside a page that scrolls up and down used to take
//! every drag that started on it, whatever its direction, because egui gives a drag to the innermost scroll area at
//! the moment of the press.
//!
//! As on Android, nothing moves until the finger has gone [`SLOP`] points. Then the direction is judged once and
//! holds until the finger lifts: the row only for a clearly sideways movement ([`SIDEWAYS`]), else the page. Until
//! then egui is not told that the finger moves, so a small wobble is still a tap or a press and hold. The distance
//! held back is given out little by little as the finger goes on, so the content catches up without a jump.
//!
//! The same judgement serves swipes: a view can register a rectangle on a page that answers a sideways finger
//! ([`swipeable`]), such as a message that is swiped to reply. The page then stands still and the view reads how far
//! the finger went.
//!
//! Only presses that egui gave to such a row or page are treated this way. The mouse, the wheel, the touchpad, and a
//! finger anywhere else are left alone.

use egui::scroll_area::{ScrollAreaOutput, State};
use egui::{Context, Event, Id, Pos2, RawInput, Rect, ScrollArea, Sense, Ui, Vec2, Vec2b, vec2};

/// How far a finger goes before its direction is judged, in points. Android waits for 8.
pub const SLOP: f32 = 10.0;
/// The movement is sideways if it goes at least this many times as far across as up or down: within 30.5 degrees of
/// horizontal.
pub const SIDEWAYS: f32 = 1.7;
/// How much of the distance held back is given out for each point the finger goes on.
const CATCH_UP: f32 = 0.5;
/// A touch that stops something faster than this, in points a second, only stops it: it is no tap.
const GLIDING: f32 = 50.0;
/// How long something swiped takes to go back to its place, in seconds.
const SETTLE: f64 = 0.17;
/// The speed of a swipe is measured over its last moments, in seconds.
const SPEED_WINDOW: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Row,
    Page,
}

/// Which way a finger goes that is `offset` away from where it came down. `None` while it is too early to say.
pub fn decide(offset: Vec2) -> Option<Axis> {
    if offset.length() < SLOP {
        None
    } else if offset.x.abs() >= SIDEWAYS * offset.y.abs() {
        Some(Axis::Row)
    } else {
        Some(Axis::Page)
    }
}

/// The directions a rectangle can be swiped in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ways {
    Right,
    Left,
    Both,
}

impl Ways {
    fn allow(self, across: f32) -> bool {
        match self {
            Self::Right => across > 0.0,
            Self::Left => across < 0.0,
            Self::Both => true,
        }
    }
}

/// How a swipeable rectangle stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Swipe {
    /// How far it is from its place, in points; to the right is positive.
    pub offset: f32,
    /// The finger let go in this pass: its speed in points a second.
    pub released: Option<f32>,
    /// A finger is moving it, or just let go.
    pub moving: bool,
}

#[derive(Clone, Copy)]
struct Target {
    id: Id,
    page: Id,
    rect: Rect,
    ways: Ways,
}

#[derive(Clone, Copy)]
struct Gesture {
    /// The scroll areas: the row under the finger and the page around it.
    row: Id,
    page: Id,
    /// Where the finger came down, and where it is.
    origin: Pos2,
    finger: Pos2,
    /// Where egui believes the finger is.
    told: Pos2,
    axis: Option<Axis>,
    /// The way still held back: a direction and a distance.
    behind: Vec2,
    left: f32,
    /// The touch stopped a glide, so it must not open anything.
    stopped_glide: bool,
    /// The finger lifted, or a press and hold took it. The areas are held still for this one pass more.
    over: bool,
    /// What a sideways finger swipes, when it is not a row that scrolls. `row` is then its id.
    swipe: Option<Ways>,
    /// How far the swipe is, and the last places of the finger with their times.
    swiped: f32,
    trail: [(f64, f32); 6],
    /// A second finger came down, or the system took the touch: the swipe does nothing.
    cancelled: bool,
}

impl Gesture {
    fn swiping(&self) -> bool {
        self.swipe.is_some() && self.axis == Some(Axis::Row)
    }

    /// The finger of a swipe moved: what is swiped stays on its side of its place.
    fn swiped_to(&mut self, told: Pos2, at: f64) {
        if self.cancelled {
            return;
        }
        let across = told.x - self.origin.x;
        let side = if self.behind.x < 0.0 { -1.0 } else { 1.0 };
        self.swiped = (across * side).max(0.0) * side;
        self.trail.rotate_left(1);
        self.trail[self.trail.len() - 1] = (at, self.finger.x);
    }

    /// The speed of the finger across, in points a second.
    fn speed(&self, now: f64) -> f32 {
        let (last_at, last) = self.trail[self.trail.len() - 1];
        let first = self.trail.iter().find(|(at, _)| now - at <= SPEED_WINDOW);
        match first {
            Some((at, x)) if last_at - at > 0.004 => (last - x) / (last_at - at) as f32,
            _ => 0.0,
        }
    }

    /// The scroll area that moves.
    fn moving(&self) -> Option<Id> {
        self.axis.map(|axis| {
            if axis == Axis::Row {
                self.row
            } else {
                self.page
            }
        })
    }

    /// The finger moved. Returns where egui should believe it is, or nothing while undecided.
    fn moved(&mut self, to: Pos2) -> Option<Pos2> {
        if self.axis.is_none() {
            self.finger = to;
            let mut axis = decide(to - self.origin)?;
            if axis == Axis::Row
                && self
                    .swipe
                    .is_some_and(|ways| !ways.allow(to.x - self.origin.x))
            {
                axis = Axis::Page;
            }
            self.axis = Some(axis);
            let ahead = to - self.told;
            self.left = ahead.length().min(SLOP);
            self.behind = ahead.normalized();
        } else {
            self.left = (self.left - CATCH_UP * (to - self.finger).length()).max(0.0);
            self.finger = to;
        }
        let told = to - self.behind * self.left;
        // egui is not told about a swipe, so the page stands still.
        if !self.swiping() {
            self.told = told;
        }
        Some(told)
    }
}

#[derive(Clone, Default)]
struct Tracker {
    /// Rows with more to show than fits, each with the page around it, as drawn in this pass.
    rows: Vec<(Id, Id)>,
    /// The pages being drawn, outermost first.
    pages: Vec<Id>,
    /// What can be swiped, as drawn in this pass: the last one under the finger is the one.
    targets: Vec<Target>,
    gesture: Option<Gesture>,
    /// What goes back to its place: from how far, and since when.
    settling: Option<(Id, f32, f64)>,
}

fn tracker<R>(ctx: &Context, use_it: impl FnOnce(&mut Tracker) -> R) -> R {
    ctx.data_mut(|data| use_it(data.get_temp_mut_or_default(Id::unique("touch-axis"))))
}

/// The widget with which egui lets a finger drag the scroll area `area`.
fn handle(area: Id) -> Id {
    area.with("area")
}

/// The same for a page whose content fits, which egui gives no drag.
fn still_handle(area: Id) -> Id {
    area.with("still-area")
}

/// Call once for each pass, before anything is drawn: notices when egui gives a finger to a row.
pub(super) fn note(ctx: &Context) {
    let (press, touch) = ctx.input(|input| {
        let pointer = &input.pointer;
        let press = pointer
            .any_down()
            .then(|| pointer.press_origin().zip(pointer.latest_pos()))
            .flatten();
        (press, input.any_touches())
    });
    let started = ctx.drag_started_id();
    let dragged = ctx.dragged_id();
    let now = ctx.input(|input| input.time);
    let new = tracker(ctx, |tracker| {
        let rows = std::mem::take(&mut tracker.rows);
        let targets = std::mem::take(&mut tracker.targets);
        tracker.pages.clear();
        tracker.gesture = tracker.gesture.filter(|gesture| !gesture.over);
        if let Some(gesture) = &mut tracker.gesture {
            let ours = match gesture.swipe {
                Some(_) => [handle(gesture.page), still_handle(gesture.page)],
                None => [handle(gesture.row); 2],
            };
            let taken = gesture.axis.is_none() && !dragged.is_some_and(|id| ours.contains(&id));
            gesture.over = press.is_none() || taken;
            if gesture.over && gesture.swiping() && !gesture.cancelled {
                tracker.settling = Some((gesture.row, gesture.swiped, now));
            }
        }
        let ((origin, told), started) = (press.filter(|_| touch)?, started?);
        if tracker.gesture.is_some() {
            return None;
        }
        let row = rows.into_iter().find(|(row, _)| handle(*row) == started);
        let (row, page, swipe) = match row {
            Some((row, page)) => (row, page, None),
            None => {
                let target = targets.into_iter().rev().find(|target| {
                    [handle(target.page), still_handle(target.page)].contains(&started)
                        && target.rect.contains(origin)
                })?;
                (target.id, target.page, Some(target.ways))
            }
        };
        Some(Gesture {
            row,
            page,
            swipe,
            swiped: 0.0,
            trail: [(f64::NEG_INFINITY, 0.0); 6],
            cancelled: false,
            origin,
            finger: told,
            told,
            axis: None,
            behind: Vec2::ZERO,
            left: 0.0,
            stopped_glide: false,
            over: false,
        })
    });
    if let Some(mut gesture) = new {
        gesture.stopped_glide = [gesture.row, gesture.page].iter().any(|area| {
            State::load(ctx, *area).is_some_and(|state| state.velocity().length() > GLIDING)
        });
        tracker(ctx, |tracker| tracker.gesture = Some(gesture));
    }
}

/// Call before each frame with the input egui is about to get: holds a finger on a row back until its direction is
/// clear and hands the drag to the page if it goes up or down.
pub fn steer(ctx: &Context, input: &mut RawInput) {
    let Some(mut gesture) = tracker(ctx, |tracker| tracker.gesture).filter(|gesture| !gesture.over)
    else {
        return;
    };
    let mut lifted = false;
    let mut cancelled = false;
    let now = input.time.unwrap_or_else(|| ctx.input(|input| input.time));
    let mut events = Vec::with_capacity(input.events.len() + 3);
    // Tells egui that this is no click, without moving anything: it counts how far each step is from the press.
    let no_click = |events: &mut Vec<Event>, gesture: &Gesture| {
        events.push(Event::PointerMoved(gesture.origin + vec2(0.0, 1000.0)));
        events.push(Event::PointerMoved(gesture.told));
    };
    if std::mem::take(&mut gesture.stopped_glide) {
        no_click(&mut events, &gesture);
    }
    for mut event in input.events.drain(..) {
        match &mut event {
            Event::Touch {
                phase: egui::TouchPhase::Cancel,
                ..
            } => {
                cancelled = true;
                stop_swipe(ctx, &mut gesture, now);
            }
            Event::Touch {
                phase: egui::TouchPhase::Start,
                ..
            } => stop_swipe(ctx, &mut gesture, now),
            Event::PointerMoved(pos) if !lifted => {
                let undecided = gesture.axis.is_none();
                let Some(told) = gesture.moved(*pos) else {
                    continue;
                };
                if undecided {
                    no_click(&mut events, &gesture);
                    if gesture.axis == Some(Axis::Page) && gesture.swipe.is_none() {
                        ctx.set_dragged_id(handle(gesture.page));
                    }
                }
                if gesture.swiping() {
                    gesture.swiped_to(told, now);
                    continue;
                }
                *pos = told;
            }
            Event::PointerButton {
                pos,
                pressed: false,
                ..
            } if !lifted => {
                if cancelled {
                    no_click(&mut events, &gesture);
                }
                *pos = gesture.told;
                lifted = true;
            }
            _ => {}
        }
        events.push(event);
    }
    input.events = events;
    tracker(ctx, |tracker| tracker.gesture = Some(gesture));
}

/// A swipe that will do nothing goes back to its place at once.
fn stop_swipe(ctx: &Context, gesture: &mut Gesture, now: f64) {
    if gesture.swiping() && !std::mem::replace(&mut gesture.cancelled, true) {
        tracker(ctx, |tracker| {
            tracker.settling = Some((gesture.row, gesture.swiped, now));
        });
    }
}

/// Let a finger swipe `rect` sideways on the page being drawn, as long as this is called in every pass. Returns how
/// it stands.
pub fn swipeable(ui: &Ui, id: Id, rect: Rect, ways: Ways) -> Swipe {
    let rect = rect.intersect(ui.clip_rect());
    if ui.is_enabled() && rect.is_positive() {
        tracker(ui.ctx(), |tracker| {
            if let Some(&page) = tracker.pages.last() {
                tracker.targets.push(Target {
                    id,
                    page,
                    rect,
                    ways,
                });
            }
        });
    }
    swiped(ui.ctx(), id)
}

/// How the swipeable `id` stands.
pub fn swiped(ctx: &Context, id: Id) -> Swipe {
    let now = ctx.input(|input| input.time);
    let (gesture, settling) = tracker(ctx, |tracker| (tracker.gesture, tracker.settling));
    if let Some(gesture) =
        gesture.filter(|gesture| gesture.row == id && gesture.swiping() && !gesture.cancelled)
    {
        return Swipe {
            offset: gesture.swiped,
            released: gesture.over.then(|| gesture.speed(now)),
            moving: true,
        };
    }
    let offset = settling
        .filter(|(settling, ..)| *settling == id)
        .map(|(_, from, since)| (from, ((now - since) / SETTLE) as f32));
    match offset {
        Some((from, part)) if part < 1.0 => {
            ctx.request_repaint();
            Swipe {
                offset: from * (1.0 - part.max(0.0)).powi(3),
                ..Swipe::default()
            }
        }
        Some(_) => {
            tracker(ctx, |tracker| tracker.settling = None);
            Swipe::default()
        }
        None => Swipe::default(),
    }
}

/// Whether a swipe let go at `offset` with `speed` closes a view `width` wide.
pub fn carried(offset: f32, speed: f32, width: f32) -> bool {
    let (offset, speed) = (offset.abs(), speed * offset.signum());
    offset > 0.3 * width && speed > -200.0 || offset > 24.0 && speed > 500.0
}

/// The view that owns the swipeable `id` moves it from here, so it does not go back to its place.
pub fn keep(ctx: &Context, id: Id) {
    tracker(ctx, |tracker| {
        tracker.settling = tracker.settling.filter(|(settling, ..)| *settling != id);
    });
}

/// Whether the scroll area `id` must stand still because the finger is on a row and does not move this one.
fn held(ctx: &Context, id: Id) -> bool {
    let still = tracker(ctx, |tracker| {
        tracker.gesture.is_some_and(|gesture| {
            (id == gesture.row || id == gesture.page) && gesture.moving() != Some(id)
        })
    });
    still
        // One that springs back from beyond its edge gets there by itself.
        && State::load(ctx, id).is_some_and(|state| state.velocity() != Vec2::ZERO && state.overscroll() == Vec2::ZERO)
}

/// Show `area`, whose id is `id` and which scrolls along `axes`, as part of the gestures above.
pub fn show<R>(
    ui: &mut Ui,
    id: Id,
    axes: Vec2b,
    area: ScrollArea,
    contents: impl FnOnce(&mut Ui) -> R,
) -> ScrollAreaOutput<R> {
    around(ui, id, axes, |ui| area.show(ui, contents))
}

/// A page that scrolls up and down, named by `salt`.
pub fn column<R>(
    ui: &mut Ui,
    salt: impl egui::AsIdSalt,
    area: ScrollArea,
    contents: impl FnOnce(&mut Ui) -> R,
) -> ScrollAreaOutput<R> {
    let id = ui.make_persistent_id(egui::IdSalt::new(&salt));
    show(
        ui,
        id,
        Vec2b::new(false, true),
        area.id_salt(salt),
        contents,
    )
}

/// A row that scrolls sideways, named by `salt`.
pub fn row<R>(
    ui: &mut Ui,
    salt: impl egui::AsIdSalt,
    area: ScrollArea,
    contents: impl FnOnce(&mut Ui) -> R,
) -> ScrollAreaOutput<R> {
    let id = ui.make_persistent_id(egui::IdSalt::new(&salt));
    show(
        ui,
        id,
        Vec2b::new(true, false),
        area.id_salt(salt),
        contents,
    )
}

/// The same for a page that scrolls up and down and is shown in another way, such as by rows.
pub fn page<R>(
    ui: &mut Ui,
    id: Id,
    show: impl FnOnce(&mut Ui) -> ScrollAreaOutput<R>,
) -> ScrollAreaOutput<R> {
    around(ui, id, Vec2b::new(false, true), show)
}

/// The same for any scroll area that is shown in another way.
pub fn around<R>(
    ui: &mut Ui,
    id: Id,
    axes: Vec2b,
    show: impl FnOnce(&mut Ui) -> ScrollAreaOutput<R>,
) -> ScrollAreaOutput<R> {
    // egui keeps the speed of a scroll area to itself, but ends a glide with less than this left to go.
    let normal = ui.spacing().scroll;
    if held(ui.ctx(), id) {
        ui.spacing_mut().scroll.kinetic.stop_distance = f32::INFINITY;
    }
    if super::tablet() && super::active(ui.ctx()) {
        // A finger drags the page itself; the bar only says where it is.
        let scroll = &mut ui.spacing_mut().scroll;
        scroll.bar_width = 3.0;
        scroll.floating_width = 3.0;
    }
    if axes.y {
        tracker(ui.ctx(), |tracker| tracker.pages.push(id));
        let fits = ui
            .ctx()
            .data(|data| data.get_temp::<bool>(still_handle(id)));
        if fits == Some(true) && super::active(ui.ctx()) {
            ui.interact(
                ui.available_rect_before_wrap(),
                still_handle(id),
                Sense::drag(),
            );
        }
    }
    let output = show(ui);
    ui.spacing_mut().scroll = normal;
    if axes.y
        && ui.ctx().is_being_dragged(handle(id))
        && ui.input(|input| input.any_touches() && input.pointer.is_decidedly_dragging())
        && !tracker(ui.ctx(), |tracker| {
            tracker.gesture.is_some_and(|gesture| gesture.swiping())
        })
        && ui.ctx().text_edit_focused()
    {
        // Whoever scrolls reads: the keyboard gives its room back.
        ui.memory_mut(|memory| memory.stop_text_input());
    }
    debug_assert_eq!(output.id, id, "the scroll area has another id");
    if axes.y {
        let fits = output.content_size.y <= output.inner_rect.height();
        ui.ctx()
            .data_mut(|data| data.insert_temp(still_handle(id), fits));
        tracker(ui.ctx(), |tracker| tracker.pages.pop());
    } else if axes.x && output.content_size.x > output.inner_rect.width() {
        tracker(ui.ctx(), |tracker| {
            if let Some(page) = tracker.pages.last() {
                tracker.rows.push((id, *page));
            }
        });
    }
    output
}

#[cfg(test)]
#[path = "axis_tests.rs"]
mod tests;
