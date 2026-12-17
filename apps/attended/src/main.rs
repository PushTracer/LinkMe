#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use eframe::egui::{self, Color32 as Color, RichText as Text, Stroke, Vec2};
use linkme_local::Report;
use linkme_session::{continuity::Continuity, Actor, Capability, Event, Session, State};
use std::{
    sync::{mpsc, Arc},
    time::Duration,
};
mod pairing;
mod typography;
use typography::Language;

const INK: Color = Color::from_rgb(15, 61, 53);
const MINT: Color = Color::from_rgb(188, 247, 158);
const GREEN: Color = Color::from_rgb(0, 103, 84);
const GRAY: Color = Color::from_rgb(75, 101, 93);
const LIGHT: Color = Color::from_rgb(242, 247, 244);
const BORDER: Color = Color::from_rgb(211, 227, 218);
const RED: Color = Color::from_rgb(163, 56, 44);
// Source-only icon. Rounded dark tile, paired corner brackets and a mint link.
fn icon_rgba() -> Vec<u8> {
    let mut data = Vec::with_capacity(128 * 128 * 4);
    for y in 0_i32..128 {
        for x in 0_i32..128 {
            let dx = x - x.clamp(26, 101);
            let dy = y - y.clamp(26, 101);
            let pixel = if dx * dx + dy * dy > 26 * 26 {
                [0, 0, 0, 0]
            } else if ((23..33).contains(&x) && (26..74).contains(&y))
                || ((23..75).contains(&x) && (25..35).contains(&y))
                || ((95..105).contains(&x) && (54..102).contains(&y))
                || ((53..105).contains(&x) && (93..103).contains(&y))
            {
                [241, 255, 249, 255]
            } else if (32..97).contains(&x) && (x + y - 127).abs() <= 6 {
                [188, 247, 158, 255]
            } else {
                [0, 103, 84, 255]
            };
            data.extend_from_slice(&pixel);
        }
    }
    data
}
type Check = mpsc::Receiver<Result<Report, ()>>;
struct Preview {
    window: Option<linkme_window::LocalWindow>,
    window_failed: bool,
    window_expired: bool,
    pair_mode: bool,
    pair_panel: pairing::PairPanel,
    clock: Continuity,
    seq: u64,
    gate: Session,
    language: Language,
    receiver: Option<Check>,
    result: Option<Result<Report, ()>>,
}
impl Default for Preview {
    fn default() -> Self {
        Self {
            window: None,
            window_failed: false,
            window_expired: false,
            pair_mode: true,
            pair_panel: pairing::PairPanel::default(),
            clock: Continuity::default(),
            seq: 1,
            gate: Session::new(1),
            language: Language::default(),
            receiver: None,
            result: None,
        }
    }
}
impl Preview {
    fn now(&self) -> u64 {
        self.clock
            .elapsed()
            .and_then(|d| u64::try_from(d.as_millis()).ok())
            .unwrap_or(u64::MAX)
    }
    fn reset(&mut self) {
        self.clock.close();
        self.clock = Continuity::default();
        self.seq = self.seq.wrapping_add(1);
        self.gate = Session::new(self.seq);
        self.receiver = None;
        self.result = None;
    }
    fn run_probe(&mut self) {
        if self.receiver.is_some() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        self.receiver = Some(rx);
        self.result = None;
        std::thread::spawn(move || {
            let _ = tx.send(linkme_local::self_check().map_err(|_| ()));
        });
    }
    fn interrupt_rehearsal(&mut self) {
        // A discontinuity ends the current grant. An idle page may make a
        // fresh invitation on a subsequent click, never from this callback.
        self.receiver = None;
        self.result = None;
        if self.gate.state() == State::Idle {
            self.reset();
        } else if !self.gate.state().closed() {
            let _ = self.gate.check(u64::MAX);
        }
    }
    fn event(&mut self, who: Actor, event: Event) {
        let now = self.now();
        if now == u64::MAX {
            self.interrupt_rehearsal();
            return;
        }
        let _ = self.gate.dispatch(self.seq, who, event, now);
        if self.gate.state().closed() {
            self.receiver = None;
            self.result = None;
        }
        if self.gate.state() == State::Sharing && self.result.is_none() {
            self.run_probe();
        }
    }
    fn tick(&mut self) {
        if self.clock.pulse().is_none() {
            self.interrupt_rehearsal();
            return;
        }
        let _ = self.gate.check(self.now());
        if self.gate.state().closed() {
            self.receiver = None;
            self.result = None;
            return;
        }
        if let Some(ch) = &self.receiver {
            match ch.try_recv() {
                Ok(value) => {
                    self.result = Some(value);
                    self.receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.result = Some(Err(()));
                    self.receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if matches!(self.result, Some(Err(()))) && self.gate.state() == State::Sharing {
            self.event(Actor::System, Event::TransportLost);
        }
    }
}
fn label<'a>(en: bool, zh: &'a str, english: &'a str) -> &'a str {
    if en {
        english
    } else {
        zh
    }
}
fn title(state: State, en: bool) -> &'static str {
    let (zh, english) = [
        ("先确认，再分享", "Verify first. Share second."),
        ("已创建演示邀请", "Invitation ready"),
        ("有一条观看请求", "View request"),
        ("请双方核对", "Compare on both sides"),
        ("等待观看者确认", "Waiting for the viewer"),
        ("等待分享者确认", "Waiting for the sharer"),
        ("已确认，尚未展示", "Verified. Nothing shared."),
        ("正在展示测试图", "Synthetic view"),
        ("会话已结束", "Session ended"),
        ("已拒绝请求", "Request declined"),
        ("本次授权已到期", "Authorization expired"),
        ("核对不一致，已断开", "Mismatch. Disconnected."),
        ("连接中断，权限已撤销", "Disconnected. Access revoked."),
    ][state as usize];
    label(en, zh, english)
}
fn frame(color: Color) -> egui::Frame {
    egui::Frame::none()
        .fill(color)
        .stroke(Stroke::new(
            1.0_f32,
            if color == INK { INK } else { BORDER },
        ))
        .rounding(18.)
        .inner_margin(20.)
}
fn action(ui: &mut egui::Ui, text: &str, primary: bool) -> bool {
    let fg = if primary { Color::WHITE } else { RED };
    let bg = if primary {
        GREEN
    } else {
        Color::from_rgb(254, 242, 238)
    };
    let button = egui::Button::new(Text::new(text).color(fg).size(16.).strong())
        .fill(bg)
        .stroke(Stroke::NONE)
        .rounding(10.);
    ui.add_sized([ui.available_width(), 45.], button).clicked()
}
impl Preview {
    fn controls(&mut self, ui: &mut egui::Ui) {
        use Actor::*;
        use Event::*;
        use State::*;
        let en = self.language.english();
        let state = self.gate.state();
        frame(Color::WHITE).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(236.);
            ui.label(
                Text::new(label(en, "01   双方授权预演", "01   CONSENT REHEARSAL"))
                    .color(GREEN)
                    .strong()
                    .size(14.),
            );
            ui.add_space(8.);
            let hint = match state {
                Idle | Invited => label(
                    en,
                    "在同一台设备模拟双方。不会连接他人，也不需要真实邀请码。",
                    "Rehearse both roles on this device. No real invitation or remote peer.",
                ),
                Requested => label(
                    en,
                    "接受只进入核对步骤。拒绝后，旧会话不可恢复。",
                    "Acceptance starts verification only. Declining invalidates this session.",
                ),
                CheckBoth | HostReady | ViewerReady => label(
                    en,
                    "仅演示核对步骤。真实会话必须通过可信渠道逐位核对。",
                    "Simulated check only. Compare real numbers over a trusted channel.",
                ),
                Connected => label(
                    en,
                    "可展示回环传输的合成图。不会采集你的真实桌面。",
                    "View a synthetic image from the loopback test. No desktop capture.",
                ),
                Sharing => label(
                    en,
                    "按 Esc 停止展示，或结束整个会话。",
                    "Press Esc to stop the view or end this session.",
                ),
                _ => label(
                    en,
                    "原会话不可恢复。如需继续，请重新发起。",
                    "This session cannot resume. Start a new one to continue.",
                ),
            };
            ui.label(Text::new(hint).size(15.).color(GRAY));
            ui.add_space(9.);
            let mut actions = Vec::new();
            match state {
                Idle => actions.push((
                    Host,
                    Invite,
                    label(en, "分享者 · 创建演示邀请", "Sharer · Create invitation"),
                )),
                Invited => actions.push((
                    Viewer,
                    Join,
                    label(en, "观看者 · 请求加入", "Viewer · Request to join"),
                )),
                Requested => actions.push((
                    Host,
                    Accept,
                    label(en, "分享者 · 接受请求", "Sharer · Accept request"),
                )),
                CheckBoth | HostReady | ViewerReady => {
                    if state != HostReady {
                        actions.push((
                            Host,
                            VerifyHost,
                            label(en, "分享者 · 确认一致", "Sharer · Confirm match"),
                        ));
                    }
                    if state != ViewerReady {
                        actions.push((
                            Viewer,
                            VerifyViewer,
                            label(en, "观看者 · 确认一致", "Viewer · Confirm match"),
                        ));
                    }
                }
                Connected => actions.push((
                    Host,
                    Start,
                    label(en, "展示合成测试图", "Show synthetic test view"),
                )),
                Sharing => actions.push((
                    Host,
                    Pause,
                    label(en, "停止展示   Esc", "Stop viewing   Esc"),
                )),
                _ => {
                    if action(ui, label(en, "重新开始", "Start over"), true) {
                        self.reset();
                    }
                }
            }
            for (actor, event, text) in actions {
                if action(ui, text, true) {
                    self.event(actor, event);
                }
                ui.add_space(4.);
            }
            if state != Idle && !state.closed() {
                let (cancel, caption) = match state {
                    Requested => (Decline, label(en, "拒绝请求", "Decline request")),
                    CheckBoth | HostReady | ViewerReady => (
                        RejectCode,
                        label(en, "不一致，断开", "Mismatch · Disconnect"),
                    ),
                    _ => (End, label(en, "结束会话", "End session")),
                };
                if action(ui, caption, false) {
                    self.event(Host, cancel);
                }
            }
        });
    }
    fn view(&mut self, ui: &mut egui::Ui) {
        let en = self.language.english();
        let visible = self
            .gate
            .authorize(self.seq, Capability::ViewSample, self.now());
        frame(INK).show(ui,|ui|{
            ui.set_min_width(ui.available_width());ui.set_min_height(236.);
            ui.label(Text::new(label(en,"02   本机链路自检","02   LOOPBACK CHECK")).color(MINT).strong().size(14.));
            ui.add_space(10.);
            if let Some(Ok(report))=&self.result {
                let s=report.stats;
                ui.label(Text::new(label(en,"QUIC 完整性验证通过","QUIC integrity verified")).color(Color::WHITE).size(21.).strong());
                ui.label(Text::new(format!("{} / {}   ·   {} KiB   ·   TLS 1.3",report.verified_hashes,linkme_local::ROUNDS,s.payload_bytes/1024)).color(MINT).size(15.));
                ui.label(Text::new(format!("p50   {} µs      p95   {} µs",s.p50_us.unwrap_or(0),s.p95_us.unwrap_or(0))).color(Color::WHITE).size(15.));
                if visible {
                    let (rect,_)=ui.allocate_exact_size(Vec2::new(ui.available_width(),88.),egui::Sense::hover());
                    let paint=ui.painter();
                    for i in 0..64 {
                        let col=report.received[i*13 % linkme_local::BLOCK];
                        let start=rect.left()+i as f32*rect.width()/64.;
                        let top=rect.bottom()-rect.height()*f32::from(col)/255.;
                        paint.line_segment([egui::pos2(start,rect.bottom()),egui::pos2(start,top)],Stroke::new((rect.width()/92.).max(1.),MINT));
                    }
                }
            }else{
                let message=if self.receiver.is_some(){label(en,"正在核验合成数据…","Checking synthetic blocks…")}
                else if self.result.is_some(){label(en,"自检失败，未建立直连","Self-check failed")}
                else{label(en,"没有外部连接","No external peers")};
                ui.label(Text::new(message).color(Color::WHITE).size(23.).strong());
                ui.label(Text::new(label(en,"在这台设备内建立临时加密连接，校验 32 份合成数据。结果不代表跨网速度。","Check 32 synthetic blocks over a local encrypted path. Not a WAN benchmark.")).size(15.).color(Color::from_rgb(201,225,216)));
            }
            if !self.gate.state().closed()&&self.receiver.is_none()&&!visible{
                ui.add_space(14.);
                let b=egui::Button::new(Text::new(label(en,"运行本机自检","Run local check")).color(INK).strong().size(16.)).fill(MINT).rounding(10.).stroke(Stroke::NONE);
                if ui.add_sized([ui.available_width(),44.],b).clicked(){self.run_probe();}
            }
        });
    }

    fn browser_mode(&mut self, ui: &mut egui::Ui) {
        let en = self.language.english();
        if let Some(w) = self.window.as_ref().filter(|w| !w.running()) {
            self.window_expired = w.remaining_ms() == 0;
            self.window_failed = !self.window_expired;
            self.window = None;
        }
        if self.window.is_some() {
            ui.label(
                Text::new(label(
                    en,
                    "只读协助 · 本机双窗",
                    "View-only · Two local windows",
                ))
                .size(29.)
                .strong()
                .color(INK),
            );
            ui.add_space(12.);
            frame(Color::WHITE).show(ui,|ui|{
                ui.set_min_width(ui.available_width());
                ui.label(Text::new(label(en,
                    "在同一台电脑的两个浏览器窗口打开下方地址。一个窗口创建邀请，另一个加入。核对数字后才能预览，确认分享后对方才能看见。",
                    "Open this local address in two windows on this computer. Confirm the numbers, preview your selection privately, then choose whether to share.")).size(16.).color(INK));
                ui.add_space(10.);
                let window=self.window.as_ref().unwrap();
                let seconds=window.remaining_ms().div_ceil(1000);
                let prefix=label(en, "本机入口剩余", "Local preview closes in");
                ui.label(Text::new(format!("{prefix}  {:02}:{:02}",seconds/60,seconds%60)).color(if seconds<=60 {RED} else {GREEN}).strong());
                let url=window.url().to_owned();
                ui.monospace(&url);ui.add_space(10.);
                if action(ui,label(en,"在浏览器打开一扇窗口","Open one browser window"),true){
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
                }
                if ui.button(label(en,"复制本机地址","Copy local address")).clicked(){ui.ctx().copy_text(url);}
                ui.add_space(14.);
                ui.label(Text::new(label(en,"仅允许单个窗口或标签页，不采集音频。退出此入口后，本机临时服务关闭。会话不能超过入口剩余时间。","One window or tab only. No audio. Closing this local preview ends all sessions. No session can run past the timer.")).color(GRAY));
                if action(ui,label(en,"关闭只读预览","Stop local preview"),false){self.window=None;}
            });
        } else {
            self.pair_panel.show(ui, en);
            if !self.pair_panel.busy() {
                ui.add_space(12.);
                let button = egui::Button::new(
                    Text::new(label(
                        en,
                        "试用只读窗口共享 · 本机浏览器",
                        "Try view-only sharing · Local browser",
                    ))
                    .color(GREEN)
                    .strong(),
                )
                .fill(Color::WHITE)
                .stroke(Stroke::new(1.0_f32, BORDER))
                .rounding(10.);
                if ui.add_sized([ui.available_width(), 44.], button).clicked() {
                    self.window = linkme_window::LocalWindow::open().ok();
                    self.window_failed = self.window.is_none();
                    self.window_expired = false;
                }
                if self.window_expired {
                    ui.label(
                        Text::new(label(
                            en,
                            "本机入口到期或计时中断。请重新开启并创建新邀请。",
                            "Local preview expired or timing stopped. Reopen it and create a new invitation.",
                        ))
                        .color(GRAY),
                    );
                }
                if self.window_failed {
                    ui.label(
                        Text::new(label(
                            en,
                            "无法打开本机预览。未启动共享。",
                            "Could not open the local preview. Nothing is shared.",
                        ))
                        .color(RED),
                    );
                }
            }
        }
    }
    fn header(&mut self, ui: &mut egui::Ui) {
        let en = self.language.english();
        let compact = ui.available_width() < 520.;
        ui.horizontal(|ui| {
            ui.label(Text::new("LinkMe").size(25.).strong().color(INK));
            let subtitle = if compact {
                label(en, "本机预览", "Local only")
            } else {
                label(en, "  2.0  /  本机验证版", "  2.0  /  Local preview")
            };
            ui.label(Text::new(subtitle).size(14.).color(GREEN));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(self.language.button()).clicked() {
                    self.language.toggle();
                    ui.ctx().request_repaint();
                }
                let can_switch = self.window.is_none()
                    && !self.pair_panel.busy()
                    && (self.gate.state() == State::Idle || self.gate.state().closed())
                    && self.receiver.is_none();
                let switch = if self.pair_mode {
                    label(en, "单窗预演", "Rehearsal")
                } else {
                    label(en, "双窗协作", "Two windows")
                };
                if ui
                    .add_enabled(can_switch, egui::Button::new(switch))
                    .clicked()
                {
                    self.reset();
                    self.pair_mode = !self.pair_mode;
                }
            });
        });
        if let Some(text) = self.language.tip() {
            ui.add_space(8.);
            ui.label(Text::new(text).color(GRAY).size(14.));
        }
    }
    fn render(&mut self, ctx: &egui::Context) {
        self.tick();
        if ctx.input(|input| input.key_pressed(egui::Key::Escape))
            && self.gate.state() == State::Sharing
        {
            self.event(Actor::Host, Event::Pause);
        }
        let en = self.language.english();
        egui::CentralPanel::default().frame(egui::Frame::none().fill(LIGHT).inner_margin(26.)).show(ctx,|ui|{
            egui::ScrollArea::vertical().show(ui,|ui|{
                ui.set_max_width(ui.available_width().min(1220.));
                self.header(ui);
                ui.add_space(18.);
                if self.pair_mode{self.browser_mode(ui);return;}
                ui.label(Text::new(title(self.gate.state(),en)).size(34.).strong().color(INK));
                ui.label(Text::new(label(en,"仅测试授权流程与本机加密传输，不访问真实屏幕、文件、终端或剪贴板。","Authorization and encrypted local transport only. No desktop, file, terminal or clipboard access.")).size(15.).color(GRAY));
                ui.add_space(18.);
                if ui.available_width()>780.{
                    ui.columns(2,|columns|{self.controls(&mut columns[0]);self.view(&mut columns[1]);});
                }else{self.controls(ui);ui.add_space(12.);self.view(ui);}
                ui.add_space(18.);ui.separator();ui.add_space(8.);
                let seconds=self.gate.remaining_ms(self.now()).div_ceil(1000);
                let prefix=if seconds>0{format!("{:02}:{:02}    ",seconds/60,seconds%60)}else{String::new()};
                ui.label(Text::new(format!("{}{}",prefix,label(en,"一次授权，仅本次有效。结束后不可恢复。","Consent is for this session only. A closed session cannot resume."))).size(14.).color(GRAY));
            });
        });
        ctx.request_repaint_after(Duration::from_millis(if self.receiver.is_some() {
            100
        } else {
            500
        }));
    }
}
impl eframe::App for Preview {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render(ctx);
    }
}
fn main() -> eframe::Result {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--window-check")) {
        use std::io::{BufRead, Read, Write};
        let Ok(server) = linkme_window::LocalWindow::open() else {
            std::process::exit(4);
        };
        println!("{}", server.url());
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        let _ = std::io::stdin().lock().take(16).read_line(&mut line);
        drop(server);
        return Ok(());
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--pair-check")) {
        match linkme_local::pair::check_pair() {
            Ok(frames) => println!(
                "PAIRED_LOCAL_OK frames={} marker=ok pause=ok revoke=ok",
                frames
            ),
            Err(_) => {
                eprintln!("PAIRED_LOCAL_FAILED");
                std::process::exit(3);
            }
        }
        return Ok(());
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--self-check")) {
        match linkme_local::self_check() {
            Ok(r) => println!(
                "LOCAL_QUIC_OK blocks={} bytes={} p50_us={} p95_us={}",
                r.verified_hashes,
                r.stats.payload_bytes,
                r.stats.p50_us.unwrap(),
                r.stats.p95_us.unwrap()
            ),
            Err(_) => {
                eprintln!("LOCAL_QUIC_FAILED");
                std::process::exit(2);
            }
        }
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("LinkMe 2.0 · Local preview")
            .with_inner_size([1050., 660.])
            .with_min_inner_size([460., 440.])
            .with_icon(Arc::new(egui::IconData {
                rgba: icon_rgba(),
                width: 128,
                height: 128,
            })),
        ..Default::default()
    };
    eframe::run_native(
        "LinkMe · Local",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::light());
            let language = typography::setup_typography(&cc.egui_ctx);
            let model = Preview {
                language,
                ..Default::default()
            };
            Ok(Box::new(model))
        }),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn render_narrow_and_wide_rehearsal_states() {
        let ctx = egui::Context::default();
        let mut app = Preview {
            pair_mode: false,
            ..Default::default()
        };
        let draw = |app: &mut Preview, width: f32| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(width, 790.),
                )),
                ..Default::default()
            };
            let render = ctx.run(input, |ctx| app.render(ctx));
            assert!(!render.shapes.is_empty());
        };
        for en in [false, true] {
            for width in [460., 850., 1366.] {
                app.reset();
                app.language = Language::with_fonts(en);
                draw(&mut app, width);
                for (a, e) in [
                    (Actor::Host, Event::Invite),
                    (Actor::Viewer, Event::Join),
                    (Actor::Host, Event::Accept),
                    (Actor::Viewer, Event::VerifyViewer),
                    (Actor::Host, Event::VerifyHost),
                    (Actor::Host, Event::End),
                ] {
                    app.event(a, e);
                    draw(&mut app, width);
                }
                assert_eq!(app.gate.state(), State::Ended);
            }
        }
    }
    #[test]
    fn two_window_landing_renders_at_small_and_large_widths() {
        let ctx = egui::Context::default();
        let mut app = Preview::default();
        for en in [false, true] {
            app.language = Language::with_fonts(en);
            for w in [460., 850., 1366.] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(w, 800.),
                    )),
                    ..Default::default()
                };
                let result = ctx.run(input, |c| app.render(c));
                assert!(!result.shapes.is_empty());
                assert!(result.shapes.iter().all(|x| x.clip_rect.is_finite()));
            }
        }
    }
    #[test]
    fn local_window_countdown_renders_in_both_languages() {
        let ctx = egui::Context::default();
        let mut app = Preview {
            window: Some(linkme_window::LocalWindow::open().unwrap()),
            ..Default::default()
        };
        for en in [false, true] {
            app.language = Language::with_fonts(en);
            for w in [460., 1050.] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(w, 560.),
                    )),
                    ..Default::default()
                };
                let result = ctx.run(input, |c| app.render(c));
                assert!(!result.shapes.is_empty());
                assert!(result.shapes.iter().all(|x| x.clip_rect.is_finite()));
                assert!(app.window.as_ref().unwrap().running());
            }
        }
    }

    #[test]
    fn interrupted_rehearsal_drops_results_and_requires_a_fresh_invitation() {
        let mut app = Preview::default();
        app.event(Actor::Host, Event::Invite);
        app.result = Some(Ok(linkme_local::self_check().unwrap()));
        let old = app.clock.clone();
        old.close();
        app.event(Actor::Viewer, Event::Join);
        assert_eq!(app.gate.state(), State::Expired);
        assert!(app.result.is_none() && app.receiver.is_none());
        app.tick();
        app.event(Actor::Host, Event::Invite);
        assert!(app.gate.state().closed());
        app.reset();
        app.event(Actor::Host, Event::Invite);
        assert_eq!(app.gate.state(), State::Invited);
        assert!(old.pulse().is_none());
    }
    #[test]
    fn an_interrupted_idle_view_needs_a_new_user_action() {
        let mut app = Preview::default();
        app.clock.close();
        app.event(Actor::Host, Event::Invite);
        assert_eq!(app.gate.state(), State::Idle);
        app.event(Actor::Host, Event::Invite);
        assert_eq!(app.gate.state(), State::Invited);
    }

    #[test]
    fn revocation_drops_pending_telemetry_and_sample() {
        let mut app = Preview::default();
        app.event(Actor::Host, Event::Invite);
        app.result = Some(Ok(linkme_local::self_check().unwrap()));
        app.event(Actor::Viewer, Event::End);
        assert!(app.result.is_none());
        assert!(!app.gate.state().allows(Capability::ViewSample));
    }
}
