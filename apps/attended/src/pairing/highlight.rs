//! Local annotation UI. Only a finished, validated box can reach Pair.
use super::{action, label, Color, Pair, Text, Vec2, View, GRAY, INK, MINT};
use eframe::egui::{self, Key, Pos2, Rect, Stroke};
use linkme_local::pair::{Region, SampleId};
use linkme_session::Actor;
use std::time::{Duration, Instant};

const DRAFT: Duration = Duration::from_secs(20);
const AMBER: Color = Color::from_rgb(255, 216, 135);
type Point = [u16; 2];

struct Draft {
    sample: SampleId,
    started: Instant,
    corner: Option<Point>,
    cursor: Point,
    small: bool,
    focus: bool,
}
impl Draft {
    fn active(&self, v: &View, now: Instant) -> bool {
        v.actor == Actor::Viewer
            && v.showing(&self.sample)
            && now
                .checked_duration_since(self.started)
                .is_some_and(|elapsed| elapsed < DRAFT)
    }
    fn pick(&mut self, point: Point) -> Option<Region> {
        self.cursor = point;
        if let Some(origin) = self.corner {
            let area = Region::between(origin, point);
            self.small = area.is_none();
            area
        } else {
            self.corner = Some(point);
            None
        }
    }
    fn step(&mut self, key: Key) {
        let [x, y] = self.cursor;
        self.cursor = match key {
            Key::ArrowLeft => [x.saturating_sub(50), y],
            Key::ArrowUp => [x, y.saturating_sub(50)],
            Key::ArrowRight => [(x + 50).min(1000), y],
            Key::ArrowDown => [x, (y + 50).min(1000)],
            _ => return,
        };
        self.small = false;
    }
}

#[derive(Default)]
pub(super) struct Highlight {
    draft: Option<Draft>,
    dropped: bool,
}
impl Highlight {
    pub(super) fn sync(&mut self, v: &View, now: Instant, cancel: bool) {
        self.dropped = self
            .draft
            .as_ref()
            .is_some_and(|d| cancel || !d.active(v, now));
        if self.dropped {
            self.draft = None;
        }
    }
    pub(super) fn controls(&mut self, ui: &mut egui::Ui, v: &View, en: bool) {
        let Some(sample) = v.sample_id() else { return };
        let busy = self.draft.is_some();
        let text = if busy {
            label(en, "取消框选 · Esc", "Cancel highlight · Esc")
        } else {
            label(en, "临时框选", "Highlight an area")
        };
        if action(ui, text, !busy) && !self.dropped {
            self.draft = if busy {
                None
            } else {
                Some(Draft {
                    sample,
                    started: Instant::now(),
                    corner: None,
                    cursor: [500, 500],
                    small: false,
                    focus: true,
                })
            };
        }
        // Always reserve two lines so that a hint cannot move the image between taps.
        ui.allocate_ui(Vec2::new(ui.available_width(), 52.), |ui| {
            let help = match self.draft.as_ref() {
                Some(d) if d.small => label(
                    en,
                    "区域过小，再选远些的对角。",
                    "Too small. Pick a more distant corner.",
                ),
                Some(d) if d.corner.is_some() => label(
                    en,
                    "再选一个对角。方向键移动，回车选定。",
                    "Choose the opposite corner. Arrows move, Enter selects.",
                ),
                Some(_) => label(
                    en,
                    "20 秒内选两个对角。方向键移动，回车选定。",
                    "Pick two corners in 20 s. Arrows move, Enter selects.",
                ),
                None => label(
                    en,
                    "点击图上任意位置标记 1.6 秒。框选后双方可见约 4 秒。",
                    "Click to mark for 1.6 s. Shared outlines last 4 s.",
                ),
            };
            ui.label(Text::new(help).color(GRAY));
        });
    }
    pub(super) fn image(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        v: &View,
        pair: &Pair,
    ) {
        let rect = response.rect;
        if !rect.is_positive() {
            return;
        }
        let viewer = v.actor == Actor::Viewer;
        if viewer && !self.dropped {
            let clicked = response.clicked_by(egui::PointerButton::Primary);
            let cursor = response
                .interact_pointer_pos()
                .filter(|p| clicked && rect.contains(*p));
            if let Some(d) = self.draft.as_mut() {
                let first = std::mem::take(&mut d.focus);
                if first {
                    response.request_focus();
                }
                let mut pick = cursor.map(|pos| point(rect, pos));
                if response.has_focus() && !first {
                    ui.memory_mut(|m| {
                        m.set_focus_lock_filter(
                            response.id,
                            egui::EventFilter {
                                horizontal_arrows: true,
                                vertical_arrows: true,
                                ..Default::default()
                            },
                        )
                    });
                    ui.input(|input| {
                        for event in &input.events {
                            if let egui::Event::Key {
                                key,
                                pressed: true,
                                repeat: false,
                                modifiers,
                                ..
                            } = event
                            {
                                if !modifiers.is_none() {
                                    continue;
                                }
                                match key {
                                    Key::Enter | Key::Space => {
                                        pick = Some(d.cursor);
                                        break;
                                    }
                                    _ => d.step(*key),
                                }
                            }
                        }
                    });
                }
                if !d.active(v, Instant::now()) {
                    self.draft = None;
                } else if let Some(area) = pick.and_then(|p| d.pick(p)) {
                    pair.highlight(&d.sample, area);
                    self.draft = None;
                }
            } else if let (Some(at), Some(sample)) = (cursor, v.sample_id()) {
                let xy = (at - rect.min) / rect.width() * 64.;
                pair.mark_on(
                    &sample,
                    xy.x.clamp(0., 63.) as u8,
                    xy.y.clamp(0., 63.) as u8,
                );
            }
        }
        let paint = ui.painter_at(rect);
        let map = |[x, y]: Point| rect.min + Vec2::new(x as f32, y as f32) * rect.width() / 1000.;
        let circle = |pos: Pos2, color: Color| {
            paint.circle_stroke(pos, 9., Stroke::new(5.0_f32, INK));
            paint.circle_stroke(pos, 9., Stroke::new(2.5_f32, color));
        };
        let outline = |a, b, color| {
            let bounds = Rect::from_two_pos(a, b);
            paint.rect_stroke(bounds, 0., Stroke::new(4.0_f32, INK));
            paint.rect_stroke(bounds, 0., Stroke::new(2.0_f32, color));
        };
        if let Some(d) = &self.draft {
            if let Some(corner) = d.corner {
                if corner != d.cursor {
                    outline(map(corner), map(d.cursor), AMBER);
                }
                circle(map(corner), AMBER);
            }
            circle(map(d.cursor), AMBER);
        } else if let Some(area) = v.outline {
            let [x, y, right, bottom] = area.edges();
            outline(map([x, y]), map([right, bottom]), MINT);
        } else if let Some((x, y)) = v.mark {
            circle(
                rect.min + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * rect.width() / 64.,
                MINT,
            );
        }
    }
    #[cfg(test)]
    pub(super) fn age_for_test(&mut self, age: Duration) {
        self.draft.as_mut().expect("draft").started = Instant::now() - age;
    }
    #[cfg(test)]
    pub(super) fn drafting(&self) -> bool {
        self.draft.is_some()
    }
}

fn point(rect: Rect, pos: Pos2) -> Point {
    let v = (pos - rect.min) / rect.width() * 1000.;
    [
        v.x.round().clamp(0., 1000.) as u16,
        v.y.round().clamp(0., 1000.) as u16,
    ]
}
