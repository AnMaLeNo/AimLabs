//! Une partie entière, sans rendu : la vraie simulation, le vrai pont, et un programme qui triche. C'est aussi la boucle
//! que le jeu écrit autour des deux.

use std::thread;
use std::time::{Duration, Instant};

use aimlabs_bridge::{Bot, Error, Picture, Rules, Server, Vision};
use aimlabs_core::control::GameCommand;
use aimlabs_core::roster::Roster;
use aimlabs_core::settings::Settings;
use aimlabs_core::sim::{Held, Pressed, Sim, Step};

const SCREEN: [u32; 2] = [1920, 1080];

/// Il connaît la place des têtes : il vise la première, et tire quand le jeu dit qu'il est dessus.
fn cheat(address: &str) -> Result<(), Error> {
    let mut game = Bot::new("Tricheur").game(address).sees(Vision::square(640)).connect()?;
    while let Some(frame) = game.next_frame()? {
        let Some(target) = frame.truth().and_then(|truth| truth.targets.first()) else { continue };
        let [x, y, width, height] = target.head;
        game.aim_at(&frame, x + width / 2.0, y + height / 2.0)?;
        if frame.on_target() {
            game.fire()?;
        }
    }
    Ok(())
}

#[test]
fn a_program_that_knows_everything_hits_heads() {
    let start = Instant::now();
    let clock = move || start.elapsed().as_secs_f64();
    let rules = Rules { truth: true, ..Rules::default() };
    let mut sim = Sim::new(Roster::default(), Settings { rules, ..Settings::default() });
    sim.set_playing(true);
    let server = Server::open(0, false, clock).unwrap();
    server.set_rules(rules);
    let address = server.address().to_string();
    let bot = thread::spawn(move || cheat(&address));

    while sim.stats().headshots == 0 {
        let now = clock();
        assert!(now < 20.0, "{:?}, {:?}, vue {:?}", sim.stats(), sim.commands(), sim.view());
        sim.bot_connected(server.bot_name().as_deref());
        let commands = server.take_commands();
        let step = Step {
            now,
            mouse: Default::default(),
            held: Held::default(),
            pressed: Pressed::default(),
            commands: &commands,
        };
        let report = sim.step(step);
        if let Some(view) = server.view(SCREEN, SCREEN[1] as f32 / 2.0 / (sim.view().vertical_fov / 2.0).tan()) {
            sim.image_sent(report.frame, view.image);
            let picture = Picture {
                id: report.frame,
                time: now,
                captured_at: now,
                image: view.image,
                yaw: sim.view().yaw.to_degrees(),
                pitch: sim.view().pitch.to_degrees(),
                armed: sim.armed(),
                truth: Some(sim.truth(view.image)),
            };
            server.show(picture, |_| {});
        }
        // Désarmé, il voit mais ne peut rien : on ne l'arme qu'après l'avoir constaté.
        if !sim.armed() && sim.commands().received > 20 {
            assert_eq!((sim.commands().refused, sim.stats().shots), (sim.commands().received, 0));
            sim.apply(GameCommand::Arm(true)).unwrap();
        }
        thread::sleep(Duration::from_millis(4));
    }
    let status = server.status().unwrap();
    assert!(status.latency.is_some_and(|latency| latency.total < 100.0), "{status:?}");
    server.dismiss();
    bot.join().unwrap().unwrap();
}
