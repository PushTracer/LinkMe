//! Drive egui through actual widget clicks, paste and Escape in two independent
//! contexts. No OS display, clipboard, simulated keyboard driver or user data.
use super::*;
use crate::Preview;
use egui::{
    Context, Event as UiEvent, FullOutput, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape,
};
use std::time::Instant;

struct Window {
    ctx: Context,
    app: Preview,
    width: f32,
}
impl Window {
    fn new(english: bool, width: f32) -> Self {
        Self {
            ctx: Context::default(),
            app: Preview {
                english,
                ..Default::default()
            },
            width,
        }
    }
    fn draw(&mut self, events: Vec<UiEvent>) -> FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(self.width, 900.))),
            events,
            ..Default::default()
        };
        self.ctx.run(input, |ctx| self.app.render(ctx))
    }
    fn control(&mut self, value: &str) -> Pos2 {
        self.draw(vec![]);
        let shapes = self.draw(vec![]).shapes;
        for s in shapes {
            if let Shape::Text(t) = s.shape {
                if t.galley.text() == value {
                    let point = t.pos + t.galley.size() * 0.5;
                    assert!(s.clip_rect.contains(point), "control is clipped: {value}");
                    return point;
                }
            }
        }
        panic!("control not found: {value}");
    }
    fn tap(&mut self, point: Pos2) -> FullOutput {
        let mouse = |pressed| UiEvent::PointerButton {
            pos: point,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.draw(vec![UiEvent::PointerMoved(point), mouse(true)]);
        self.draw(vec![mouse(false)])
    }
    fn click(&mut self, value: &str) -> FullOutput {
        let point = self.control(value);
        self.tap(point)
    }
    fn wait(&mut self, condition: impl Fn(&View) -> bool) {
        let start = Instant::now();
        loop {
            self.draw(vec![]);
            let v = self
                .app
                .pair_panel
                .pair
                .as_ref()
                .expect("expected an active pair")
                .view();
            if condition(&v) {
                self.draw(vec![]);
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(4),
                "timeout at {:?}",
                v.state
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn state(&mut self, state: State) {
        self.wait(|v| v.state == state);
    }
}

#[test]
fn two_windows_use_actual_controls_for_consent_frames_marks_pause_and_exit() {
    let mut a = Window::new(true, 960.);
    let mut b = Window::new(false, 460.);
    a.click("Create one-time invitation");
    a.state(State::Invited);
    let invitation = a.click("Copy local invitation").platform_output.copied_text;
    assert!(invitation.starts_with("LINKME-LOCAL-2."));
    b.click("粘贴完整邀请 · Ctrl+V");
    b.draw(vec![UiEvent::Paste(invitation)]);
    b.click("请求加入");
    a.state(State::Requested);
    b.state(State::Requested);
    assert!(b.app.pair_panel.typed.is_empty());
    a.click("Accept request");
    a.state(State::CheckBoth);
    b.state(State::CheckBoth);
    let digits = |window: &Window| window.app.pair_panel.pair.as_ref().unwrap().view().digits;
    assert!(digits(&a).is_some() && digits(&a) == digits(&b));
    a.click("Numbers match");
    b.state(State::HostReady);
    assert!(a.app.pair_panel.texture.is_none() && b.app.pair_panel.texture.is_none());
    b.click("数字一致，确认");
    a.state(State::Connected);
    b.state(State::Connected);
    a.click("Start synthetic stream");
    a.wait(|v| v.picture.is_some());
    b.wait(|v| v.picture.is_some());
    assert!(a.app.pair_panel.texture.is_some() && b.app.pair_panel.texture.is_some());
    let out = b.draw(vec![]);
    let rendered = b.ctx.tessellate(out.shapes, out.pixels_per_point);
    let location = rendered
        .iter()
        .find_map(|shape| match &shape.primitive {
            egui::epaint::Primitive::Mesh(m)
                if m.texture_id == b.app.pair_panel.texture.as_ref()?.id() =>
            {
                Some(m.calc_bounds().center())
            }
            _ => None,
        })
        .expect("missing rendered synthetic image");
    b.tap(location);
    a.wait(|v| matches!(v.mark, Some((31..=32, 31..=32))));
    a.draw(vec![UiEvent::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    a.state(State::Connected);
    b.state(State::Connected);
    assert!(a.app.pair_panel.texture.is_none() && b.app.pair_panel.texture.is_none());
    a.click("Start synthetic stream");
    b.wait(|v| v.picture.is_some() && v.mark.is_none());
    b.click("结束会话");
    a.wait(|v| v.state.closed());
    assert!(b.app.pair_panel.pair.is_none() && a.app.pair_panel.texture.is_none());
    a.click("Back");
    assert!(!a.app.pair_panel.busy() && !b.app.pair_panel.busy());
}

#[test]
fn invalid_paste_returns_to_empty_field_without_autoconnecting() {
    let mut b = Window::new(true, 1024.);
    b.click("Paste the full invitation · Ctrl+V");
    b.draw(vec![UiEvent::Paste("invalid-local-invitation".into())]);
    assert!(!b.app.pair_panel.busy());
    b.click("Request to join");
    let panel = &b.app.pair_panel;
    assert!(panel.invalid && panel.typed.is_empty() && !panel.busy());
}

#[test]
fn native_window_companion_starts_only_after_click_and_stops() {
    for (english, width, open, end) in [
        (
            true,
            960.,
            "Try view-only sharing · Local browser",
            "Stop local preview",
        ),
        (false, 460., "试用只读窗口共享 · 本机浏览器", "关闭只读预览"),
    ] {
        let mut window = Window::new(english, width);
        window.draw(vec![]);
        assert!(window.app.window.is_none());
        window.click(open);
        let preview = window.app.window.as_ref().unwrap();
        assert!(preview.running());
        assert!(preview.url().starts_with("http://127.0.0.1:"));
        window.click(end);
        assert!(window.app.window.is_none());
    }
}
