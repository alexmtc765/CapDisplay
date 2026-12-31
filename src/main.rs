#![windows_subsystem = "windows"]
mod audio;
mod video;
use eframe::egui::{self, Key, ViewportCommand as Cmd};
use std::sync::{atomic::{AtomicU32, Ordering::Relaxed}, Arc};
use std::time::Instant;

struct App {
    cards: Vec<(String, String)>,
    card: usize,
    cap: Option<video::Capture>,
    inputs: Vec<String>,
    input: Option<String>,
    audio: Option<audio::Audio>,
    audio_err: Option<String>,
    volume: f32,
    muted: bool,
    vol_bits: Arc<AtomicU32>,
    tex: Option<egui::TextureHandle>,
    fps: (Instant, u64, f32),
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        let mut a = App {
            cards: vec![], card: 0, cap: None, inputs: vec![], input: None, audio: None, audio_err: None,
            volume: 1.0, muted: false, vol_bits: Arc::new(AtomicU32::new(1f32.to_bits())), tex: None,
            fps: (Instant::now(), 0, 0.0),
        };
        a.refresh(ctx);
        a
    }
    fn refresh(&mut self, ctx: &egui::Context) {
        self.cards = video::devices();
        self.inputs = audio::inputs();
        self.card = 0;
        self.select_card(ctx);
    }
    fn select_card(&mut self, ctx: &egui::Context) {
        self.open(None, ctx);
        // Capture cards expose audio as a separate input carrying the same name.
        self.input = self.cards.get(self.card).and_then(|c| self.inputs.iter().find(|i| i.contains(&c.0)).cloned());
        self.open_audio();
    }
    fn open(&mut self, f: Option<video::Format>, ctx: &egui::Context) {
        self.tex = None;
        self.fps = (Instant::now(), 0, 0.0);
        if let Some(c) = self.cards.get(self.card) {
            self.cap = Some(video::Capture::start(c.1.clone(), f, self.cap.take(), ctx.clone()));
        }
    }
    fn open_audio(&mut self) {
        self.audio = None;
        self.audio_err = None;
        if let Some(n) = &self.input {
            match audio::start(n, self.vol_bits.clone(), true) {
                Ok(a) => self.audio = Some(a.0),
                Err(e) => self.audio_err = Some(format!("Audio: {e}")),
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        let (mut toggle, esc) = ctx.input(|i| (i.key_pressed(Key::F11) || i.key_pressed(Key::F), i.key_pressed(Key::Escape)));
        if ctx.input(|i| i.key_pressed(Key::M)) { self.muted = !self.muted }

        let (mut formats, mut current, mut error, mut frame) = (vec![], None, None, None);
        if let Some(c) = &self.cap {
            let mut s = c.state.lock().unwrap();
            frame = s.frame.take();
            formats = s.formats.clone();
            current = s.current.clone();
            error = s.error.clone();
            let dt = self.fps.0.elapsed().as_secs_f32();
            if dt >= 1.0 { self.fps = (Instant::now(), s.frames, (s.frames - self.fps.1) as f32 / dt) }
        }
        if let Some(img) = frame {
            match &mut self.tex {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => self.tex = Some(ctx.load_texture("video", img, egui::TextureOptions::LINEAR)),
            }
        }

        if !full {
            egui::TopBottomPanel::top("bar").show(ctx, |ui| ui.horizontal_wrapped(|ui| {
                let mut card = self.card;
                egui::ComboBox::from_id_salt("card").selected_text(self.cards.get(card).map_or("No capture card", |c| &c.0))
                    .show_ui(ui, |ui| for (i, c) in self.cards.iter().enumerate() { ui.selectable_value(&mut card, i, &c.0); });
                if card != self.card { self.card = card; self.select_card(ctx) }

                let mut pick = None;
                egui::ComboBox::from_id_salt("fmt").width(190.0).height(500.0)
                    .selected_text(current.as_ref().map_or("Resolution".into(), |f| f.label()))
                    .show_ui(ui, |ui| for f in &formats {
                        if ui.selectable_label(current.as_ref() == Some(f), f.label()).clicked() { pick = Some(f.clone()) }
                    });
                if pick.is_some() && pick != current { self.open(pick, ctx) }

                let old = self.input.clone();
                egui::ComboBox::from_id_salt("aud").width(200.0).selected_text(self.input.as_deref().unwrap_or("No audio"))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.input, None, "No audio");
                        for i in &self.inputs { ui.selectable_value(&mut self.input, Some(i.clone()), i); }
                    });
                if old != self.input { self.open_audio() }

                ui.checkbox(&mut self.muted, "Mute");
                ui.add(egui::Slider::new(&mut self.volume, 0.0..=1.0).show_value(false).text("Volume"));
                if ui.button("Refresh").clicked() { self.refresh(ctx) }
                if ui.button("Fullscreen (F11)").clicked() { toggle = true }
                ui.label(format!("{:.0} fps", self.fps.2));
                if let Some(e) = &self.audio_err { ui.colored_label(egui::Color32::LIGHT_RED, e); }
            }));
        }
        self.vol_bits.store(if self.muted { 0.0 } else { self.volume * self.volume }.to_bits(), Relaxed);

        egui::CentralPanel::default().frame(egui::Frame::none().fill(egui::Color32::BLACK)).show(ctx, |ui| {
            let area = ui.max_rect();
            if ui.interact(area, ui.id().with("video"), egui::Sense::click()).double_clicked() { toggle = true }
            if let (Some(t), None) = (&self.tex, &error) {
                let s = t.size_vec2();
                let r = egui::Rect::from_center_size(area.center(), s * (area.width() / s.x).min(area.height() / s.y));
                ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            } else {
                let msg = error.unwrap_or_else(|| if self.cards.is_empty() { "No capture card found".into() } else { "Waiting for video...".into() });
                ui.painter().text(area.center(), egui::Align2::CENTER_CENTER, msg, egui::FontId::proportional(20.0), egui::Color32::GRAY);
            }
        });
        if full { ctx.set_cursor_icon(egui::CursorIcon::None) }
        if toggle { ctx.send_viewport_cmd(Cmd::Fullscreen(!full)) } else if esc && full { ctx.send_viewport_cmd(Cmd::Fullscreen(false)) }
    }
}

/// `--probe`: headless and silent check of the first card; prints what it receives.
fn probe() {
    let cards = video::devices();
    let inputs = audio::inputs();
    println!("cards: {:?}\ninputs: {inputs:?}", cards.iter().map(|c| &c.0).collect::<Vec<_>>());
    let Some(c) = cards.first() else { return };
    let cap = video::Capture::start(c.1.clone(), None, None, egui::Context::default());
    let aud = inputs.iter().find(|i| i.contains(&c.0)).map(|n| audio::start(n, Default::default(), false));
    std::thread::sleep(std::time::Duration::from_secs(3));
    let a = cap.state.lock().unwrap().frames;
    std::thread::sleep(std::time::Duration::from_secs(3));
    let s = cap.state.lock().unwrap();
    println!("formats: {:?}", s.formats.iter().map(|f| f.label()).collect::<Vec<_>>());
    println!("current: {:?} fps: {} error: {:?}", s.current.as_ref().map(|f| f.label()), (s.frames - a) as f32 / 3.0, s.error);
    if let Some(f) = &s.frame {
        let avg = f.pixels.iter().map(|p| p.r() as u64 + p.g() as u64 + p.b() as u64).sum::<u64>() / (f.pixels.len() as u64 * 3);
        println!("frame {:?}, average brightness {avg}", f.size);
    }
    match aud {
        Some(Ok((_s, b))) => { let b = b.lock().unwrap(); println!("audio buffered: {}, peak {}", b.len(), b.iter().fold(0f32, |m, s| m.max(s[0].abs()))) }
        Some(Err(e)) => println!("audio error: {e}"),
        None => println!("no matching audio"),
    }
}

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--probe") { probe(); return Ok(()) }
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 760.0]).with_title("CapDisplay"),
        ..Default::default()
    };
    eframe::run_native("CapDisplay", opts, Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))))
}
