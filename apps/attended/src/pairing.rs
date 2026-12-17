//! Local, two-instance interaction surface. Distinct from rehearsal mode.
use super::{
    action, frame, label, title, Actor, Color, Event, State, Text, Vec2, GRAY, GREEN, INK, MINT,
    RED,
};
use eframe::egui;
use linkme_local::pair::{Pair, View};
use std::time::Duration;

#[derive(Default)]
pub(super) struct PairPanel {
    pair: Option<Pair>,
    typed: String,
    invalid: bool,
    copied: bool,
    show_ticket: bool,
    texture: Option<egui::TextureHandle>,
    last_frame: u64,
}
impl PairPanel {
    pub(super) fn busy(&self) -> bool {
        self.pair.is_some()
    }
    fn leave(&mut self) {
        if let Some(pair) = self.pair.take() {
            pair.revoke();
        }
        *self = Self::default();
    }
    fn open(&mut self, host: bool) {
        let start = if host {
            Pair::host()
        } else {
            Pair::viewer(&self.typed)
        };
        self.typed.clear();
        self.invalid = start.is_err();
        self.pair = start.ok();
        self.copied = false;
        self.show_ticket = false;
        self.texture = None;
        self.last_frame = 0;
    }
    fn landing(&mut self, ui: &mut egui::Ui, en: bool) {
        ui.label(
            Text::new(label(
                en,
                "两扇窗口，一次授权。",
                "Two windows. One invitation.",
            ))
            .size(32.)
            .strong()
            .color(INK),
        );
        ui.label(Text::new(label(en,"在同一台电脑上打开两次 LinkMe。第一扇创建邀请，第二扇加入。仅传演示图，不会截取你的桌面。","Open LinkMe twice on this computer. Create an invitation in one window and join in the other. Synthetic frames only.")).size(15.).color(GRAY));
        ui.add_space(18.);
        if ui.available_width() > 780. {
            ui.columns(2, |cols| {
                self.host_card(&mut cols[0], en);
                self.join_card(&mut cols[1], en);
            });
        } else {
            self.host_card(ui, en);
            ui.add_space(12.);
            self.join_card(ui, en);
        }
        if self.invalid {
            ui.add_space(12.);
            ui.label(
                Text::new(label(
                    en,
                    "无法创建或解析本机邀请，请复制完整的新邀请再试。",
                    "Could not start. Copy a new, complete local invitation.",
                ))
                .color(RED),
            );
        }
        ui.add_space(18.);
        ui.separator();
        ui.add_space(8.);
        ui.label(
            Text::new(label(
                en,
                "仅限本机回环 · 不访问公网 · 观看端只能在演示图上临时标记",
                "This computer only · No internet path · Temporary marks on synthetic frames only",
            ))
            .color(GRAY),
        );
    }
    fn host_card(&mut self, ui: &mut egui::Ui, en: bool) {
        frame(INK).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(193.);
            ui.label(
                Text::new(label(en, "01    分享者", "01    SHARER"))
                    .color(MINT)
                    .strong(),
            );
            ui.add_space(8.);
            ui.label(
                Text::new(label(en, "发起本机共享", "Start a local share"))
                    .color(Color::WHITE)
                    .size(23.)
                    .strong(),
            );
            ui.add_space(9.);
            ui.label(
                Text::new(label(
                    en,
                    "两分钟内有效。只有双方确认后才能展示。",
                    "Valid for two minutes. Both sides must verify before sharing.",
                ))
                .color(Color::from_rgb(207, 230, 219))
                .size(15.),
            );
            ui.add_space(22.);
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                let button = egui::Button::new(
                    Text::new(label(en, "创建一次性邀请", "Create one-time invitation"))
                        .color(INK)
                        .size(16.)
                        .strong(),
                )
                .fill(MINT)
                .stroke(egui::Stroke::NONE)
                .rounding(10.);
                if ui.add_sized([ui.available_width(), 46.], button).clicked() {
                    self.open(true);
                }
            });
        });
    }
    fn join_card(&mut self, ui: &mut egui::Ui, en: bool) {
        frame(Color::WHITE).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(193.);
            ui.label(
                Text::new(label(en, "02    观看者", "02    VIEWER"))
                    .color(GREEN)
                    .strong(),
            );
            ui.add_space(8.);
            ui.label(
                Text::new(label(en, "加入另一扇窗口", "Join the other window"))
                    .color(INK)
                    .size(23.)
                    .strong(),
            );
            ui.add_space(10.);
            let field = egui::TextEdit::singleline(&mut self.typed)
                .password(true)
                .char_limit(1800)
                .hint_text(label(
                    en,
                    "粘贴完整邀请 · Ctrl+V",
                    "Paste the full invitation · Ctrl+V",
                ));
            let r = ui.add_sized([ui.available_width(), 40.], field);
            let enter = r.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            ui.add_space(14.);
            let enabled = !self.typed.trim().is_empty();
            let clicked = ui
                .add_enabled_ui(enabled, |ui| {
                    action(ui, label(en, "请求加入", "Request to join"), true)
                })
                .inner;
            if enabled && (enter || clicked) {
                self.open(false);
            }
        });
    }
    fn picture(&mut self, ui: &mut egui::Ui, v: &View, en: bool) {
        let Some(data) = &v.picture else {
            ui.label(Text::new(label(en, "等待第一帧…", "Waiting for first frame…")).color(GRAY));
            return;
        };
        let viewer = v.actor == Actor::Viewer;
        if self.texture.is_none() || self.last_frame != v.frames {
            let colors = data
                .iter()
                .map(|&n| Color::from_rgb(18 + n / 2, 60 + n / 2, 72 + n / 3))
                .collect();
            let image = egui::ColorImage {
                size: [64, 64],
                pixels: colors,
            };
            match self.texture.as_mut() {
                Some(t) => t.set(image, egui::TextureOptions::LINEAR),
                None => {
                    self.texture = Some(ui.ctx().load_texture(
                        "local-only-frame",
                        image,
                        egui::TextureOptions::LINEAR,
                    ))
                }
            }
            self.last_frame = v.frames;
        }
        let Some(texture) = self.texture.as_ref() else {
            return;
        };
        let side = ui.available_width().min(300.);
        let response = ui.add(
            egui::Image::new((texture.id(), Vec2::splat(side)))
                .rounding(10.)
                .sense(if viewer {
                    egui::Sense::click()
                } else {
                    egui::Sense::hover()
                }),
        );
        if viewer && response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                let xy = (pos - response.rect.min) / side * 64.;
                if let Some(p) = &self.pair {
                    p.mark(xy.x.clamp(0., 63.) as u8, xy.y.clamp(0., 63.) as u8);
                }
            }
        }
        if let Some((x, y)) = v.mark {
            let position =
                response.rect.min + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * side / 64.;
            let paint = ui.painter_at(response.rect);
            paint.circle_stroke(position, 10., egui::Stroke::new(6.0_f32, INK));
            paint.circle_stroke(position, 10., egui::Stroke::new(3.0_f32, MINT));
        }
        let suffix = if viewer {
            label(
                en,
                "帧已校验 · 点击图上任意位置标记",
                "verified · Click to mark",
            )
        } else {
            label(en, "帧已发送 · 仅传合成数据", "sent · Synthetic data only")
        };
        ui.label(Text::new(format!("{} {suffix}", v.frames)).color(GRAY));
    }
    fn panel(&mut self, ui: &mut egui::Ui, v: &View, en: bool) {
        let host = v.actor == Actor::Host;
        let pair = self.pair.as_ref().expect("panel requires a current pair");
        frame(Color::WHITE).show(ui,|ui|{
            ui.set_min_width(ui.available_width());
            match v.state{
                State::Idle=>{ui.label(label(en,"正在建立本机通道…","Opening local channel…"));},
                State::Invited=>{
                    ui.label(Text::new(label(en,"复制邀请，在第二个 LinkMe 窗口中粘贴。","Copy this invitation and paste it into the second LinkMe window.")).size(17.).color(INK));
                    ui.add_space(12.);
                    if let Some(invite)=&v.invitation{
                        let txt=if self.copied{label(en,"已复制 · 再次复制","Copied · Copy again")}else{label(en,"复制本机邀请","Copy local invitation")};
                        if action(ui,txt,true){ui.ctx().copy_text(invite.to_owned());self.copied=true;}
                        ui.checkbox(&mut self.show_ticket,label(en,"展开手动复制","Show for manual copy"));
                        if self.show_ticket{
                            let mut text=invite.as_str();
                            ui.add(egui::TextEdit::multiline(&mut text).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).desired_rows(4));
                        }
                    }
                    ui.add_space(6.);
                    ui.label(Text::new(label(en,"不要转发给他人。复制内容可能保留在系统剪贴板历史中。","Do not forward. A copy may remain in your clipboard history.")).color(GRAY));
                }
                State::Requested=>{
                    if host{
                        ui.label(label(en,"本机另一窗口请求观看合成图。继续只进入核对步骤。","Another local window requested to view the test image. Next: compare numbers."));
                        if action(ui,label(en,"接受本次请求","Accept request"),true){pair.send(Event::Accept);}
                        if action(ui,label(en,"拒绝","Decline"),false){pair.send(Event::Decline);}
                    }else{ui.label(label(en,"等待分享者接受。此时没有画面传输。","Waiting for the sharer. No frames are being sent."));}
                }
                State::CheckBoth|State::HostReady|State::ViewerReady=>{
                    ui.label(label(en,"两扇窗口的数字应完全相同。不要只凭收到邀请就确认。","Compare the digits in both windows. An invitation alone is not enough."));
                    ui.add_space(12.);
                    ui.label(Text::new(v.digits.as_deref().unwrap_or("")).monospace().size(34.).strong().color(INK));
                    ui.add_space(12.);
                    let done=if host{v.state==State::HostReady}else{v.state==State::ViewerReady};
                    if !done&&v.digits.is_some()&&action(ui,label(en,"数字一致，确认","Numbers match"),true){
                        pair.send(if host{Event::VerifyHost}else{Event::VerifyViewer});
                    }
                    if action(ui,label(en,"不一致，断开","Mismatch · Disconnect"),false){pair.send(Event::RejectCode);}
                }
                State::Connected=>{
                    if host{
                        ui.label(label(en,"双方已核对。你可以随时停止展示。","Both sides verified. You may stop at any time."));
                        if action(ui,label(en,"开始展示合成图","Start synthetic stream"),true){pair.send(Event::Start);}
                    }else{ui.label(label(en,"已核对。等待分享者开始展示。","Verified. Waiting for the sharer to start."));}
                }
                State::Sharing=>{
                    if host {
                        if ui.input(|i|i.key_pressed(egui::Key::Escape))||action(ui,label(en,"停止展示   Esc","Stop sharing   Esc"),true){pair.send(Event::Pause);}
                    }else{ui.label(label(en,"点击图上任意位置，标记仅出现 1.6 秒。","Click the image to mark a point for 1.6 seconds."));}
                }
                _=>{ui.label(label(en,"本次邀请已关闭，请重新创建。","This invitation has closed. Create a new one."));}
            }
        });
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui, en: bool) {
        let Some(v) = self.pair.as_ref().map(Pair::view) else {
            self.landing(ui, en);
            return;
        };
        let who = if v.actor == Actor::Host {
            label(en, "分享者", "Sharer")
        } else {
            label(en, "观看者", "Viewer")
        };
        let remaining = v.remaining.as_secs();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                Text::new(format!(
                    "{}   /   QUIC · TLS 1.3   /   {:02}:{:02}",
                    who,
                    remaining / 60,
                    remaining % 60
                ))
                .strong()
                .color(GREEN),
            );
            if ui
                .button(
                    Text::new(if v.state.closed() {
                        label(en, "返回首页", "Back")
                    } else {
                        label(en, "结束会话", "End session")
                    })
                    .color(RED),
                )
                .clicked()
            {
                self.leave();
            }
        });
        if self.pair.is_none() {
            return;
        }
        let heading = match v.state {
            State::Invited => label(en, "等待另一扇窗口", "Waiting for the second window"),
            State::Idle => label(en, "建立本机通道", "Opening local channel"),
            _ => title(v.state, en),
        };
        ui.label(Text::new(heading).size(28.).color(INK).strong());
        ui.add_space(12.);
        if v.state != State::Sharing {
            self.texture = None;
            self.last_frame = 0;
        }
        if v.state == State::Sharing && ui.available_width() > 740. {
            ui.columns(2, |cols| {
                self.picture(&mut cols[0], &v, en);
                self.panel(&mut cols[1], &v, en);
            });
        } else {
            self.panel(ui, &v, en);
            if v.state == State::Sharing {
                ui.add_space(12.);
                self.picture(ui, &v, en);
            }
        }
        ui.ctx().request_repaint_after(Duration::from_millis(70));
    }
}

#[cfg(test)]
mod tests;
