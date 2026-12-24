//! Breaks the input method's echo while a text field has focus.
//!
//! On Wayland winit reports every `done` of the text-input protocol as an
//! empty preedit, even when nothing is being composed. egui-winit, for its
//! part, sends the text field's cursor rectangle again (and commits it)
//! after every frame that had any input event. An input method such as
//! fcitx5 answers each commit with another `done`, so the empty preedit,
//! the rectangle and the `done` chase each other at the display's rate for
//! as long as the window is focused with a field in it: about half a core
//! on a 144 Hz panel (#1153).
//!
//! An empty preedit means "clear the composition", and egui's text field
//! ignores one while nothing is composed. So [`ImeEcho`] drops exactly
//! those before egui sees them: the frame then carries no event, egui-winit
//! leaves the rectangle alone, and the loop stops. Every other IME event,
//! and an empty preedit that ends a composition, passes untouched.

/// The egui plugin that drops empty preedits outside a composition.
#[derive(Default)]
pub struct ImeEcho {
    composing: bool,
}

impl ImeEcho {
    /// Whether `event` reaches egui, following the composition as it goes.
    fn keep(&mut self, event: &egui::Event) -> bool {
        let egui::Event::Ime(ime) = event else {
            return true;
        };
        match ime {
            egui::ImeEvent::Preedit { text, .. } if text.is_empty() => {
                std::mem::replace(&mut self.composing, false)
            }
            egui::ImeEvent::Preedit { .. } => {
                self.composing = true;
                true
            }
            egui::ImeEvent::Commit(_) => {
                self.composing = false;
                true
            }
            _ => true,
        }
    }
}

impl egui::plugin::Plugin for ImeEcho {
    fn debug_name(&self) -> &'static str {
        "zapfast-ime-echo"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if !input.focused {
            self.composing = false;
        }
        input.events.retain(|event| self.keep(event));
        ctx.data_mut(|data| data.insert_temp(composing_id(), self.composing));
    }
}

/// Whether the input method has a composition in the text field.
fn composing_id() -> egui::Id {
    egui::Id::unique("ime-composing")
}

/// The text around the cursor, with the byte offsets of the cursor and of the other end of the selection.
pub type Surrounding = (String, usize, usize);

/// How much of a text the input method gets on either side of the cursor, in characters. The Wayland protocol takes
/// at most 4000 bytes, and a character has four at most.
const AROUND: usize = 450;

/// What the input method learns about the text field that has the focus. The on-screen keyboard completes and
/// replaces words with it, and shows the text under its magnifier. `None` while a composition is in the field: the
/// protocol wants the text without it, which is the one sent before.
pub fn surrounding(ctx: &egui::Context, app: &crate::app::App) -> Option<Surrounding> {
    let field = ctx.memory(|memory| memory.focused())?;
    if ctx.data(|data| data.get_temp::<bool>(composing_id())) == Some(true) {
        return None;
    }
    // The other fields are left out, among them the passwords.
    let text = crate::ui::field_text(app, field).unwrap_or_default();
    let range = egui::TextEdit::load_state(ctx, field)
        .and_then(|state| state.cursor.char_range())
        .map_or((0, 0), |range| {
            (range.primary.index.0, range.secondary.index.0)
        });
    Some(around(text, range.0, range.1))
}

/// The part of `text` around the character `cursor`, with both ends of the selection in bytes of that part.
fn around(text: &str, cursor: usize, anchor: usize) -> Surrounding {
    let from = cursor.saturating_sub(AROUND);
    let part: String = text.chars().skip(from).take(2 * AROUND).collect();
    let byte = |at: usize| {
        part.char_indices()
            .nth(at.saturating_sub(from))
            .map_or(part.len(), |(byte, _)| byte)
    };
    let (cursor, anchor) = (byte(cursor), byte(anchor));
    (part, cursor, anchor)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preedit(text: &str) -> egui::Event {
        egui::Event::Ime(egui::ImeEvent::Preedit {
            text: text.into(),
            active_range_chars: None,
        })
    }

    fn commit(text: &str) -> egui::Event {
        egui::Event::Ime(egui::ImeEvent::Commit(text.into()))
    }

    #[test]
    fn the_input_method_gets_the_text_around_the_cursor() {
        assert_eq!(
            around("na\u{ef}ve ok", 5, 5),
            ("na\u{ef}ve ok".into(), 6, 6)
        );
        assert_eq!(
            around("na\u{ef}ve ok", 5, 2),
            ("na\u{ef}ve ok".into(), 6, 2)
        );
        assert_eq!(around("", 0, 0), (String::new(), 0, 0));
        let long = "\u{1f600}".repeat(5000);
        let (part, cursor, anchor) = around(&long, 2500, 0);
        assert!(part.len() <= 4000);
        assert_eq!((cursor, anchor), (4 * AROUND, 0));
    }

    #[test]
    fn idle_empty_preedits_are_dropped_and_compositions_pass() {
        let mut echo = ImeEcho::default();
        // The input method's answer to each cursor rectangle.
        assert!(!echo.keep(&preedit("")));
        assert!(!echo.keep(&preedit("")));
        // A composition, cleared and committed as winit reports it.
        assert!(echo.keep(&preedit("ni")));
        assert!(echo.keep(&preedit("nih")));
        assert!(echo.keep(&preedit("")));
        assert!(echo.keep(&commit("你")));
        assert!(!echo.keep(&preedit("")));
        // A composition cleared without a commit (Backspace over it).
        assert!(echo.keep(&preedit("a")));
        assert!(echo.keep(&preedit("")));
        assert!(!echo.keep(&preedit("")));
        let key = egui::Event::Text("x".into());
        assert!(echo.keep(&key));
    }

    /// A frame whose only event is the echo leaves egui with no events, so
    /// egui-winit does not send the cursor rectangle again, and the focused
    /// field asks for no further frame once its cursor stops blinking.
    #[test]
    fn the_echo_leaves_a_focused_field_idle() {
        let ctx = egui::Context::default();
        ctx.add_plugin(ImeEcho::default());
        let field = egui::Id::unique("field");
        ctx.memory_mut(|memory| memory.request_focus(field));
        let mut text = String::new();
        let mut events_seen = 0;
        for frame in 0..4 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(f64::from(frame)),
                    focused: true,
                    events: vec![preedit("")],
                    ..Default::default()
                },
                |ui| {
                    ui.style_mut().visuals.text_cursor.blink = false;
                    ui.add(egui::TextEdit::singleline(&mut text).id(field));
                    events_seen = ui.input(|input| input.events.len());
                },
            );
            output.textures_delta.clear();
            assert!(
                output.platform_output.ime.is_some(),
                "the field has the IME"
            );
        }
        assert_eq!(events_seen, 0);
    }
}
