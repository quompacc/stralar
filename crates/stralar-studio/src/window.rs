//! Fenster, Eingaben und Dateidialoge.

use crate::app::App;
use crate::frame::Wish;
use crate::gfx::Gfx;
use crate::state::Ask;
use crate::theme::{DARK, LIGHT};
use crate::ui::Key;
use crate::{store, system};
use std::path::PathBuf;
use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WinitKey, NamedKey};
use winit::window::{CursorIcon, ResizeDirection, Theme, Window, WindowId};

enum News {
    Dark(bool),
    Close,
    /// Im Hintergrund hat sich etwas getan.
    Done,
    Open(Vec<PathBuf>),
    Saved(Result<PathBuf, String>),
}

struct Screen {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gfx: Gfx,
}

struct Program {
    app: App,
    proxy: EventLoopProxy<News>,
    screen: Option<Screen>,
    failed: Option<String>,
    /// Hat das Portal schon gesprochen, zählt nur noch das.
    told: bool,
    clock: Option<(u32, u32)>,
    pointer: CursorIcon,
    waiting: Vec<PathBuf>,
}

pub fn run(files: Vec<PathBuf>) -> Result<(), String> {
    let events = EventLoop::<News>::with_user_event()
        .build()
        .map_err(|e| e.to_string())?;
    let proxy = events.create_proxy();
    let tell = proxy.clone();
    system::watch(move |dark| {
        let _ = tell.send_event(News::Dark(dark));
    });
    let mut app = App::new(DARK);
    // Zuerst, denn der Stand verweist darauf
    if let Some(v) = store::load(store::SHELF) {
        app.state.shelf.import(&v);
    }
    if let Some(v) = store::load(store::STATE) {
        app.state.import(&v);
    }
    if let Some(v) = store::load(store::DEVICE) {
        app.state.import_devices(&v);
    }
    #[cfg(target_os = "linux")]
    {
        app.frame.minimizes = system::minimizes();
        app.frame.square = system::is_square();
    }
    let mut p = Program {
        app,
        proxy,
        screen: None,
        failed: None,
        told: false,
        clock: None,
        pointer: CursorIcon::Default,
        waiting: files,
    };
    events.run_app(&mut p).map_err(|e| e.to_string())?;
    p.failed.map_or(Ok(()), Err)
}

impl Screen {
    fn new(events: &ActiveEventLoop) -> Result<Self, String> {
        let look = Window::default_attributes()
            .with_title("Stralar Studio")
            .with_inner_size(winit::dpi::LogicalSize::new(1360.0, 860.0))
            .with_min_inner_size(winit::dpi::LogicalSize::new(1080.0, 680.0));
        #[cfg(target_os = "linux")]
        let look = {
            use winit::platform::wayland::WindowAttributesExtWayland;
            // Der Rahmen kommt aus `frame.rs`
            look.with_name("de.stralar.Studio", "stralar-studio")
                .with_decorations(false)
        };
        let window = Arc::new(events.create_window(look).map_err(|e| e.to_string())?);
        let instance = wgpu::Instance::new(
            // OpenGL, für ältere Rechner ohne Vulkan, braucht die Verbindung zum Bildschirm
            wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(
                events.owned_display_handle(),
            )),
        );
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .map_err(|e| format!("Keine passende Grafikkarte: {e}"))?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("Die Grafikkarte kann in dieses Fenster nicht zeichnen")?;
        // Farben sind schon so gemeint, wie sie auf den Schirm sollen
        let formats = surface.get_capabilities(&adapter).formats;
        config.format = formats
            .iter()
            .copied()
            .find(|f| !f.has_srgb_suffix())
            .unwrap_or(config.format);
        config.present_mode = wgpu::PresentMode::AutoVsync;
        let gfx = Gfx::new(&adapter, config.format)?;
        surface.configure(&gfx.device, &config);
        Ok(Self {
            window,
            surface,
            config,
            gfx,
        })
    }
}

fn direction(edge: [i8; 2]) -> Option<ResizeDirection> {
    Some(match edge {
        [0, -1] => ResizeDirection::North,
        [0, 1] => ResizeDirection::South,
        [-1, 0] => ResizeDirection::West,
        [1, 0] => ResizeDirection::East,
        [-1, -1] => ResizeDirection::NorthWest,
        [1, -1] => ResizeDirection::NorthEast,
        [-1, 1] => ResizeDirection::SouthWest,
        [1, 1] => ResizeDirection::SouthEast,
        _ => return None,
    })
}

fn pointer(edge: Option<[i8; 2]>) -> CursorIcon {
    let along = edge.and_then(direction);
    along.map_or(CursorIcon::Default, CursorIcon::from)
}

impl Program {
    fn draw(&mut self) {
        let Some(s) = &mut self.screen else { return };
        use wgpu::CurrentSurfaceTexture as Got;
        let texture = match s.surface.get_current_texture() {
            Got::Success(t) | Got::Suboptimal(t) => t,
            Got::Outdated | Got::Lost => {
                s.surface.configure(&s.gfx.device, &s.config);
                s.window.request_redraw();
                return;
            }
            Got::Timeout | Got::Occluded | Got::Validation => return,
        };
        let view = texture.texture.create_view(&Default::default());
        let size = [s.config.width, s.config.height];
        self.app.frame.filled = s.window.is_maximized();
        let proxy = self.proxy.clone();
        let wake = move || {
            let _ = proxy.send_event(News::Done);
        };
        self.app.frame(&mut s.gfx, &view, size, self.clock, &wake);
        // Eigenes sofort sichern: Darin steckt Arbeit
        let state = &mut self.app.state;
        if std::mem::take(&mut state.shelf.unsaved)
            && let Err(e) = store::save(store::SHELF, &state.shelf.export())
        {
            state.message = Some(format!("Eigene Profile nicht gesichert: {e}"));
            s.window.request_redraw();
        }
        s.window.pre_present_notify();
        s.gfx.queue.present(texture);
        if self.app.ui.again {
            s.window.request_redraw();
        }
        let pointer = pointer(self.app.frame.edge);
        if pointer != self.pointer {
            s.window.set_cursor(pointer);
            self.pointer = pointer;
        }
        if let Some(ask) = self.app.state.ask.take() {
            self.ask(ask);
        }
        if let Some(wish) = self.app.frame.wish.take() {
            self.fulfil(wish);
        }
    }

    fn fulfil(&mut self, wish: Wish) {
        let Some(s) = &self.screen else { return };
        let done = match wish {
            Wish::Move => s.window.drag_window(),
            Wish::Pull(edge) => direction(edge).map_or(Ok(()), |d| s.window.drag_resize_window(d)),
            Wish::Minimize => {
                s.window.set_minimized(true);
                Ok(())
            }
            Wish::Fill => {
                s.window.set_maximized(!s.window.is_maximized());
                Ok(())
            }
            Wish::Close => {
                let _ = self.proxy.send_event(News::Close);
                Ok(())
            }
        };
        if let Err(e) = done {
            eprintln!("stralar-studio: Fenster folgt nicht: {e}");
        }
        // Das Loslassen geht dann an den Desktop, hier käme es nie an
        if matches!(wish, Wish::Move | Wish::Pull(_)) {
            self.app.ui.input.down = false;
            self.app.ui.active = None;
        }
    }

    fn redraw(&self) {
        if let Some(s) = &self.screen {
            s.window.request_redraw();
        }
    }

    /// Dateidialoge laufen nebenher, das Fenster bleibt bedienbar.
    fn ask(&mut self, ask: Ask) {
        let Some(s) = &self.screen else { return };
        let proxy = self.proxy.clone();
        let dialog = rfd::AsyncFileDialog::new().set_parent(&*s.window);
        match ask {
            Ask::Open => {
                let pick = dialog
                    .set_title("Teil öffnen")
                    .add_filter("3MF und STL", &["3mf", "3MF", "stl", "STL"])
                    .pick_files();
                std::thread::spawn(move || {
                    if let Some(files) = pollster::block_on(pick) {
                        let _ = proxy.send_event(News::Open(
                            files.iter().map(|f| f.path().to_owned()).collect(),
                        ));
                    }
                });
            }
            Ask::Save => {
                // Gesichert wird genau das, was beim Klick zu sehen war
                let Some(sliced) = self
                    .app
                    .state
                    .sliced
                    .clone()
                    .filter(|s| s.problems.is_empty())
                else {
                    return;
                };
                let name = self
                    .app
                    .state
                    .parts
                    .first()
                    .map_or("Druck", |p| p.name.as_str());
                let pick = dialog
                    .set_title("G-Code sichern")
                    .set_file_name(format!("{name}.gcode"))
                    .add_filter("G-Code", &["gcode"])
                    .save_file();
                // Der Drucker von Bambu Lab bekommt sein Bild beim Senden, Mainsail liest es hier
                let klipper = self.app.state.printer.klipper;
                let screen = self.screen.as_mut().filter(|_| klipper);
                let picture = screen.and_then(|s| self.app.portrait(&mut s.gfx));
                std::thread::spawn(move || {
                    if let Some(file) = pollster::block_on(pick) {
                        let path = file.path().to_owned();
                        let text = match &picture {
                            Some(p) => stralar_printer::with_cover(&sliced.gcode, p).into(),
                            None => std::borrow::Cow::from(&sliced.gcode),
                        };
                        let done = std::fs::write(&path, text.as_bytes())
                            .map(|()| path)
                            .map_err(|e| e.to_string());
                        let _ = proxy.send_event(News::Saved(done));
                    }
                });
            }
        }
    }

    fn set_dark(&mut self, dark: bool) {
        self.app.ui.theme = if dark { DARK } else { LIGHT };
        self.redraw();
    }

    fn save(&mut self) {
        let s = &mut self.app.state;
        for (name, value) in [
            (store::STATE, s.export()),
            (store::DEVICE, s.export_devices()),
        ] {
            if let Err(e) = store::save(name, &value) {
                eprintln!("stralar-studio: Einstellungen nicht gesichert: {e}");
            }
        }
    }
}

impl ApplicationHandler<News> for Program {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        match Screen::new(events) {
            Ok(s) => {
                self.app.ui.scale = s.window.scale_factor() as f32;
                if let (Some(theme), false) = (s.window.theme(), self.told) {
                    self.app.ui.theme = if theme == Theme::Light { LIGHT } else { DARK };
                }
                s.window.request_redraw();
                self.screen = Some(s);
            }
            Err(e) => {
                self.failed = Some(e);
                events.exit();
            }
        }
        for f in std::mem::take(&mut self.waiting) {
            self.app.state.load(f);
        }
    }

    fn user_event(&mut self, events: &ActiveEventLoop, news: News) {
        match news {
            News::Close => {
                self.save();
                events.exit();
                return;
            }
            News::Dark(dark) => {
                self.told = true;
                self.set_dark(dark);
            }
            News::Done => {
                if self.app.state.collect() {
                    self.clock = system::clock();
                }
            }
            News::Open(files) => files.into_iter().for_each(|f| self.app.state.load(f)),
            News::Saved(Ok(path)) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.app.state.message = Some(format!("{name} gesichert"));
            }
            News::Saved(Err(e)) => self.app.state.message = Some(format!("Nicht gesichert: {e}")),
        }
        self.redraw();
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let input = &mut self.app.ui.input;
        match event {
            // Die Anordnung des Desktops kann sich inzwischen geändert haben
            #[cfg(target_os = "linux")]
            WindowEvent::Focused(true) => self.app.frame.square = system::is_square(),
            WindowEvent::CloseRequested => {
                self.save();
                events.exit();
                return;
            }
            WindowEvent::RedrawRequested => return self.draw(),
            WindowEvent::Resized(size) => {
                if let Some(s) = &mut self.screen {
                    let most = s.gfx.device.limits().max_texture_dimension_2d;
                    s.config.width = size.width.clamp(1, most);
                    s.config.height = size.height.clamp(1, most);
                    s.surface.configure(&s.gfx.device, &s.config);
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.app.ui.scale = scale_factor as f32
            }
            WindowEvent::ThemeChanged(theme) if !self.told => self.set_dark(theme == Theme::Dark),
            WindowEvent::DroppedFile(path) => self.app.state.load(path),
            WindowEvent::ModifiersChanged(m) => {
                let m = m.state();
                input.shift = m.shift_key();
                // Mit Alt dazu ist es auf manchen Tastaturen ein gewöhnliches Zeichen
                input.command = !m.alt_key()
                    && if cfg!(target_os = "macos") {
                        m.super_key()
                    } else {
                        m.control_key()
                    };
            }
            WindowEvent::CursorMoved { position, .. } => {
                let k = self.app.ui.scale;
                self.app.ui.input.mouse = [position.x as f32 / k, position.y as f32 / k];
            }
            WindowEvent::CursorLeft { .. } if !input.down => input.mouse = [-1.0; 2],
            WindowEvent::MouseInput { state, button, .. } => {
                let down = state == ElementState::Pressed;
                match button {
                    MouseButton::Left => {
                        input.down = down;
                        input.pressed |= down;
                        input.released |= !down;
                    }
                    MouseButton::Right | MouseButton::Middle => self.app.second = down,
                    _ => return,
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                input.wheel += match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 48.0,
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let key = match event.logical_key {
                    WinitKey::Named(NamedKey::Enter) => Key::Enter,
                    WinitKey::Named(NamedKey::Escape) => Key::Escape,
                    WinitKey::Named(NamedKey::Backspace) => Key::Backspace,
                    WinitKey::Named(NamedKey::Delete) => Key::Delete,
                    WinitKey::Named(NamedKey::Tab) => Key::Tab,
                    WinitKey::Named(NamedKey::ArrowUp) => Key::Up,
                    WinitKey::Named(NamedKey::ArrowDown) => Key::Down,
                    WinitKey::Named(NamedKey::ArrowLeft) => Key::Left,
                    WinitKey::Named(NamedKey::ArrowRight) => Key::Right,
                    WinitKey::Character(c) if input.command => {
                        match (c.to_lowercase().as_str(), input.shift) {
                            ("z", false) => Key::Undo,
                            ("z", true) | ("y", _) => Key::Redo,
                            ("d", _) => Key::Copy,
                            _ => return,
                        }
                    }
                    _ => {
                        if let Some(t) = &event.text {
                            input.typed.push_str(t);
                        }
                        self.redraw();
                        return;
                    }
                };
                input.keys.push(key);
            }
            WindowEvent::Focused(false) => {
                self.save();
                return;
            }
            WindowEvent::CursorLeft { .. } => {}
            _ => return,
        }
        self.redraw();
    }
}
