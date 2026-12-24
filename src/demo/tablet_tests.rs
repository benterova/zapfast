//! The tablet's shape and gestures, with the sample chats and a finger on the whole window.

use egui::{Event, Pos2, Rect, TouchPhase, Vec2, pos2, vec2};

use super::apply_flags;
use super::tests::app;
use crate::app::App;
use crate::touch::{axis, set_tablet};

const PORTRAIT: Vec2 = vec2(800.0, 1280.0);
const HALF: Vec2 = vec2(640.0, 800.0);
const LANDSCAPE: Vec2 = vec2(1280.0, 800.0);

struct Tablet {
    app: App,
    ctx: egui::Context,
    size: Vec2,
    time: f64,
    /// Nothing asked for a frame at once.
    sleeps: bool,
}

impl Tablet {
    fn new(size: Vec2, page: &str) -> Self {
        set_tablet(true);
        let mut app = app();
        let ctx = egui::Context::default();
        app.attach(&ctx);
        apply_flags(&mut app, Some(page));
        let mut tablet = Self {
            app,
            ctx,
            size,
            time: 0.0,
            sleeps: false,
        };
        tablet.rest(6);
        tablet
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 1.0 / 60.0;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            focused: true,
            events,
            ..Default::default()
        };
        crate::touch::announce(&self.ctx, &mut input);
        crate::touch::back(&mut input);
        axis::steer(&self.ctx, &mut input);
        let app = &mut self.app;
        let mut output = self.ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            app.background_frame(&ctx);
            app.frame_ui(ui);
        });
        output.textures_delta.clear();
        self.sleeps = output
            .viewport_output
            .values()
            .all(|view| view.repaint_delay > std::time::Duration::from_millis(400));
    }

    fn rest(&mut self, frames: usize) {
        for _ in 0..frames {
            self.frame(vec![]);
        }
    }

    fn touch(&mut self, phase: TouchPhase, pos: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let mut events = vec![Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(1),
            phase,
            pos,
            force: None,
        }];
        match phase {
            TouchPhase::Start => events.extend([Event::PointerMoved(pos), button(true)]),
            TouchPhase::Move => events.push(Event::PointerMoved(pos)),
            _ => events.extend([button(false), Event::PointerGone]),
        }
        self.frame(events);
    }

    fn tap(&mut self, pos: Pos2) {
        self.touch(TouchPhase::Start, pos);
        self.rest(2);
        self.touch(TouchPhase::End, pos);
        self.rest(30);
    }

    fn drag(&mut self, from: Pos2, way: Vec2) {
        self.touch(TouchPhase::Start, from);
        for step in 1..=20 {
            self.touch(TouchPhase::Move, from + way * (step as f32 / 20.0));
        }
        // The finger rests, so distance decides and not speed.
        self.rest(20);
        self.touch(TouchPhase::End, from + way);
        self.rest(40);
    }

    fn rect(&self, id: egui::Id) -> Option<Rect> {
        self.ctx.data(|data| data.get_temp::<Rect>(id))
    }

    fn bubble(&self, message: &str) -> Rect {
        let chat = self.app.open_chat.clone().expect("an open chat");
        self.rect(crate::ui::conversation::bubble_id(&chat, message).with("rect"))
            .expect("the message on the screen")
    }

    fn back(&mut self) {
        self.frame(vec![Event::Key {
            key: egui::Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::ALT,
        }]);
        self.rest(30);
    }

    fn typing(&self) -> bool {
        self.ctx.text_edit_focused()
    }
}

impl Drop for Tablet {
    fn drop(&mut self) {
        set_tablet(false);
    }
}

#[test]
fn one_pane_has_the_sections_at_the_bottom_and_two_panes_have_them_at_the_side() {
    for size in [PORTRAIT, HALF] {
        let mut tablet = Tablet::new(size, "chat");
        assert!(
            tablet.rect(crate::ui::rail::bar_id()).is_none(),
            "in a chat"
        );
        tablet.back();
        let bar = tablet
            .rect(crate::ui::rail::bar_id())
            .expect("the bar under the list");
        assert_eq!((bar.width(), bar.bottom()), (size.x, size.y));
        assert!(tablet.rect(crate::ui::rail::rect_id()).is_none());
        // Calls is the fourth of five.
        tablet.tap(pos2(size.x * 0.7, bar.center().y));
        assert_eq!(tablet.app.page, crate::model::Page::Calls);
        // A swipe to the right goes to the section before it.
        tablet.drag(pos2(size.x * 0.3, size.y * 0.8), vec2(size.x * 0.5, 5.0));
        assert!(tablet.app.page == crate::model::Page::Communities);
    }
    let tablet = Tablet::new(LANDSCAPE, "chat");
    assert!(tablet.rect(crate::ui::rail::bar_id()).is_none());
    let rail = tablet.rect(crate::ui::rail::rect_id()).expect("the rail");
    assert_eq!(rail.width(), crate::ui::rail::width());
    assert!(tablet.app.open_chat.is_some());
}

#[test]
fn a_swipe_to_the_right_replies_and_an_upright_one_does_not() {
    for size in [PORTRAIT, HALF, LANDSCAPE] {
        let mut tablet = Tablet::new(size, "chat");
        let on = tablet.bubble("ada-link").center();
        tablet.drag(on, vec2(40.0, 3.0));
        assert!(tablet.app.reply_to.is_none(), "too short");
        tablet.drag(on, vec2(20.0, 90.0));
        assert!(tablet.app.reply_to.is_none(), "it scrolled");
        assert!(!tablet.typing());
        let on = tablet
            .bubble("ada-link")
            .center()
            .min(size.to_pos2() - vec2(90.0, 90.0));
        tablet.drag(on, vec2(130.0, 10.0));
        let reply = tablet.app.reply_to.as_ref().expect("a reply");
        assert_eq!(reply.id, "ada-link");
        assert!(tablet.typing(), "the reply is typed next");
        assert!(tablet.app.open_chat.is_some());
    }
}

#[test]
fn a_swipe_from_the_edge_and_the_back_gesture_leave_the_chat() {
    let mut tablet = Tablet::new(PORTRAIT, "chat");
    tablet.drag(pos2(8.0, 500.0), vec2(150.0, 0.0));
    assert!(tablet.app.open_chat.is_some(), "not far enough");
    tablet.drag(pos2(8.0, 500.0), vec2(400.0, 10.0));
    assert!(tablet.app.open_chat.is_none());
    let mut tablet = Tablet::new(PORTRAIT, "chat");
    tablet.back();
    assert!(tablet.app.open_chat.is_none());
    // Two panes have nothing to go back to.
    let mut tablet = Tablet::new(LANDSCAPE, "chat");
    tablet.drag(pos2(500.0, 500.0), vec2(500.0, 10.0));
    assert!(tablet.app.open_chat.is_some());
}

#[test]
fn a_chat_opens_without_the_keyboard_and_scrolling_puts_it_away() {
    let mut tablet = Tablet::new(PORTRAIT, "chat");
    tablet.back();
    tablet.tap(pos2(400.0, 190.0));
    assert!(tablet.app.open_chat.is_some());
    assert!(!tablet.typing());
    tablet.tap(pos2(400.0, 1246.0));
    assert!(tablet.typing(), "a tap in the message field");
    tablet.drag(pos2(700.0, 300.0), vec2(0.0, 200.0));
    assert!(!tablet.typing());
}

#[test]
fn a_chat_is_archived_and_marked_with_a_swipe() {
    use crate::backend::Command;
    let mut tablet = Tablet::new(PORTRAIT, "chat");
    tablet.back();
    assert!(tablet.app.open_chat.is_none());
    tablet.app.backend.record_demo_commands();
    let archived = |tablet: &Tablet| {
        let commands = tablet.app.backend.take_demo_commands();
        commands
            .iter()
            .filter(|command| matches!(command, Command::SetArchived(_, true)))
            .count()
    };
    let unread = |tablet: &Tablet| {
        let chats = tablet.app.chats.iter();
        chats.filter(|chat| chat.looks_unread()).count()
    };
    let before = unread(&tablet);
    tablet.drag(pos2(400.0, 190.0), vec2(-60.0, 0.0));
    tablet.drag(pos2(400.0, 190.0), vec2(60.0, 0.0));
    assert_eq!(
        (archived(&tablet), unread(&tablet)),
        (0, before),
        "too short"
    );
    tablet.drag(pos2(400.0, 190.0), vec2(-200.0, 10.0));
    assert_eq!((archived(&tablet), unread(&tablet)), (1, before));
    let undo = tablet
        .app
        .toasts
        .last()
        .and_then(|toast| toast.undo.clone());
    assert!(undo.is_some_and(|(_, archived)| archived));
    let button = tablet
        .ctx
        .data(|data| data.get_temp::<egui::Rect>(crate::ui::toast_close_id(0)))
        .expect("the toast has a button");
    tablet.tap(button.center());
    let undone = tablet.app.backend.take_demo_commands();
    let undone = undone.iter();
    assert_eq!(
        undone
            .filter(|command| matches!(command, Command::SetArchived(_, false)))
            .count(),
        1
    );
    assert!(tablet.app.toasts.is_empty());
    tablet.drag(pos2(200.0, 190.0), vec2(200.0, 10.0));
    assert_eq!(archived(&tablet), 0);
    assert_ne!(unread(&tablet), before);
    assert!(tablet.app.open_chat.is_none(), "a swipe is no tap");
}

#[test]
fn the_window_rests_once_a_gesture_is_over() {
    let mut tablet = Tablet::new(PORTRAIT, "chat");
    tablet.drag(pos2(400.0, 500.0), vec2(120.0, 0.0));
    tablet.rest(120);
    assert!(tablet.sleeps, "{:?}", tablet.ctx.repaint_causes());
}
