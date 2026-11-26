use nexus::app::{NexusApp, Screen};
use nexus::theme;
use nexus_core::theme_types::ThemeMode;
use nexus_storage::settings::Settings;
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use winit::platform::x11::EventLoopBuilderExtX11;

struct Shell {
    app: NexusApp,
    shot: Option<PathBuf>,
    frames: u32,
    requested: bool,
    theme_applied: Option<(ThemeMode, usize, u32, u32)>,
    finished: bool,
}

impl eframe::App for Shell {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let key = (
            self.app.settings.theme,
            self.app.settings.accent,
            self.app.settings.font_size.to_bits(),
            self.app.settings.reading_size.to_bits(),
        );
        if self.theme_applied != Some(key) {
            self.app.sync_theme(ctx);
            self.theme_applied = Some(key);
        }

        self.app.handle_shortcuts(ctx);
        self.app.tick(ctx);
        if self.app.screen == Screen::Workspace && self.app.vault.is_none() {
            self.app.screen = Screen::Welcome;
        }

        nexus::ui::root(&mut self.app, ctx);

        // Keep frames coming while background work is pending (indexing, search
        // debounce, toast fade, autosave); otherwise the UI freezes on its last
        // frame until the next input event.
        if self.app.needs_animation() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }

        if let Some(path) = self.shot.clone() {
            ctx.request_repaint();
            self.frames += 1;
            if self.frames >= 120 && !self.requested {
                self.requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
            }
            let image = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = image {
                if !self.finished {
                    self.finished = true;
                    if let Some(dir) = path.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let pixels: Vec<u8> = image
                        .pixels
                        .iter()
                        .flat_map(|p| [p.r(), p.g(), p.b(), p.a()])
                        .collect();
                    match image::save_buffer(
                        &path,
                        &pixels,
                        image.size[0] as u32,
                        image.size[1] as u32,
                        image::ColorType::Rgba8,
                    ) {
                        Ok(()) => eprintln!("NEXUS: captura salva em {}", path.display()),
                        Err(err) => eprintln!("NEXUS: falha ao salvar a captura: {err}"),
                    }
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Durability pass: fsync everything still dirty, then persist settings.
        self.app.flush_dirty();
        if let Err(err) = self.app.settings.save() {
            eprintln!("NEXUS: falha ao salvar configurações ao sair: {err}");
        }
    }
}

fn main() -> eframe::Result<()> {
    // Prefer Wayland when a compositor is present (the usual case inside a
    // Flatpak sandbox); only fall back to X11 when there is no Wayland socket.
    let args: Vec<String> = std::env::args().collect();
    let shot = args
        .iter()
        .position(|a| a == "--screenshot")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);

    let mut app = NexusApp::new(Settings::load(), shot.clone());

    // Optional convenience: `nexus /caminho/do/vault` opens that folder.
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--screenshot" {
            i += 2;
            continue;
        }
        if !args[i].starts_with("--") {
            let path = PathBuf::from(&args[i]);
            if path.is_dir() {
                app.open_vault(path);
                break;
            }
        }
        i += 1;
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1320.0, 840.0])
        .with_min_inner_size([980.0, 640.0])
        .with_title("NEXUS");
    if shot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::viewport::WindowLevel::AlwaysOnBottom);
        }
    }

    #[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(unused_mut))]
    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    // Keep the normal accelerated path: the Flatpak runtime provides EGL/GL,
    // and forcing software rendering under X11 fails with NoGlutinConfigs
    // when no software driver is available.
    if shot.is_some() {
        options.run_and_return = true;
    }
    #[cfg(target_os = "macos")]
    {
        if shot.is_some() {
            options.event_loop_builder = Some(Box::new(|builder| {
                builder.with_activation_policy(winit::platform::macos::ActivationPolicy::Accessory);
            }));
        }
    }
    #[cfg(target_os = "linux")]
    {
        // Force X11 backend when no Wayland compositor is available
        let no_wayland = std::env::var_os("WAYLAND_DISPLAY").is_none();
        if no_wayland {
            options.event_loop_builder = Some(Box::new(|builder| {
                builder.with_x11();
            }));
        }
    }

    eframe::run_native(
        "NEXUS",
        options,
        Box::new(move |cc| {
            theme::install_fonts(&cc.egui_ctx);
            Ok(Box::new(Shell {
                app,
                shot,
                frames: 0,
                requested: false,
                theme_applied: None,
                finished: false,
            }))
        }),
    )
}
