//! Le jeu dans une fenêtre : ce qu'elle reçoit, et qui tient la souris.

mod keyboard;
#[cfg(target_os = "macos")]
mod mac;
mod page;
mod place;
#[cfg(any(target_os = "macos", windows))]
mod view;
#[cfg(windows)]
mod win;

use std::sync::Arc;

use aimlabs_core::run::Run;
use aimlabs_core::settings::WindowPlace;
use aimlabs_lab::Lab;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{DeviceEvent, DeviceId, ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

use crate::clock::Clock;
use crate::display::Display;
use crate::engine::{Engine, Graphics};
use crate::pace::Pace;
use crate::play::{Ending, Opening, Play, button_name, key_name};
use crate::{GameError, GameOptions, Watch, next_image};
use keyboard::Keyboard;
use page::Page;

const SIZE: LogicalSize<f64> = LogicalSize::new(1280.0, 720.0);
/// En dessous, l'interface n'a plus la place de montrer « Reprendre » à côté du nom d'un bot.
const SMALLEST: LogicalSize<f64> = LogicalSize::new(960.0, 540.0);

pub fn run(lab: &Lab, options: GameOptions) -> Result<Option<Run>, GameError> {
    let events = EventLoop::new().map_err(|error| GameError::Window(error.to_string()))?;
    // Le jeu tourne à plein régime, fenêtre devant ou non : un bot peut y travailler sans nous.
    events.set_control_flow(ControlFlow::Poll);
    let mut shell = Shell { lab, options: Some(options), table: None, ending: Ok(None) };
    events.run_app(&mut shell).map_err(|error| GameError::Window(error.to_string()))?;
    shell.ending
}

/// Ce que winit appelle. La fenêtre n'existe qu'une fois sa boucle lancée.
struct Shell<'lab> {
    lab: &'lab Lab,
    options: Option<GameOptions>,
    table: Option<Table<'lab>>,
    ending: Result<Option<Run>, GameError>,
}

/// La fenêtre ouverte, et la partie dedans. Les champs sont dans l'ordre où ils se ferment : la fenêtre après tout ce qui
/// est posé dessus.
struct Table<'lab> {
    page: Page,
    keyboard: Keyboard,
    #[cfg(target_os = "macos")]
    natives: mac::Natives,
    play: Play<'lab>,
    engine: Engine,
    display: Display,
    window: Arc<Window>,
    pace: Pace,
    /// Où elle était en dernier, quand c'est la personne qui l'y avait mise.
    place: Option<WindowPlace>,
    /// L'épreuve demandée au lancement : le jeu se ferme quand elle est finie.
    sitting: bool,
    watch: Option<Watch>,
    watched_enough: bool,
    focused: bool,
    fullscreen: bool,
    /// La souris est à nous : cachée, immobile, seuls ses mouvements comptent.
    captured: bool,
    /// Windows a dessiné depuis la dernière image : s'il recommence, c'est qu'il garde la main.
    stuck: bool,
}

impl ApplicationHandler for Shell<'_> {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if let Some(options) = self.options.take() {
            match Table::open(self.lab, options, events) {
                Ok(table) => self.table = Some(table),
                Err(error) => self.leave(events, Err(error)),
            }
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.leave(events, Ok(None)),
            WindowEvent::RedrawRequested => self.redraw(events),
            event => {
                if let Some(table) = &mut self.table {
                    table.window_event(event);
                }
            }
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        // macOS y a déjà mis son accélération : là-bas, les mouvements bruts viennent de `mac`.
        if let (DeviceEvent::MouseMotion { delta: (right, down) }, Some(table), false) =
            (event, &mut self.table, cfg!(target_os = "macos"))
            && table.captured
        {
            table.play.hands.move_mouse(right, down);
        }
    }

    /// macOS ferme l'application sans passer par `leave` quand la session se termine.
    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some(table) = self.table.take() {
            table.close(None);
        }
    }

    /// Tout ce qui est arrivé a été dit : une image.
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        self.play(events);
        if let Some(table) = self.table.as_mut().filter(|_| cfg!(windows)) {
            table.stuck = false;
            table.window.request_redraw();
        }
    }
}

impl Shell<'_> {
    fn play(&mut self, events: &ActiveEventLoop) {
        let Some(table) = &mut self.table else { return };
        if let Err(error) = table.frame() {
            self.leave(events, Err(error));
        } else if table.play.is_quitting() || table.watched_enough {
            self.leave(events, Ok(None));
        } else if let Some(ending) = table.play.take_ending().filter(|_| table.sitting) {
            self.leave(events, ending.into_result());
        }
    }

    /// Tant qu'on tient sa barre de titre ou son bord, Windows fait tourner sa propre boucle : `about_to_wait` n'est plus
    /// appelé, seules y passent les demandes de dessin. Deux de suite sans lui, et la partie avance par elles.
    ///
    /// D'après la documentation de Microsoft et les sources de winit : pas encore essayé.
    fn redraw(&mut self, events: &ActiveEventLoop) {
        let Some(table) = self.table.as_mut().filter(|_| cfg!(windows)) else { return };
        if std::mem::replace(&mut table.stuck, true) {
            self.play(events);
        }
        if let Some(table) = &self.table {
            table.window.request_redraw();
        }
    }

    fn leave(&mut self, events: &ActiveEventLoop, ending: Result<Option<Run>, GameError>) {
        let last = self.table.take().and_then(|table| {
            table.window.set_visible(false);
            table.close(ending.as_ref().err())
        });
        self.ending = Ending::at_closing(ending, last);
        events.exit();
    }
}

impl<'lab> Table<'lab> {
    fn open(lab: &'lab Lab, options: GameOptions, events: &ActiveEventLoop) -> Result<Self, GameError> {
        let GameOptions { settings, catalog, bot_port, bot, trial, interface, watch, .. } = options;
        let display = settings.display.clone();
        let place = settings.window.and_then(|place| place::still_there(place, events));
        let shape = Window::default_attributes().with_title("AimLabs").with_min_inner_size(SMALLEST);
        let shape = match place {
            Some(place) => place::give(shape, place),
            None => shape.with_inner_size(SIZE),
        };
        let shape = shape.with_fullscreen(display.fullscreen.then_some(Fullscreen::Borderless(None)));
        // Windows ne dessine pas la partie là où la page est posée, sauf si on le lui demande : elle se devine derrière.
        #[cfg(windows)]
        let shape = winit::platform::windows::WindowAttributesExtWindows::with_clip_children(shape, false);
        let window = events.create_window(shape).map_err(|error| GameError::Window(error.to_string()))?;
        if let Some(place) = place {
            place::settle(&window, place);
        }
        let window = Arc::new(window);
        let (graphics, surface) = Graphics::open(Some(&window))?;
        let surface = surface.ok_or_else(|| GameError::Graphics("elle n'a pas d'écran".into()))?;
        let clock = Clock::start();
        let opening = Opening { catalog: &catalog, settings, bot_port, bot, gpu: graphics.name() };
        let mut play = Play::open(lab, clock, opening)?;
        let (size, density) = (size_of(&window), window.scale_factor() as f32);
        let mut screen = Display::new(&graphics, surface, size, density, display.vsync)?;
        screen.set_refresh_rate(refresh_rate(&window));
        let engine = Engine::new(graphics, catalog, play.server(), clock, size)?;
        let sitting = trial.is_some();
        if let Some(trial) = trial {
            play.sit(trial)?;
        }
        Ok(Self {
            pace: Pace::default(),
            place,
            page: Page::new(interface, lab.data_dir()),
            keyboard: Keyboard::default(),
            #[cfg(target_os = "macos")]
            natives: mac::Natives::watch(),
            focused: window.has_focus(),
            fullscreen: display.fullscreen,
            captured: false,
            stuck: false,
            window,
            play,
            engine,
            display: screen,
            sitting,
            watch,
            watched_enough: false,
        })
    }

    /// Se ferme, parce qu'on le lui demande ou que le jeu ne peut pas continuer. Rend l'épreuve demandée au lancement, si elle
    /// n'était pas finie.
    fn close(mut self, failure: Option<&GameError>) -> Option<Ending> {
        // Une épreuve demandée au lancement a ses propres réglages, que rien ne doit faire garder.
        if let Some(place) = self.place.filter(|_| !self.sitting) {
            self.play.keep_window(place);
        }
        self.play.close(failure).filter(|_| self.sitting)
    }

    fn window_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                let PhysicalSize { width, height } = self.window.inner_size();
                // Réduite dans la barre des tâches de Windows, elle n'a plus de taille : la partie garde la sienne.
                let hidden = width == 0 || height == 0;
                self.display.set_hidden(hidden);
                if !hidden {
                    self.engine.resize([width, height]);
                    self.display.resize([width, height], self.window.scale_factor() as f32);
                    self.page.follow(&self.window);
                    // La souris arrêtée au milieu de l'ancienne fenêtre est peut-être hors de la nouvelle.
                    self.capture(false);
                }
                self.place = place::of(&self.window).or(self.place);
            }
            WindowEvent::Moved(_) => {
                // Elle est peut-être passée sur un autre écran.
                self.display.set_refresh_rate(refresh_rate(&self.window));
                self.place = place::of(&self.window).or(self.place);
            }
            WindowEvent::Focused(focused) => {
                // Wayland ne dit sur quel écran elle est qu'une fois qu'elle y est.
                self.display.set_refresh_rate(refresh_rate(&self.window));
                self.focused = focused;
                if focused {
                    self.page.take_keyboard();
                } else {
                    self.play.leave();
                }
            }
            WindowEvent::KeyboardInput { event, .. } if !event.repeat => {
                self.keyboard.hear(&event);
                let key = event.physical_key;
                #[cfg(target_os = "macos")]
                let key = self.natives.placed(key);
                let Some(key) = key_name(key) else { return };
                match event.state {
                    ElementState::Pressed => self.play.press_key(&key),
                    ElementState::Released => self.play.hands.release(&key),
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(button) = button_name(button) else { return };
                match state {
                    ElementState::Pressed => self.play.press_button(button),
                    ElementState::Released => self.play.hands.release(button),
                }
            }
            _ => {}
        }
    }

    fn frame(&mut self) -> Result<(), GameError> {
        #[cfg(target_os = "macos")]
        self.hear_natives();
        if let Some(printed) = self.keyboard.news() {
            self.play.set_keyboard(printed);
        }
        self.follow_play();
        if let Some(drawn) = next_image(&mut self.play, &mut self.engine)? {
            let card = if self.play.is_playing() { None } else { self.page.card() };
            let shown = self.display.show(&self.engine.graphics, &drawn.screen, || self.play.hud(card));
            self.engine.await_image(drawn, shown);
        }
        let finished = self.engine.take_finished();
        if let Some(watch) = &mut self.watch {
            self.watched_enough |= finished.into_iter().any(|times| watch(times).is_break());
        }
        // À la fin plutôt qu'au début : les entrées arrivées pendant ces attentes comptent pour l'image suivante. Et après
        // avoir remis la sienne au bot, qui n'attend jamais l'écran.
        self.engine.wait_for_room()?;
        self.display.wait_for_turn();
        self.pace.wait(self.play.max_fps(self.display.max_shown()));
        Ok(())
    }

    /// Met la fenêtre, la souris et l'interface dans l'état que veut la partie.
    fn follow_play(&mut self) {
        let display = self.play.display();
        self.display.set_vsync(display.vsync);
        if display.fullscreen != self.fullscreen {
            self.fullscreen = display.fullscreen;
            self.window.set_fullscreen(display.fullscreen.then_some(Fullscreen::Borderless(None)));
        }
        let playing = self.play.is_playing();
        if self.page.set_open(!playing, &self.window) {
            self.play.escape();
        }
        self.capture(playing && self.focused);
    }

    fn capture(&mut self, captured: bool) {
        if captured == self.captured {
            return;
        }
        self.captured = captured;
        self.window.set_cursor_visible(!captured);
        if captured {
            // Arrêtée hors de la fenêtre, la souris y cliquerait ailleurs que dans le jeu. Wayland refuse, et n'en a pas
            // besoin : une souris verrouillée y clique toujours dans la fenêtre.
            let [width, height] = size_of(&self.window);
            let _ = self.window.set_cursor_position(PhysicalPosition::new(width / 2, height / 2));
        }
        let mode = if captured { CursorGrabMode::Locked } else { CursorGrabMode::None };
        // X11 ne sait que l'enfermer dans la fenêtre : ses mouvements bruts continuent au bord.
        if self.window.set_cursor_grab(mode).is_err() && captured {
            let _ = self.window.set_cursor_grab(CursorGrabMode::Confined);
        }
    }

    #[cfg(target_os = "macos")]
    fn hear_natives(&mut self) {
        // Son bouton vert la met aussi en plein écran, et l'en sort : le réglage le suit.
        let fullscreen = self.window.fullscreen().is_some();
        if fullscreen != self.fullscreen {
            self.fullscreen = fullscreen;
            self.play.note_fullscreen(fullscreen);
        }
        for native in self.natives.take() {
            match native {
                mac::Native::Moved { right, down } if self.captured => self.play.hands.move_mouse(right, down),
                mac::Native::Moved { .. } => {}
                // Le système n'en dit pas le relâchement.
                mac::Native::CapsLock => {
                    self.play.press_key("CapsLock");
                    self.play.hands.release("CapsLock");
                }
                mac::Native::Escape => self.page.escape_pressed(),
            }
        }
    }
}

fn size_of(window: &Window) -> [u32; 2] {
    let size = window.inner_size();
    [size.width.max(1), size.height.max(1)]
}

fn refresh_rate(window: &Window) -> Option<u32> {
    window.current_monitor()?.refresh_rate_millihertz()
}
