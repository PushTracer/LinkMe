//! Drive egui through actual widget clicks, paste and Escape in two independent
//! contexts. No OS display, clipboard, simulated keyboard driver or user data.
use super::*;
use crate::{Language, Preview};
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
                language: Language::with_fonts(english),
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
    fn key(&mut self, key: egui::Key) {
        for pressed in [true, false] {
            self.draw(vec![UiEvent::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
    }
    fn actual_image(&mut self) -> Rect {
        let out = self.draw(vec![]);
        let texture = self
            .app
            .pair_panel
            .texture
            .as_ref()
            .expect("visible texture")
            .id();
        self.ctx
            .tessellate(out.shapes, out.pixels_per_point)
            .iter()
            .find_map(|shape| match &shape.primitive {
                egui::epaint::Primitive::Mesh(m) if m.texture_id == texture => {
                    Some(m.calc_bounds())
                }
                _ => None,
            })
            .expect("painted chart")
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
    assert!(invitation.starts_with("LINKME-LOCAL-3."));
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

fn check_english_landing(window: &mut Window, expecting_tip: bool) {
    window.draw(vec![]);
    let shapes = window.draw(vec![]).shapes;
    let mut found_tip = false;
    let mut heading = Vec::new();
    for shape in shapes {
        let Shape::Text(label) = shape.shape else {
            continue;
        };
        let text = label.galley.text();
        assert!(!text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)));
        found_tip |= text.starts_with("Chinese needs a supported font.");
        if [
            "LinkMe",
            "Language",
            "Close tip",
            "Rehearsal",
            "Local only",
            "  2.0  /  Local preview",
        ]
        .contains(&text)
        {
            let rect = Rect::from_min_size(label.pos, label.galley.size());
            assert!(
                shape.clip_rect.expand(1.).contains_rect(rect),
                "clipped: {text}"
            );
            assert!(
                !heading.iter().any(|r: &Rect| r.intersects(rect)),
                "overlap: {text}"
            );
            heading.push(rect);
        }
    }
    assert_eq!(heading.len(), 4);
    assert_eq!(found_tip, expecting_tip);
}

#[test]
fn missing_chinese_font_keeps_labels_readable_and_cannot_start_a_session() {
    for width in [460., 550., 580., 960.] {
        let mut window = Window::new(true, width);
        window.app.language = Language::EnglishOnly;
        check_english_landing(&mut window, false);
        window.click("Language");
        check_english_landing(&mut window, true);
        window.click("Close tip");
        check_english_landing(&mut window, false);
        assert!(window.app.window.is_none());
        assert!(!window.app.pair_panel.busy());
        assert_eq!(window.app.gate.state(), State::Idle);
    }
}

#[test]
fn switching_language_in_a_pending_invite_keeps_the_same_pending_consent() {
    let mut window = Window::new(true, 460.);
    window.click("Create one-time invitation");
    window.state(State::Invited);
    let original = window
        .app
        .pair_panel
        .pair
        .as_ref()
        .unwrap()
        .view()
        .invitation;
    assert!(original.is_some());
    window.click("中文");
    window.control("等待另一扇窗口");
    window.click("EN");
    window.control("Waiting for the second window");
    let view = window.app.pair_panel.pair.as_ref().unwrap().view();
    assert_eq!(view.state, State::Invited);
    assert!(view.picture.is_none() && view.digits.is_none());
    // Never include an invitation, even a synthetic one, in assertion output.
    assert!(view.invitation == original);
    window.click("End session");
    assert!(!window.app.pair_panel.busy());
}

#[test]
fn real_local_font_choice_and_consent_labels_render_at_two_pixel_scales() {
    for width in [460., 1050.] {
        for scale in [1., 1.5] {
            let mut window = Window::new(true, width);
            window.app.language = crate::typography::setup_typography(&window.ctx);
            window.ctx.set_pixels_per_point(scale);
            let available = window.app.language == Language::Chinese;
            window.draw(vec![]);
            let rendered = window.draw(vec![]);
            assert!((rendered.pixels_per_point - scale).abs() < 0.01);
            let mut checked = 0;
            for shape in &rendered.shapes {
                if let Shape::Text(label) = &shape.shape {
                    let text = label.galley.text();
                    if text == "创建一次性邀请" || text == "Create one-time invitation" {
                        checked += 1;
                        let rect = Rect::from_min_size(label.pos, label.galley.size());
                        assert!(shape.clip_rect.expand(1.).contains_rect(rect));
                    }
                    if available {
                        window.ctx.fonts(|fonts| {
                            let id = egui::FontId::proportional(15.);
                            for ch in text.chars().filter(|ch| !ch.is_ascii_whitespace()) {
                                assert!(fonts.has_glyph(&id, ch), "unavailable label glyph: {ch}");
                            }
                        });
                    }
                }
            }
            assert_eq!(checked, 1);
            let meshes = window
                .ctx
                .tessellate(rendered.shapes, rendered.pixels_per_point);
            assert!(!meshes.is_empty());
            for shape in meshes {
                if let egui::epaint::Primitive::Mesh(mesh) = shape.primitive {
                    assert!(mesh.is_valid());
                    assert!(mesh.vertices.iter().all(|vertex| vertex.pos.is_finite()));
                }
            }
            if available {
                window.click("EN");
                window.control("Create one-time invitation");
                window.click("中文");
                window.control("创建一次性邀请");
            } else {
                check_english_landing(&mut window, false);
            }
        }
    }
}

#[test]
fn real_outline_controls_keep_drafts_private_and_clear_on_escape_pause_and_exit() {
    use egui::Key;
    use linkme_local::pair::Region;
    let mut a = Window::new(true, 960.);
    let mut b = Window::new(false, 460.);
    a.click("Create one-time invitation");
    a.state(State::Invited);
    let ticket = a.click("Copy local invitation").platform_output.copied_text;
    b.click("粘贴完整邀请 · Ctrl+V");
    b.draw(vec![UiEvent::Paste(ticket)]);
    b.click("请求加入");
    a.state(State::Requested);
    a.click("Accept request");
    b.state(State::CheckBoth);
    b.click("数字一致，确认");
    a.state(State::ViewerReady);
    a.click("Numbers match");
    a.state(State::Connected);
    a.click("Start synthetic stream");
    a.wait(|v| v.picture.is_some());
    b.wait(|v| v.picture.is_some());
    let get = |w: &Window| w.app.pair_panel.pair.as_ref().unwrap().view();
    b.click("临时框选");
    let chart = b.actual_image();
    b.tap(chart.center());
    b.tap(chart.center() + Vec2::splat(1.));
    b.control("区域过小，再选远些的对角。");
    assert_eq!(chart, b.actual_image());
    assert!(get(&a).outline.is_none() && get(&a).mark.is_none());
    assert!(b.app.pair_panel.highlight.drafting());
    b.key(Key::Escape);
    assert!(!b.app.pair_panel.highlight.drafting());

    b.click("临时框选");
    b.tap(chart.center());
    b.app
        .pair_panel
        .highlight
        .age_for_test(Duration::from_secs(20));
    b.draw(vec![]);
    assert!(!b.app.pair_panel.highlight.drafting() && get(&a).outline.is_none());
    b.click("临时框选");
    b.click("取消框选 · Esc");
    assert!(!b.app.pair_panel.highlight.drafting());

    b.click("临时框选");
    b.draw(vec![]);
    b.key(Key::Enter);
    b.key(Key::ArrowRight);
    b.key(Key::ArrowDown);
    b.key(Key::Space);
    a.wait(|v| v.outline == Region::between([500, 500], [550, 550]));
    assert!(!b.app.pair_panel.highlight.drafting());
    b.tap(chart.center());
    a.wait(|v| v.mark.is_some() && v.outline.is_none());

    b.click("临时框选");
    let at = |x, y| chart.min + Vec2::new(x, y) * chart.width();
    b.tap(at(0.82, 0.76));
    b.tap(at(0.18, 0.24));
    a.wait(|v| v.mark.is_none() && v.outline.is_some());
    b.wait(|v| v.mark.is_none() && v.outline == get(&a).outline);
    let measured = get(&a).outline.unwrap().edges();
    for (edge, expected) in measured.into_iter().zip([180, 240, 820, 760]) {
        assert!(
            edge.abs_diff(expected) <= 5,
            "outline geometry: {measured:?}"
        );
    }
    for w in [&mut a, &mut b] {
        let image = w.actual_image();
        assert!(
            w.draw(vec![])
                .shapes
                .iter()
                .any(|shape| match &shape.shape {
                    Shape::Rect(rect) =>
                        rect.stroke.color == MINT
                            && rect.fill == Color::TRANSPARENT
                            && image.contains_rect(rect.rect)
                            && rect.rect.width() > image.width() / 2.,
                    _ => false,
                }),
            "expected an unfilled overlay"
        );
    }
    b.width = 1040.;
    b.draw(vec![]);
    b.click("临时框选");
    let wide = b.actual_image();
    let gap = wide.right_center() + Vec2::new(26., 0.);
    b.tap(gap);
    b.tap(wide.center());
    assert!(
        b.app.pair_panel.highlight.drafting(),
        "the column gutter must not set the first corner"
    );
    assert_eq!(get(&b).outline.unwrap().edges(), measured);
    b.tap(wide.min + wide.size() * 0.25);
    a.wait(|v| {
        v.outline.is_some_and(|r| {
            r.edges()
                .into_iter()
                .zip([250, 250, 500, 500])
                .all(|(edge, expected)| edge.abs_diff(expected) <= 5)
        })
    });
    b.click("临时框选");
    b.tap(wide.center());
    a.key(Key::Escape);
    b.state(State::Connected);
    assert!(!b.app.pair_panel.highlight.drafting() && get(&b).outline.is_none());
    a.click("Start synthetic stream");
    b.wait(|v| v.picture.is_some() && v.outline.is_none());
    b.click("临时框选");
    a.click("End session");
    b.wait(|v| v.state.closed());
    assert!(!b.app.pair_panel.highlight.drafting() && get(&b).outline.is_none());
}
