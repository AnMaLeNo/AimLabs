//! Le vrai programme, lancé comme le fait le labo, face à un jeu dont la vue tourne quand il vise.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use aimlabs_bridge::{Angles, BotCommand, Frame, ParamValue, Picture, Server, View};

/// Une capture prise vue à plat : l'horizon en est la ligne du milieu, et la tête est là.
const CAPTURE: &[u8] = include_bytes!("../images/d10.png");
const SIDE: usize = 384;
const HEAD: [f32; 2] = [193.8, 168.5];
const HEAD_RADIUS: f32 = 10.9;
const FOCAL: f32 = 703.74;
/// Un petit écran, pour que la vue ait la place de tourner dans la capture.
const SCREEN: [u32; 2] = [220, 220];

struct Play {
    server: Server,
    capture: Vec<u8>,
    clock: Instant,
    aim: Angles,
    shown: Vec<(View, Angles)>,
}

impl Play {
    /// Une image : ce que la vue montre de la capture, puis ce que le programme en a décidé.
    fn step(&mut self) -> Vec<BotCommand> {
        if let Some(view) = self.server.view(SCREEN, FOCAL) {
            let time = self.clock.elapsed().as_secs_f64();
            self.shown.push((view, self.aim));
            let picture = Picture {
                id: self.shown.len() as u64,
                time,
                captured_at: time,
                image: view.image,
                yaw: self.aim.yaw,
                pitch: self.aim.pitch,
                armed: true,
                ready: true,
                truth: None,
            };
            let [left, top] = [-self.aim.yaw, -self.aim.pitch].map(|angle| {
                let shift = FOCAL * angle.to_radians().tan();
                (SIDE as f32 / 2.0 + shift - view.image.width as f32 / 2.0).round() as usize
            });
            let row = 3 * view.image.width as usize;
            self.server.show(picture, |pixels| {
                for (y, line) in pixels.chunks_exact_mut(row).enumerate() {
                    line.copy_from_slice(&self.capture[3 * ((top + y) * SIDE + left)..][..row]);
                }
            });
        }
        thread::sleep(Duration::from_millis(2));
        let commands: Vec<_> = self.server.take_commands().into_iter().map(|timed| timed.command).collect();
        for command in &commands {
            if let BotCommand::AimAt { frame, x, y } = *command {
                let (view, aim) = self.shown[frame as usize - 1];
                let blank = vec![0; 3 * (view.image.width * view.image.height) as usize];
                self.aim = Frame::new(view.image, aim, blank).direction(x, y);
            }
        }
        commands
    }

    fn until(&mut self, what: &str, mut done: impl FnMut(&Self, &[BotCommand]) -> bool) {
        let start = Instant::now();
        loop {
            let commands = self.step();
            if done(self, &commands) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "toujours pas : {what} ({:?})", self.aim);
        }
    }

    /// Du réticule à la tête, en pixels de la capture.
    fn miss(&self) -> f32 {
        let point = |angle: f32| SIDE as f32 / 2.0 - FOCAL * angle.to_radians().tan();
        (point(self.aim.yaw) - HEAD[0]).hypot(point(self.aim.pitch) - HEAD[1])
    }

    fn set(&self, aim: bool, fire: bool) {
        let values = [("aim", aim), ("fire", fire)].map(|(id, on)| (id.to_owned(), ParamValue::Toggle(on)));
        self.server.set_params(&BTreeMap::from([("Débutant".to_owned(), BTreeMap::from(values))]));
    }
}

#[test]
fn it_finds_the_head_aims_at_it_and_fires_when_told_to() {
    let mut reader = png::Decoder::new(Cursor::new(CAPTURE)).read_info().unwrap();
    let mut capture = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut capture).unwrap();
    let clock = Instant::now();
    let server = Server::open(0, false, move || clock.elapsed().as_secs_f64()).unwrap();
    let mut play = Play { server, capture, clock, aim: Angles { yaw: 5.0, pitch: -3.0 }, shown: Vec::new() };

    // Au repos : il montre ce qu'il voit, sans rien commander.
    play.set(false, false);
    let address = play.server.address().to_string();
    let mut bot = Command::new(env!("CARGO_BIN_EXE_debutant")).args(["--game", &address]).spawn().unwrap();
    play.until("un dessin", |play, commands| {
        assert_eq!(commands, []);
        play.server.drawing().is_some_and(|drawing| !drawing.shapes.is_empty())
    });
    // Tirer sans viser : la tête n'est pas sous le réticule, rien ne part.
    play.set(false, true);
    for _ in 0..50 {
        assert_eq!(play.step(), []);
    }
    play.set(true, true);
    play.until("le réticule sur la tête", |play, _| play.miss() < 0.5 * HEAD_RADIUS);
    play.until("un tir", |_, commands| commands.contains(&BotCommand::Fire));
    assert!(play.miss() < 0.5 * HEAD_RADIUS);

    bot.kill().unwrap();
    bot.wait().unwrap();
}
