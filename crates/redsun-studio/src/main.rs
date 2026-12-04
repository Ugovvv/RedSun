//! `RedSun` Studio: the first editor window. It shows the 3D sandbox in a selectable
//! console look (PSX, N64, CRT, Game Boy) with a scene list, inspector and log.
//!
//! Controls in the viewport: W A S D move, Q and E go down and up, hold Shift to
//! move faster, drag with the mouse to look around, Space pauses the animation.
//!
//! `redsun-studio --screenshot out.png [--style psx]` draws a few frames, saves a
//! picture of the whole window and quits; it is meant for automated checks.

// A single `update` function builds the whole window, so it is long on purpose.
#![allow(clippy::too_many_lines)]
// Pixel and colour math converts between small bounded numeric types on purpose.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use std::path::PathBuf;
use std::time::Instant;

use eframe::egui::{self, Color32, Key, RichText, Sense, Stroke, TextureOptions};
use redsun_render::d3::{
    Camera3D, RetroStyle, Scene3D, StylePreset, default_camera, render_3d, sandbox_scene,
};
use redsun_render::framebuffer::Framebuffer;
use redsun_render::png;

const DEVKIT: Color32 = Color32::from_rgb(0xc9, 0xc4, 0xb6);
const DEVKIT_DARK: Color32 = Color32::from_rgb(0xaa, 0xa5, 0x97);
const DEVKIT_LIGHT: Color32 = Color32::from_rgb(0xec, 0xe8, 0xdc);
const INK: Color32 = Color32::from_rgb(0x1c, 0x1a, 0x1f);
const SUN: Color32 = Color32::from_rgb(0xe5, 0x50, 0x2b);
const SCREEN: Color32 = Color32::from_rgb(0x0d, 0x0c, 0x10);
const RESOLUTIONS: [(u32, u32); 5] = [(160, 144), (256, 192), (320, 240), (480, 360), (640, 480)];
const MAX_LOG_LINES: usize = 200;

fn preset_label(preset: StylePreset) -> &'static str {
    match preset {
        StylePreset::Modern => "Moderno",
        StylePreset::Psx => "PSX",
        StylePreset::N64 => "N64",
        StylePreset::Crt => "CRT",
        StylePreset::GameBoy => "Game Boy",
    }
}

struct Options {
    screenshot: Option<PathBuf>,
    preset: StylePreset,
}

struct Studio {
    preset: Option<StylePreset>,
    style: RetroStyle,
    camera: Camera3D,
    scene: Scene3D,
    time: f32,
    paused: bool,
    selected: usize,
    view: Option<egui::TextureHandle>,
    last_image: Option<Framebuffer>,
    log: Vec<String>,
    last_frame: Instant,
    frames_per_second: f32,
    screenshot: Option<PathBuf>,
    frame_count: u32,
    captures: u32,
}

fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = DEVKIT;
    visuals.window_fill = DEVKIT;
    visuals.extreme_bg_color = DEVKIT_LIGHT;
    visuals.faint_bg_color = DEVKIT_DARK;
    visuals.override_text_color = Some(INK);
    visuals.selection.bg_fill = SUN;
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, DEVKIT_DARK);
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
    ] {
        widget.corner_radius = egui::CornerRadius::ZERO;
        widget.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x6f, 0x6b, 0x61));
    }
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::ZERO;
    visuals.widgets.inactive.weak_bg_fill = DEVKIT_LIGHT;
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0xf6, 0xd9, 0xc8);
    visuals.widgets.active.weak_bg_fill = SUN;
    visuals.window_corner_radius = egui::CornerRadius::ZERO;
    ctx.set_visuals(visuals);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 5.0);
        style
            .text_styles
            .insert(egui::TextStyle::Heading, egui::FontId::proportional(17.0));
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(13.5));
    });
}

impl Studio {
    fn new(cc: &eframe::CreationContext<'_>, options: Options) -> Self {
        apply_theme(&cc.egui_ctx);
        let mut studio = Self {
            preset: Some(options.preset),
            style: RetroStyle::preset(options.preset),
            camera: default_camera(),
            scene: sandbox_scene(0.0),
            time: 0.0,
            paused: false,
            selected: 0,
            view: None,
            last_image: None,
            log: Vec::new(),
            last_frame: Instant::now(),
            frames_per_second: 0.0,
            screenshot: options.screenshot,
            frame_count: 0,
            captures: 0,
        };
        studio.note("RedSun Studio iniciado. Cena de teste: sandbox 3D.");
        studio.note(&format!(
            "Estilo inicial: {}.",
            preset_label(options.preset)
        ));
        studio
    }

    fn note(&mut self, line: &str) {
        self.log.push(line.to_owned());
        if self.log.len() > MAX_LOG_LINES {
            self.log.remove(0);
        }
    }

    fn set_preset(&mut self, preset: StylePreset) {
        self.preset = Some(preset);
        self.style = RetroStyle::preset(preset);
        self.note(&format!("Estilo gráfico: {}.", preset_label(preset)));
    }

    fn move_camera(&mut self, ctx: &egui::Context, dt: f32) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let (forward, right, up, fast, toggle) = ctx.input(|input| {
            let axis = |plus: Key, minus: Key| {
                f32::from(u8::from(input.key_down(plus)))
                    - f32::from(u8::from(input.key_down(minus)))
            };
            (
                axis(Key::W, Key::S),
                axis(Key::D, Key::A),
                axis(Key::E, Key::Q),
                input.modifiers.shift,
                input.key_pressed(Key::Space),
            )
        });
        let speed = if fast { 18.0 } else { 6.0 } * dt;
        self.camera.walk(forward * speed, right * speed, up * speed);
        if toggle {
            self.paused = !self.paused;
            self.note(if self.paused {
                "Animação pausada."
            } else {
                "Animação retomada."
            });
        }
    }

    fn draw_viewport(&mut self, ui: &mut egui::Ui) {
        let available = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(available, Sense::click_and_drag());
        ui.painter().rect_filled(rect, 0.0, SCREEN);
        if response.dragged() {
            let delta = response.drag_delta();
            self.camera.yaw += delta.x * 0.005;
            self.camera.pitch = (self.camera.pitch - delta.y * 0.005).clamp(-1.4, 1.4);
        }
        let ppp = ui.ctx().pixels_per_point();
        let (iw, ih) = (self.style.internal_width, self.style.internal_height);
        let scale = ((rect.width() * ppp / iw as f32).min(rect.height() * ppp / ih as f32))
            .floor()
            .max(1.0) as u32;
        let (out_w, out_h) = (iw * scale, ih * scale);
        match render_3d(&self.scene, &self.camera, &self.style, out_w, out_h) {
            Ok(image) => {
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [out_w as usize, out_h as usize],
                    image.pixels(),
                );
                match &mut self.view {
                    Some(texture) => texture.set(color, TextureOptions::NEAREST),
                    None => {
                        self.view = Some(ui.ctx().load_texture(
                            "view",
                            color,
                            TextureOptions::NEAREST,
                        ));
                    }
                }
                self.last_image = Some(image);
            }
            Err(error) => self.note(&format!("Erro ao desenhar: {error}.")),
        }
        if let Some(texture) = &self.view {
            let size = egui::vec2(out_w as f32 / ppp, out_h as f32 / ppp);
            let image_rect = egui::Align2::CENTER_CENTER.align_size_within_rect(size, rect);
            ui.painter().image(
                texture.id(),
                image_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        let label = format!(
            "{} {}x{}   {:.0} quadros/s{}",
            self.preset.map_or("Personalizado", preset_label),
            iw,
            ih,
            self.frames_per_second,
            if self.paused { "   PAUSADO" } else { "" }
        );
        ui.painter().text(
            rect.min + egui::vec2(10.0, 8.0),
            egui::Align2::LEFT_TOP,
            label,
            egui::FontId::monospace(12.5),
            Color32::from_rgb(0xff, 0xd9, 0x7a),
        );
    }

    fn style_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Estilo gráfico");
        ui.horizontal_wrapped(|ui| {
            for preset in StylePreset::ALL {
                if ui
                    .selectable_label(self.preset == Some(preset), preset_label(preset))
                    .clicked()
                {
                    self.set_preset(preset);
                }
            }
        });
        ui.add_space(4.0);
        let before = self.style.clone();
        egui::CollapsingHeader::new("Ajustes")
            .default_open(true)
            .show(ui, |ui| {
                let current = (self.style.internal_width, self.style.internal_height);
                egui::ComboBox::from_label("Resolução interna")
                    .selected_text(format!("{}x{}", current.0, current.1))
                    .show_ui(ui, |ui| {
                        for (w, h) in RESOLUTIONS {
                            ui.selectable_value(
                                &mut (self.style.internal_width, self.style.internal_height),
                                (w, h),
                                format!("{w}x{h}"),
                            );
                        }
                    });
                ui.checkbox(&mut self.style.vertex_snap, "Vértices serrilhados");
                ui.checkbox(
                    &mut self.style.affine_textures,
                    "Texturas deformadas (afins)",
                );
                ui.checkbox(&mut self.style.bilinear_textures, "Filtro nas texturas");
                ui.checkbox(&mut self.style.bilinear_upscale, "Suavizar ampliação");
                ui.checkbox(&mut self.style.dither, "Dither");
                ui.add(egui::Slider::new(&mut self.style.color_bits, 1..=8).text("Bits por cor"));
                ui.checkbox(&mut self.style.fog, "Névoa");
                ui.add_enabled(
                    self.style.fog,
                    egui::Slider::new(&mut self.style.fog_near, 1.0..=60.0).text("Início"),
                );
                ui.add_enabled(
                    self.style.fog,
                    egui::Slider::new(&mut self.style.fog_far, 5.0..=120.0).text("Fim"),
                );
                let mut four_colors = self.style.palette.is_some();
                if ui
                    .checkbox(&mut four_colors, "Paleta de 4 verdes")
                    .changed()
                {
                    self.style.palette = four_colors
                        .then(|| RetroStyle::preset(StylePreset::GameBoy).palette)
                        .flatten();
                }
            });
        egui::CollapsingHeader::new("Tela CRT")
            .default_open(true)
            .show(ui, |ui| {
                ui.add(
                    egui::Slider::new(&mut self.style.scanlines, 0.0..=1.0)
                        .text("Linhas de varredura"),
                );
                ui.add(
                    egui::Slider::new(&mut self.style.mask, 0.0..=1.0).text("Máscara de fósforo"),
                );
                ui.add(
                    egui::Slider::new(&mut self.style.curvature, 0.0..=0.5)
                        .text("Curvatura do vidro"),
                );
                ui.add(
                    egui::Slider::new(&mut self.style.vignette, 0.0..=1.0).text("Cantos escuros"),
                );
            });
        if self.style != before {
            self.preset = StylePreset::ALL
                .into_iter()
                .find(|preset| RetroStyle::preset(*preset) == self.style);
        }
    }

    fn inspector(&self, ui: &mut egui::Ui) {
        ui.heading("Inspetor");
        let Some(object) = self.scene.objects.get(self.selected) else {
            ui.label("Nenhum objeto selecionado.");
            return;
        };
        ui.label(RichText::new(&object.name).strong());
        let p = object.position;
        ui.label(format!("Posição  {:.2}  {:.2}  {:.2}", p.x, p.y, p.z));
        ui.label(format!("Giro  {:.0} graus", object.yaw.to_degrees()));
        let mesh = &self.scene.meshes[object.mesh];
        ui.label(format!("Malha  {} triângulos", mesh.triangles.len()));
        ui.label(match object.texture {
            Some(index) => format!(
                "Textura  {}x{} texels",
                self.scene.textures[index].width, self.scene.textures[index].height
            ),
            None => "Sem textura".to_owned(),
        });
        ui.weak("Somente leitura nesta versão.");
    }

    fn save_capture(&mut self) {
        let Some(image) = &self.last_image else {
            return;
        };
        self.captures += 1;
        let path = PathBuf::from(format!("redsun-captura-{}.png", self.captures));
        let line = match png::encode(image)
            .map_err(|e| e.to_string())
            .and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| e.to_string()))
        {
            Ok(()) => format!("Captura salva em {}.", path.display()),
            Err(error) => format!("Não foi possível salvar a captura: {error}."),
        };
        self.note(&line);
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else {
            return;
        };
        self.frame_count += 1;
        if self.frame_count == 10 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        let shot = ctx.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = shot {
            let [w, h] = image.size;
            let bytes: Vec<u8> = image
                .pixels
                .iter()
                .flat_map(eframe::egui::Color32::to_array)
                .collect();
            if let Ok(mut frame) = Framebuffer::new(w as u32, h as u32) {
                frame.copy_rows_from(&bytes, w * 4, w * 4);
                if let Ok(data) = png::encode(&frame) {
                    let _ = std::fs::write(&path, data);
                }
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for Studio {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        if dt > 0.0 {
            self.frames_per_second += (1.0 / dt - self.frames_per_second) * 0.1;
        }
        self.move_camera(ctx, dt);
        if !self.paused {
            self.time += dt;
        }
        self.scene = sandbox_scene(self.time);
        self.selected = self
            .selected
            .min(self.scene.objects.len().saturating_sub(1));

        egui::TopBottomPanel::top("menu").show(ctx, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 8.0, SUN);
                ui.painter()
                    .circle_stroke(rect.center(), 8.0, Stroke::new(1.0_f32, INK));
                ui.label(RichText::new("RedSun").heading());
                ui.menu_button("Arquivo", |ui| {
                    if ui.button("Salvar captura da tela 3D").clicked() {
                        self.save_capture();
                        ui.close();
                    }
                    if ui.button("Sair").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("Exibir", |ui| {
                    if ui.button("Voltar a câmera ao início").clicked() {
                        self.camera = default_camera();
                        self.note("Câmera redefinida.");
                        ui.close();
                    }
                    if ui
                        .button(if self.paused {
                            "Retomar animação"
                        } else {
                            "Pausar animação"
                        })
                        .clicked()
                    {
                        self.paused = !self.paused;
                        ui.close();
                    }
                });
                ui.menu_button("Ajuda", |ui| {
                    ui.label("WASD move, Q e E descem e sobem, Shift acelera.");
                    ui.label("Arraste com o mouse para olhar. Espaço pausa.");
                });
            });
        });
        egui::TopBottomPanel::bottom("log")
            .resizable(true)
            .default_height(110.0)
            .show(ctx, |ui| {
                ui.heading("Registro");
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &self.log {
                            ui.monospace(line);
                        }
                    });
            });
        egui::SidePanel::left("scene")
            .resizable(true)
            .default_width(210.0)
            .show(ctx, |ui| {
                ui.heading("Cena");
                ui.weak(format!("{} objetos", self.scene.objects.len()));
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (index, object) in self.scene.objects.iter().enumerate() {
                        if ui
                            .selectable_label(self.selected == index, &object.name)
                            .clicked()
                        {
                            self.selected = index;
                        }
                    }
                });
            });
        egui::SidePanel::right("settings")
            .resizable(true)
            .default_width(290.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.style_panel(ui);
                    ui.separator();
                    self.inspector(ui);
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(SCREEN))
            .show(ctx, |ui| {
                self.draw_viewport(ui);
            });
        self.handle_screenshot(ctx);
        ctx.request_repaint();
    }
}

fn parse_options() -> Result<Options, String> {
    let mut options = Options {
        screenshot: None,
        preset: StylePreset::Psx,
    };
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--screenshot" => {
                options.screenshot = Some(PathBuf::from(
                    arguments.next().ok_or("--screenshot needs a file name")?,
                ));
            }
            "--style" => {
                let name = arguments.next().ok_or("--style needs a name")?;
                options.preset = StylePreset::from_name(&name)
                    .ok_or("style must be modern, psx, n64, crt or gameboy")?;
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    Ok(options)
}

fn main() -> std::process::ExitCode {
    let options = match parse_options() {
        Ok(options) => options,
        Err(message) => {
            eprintln!("redsun-studio: {message}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 780.0])
            .with_title("RedSun Studio"),
        ..eframe::NativeOptions::default()
    };
    match eframe::run_native(
        "RedSun Studio",
        native,
        Box::new(|cc| Ok(Box::new(Studio::new(cc, options)))),
    ) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("redsun-studio: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
