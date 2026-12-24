use super::*;
use egui::{PointerButton, TouchPhase, pos2};

/// A page of rows as the home page has them, 60 frames a second, with the events the window system layer sends.
struct Screen {
    ctx: Context,
    size: Vec2,
    time: f64,
    touch: bool,
    steered: bool,
    page: State,
    /// Each row's top edge and state, and the one under the finger.
    rows: Vec<(f32, State)>,
    touched: usize,
    opened: usize,
    menus: usize,
    repaint: bool,
}

/// A scroll area named by `salt`.
fn show_named<R>(
    ui: &mut Ui,
    salt: impl egui::AsIdSalt,
    area: ScrollArea,
    axes: Vec2b,
    contents: impl FnOnce(&mut Ui) -> R,
) -> ScrollAreaOutput<R> {
    let id = ui.make_persistent_id(egui::IdSalt::new(&salt));
    show(ui, id, axes, area.id_salt(salt), contents)
}

const FRAME: f64 = 1.0 / 60.0;
/// On a card of the second row.
const CARD: Pos2 = pos2(420.0, 420.0);

impl Screen {
    fn new(size: Vec2) -> Self {
        let mut screen = Self {
            ctx: Context::default(),
            size,
            time: 0.0,
            touch: true,
            steered: true,
            page: State::default(),
            rows: Vec::new(),
            touched: 1,
            opened: 0,
            menus: 0,
            repaint: false,
        };
        for _ in 0..4 {
            screen.frame(vec![]);
        }
        screen
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += FRAME;
        let mut input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        super::super::announce(&self.ctx, &mut input);
        if self.steered {
            steer(&self.ctx, &mut input);
        }
        let ctx = self.ctx.clone();
        let output = ctx.run_ui(input, |ui| {
            super::super::note(ui.ctx());
            self.rows.clear();
            let up_down = Vec2b::new(false, true);
            let page = show_named(
                ui,
                "page",
                ScrollArea::vertical().auto_shrink(false),
                up_down,
                |ui| {
                    for row in 0..12 {
                        ui.allocate_space(vec2(100.0, 20.0));
                        let shelf = show_named(
                            ui,
                            ("shelf", row),
                            ScrollArea::horizontal(),
                            Vec2b::new(true, false),
                            |ui| {
                                ui.horizontal(|ui| {
                                    for _ in 0..30 {
                                        let card = ui.allocate_response(
                                            vec2(160.0, 210.0),
                                            egui::Sense::click(),
                                        );
                                        self.opened +=
                                            usize::from(card.clicked() && !card.long_touched());
                                        self.menus += usize::from(card.long_touched());
                                    }
                                });
                            },
                        );
                        self.rows.push((shelf.inner_rect.top(), shelf.state));
                    }
                },
            );
            self.page = page.state;
        });
        self.repaint = output
            .viewport_output
            .values()
            .any(|view| view.repaint_delay.is_zero());
    }

    fn pointer(&self, phase: TouchPhase, pos: Pos2) -> Vec<Event> {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let mut events = vec![];
        if self.touch {
            let (device_id, id) = (egui::TouchDeviceId(1), egui::TouchId(1));
            events.push(Event::Touch {
                device_id,
                id,
                phase,
                pos,
                force: None,
            });
        }
        match phase {
            TouchPhase::Start => events.extend([Event::PointerMoved(pos), button(true)]),
            TouchPhase::Move => events.push(Event::PointerMoved(pos)),
            TouchPhase::End | TouchPhase::Cancel => {
                events.extend([button(false), Event::PointerGone])
            }
        }
        events
    }

    fn send(&mut self, phase: TouchPhase, pos: Pos2) {
        let events = self.pointer(phase, pos);
        self.frame(events);
    }

    /// Where the page and the touched row are.
    fn at(&self) -> Vec2 {
        vec2(
            self.rows[self.touched].1.unclamped_offset().x,
            self.page.unclamped_offset().y,
        )
    }

    /// A place on a card, wherever the page is by now.
    fn aim(&mut self) -> Pos2 {
        self.touched = self.rows.iter().position(|(top, _)| *top > 200.0).unwrap();
        pos2(420.0, self.rows[self.touched].0 + 120.0)
    }

    fn speed(&self) -> Vec2 {
        vec2(
            self.rows[self.touched].1.velocity().x,
            self.page.velocity().y,
        )
    }

    /// Press at `from` and go `way` in `frames` frames. Returns the largest step of the content in one frame.
    fn press_and_move(&mut self, from: Pos2, way: Vec2, frames: usize) -> f32 {
        self.send(TouchPhase::Start, from);
        self.frame(vec![]);
        let mut largest = 0.0_f32;
        for frame in 1..=frames {
            let before = self.at();
            self.send(
                TouchPhase::Move,
                from + way * (frame as f32 / frames as f32),
            );
            largest = largest.max((self.at() - before).length());
        }
        largest
    }

    fn rest(&mut self, frames: usize) {
        for _ in 0..frames {
            self.frame(vec![]);
        }
    }
}

const SCREENS: [Vec2; 2] = [vec2(1280.0, 800.0), vec2(800.0, 1280.0)];

fn towards(degrees: f32, length: f32) -> Vec2 {
    // Up and to the left: both the page and the row have content there.
    -Vec2::angled(degrees.to_radians()) * length
}

#[test]
fn the_direction_is_judged_after_the_slop_and_vertical_wins_unless_clearly_sideways() {
    for sign in [
        vec2(1.0, 1.0),
        vec2(-1.0, 1.0),
        vec2(1.0, -1.0),
        vec2(-1.0, -1.0),
    ] {
        for (degrees, axis) in [
            (0.0, Axis::Row),
            (15.0, Axis::Row),
            (25.0, Axis::Row),
            (30.0, Axis::Row),
            (31.0, Axis::Page),
            (35.0, Axis::Page),
            (45.0, Axis::Page),
            (60.0, Axis::Page),
            (75.0, Axis::Page),
            (90.0, Axis::Page),
        ] {
            let way = towards(degrees, 1.0) * sign;
            assert_eq!(decide(way * (SLOP - 0.1)), None, "{degrees}");
            assert_eq!(decide(way * (SLOP + 0.1)), Some(axis), "{degrees}");
        }
    }
    assert_eq!(decide(Vec2::ZERO), None);
}

#[test]
fn a_finger_moves_the_row_or_the_page_and_never_both() {
    for size in SCREENS {
        for (degrees, row) in [
            (0.0, true),
            (15.0, true),
            (25.0, true),
            (35.0, false),
            (45.0, false),
            (60.0, false),
            (75.0, false),
            (90.0, false),
        ] {
            // Slow: 200 points in a second. Fast: in a tenth.
            for frames in [60, 6] {
                let name = format!("{size} {degrees} degrees in {frames} frames");
                let mut screen = Screen::new(size);
                let way = towards(degrees, 200.0);
                let largest = screen.press_and_move(CARD, way, frames);
                let step = 200.0 / frames as f32;
                assert!(
                    largest <= step * (1.0 + CATCH_UP) + 0.01,
                    "{name}: jumped {largest}"
                );
                let expected = if row {
                    vec2(-way.x, 0.0)
                } else {
                    vec2(0.0, -way.y)
                };
                assert!(
                    (screen.at() - expected).length() < 0.6,
                    "{name}: {:?}, not {expected:?}",
                    screen.at()
                );
                let lifted = screen.at();
                screen.send(TouchPhase::End, CARD + way);
                screen.rest(20);
                let glide = screen.at() - lifted;
                assert_eq!(if row { glide.y } else { glide.x }, 0.0, "{name}");
                assert!(
                    if row { glide.x } else { glide.y } > 5.0,
                    "{name}: no momentum, {glide:?}"
                );
                screen.rest(400);
                assert!(!screen.repaint, "{name}: still drawing");
                assert_eq!((screen.opened, screen.menus), (0, 0), "{name}");
            }
        }
    }
}

#[test]
fn the_axis_holds_until_the_finger_lifts() {
    for (first, then) in [(0.0, 90.0), (90.0, 0.0)] {
        let mut screen = Screen::new(SCREENS[0]);
        screen.press_and_move(CARD, towards(first, 60.0), 10);
        let corner = CARD + towards(first, 60.0);
        let before = screen.at();
        for step in 1..=20 {
            screen.send(TouchPhase::Move, corner + towards(then, step as f32 * 10.0));
        }
        let turned = screen.at() - before;
        assert_eq!(if first == 0.0 { turned.y } else { turned.x }, 0.0);
        // The next finger is judged afresh.
        screen.send(TouchPhase::End, corner + towards(then, 200.0));
        screen.rest(400);
        let card = screen.aim();
        let before = screen.at();
        screen.press_and_move(card, towards(then, 100.0), 10);
        let next = screen.at() - before;
        assert!(
            if then == 0.0 {
                next.x > 95.0 && next.y == 0.0
            } else {
                next.y > 95.0 && next.x == 0.0
            },
            "{next:?}"
        );
    }
}

#[test]
fn nothing_moves_before_the_decision_and_a_wobble_is_a_tap() {
    let mut screen = Screen::new(SCREENS[0]);
    screen.press_and_move(CARD, vec2(6.0, -7.0), 5);
    assert_eq!(screen.at(), Vec2::ZERO);
    screen.send(TouchPhase::End, CARD + vec2(6.0, -7.0));
    assert_eq!(screen.opened, 1);
    screen.rest(60);
    assert_eq!(screen.at(), Vec2::ZERO);
    // Barely past the slop: a drag, not a tap.
    screen.press_and_move(CARD, vec2(0.0, -10.5), 5);
    screen.send(TouchPhase::End, CARD + vec2(0.0, -10.5));
    assert_eq!(screen.opened, 1);
    // The system took the touch for itself.
    screen.press_and_move(CARD, vec2(0.0, -5.0), 5);
    screen.send(TouchPhase::Cancel, CARD + vec2(0.0, -5.0));
    assert_eq!(screen.opened, 1);
}

#[test]
fn press_and_hold_opens_the_menu_and_then_nothing_scrolls() {
    let mut screen = Screen::new(SCREENS[0]);
    screen.press_and_move(CARD, vec2(3.0, 4.0), 3);
    screen.rest(60);
    assert_eq!((screen.menus, screen.opened), (1, 0));
    for step in 1..=20 {
        screen.send(TouchPhase::Move, CARD - vec2(0.0, step as f32 * 10.0));
    }
    screen.send(TouchPhase::End, CARD - vec2(0.0, 200.0));
    assert_eq!(
        (screen.menus, screen.opened, screen.at()),
        (1, 0, Vec2::ZERO)
    );
}

#[test]
fn a_touch_stops_a_glide_for_good_and_opens_nothing() {
    for degrees in [0.0, 90.0] {
        let mut screen = Screen::new(SCREENS[0]);
        screen.press_and_move(CARD, towards(degrees, 150.0), 6);
        screen.send(TouchPhase::End, CARD + towards(degrees, 150.0));
        screen.rest(5);
        assert!(
            screen.speed().length() > 300.0,
            "{degrees}: {:?}",
            screen.speed()
        );
        let finger = screen.aim();
        screen.send(TouchPhase::Start, finger);
        let stopped = screen.at();
        screen.rest(5);
        assert_eq!(screen.at(), stopped, "{degrees}");
        screen.send(TouchPhase::End, finger);
        screen.rest(30);
        assert_eq!(screen.at(), stopped, "{degrees}: it went on");
        assert_eq!(screen.opened, 0);
        screen.send(TouchPhase::Start, finger);
        screen.frame(vec![]);
        screen.send(TouchPhase::End, finger);
        assert_eq!(screen.opened, 1, "the next tap opens");
    }
}

#[test]
fn a_glide_of_the_other_axis_does_not_come_back() {
    for (first, then) in [(0.0, 90.0), (90.0, 0.0)] {
        // With a slow start, and with the whole movement in the frame that also lifts the finger.
        for at_once in [false, true] {
            let mut screen = Screen::new(SCREENS[0]);
            screen.press_and_move(CARD, towards(first, 150.0), 6);
            screen.send(TouchPhase::End, CARD + towards(first, 150.0));
            screen.rest(5);
            let gliding = screen.touched;
            let card = screen.aim();
            screen.send(TouchPhase::Start, card);
            // The row that glides may be another one than the touched one only when the page moved.
            assert!(first == 90.0 || gliding == screen.touched);
            let stopped = screen.at();
            let end = card + towards(then, 100.0);
            if at_once {
                let mut events = screen.pointer(TouchPhase::Move, end);
                events.extend(screen.pointer(TouchPhase::End, end));
                screen.frame(events);
            } else {
                for step in 1..=10 {
                    screen.send(TouchPhase::Move, card + towards(then, step as f32 * 10.0));
                }
                screen.send(TouchPhase::End, end);
            }
            screen.rest(60);
            let moved = screen.at() - stopped;
            assert_eq!(
                if first == 0.0 { moved.x } else { moved.y },
                0.0,
                "{first} {at_once}"
            );
            assert_eq!(screen.opened, 0);
        }
    }
}

#[test]
fn a_mouse_and_a_wheel_do_what_they_did() {
    let mut screen = Screen::new(SCREENS[0]);
    // egui lets a mouse drag the content too once there is a touch screen, at once and by the innermost area.
    screen.touch = false;
    screen.press_and_move(CARD, vec2(-4.0, -4.0), 2);
    assert_eq!(screen.at(), vec2(4.0, 0.0));
    screen.send(TouchPhase::End, CARD - vec2(4.0, 4.0));
    screen.rest(400);
    let before = screen.at();
    screen.frame(vec![
        Event::PointerMoved(CARD),
        Event::MouseWheel {
            source: egui::MouseWheelSource::Wheel,
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -50.0),
            phase: TouchPhase::Move,
            modifiers: Default::default(),
        },
    ]);
    screen.rest(30);
    assert!((screen.at() - before - vec2(0.0, 50.0)).length() < 0.1);
}

#[test]
fn chips_in_a_page_behave_the_same() {
    for (degrees, sideways) in [(20.0, true), (40.0, false), (90.0, false)] {
        let ctx = Context::default();
        let screen = Screen::new(SCREENS[0]);
        let from = pos2(300.0, 20.0);
        let way = towards(degrees, 100.0);
        let (mut page, mut left) = (0.0, 0.0);
        let mut inputs = vec![
            vec![],
            vec![],
            vec![],
            screen.pointer(TouchPhase::Start, from),
        ];
        inputs.extend(
            (1..=20)
                .map(|step| screen.pointer(TouchPhase::Move, from + way * (step as f32 / 20.0))),
        );
        let mut start = None;
        for events in inputs {
            let mut input = RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, SCREENS[0])),
                events,
                ..Default::default()
            };
            super::super::announce(&ctx, &mut input);
            steer(&ctx, &mut input);
            let _ = ctx.run_ui(input, |ui| {
                super::super::note(ui.ctx());
                let up_down = Vec2b::new(false, true);
                let area = ScrollArea::vertical().auto_shrink(false);
                let output = show_named(ui, "page", area, up_down, |ui| {
                    crate::ui::widgets::chip_scroll_row(ui, "chips", |ui| {
                        ui.horizontal(|ui| {
                            left = ui.min_rect().left();
                            for _ in 0..40 {
                                let _ = ui.button("A chip");
                            }
                        })
                    });
                    ui.allocate_space(vec2(100.0, 3000.0));
                });
                page = output.state.unclamped_offset().y;
            });
            start.get_or_insert(left);
        }
        let row = start.unwrap_or_default() - left;
        assert_eq!(
            (row > 50.0, page > 50.0),
            (sideways, !sideways),
            "{degrees}: row {row}, page {page}"
        );
        assert!(row.abs() < 1.0 || page == 0.0);
    }
}

#[test]
fn a_flick_carries_as_far_as_without_the_decision() {
    // The same flick, at full speed and on a device that draws only every few finger events.
    for (length, frames) in [
        (150.0, 9),
        (150.0, 6),
        (150.0, 4),
        (150.0, 3),
        (150.0, 2),
        (40.0, 4),
        (40.0, 3),
        (20.0, 4),
    ] {
        let carried = [false, true].map(|steered| {
            let mut screen = Screen::new(SCREENS[0]);
            screen.steered = steered;
            screen.press_and_move(CARD, vec2(-length, 0.0), frames);
            screen.send(TouchPhase::End, CARD - vec2(length, 0.0));
            screen.rest(400);
            screen.at().x
        });
        eprintln!("{length} in {frames}: {carried:?}");
        assert!(
            carried[1] > 0.7 * carried[0],
            "{length} in {frames} frames: {carried:?}"
        );
    }
}

/// A page of 60 rows that a finger swipes, as the list of chats.
struct Rows {
    ctx: Context,
    time: f64,
    fits: bool,
    ways: Ways,
    page: State,
    swipe: Swipe,
    released: Vec<(f32, f32)>,
}

const ROW: Pos2 = pos2(300.0, 250.0);

impl Rows {
    fn new(fits: bool, ways: Ways) -> Self {
        let mut rows = Self {
            ctx: Context::default(),
            time: 0.0,
            fits,
            ways,
            page: State::default(),
            swipe: Swipe::default(),
            released: Vec::new(),
        };
        for _ in 0..4 {
            rows.frame(vec![]);
        }
        rows
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += FRAME;
        let mut input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(800.0, 1280.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        super::super::announce(&self.ctx, &mut input);
        steer(&self.ctx, &mut input);
        let ctx = self.ctx.clone();
        let _ = ctx.run_ui(input, |ui| {
            super::super::note(ui.ctx());
            let area = ScrollArea::vertical().auto_shrink(false);
            let count = if self.fits { 5 } else { 60 };
            let page = column(ui, "rows", area, |ui| {
                for row in 0..count {
                    let rect = egui::Rect::from_min_size(ui.cursor().min, vec2(800.0, 68.0));
                    let swipe = swipeable(ui, Id::unique(("row", row)), rect, self.ways);
                    if row == 3 {
                        self.swipe = swipe;
                    }
                    if let Some(speed) = swipe.released {
                        self.released.push((swipe.offset, speed));
                    }
                    ui.allocate_response(vec2(800.0, 68.0), egui::Sense::click());
                }
            });
            self.page = page.state;
        });
    }

    fn touch(&mut self, id: u64, phase: TouchPhase, pos: Pos2) {
        let mut events = vec![Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase,
            pos,
            force: None,
        }];
        // Only the first finger is the pointer.
        if id == 1 {
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            match phase {
                TouchPhase::Start => events.extend([Event::PointerMoved(pos), button(true)]),
                TouchPhase::Move => events.push(Event::PointerMoved(pos)),
                _ => events.extend([button(false), Event::PointerGone]),
            }
        }
        self.frame(events);
    }

    fn go(&mut self, way: Vec2, frames: usize) {
        self.touch(1, TouchPhase::Start, ROW);
        for frame in 1..=frames {
            let part = frame as f32 / frames as f32;
            self.touch(1, TouchPhase::Move, ROW + way * part);
        }
    }
}

#[test]
fn a_swipeable_follows_a_sideways_finger_and_the_page_an_upright_one() {
    // Also where the page has nothing to scroll.
    for fits in [false, true] {
        for degrees in [0.0, 15.0, 25.0, 35.0, 45.0, 60.0, 75.0, 90.0] {
            for frames in [40, 6] {
                let name = format!("{degrees} degrees in {frames} frames, fits: {fits}");
                let mut rows = Rows::new(fits, Ways::Both);
                let way = towards(degrees, 200.0);
                rows.go(way, frames);
                if degrees < 30.0 {
                    assert!(
                        (rows.swipe.offset - way.x).abs() < 0.6,
                        "{name}: {:?}",
                        rows.swipe
                    );
                    assert_eq!(rows.page.unclamped_offset().y, 0.0, "{name}");
                } else {
                    assert_eq!(rows.swipe.offset, 0.0, "{name}");
                    if !fits {
                        assert!(
                            (rows.page.unclamped_offset().y + way.y).abs() < 0.6,
                            "{name}"
                        );
                    }
                }
                rows.touch(1, TouchPhase::End, ROW + way);
                assert_eq!(
                    rows.released.len(),
                    usize::from(degrees < 30.0),
                    "{name}: once"
                );
                for _ in 0..30 {
                    rows.frame(vec![]);
                }
                assert_eq!(rows.swipe.offset, 0.0, "{name}: back in its place");
                assert_eq!(
                    rows.released.len(),
                    usize::from(degrees < 30.0),
                    "{name}: once"
                );
            }
        }
    }
}

#[test]
fn a_swipe_goes_only_the_ways_it_has() {
    let mut rows = Rows::new(false, Ways::Right);
    rows.go(vec2(-200.0, 0.0), 12);
    assert_eq!(rows.swipe.offset, 0.0);
    rows.touch(1, TouchPhase::End, ROW - vec2(200.0, 0.0));
    assert!(rows.released.is_empty());
    let mut rows = Rows::new(false, Ways::Right);
    rows.go(vec2(200.0, 0.0), 12);
    assert!((rows.swipe.offset - 200.0).abs() < 0.6);
}

#[test]
fn a_second_finger_ends_a_swipe_without_a_result() {
    let mut rows = Rows::new(false, Ways::Both);
    rows.go(vec2(-150.0, 0.0), 12);
    assert!(rows.swipe.offset < -100.0);
    rows.touch(2, TouchPhase::Start, pos2(500.0, 700.0));
    for _ in 0..30 {
        rows.frame(vec![]);
    }
    assert_eq!(rows.swipe.offset, 0.0);
    rows.touch(2, TouchPhase::End, pos2(500.0, 700.0));
    rows.touch(1, TouchPhase::End, ROW - vec2(150.0, 0.0));
    rows.frame(vec![]);
    assert!(rows.released.is_empty());
}

#[test]
fn a_view_closes_after_a_third_of_its_width_or_a_flick() {
    assert!(carried(300.0, 0.0, 800.0));
    assert!(!carried(200.0, 0.0, 800.0));
    assert!(carried(60.0, 900.0, 800.0));
    assert!(!carried(300.0, -900.0, 800.0), "thrown back");
    assert!(carried(-300.0, -900.0, 800.0));
    assert!(!carried(10.0, 900.0, 800.0));
}
