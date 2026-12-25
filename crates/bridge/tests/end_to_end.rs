//! Le jeu et un programme, l'un en face de l'autre par une vraie connexion.
#![expect(clippy::unwrap_used, reason = "dans une aide de test, une erreur fait échouer le test")]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use aimlabs_bridge::wire::{self, FrameHeader, Goodbye, Hello, Kind, PROTOCOL, Side, Thought, Welcome};
use aimlabs_bridge::{
    Bot, BotCommand, DrawnShape, Encoding, Error, Game, ImageGeometry, Picture, Rules, Server, Tone, Truth, Vision,
    Zone,
};
use aimlabs_core::params::ParamValue;
use aimlabs_core::settings::VisionLimit;

const SCREEN: [u32; 2] = [1920, 1080];
const FOCAL: f32 = 940.0;

/// Une horloge que le test avance lui-même.
#[derive(Clone, Default)]
struct Clock(Arc<AtomicU64>);

impl Clock {
    fn set(&self, seconds: f64) {
        self.0.store(seconds.to_bits(), Ordering::SeqCst);
    }

    fn read(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::SeqCst))
    }
}

/// Le jeu s'en sert de sa boucle et du fil qui attend le GPU.
const _: fn() = || {
    fn shared<T: Send + Sync>() {}
    shared::<Server>();
};

fn server() -> (Server, Clock) {
    let clock = Clock::default();
    let read = clock.clone();
    (Server::open(0, false, move || read.read()).unwrap(), clock)
}

fn bot(server: &Server) -> Bot {
    Bot::new("Essai").version("1.0").game(&server.address().to_string()).sees(Vision::square(16))
}

fn until(what: &str, mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < Duration::from_secs(8), "toujours pas : {what}");
        thread::sleep(Duration::from_millis(1));
    }
}

fn picture(id: u64, image: ImageGeometry) -> Picture {
    Picture { id, time: 0.0, captured_at: 0.0, image, yaw: 0.0, pitch: 0.0, armed: true, truth: None }
}

/// Dépose une image unie, dont la couleur dit le numéro.
fn show(server: &Server, id: u64) {
    let view = server.view(SCREEN, FOCAL).expect("le programme veut voir");
    server.show(picture(id, view.image), |pixels| pixels.fill(id as u8));
}

/// Un programme qui parle le pont à la main, pour tout ce qu'un vrai ne ferait pas.
struct Raw(TcpStream);

impl Raw {
    fn connect(server: &Server) -> Self {
        let stream = TcpStream::connect(server.address()).unwrap();
        stream.set_nodelay(true).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
        Self(stream)
    }

    fn hello(name: &str) -> Hello {
        Hello {
            protocol: PROTOCOL,
            name: name.into(),
            version: "1.0".into(),
            host: "ailleurs".into(),
            params: Vec::new(),
            vision: Vision::square(16),
        }
    }

    fn enter(server: &Server, name: &str) -> Self {
        let mut raw = Self::connect(server);
        wire::write_json(&mut raw.0, Kind::Hello, &Self::hello(name)).unwrap();
        assert_eq!(raw.next().0, Kind::Welcome);
        raw
    }

    fn next(&mut self) -> (Kind, Vec<u8>) {
        let mut body = Vec::new();
        let kind = wire::read_message(&mut self.0, Side::Game, &mut body).unwrap();
        (kind, body)
    }

    /// Le numéro de l'image suivante, en laissant passer les signes de vie.
    fn next_image(&mut self) -> u64 {
        loop {
            match self.next() {
                (Kind::Frame, body) => return FrameHeader::from_bytes(body.first_chunk().unwrap()).unwrap().id,
                (Kind::Alive, _) => {}
                (kind, _) => panic!("{kind:?} au lieu d'une image"),
            }
        }
    }

    fn refusal(&mut self) -> String {
        let (kind, body) = self.next();
        assert_eq!(kind, Kind::Goodbye);
        match serde_json::from_slice(&body).unwrap() {
            Goodbye::Refused { reason } => reason,
            other => panic!("{other:?} au lieu d'un refus"),
        }
    }

    fn received(&mut self, id: u64) {
        wire::write_message(&mut self.0, Kind::Received, &id.to_le_bytes()).unwrap();
    }

    /// Le jeu a fermé.
    fn is_cut(&mut self) -> bool {
        matches!(self.0.read(&mut [0; 4096]), Ok(0) | Err(_))
    }
}

#[test]
fn a_program_introduces_itself_and_receives_images() {
    let (server, clock) = server();
    assert!(server.status().is_none() && server.bot_name().is_none() && server.view(SCREEN, FOCAL).is_none());
    let mut game = bot(&server).toggle("fire", "Tirer", "", true).connect().unwrap();
    until("connecté", || server.is_connected());
    let status = server.status().unwrap();
    assert_eq!((status.name.as_str(), status.version.as_str(), status.remote), ("Essai", "1.0", false));
    assert_eq!(server.bot_name().as_deref(), Some("Essai"));
    assert_eq!(status.params.len(), 1);

    clock.set(12.5);
    let view = server.view(SCREEN, FOCAL).unwrap();
    assert_eq!((view.origin, view.region), ([952, 532], [16, 16]));
    server.show(Picture { time: 12.25, yaw: 30.0, pitch: -5.0, ..picture(7, view.image) }, |pixels| {
        assert_eq!(pixels.len(), 16 * 16 * 3);
        pixels.fill(9);
        pixels[3 * (16 * 2 + 5)..][..3].copy_from_slice(&[1, 2, 3]);
    });
    let frame = game.next_frame().unwrap().unwrap();
    assert_eq!((frame.id(), frame.width(), frame.height(), frame.armed()), (7, 16, 16, true));
    assert_eq!((frame.time(), frame.yaw(), frame.pitch(), frame.focal()), (12.25, 30.0, -5.0, FOCAL));
    assert_eq!((frame.pixel(5, 2), frame.pixel(0, 0)), ([1, 2, 3], [9, 9, 9]));
    assert_eq!(server.status().unwrap().view, Some(view));
}

#[test]
fn commands_arrive_in_order_with_their_instant() {
    let (server, clock) = server();
    let mut game = bot(&server).connect().unwrap();
    show(&server, 3);
    let frame = game.next_frame().unwrap().unwrap();

    clock.set(1.0);
    game.turn(2.0, -1.0).unwrap();
    game.aim_at(&frame, 4.0, 5.5).unwrap();
    let mut commands = Vec::new();
    until("deux commandes", || {
        commands.extend(server.take_commands());
        commands.len() == 2
    });
    clock.set(2.0);
    game.fire_at(&frame, 0.0062).unwrap();
    game.hold_fire().unwrap();
    game.mark(&frame).unwrap();
    game.fire().unwrap();
    until("six commandes", || {
        commands.extend(server.take_commands());
        commands.len() == 6
    });
    assert_eq!(commands.iter().map(|command| command.at).collect::<Vec<_>>(), [1.0, 1.0, 2.0, 2.0, 2.0, 2.0]);
    assert_eq!(
        commands.iter().map(|command| command.command).collect::<Vec<_>>(),
        [
            BotCommand::Turn { right: 2.0, up: -1.0 },
            BotCommand::AimAt { frame: 3, x: 4.0, y: 5.5 },
            BotCommand::FireAt { frame: 3, after_us: 6200 },
            BotCommand::HoldFire,
            BotCommand::Mark { frame: 3 },
            BotCommand::Fire,
        ]
    );
    assert!(server.take_commands().is_empty());
    assert_eq!(server.status().unwrap().commands, 6);
}

#[test]
fn a_command_that_is_not_a_number_never_leaves() {
    let (server, _) = server();
    let mut game = bot(&server).connect().unwrap();
    show(&server, 1);
    let frame = game.next_frame().unwrap().unwrap();
    assert!(matches!(game.turn(f32::NAN, 0.0), Err(Error::NotANumber("turn"))));
    assert!(matches!(game.aim_at(&frame, 0.0, f32::INFINITY), Err(Error::NotANumber("aim_at"))));
    assert!(matches!(game.fire_at(&frame, f64::NAN), Err(Error::NotANumber("fire_at"))));
    let shape = DrawnShape::Point { x: f32::NAN, y: 0.0, tone: Tone::Seen };
    assert!(matches!(game.draw(&frame, [shape]), Err(Error::NotANumber("draw"))));
    // Un instant déjà passé vaut « tout de suite ».
    game.fire_at(&frame, -0.5).unwrap();
    until("un tir", || {
        server.take_commands().iter().any(|c| c.command == BotCommand::FireAt { frame: 1, after_us: 0 })
    });
}

#[test]
fn a_slow_program_only_sees_the_most_recent_image() {
    let (server, _) = server();
    let mut game = bot(&server).connect().unwrap();
    for id in 1..=50 {
        show(&server, id);
        thread::sleep(Duration::from_millis(1));
    }
    thread::sleep(Duration::from_millis(50));
    let frame = game.next_frame().unwrap().unwrap();
    assert_eq!((frame.id(), frame.pixel(0, 0)), (50, [50; 3]));
}

#[test]
fn at_most_two_images_travel_and_the_stale_ones_never_leave() {
    let (server, _) = server();
    let mut raw = Raw::enter(&server, "Lent");
    for id in 1..=2 {
        show(&server, id);
        assert_eq!(raw.next_image(), id);
    }
    // Aucune des deux n'est accusée : les suivantes attendent, et seule la dernière partira.
    for id in 3..=9 {
        show(&server, id);
    }
    raw.0.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    assert!(raw.0.peek(&mut [0]).is_err(), "une troisième image est partie");
    raw.0.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    raw.received(1);
    assert_eq!(raw.next_image(), 9);
    raw.received(9);
    show(&server, 10);
    assert_eq!(raw.next_image(), 10);
}

#[test]
fn a_program_can_ask_for_fewer_images() {
    let (server, clock) = server();
    let _game = bot(&server).sees(Vision { max_rate: 60.0, ..Vision::square(16) }).connect().unwrap();
    until("connecté", || server.is_connected());
    // Une seconde de jeu à 500 images par seconde.
    let wanted = (0..500)
        .filter(|step| {
            clock.set(100.0 + f64::from(*step) * 0.002);
            server.view(SCREEN, FOCAL).is_some()
        })
        .count();
    assert!((59..=61).contains(&wanted), "{wanted} images");
    assert_eq!(server.status().unwrap().max_rate, Some(60.0));
}

#[test]
fn a_game_that_keeps_this_pace_loses_no_image() {
    let (server, clock) = server();
    let _game = bot(&server).sees(Vision { max_rate: 500.0, ..Vision::square(16) }).connect().unwrap();
    until("connecté", || server.is_connected());
    let wanted = (0..500).filter(|step| {
        // Une image sur trois part deux dixièmes de milliseconde trop tôt.
        let early = if step % 3 == 1 { 0.0002 } else { 0.0 };
        clock.set(100.0 + f64::from(*step) * 0.002 - early);
        server.view(SCREEN, FOCAL).is_some()
    });
    assert_eq!(wanted.count(), 500);
}

#[test]
fn the_truth_is_only_told_when_the_rules_allow_it() {
    let (server, _) = server();
    let mut game = bot(&server).connect().unwrap();
    assert!(!game.rules().truth);
    let truth = Truth { on_target: Some(Zone::Head), targets: Vec::new() };
    let mut look = |id| {
        until("une vue", || {
            server.view(SCREEN, FOCAL).is_some_and(|view| {
                server.show(Picture { truth: Some(truth.clone()), ..picture(id, view.image) }, |_| {});
                true
            })
        });
        let frame = game.next_frame().unwrap().unwrap();
        (frame.on_target(), frame.truth().cloned(), game.rules().truth)
    };
    assert_eq!(look(1), (false, None, false));
    server.set_rules(Rules { truth: true, ..Rules::default() });
    assert_eq!(look(2), (true, Some(truth.clone()), true));
}

#[test]
fn the_rules_also_limit_how_fine_the_image_is() {
    let (server, _) = server();
    let mut game = bot(&server).sees(Vision::square(384)).connect().unwrap();
    server.set_rules(Rules { vision: VisionLimit::Low, ..Rules::default() });
    show(&server, 1);
    let frame = game.next_frame().unwrap().unwrap();
    assert_eq!((frame.width(), frame.height()), (128, 128));
    assert!((frame.focal() - FOCAL / 3.0).abs() < 1e-3);
}

#[test]
fn parameters_are_remembered_and_follow_the_interface() {
    let values = |on, number, choice: &str| {
        BTreeMap::from([
            ("fire".to_owned(), ParamValue::Toggle(on)),
            ("margin".to_owned(), ParamValue::Number(number)),
            ("zone".to_owned(), ParamValue::Choice(choice.into())),
        ])
    };
    let (server, _) = server();
    // Ce qui n'est plus acceptable revient à sa valeur d'origine ou dans ses bornes.
    server.set_params(&BTreeMap::from([("Essai".to_owned(), values(false, 7.0, "tail"))]));
    let mut game = bot(&server)
        .toggle("fire", "Tirer", "", true)
        .slider("margin", "Marge", "", 0.0..=1.0, 0.1, "", 0.5)
        .choice("zone", "Zone", "", &[("head", "Tête"), ("body", "Corps")], "head")
        .connect()
        .unwrap();
    assert_eq!((game.toggle("fire"), game.slider("margin"), game.choice("zone")), (false, 1.0, "head"));
    assert_eq!(server.status().unwrap().values, values(false, 1.0, "head"));

    server.set_params(&BTreeMap::from([
        ("Essai".to_owned(), values(true, 0.25, "body")),
        ("Un autre".to_owned(), values(false, 0.0, "head")),
    ]));
    until("les nouvelles valeurs", || {
        show(&server, 1);
        game.next_frame().unwrap().unwrap();
        (game.toggle("fire"), game.slider("margin"), game.choice("zone")) == (true, 0.25, "body")
    });
}

#[test]
#[should_panic(expected = "margin")]
fn reading_an_undeclared_parameter_says_which() {
    let (server, _) = server();
    bot(&server).connect().unwrap().slider("margin");
}

#[test]
fn another_protocol_is_refused_with_both_versions() {
    let (server, _) = server();
    let mut raw = Raw::connect(&server);
    // D'une autre version, on ne comprend peut-être que le numéro.
    let hello = serde_json::json!({ "protocol": 999, "appelle": "autrement" });
    wire::write_json(&mut raw.0, Kind::Hello, &hello).unwrap();
    let reason = raw.refusal();
    assert!(reason.contains("999") && reason.contains(&PROTOCOL.to_string()), "{reason}");
    assert!(!server.is_connected());
}

#[test]
fn a_second_program_is_refused_and_the_first_plays_on() {
    let (server, _) = server();
    let mut first = bot(&server).connect().unwrap();
    let feeding = Instant::now();
    let refused = thread::scope(|scope| {
        let second = scope.spawn(|| Bot::new("Second").game(&server.address().to_string()).connect().map(|_| ()));
        while !second.is_finished() && feeding.elapsed() < Duration::from_secs(8) {
            show(&server, 1);
            first.next_frame().unwrap().unwrap();
        }
        second.join().unwrap()
    });
    let Err(Error::Refused(reason)) = refused else { panic!("le second est entré") };
    assert!(reason.contains("« Essai »"), "{reason}");
    show(&server, 2);
    assert_eq!(first.next_frame().unwrap().unwrap().id(), 2);
    assert_eq!(server.status().unwrap().name, "Essai");
}

#[test]
fn an_idle_connection_stays_open_and_still_refuses_a_second_program() {
    let (server, _) = server();
    let mut first = bot(&server).connect().unwrap();
    thread::sleep(wire::SILENCE + Duration::from_millis(500));
    let second = Bot::new("Second").game(&server.address().to_string()).connect();
    assert!(matches!(second, Err(Error::Refused(_))));
    show(&server, 1);
    assert_eq!(first.next_frame().unwrap().unwrap().id(), 1);
}

#[test]
fn a_program_that_vanished_leaves_its_place() {
    let (server, _) = server();
    // Il ne dit plus rien, sans que la connexion se ferme : sa machine s'est éteinte.
    let _silent = Raw::enter(&server, "Disparu");
    let start = Instant::now();
    let mut game = bot(&server).connect().unwrap();
    assert!(start.elapsed() < wire::SILENCE, "il a fallu {:?}", start.elapsed());
    assert_eq!(server.status().unwrap().name, "Essai");
    show(&server, 1);
    assert_eq!(game.next_frame().unwrap().unwrap().id(), 1);
}

#[test]
fn the_program_waits_for_the_game_and_survives_its_restart() {
    let (server, _) = server();
    let address = server.address();
    let play = thread::spawn(move || {
        let mut game = Bot::new("Essai").game(&address.to_string()).connect()?;
        let mut seen = Vec::new();
        while let Some(frame) = game.next_frame()? {
            seen.push(frame.id());
            // Une commande envoyée pendant une coupure n'est pas une erreur.
            game.fire()?;
        }
        Ok::<_, Error>(seen)
    });
    until("connecté", || server.is_connected());
    show(&server, 41);
    until("un tir", || !server.take_commands().is_empty());
    drop(server);

    thread::sleep(Duration::from_millis(100));
    let server = Server::open(address.port(), false, || 0.0).unwrap();
    until("reconnecté", || server.is_connected());
    show(&server, 1);
    until("un tir", || !server.take_commands().is_empty());
    server.dismiss();
    assert_eq!(play.join().unwrap().unwrap(), [41, 1]);
}

#[test]
fn a_dismissed_program_stops_even_if_the_game_closes_at_once() {
    for _ in 0..20 {
        let (server, _) = server();
        let mut game = bot(&server).connect().unwrap();
        server.dismiss();
        drop(server);
        assert!(game.next_frame().unwrap().is_none());
    }
}

#[test]
fn an_image_prepared_for_the_previous_program_does_not_reach_the_next() {
    let (server, _) = server();
    let first = bot(&server).connect().unwrap();
    until("connecté", || server.is_connected());
    let view = server.view(SCREEN, FOCAL).unwrap();
    drop(first);
    until("parti", || !server.is_connected());
    let mut second = bot(&server).sees(Vision::square(32)).connect().unwrap();
    until("connecté", || server.is_connected());
    // Le GPU rend seulement maintenant l'image demandée pour le premier.
    server.show(picture(1, view.image), |_| {});
    show(&server, 2);
    server.show(picture(3, view.image), |_| {});
    let frame = second.next_frame().unwrap().unwrap();
    assert_eq!((frame.id(), frame.width()), (2, 32));
}

#[test]
fn garbage_is_ignored_and_does_not_disturb_the_game() {
    let (server, _) = server();
    let mut game = bot(&server).connect().unwrap();
    for noise in
        [&b"GET / HTTP/1.1\r\nHost: jeu\r\n\r\n"[..], &[0xff; 5000], &[1, 0, 0, 0, 0xff, 0xff, 0xff, 0xff], &[1, 0]]
    {
        let mut stream = TcpStream::connect(server.address()).unwrap();
        let _ = stream.write_all(noise);
        show(&server, 1);
        assert!(game.next_frame().unwrap().is_some());
    }
    assert_eq!(server.status().unwrap().name, "Essai");
}

#[test]
fn a_port_scan_does_not_keep_a_program_out() {
    let (server, _) = server();
    // Plus de visiteurs muets que l'accueil n'en reçoit à la fois.
    let _mute: Vec<_> = (0..20).map(|_| TcpStream::connect(server.address()).unwrap()).collect();
    let start = Instant::now();
    bot(&server).connect().unwrap();
    assert!(start.elapsed() < Duration::from_secs(5), "il a fallu {:?}", start.elapsed());
}

#[test]
fn a_program_that_misspeaks_is_cut_and_told_why() {
    let (server, _) = server();
    let faults: [(Kind, &[u8]); 6] = [
        (Kind::Commands, &[0; 9]),
        (Kind::Received, &[0; 3]),
        (Kind::Drawing, b"{\"frame\":"),
        (Kind::Drawing, br#"{"frame":1,"shapes":[{"kind":"point","x":1e300,"y":0,"tone":"seen"}]}"#),
        (Kind::Welcome, b"{}"),
        (Kind::Vision, b"\"tout\""),
    ];
    for (kind, body) in faults {
        let mut raw = Raw::enter(&server, "Bavard");
        wire::write_message(&mut raw.0, kind, body).unwrap();
        // Il continue de parler : il doit quand même pouvoir lire pourquoi il est coupé.
        let _ = wire::write_message(&mut raw.0, Kind::Log, &[b'x'; 10_000]);
        assert!(!raw.refusal().is_empty());
        until("la place libre", || !server.is_connected());
        assert!(raw.is_cut());
        let log = server.take_log();
        assert!(log.iter().any(|line| line.contains("« Bavard » a été coupé")), "{log:?}");
    }
}

#[test]
fn a_chatty_program_does_not_fill_the_memory() {
    let (server, _) = server();
    let mut raw = Raw::enter(&server, "Bavard");
    let fire = wire::command_to_bytes(BotCommand::Fire);
    let volley: Vec<u8> = [0; 8].into_iter().chain(fire.repeat(1000)).collect();
    for _ in 0..50 {
        wire::write_message(&mut raw.0, Kind::Commands, &volley).unwrap();
        wire::write_message(&mut raw.0, Kind::Log, "ligne\n".repeat(1000).as_bytes()).unwrap();
    }
    until("tout entendu", || server.status().is_some_and(|status| status.commands == 50_000));
    assert!(server.take_commands().len() <= 4096);
    assert!(server.take_log().len() <= 500);
}

#[test]
fn the_interface_sees_what_the_program_sees() {
    let (server, _) = server();
    let mut game = bot(&server).connect().unwrap();
    assert!(server.seen().is_none() && server.drawing().is_none());
    show(&server, 1);
    let frame = game.next_frame().unwrap().unwrap();
    let shape = DrawnShape::Box { x: 1.0, y: 2.0, width: 3.0, height: 4.0, tone: Tone::Chosen, label: "cible".into() };
    // Pendant qu'il la regarde, d'autres partent : c'est la sienne qu'il faut montrer sous ses dessins.
    for id in 2..=6 {
        show(&server, id);
        thread::sleep(Duration::from_millis(5));
    }
    game.draw(&frame, [shape.clone()]).unwrap();
    until("un dessin", || server.drawing().is_some());
    let seen = server.seen().unwrap();
    assert_eq!((seen.picture().id, seen.pixels()[0], seen.shapes), (1, 1, vec![shape]));

    // Sur l'image suivante, il ne dessine rien.
    game.next_frame().unwrap().unwrap();
    show(&server, 7);
    game.next_frame().unwrap().unwrap();
    until("plus de dessin", || server.drawing().is_none());
    assert!(server.seen().unwrap().shapes.is_empty());

    game.log("une ligne\net une autre").unwrap();
    let mut log = Vec::new();
    until("le journal", || {
        log.extend(server.take_log());
        log.len() == 2
    });
    assert_eq!(log, ["une ligne", "et une autre"]);
}

#[test]
fn a_slow_program_is_shown_on_the_image_it_looked_at() {
    let (server, _) = server();
    let mut game = bot(&server).connect().unwrap();
    let mut pairs = Vec::new();
    thread::scope(|scope| {
        // Il dessine un point qui dit le numéro de l'image.
        let program = scope.spawn(|| {
            while let Some(frame) = game.next_frame().unwrap() {
                thread::sleep(Duration::from_millis(20));
                let point = DrawnShape::Point { x: frame.id() as f32, y: 0.0, tone: Tone::Seen };
                game.draw(&frame, [point]).unwrap();
            }
        });
        // Le jeu va bien plus vite que lui : une centaine d'images partent pendant qu'il en regarde une.
        for id in 1..=4000 {
            show(&server, id);
            thread::sleep(Duration::from_micros(100));
            if id > 1000 && id % 100 == 0 {
                let seen = server.seen().unwrap();
                pairs.push((seen.picture().id, seen.shapes));
            }
        }
        server.dismiss();
        program.join().unwrap();
    });
    // L'interface vient de s'ouvrir : le premier dessin a pu être fait sur une image que personne ne gardait.
    for (id, shapes) in &pairs[5..] {
        assert!(matches!(shapes[..], [DrawnShape::Point { x, .. }] if x == *id as f32), "{shapes:?} sur l'image {id}");
    }
}

#[test]
fn nothing_a_program_says_can_drive_a_terminal() {
    let (server, _) = server();
    let mut raw = Raw::connect(&server);
    wire::write_json(&mut raw.0, Kind::Hello, &Raw::hello("Essai\u{1b}]52;c;cm0gLXJm\u{7}")).unwrap();
    let refusal = raw.refusal();
    assert!(refusal.contains("contrôle") && !refusal.contains('\u{1b}'), "{refusal:?}");

    let mut raw = Raw::enter(&server, "Essai");
    wire::write_message(&mut raw.0, Kind::Log, "rouge \u{1b}[31m\nfin".as_bytes()).unwrap();
    let mut log = Vec::new();
    until("le journal", || {
        log.extend(server.take_log());
        log.len() == 2
    });
    assert_eq!(log, ["rouge [31m", "fin"]);
}

#[test]
fn a_program_that_speaks_for_the_game_is_cut_off_at_once() {
    let (server, _) = server();
    let mut raw = Raw::enter(&server, "Essai");
    raw.0.write_all(&wire::header(Kind::Frame, 64 << 20)).unwrap();
    assert!(raw.refusal().contains("Frame"));
}

#[test]
fn latencies_are_measured_with_the_clock_of_the_game() {
    let (server, clock) = server();
    let mut raw = Raw::enter(&server, "Essai");
    let view = server.view(SCREEN, FOCAL).unwrap();
    for id in 1..=20 {
        let time = id as f64;
        clock.set(time + 0.004);
        server.show(Picture { time, captured_at: time + 0.003, ..picture(id, view.image) }, |_| {});
        assert_eq!(raw.next_image(), id);
        raw.received(id);
        clock.set(time + 0.010);
        let command = [&id.to_le_bytes()[..], &wire::command_to_bytes(BotCommand::Fire)].concat();
        wire::write_message(&mut raw.0, Kind::Commands, &command).unwrap();
        until("la commande", || !server.take_commands().is_empty());
        clock.set(time + 0.020);
        wire::write_message(&mut raw.0, Kind::Thought, &Thought { frame: id, think_us: 5000 }.to_bytes()).unwrap();
        until("la mesure", || server.status().unwrap().latency.is_some_and(|_| true));
    }
    let latency = server.status().unwrap().latency.unwrap();
    let expected = [(latency.capture, 3.0), (latency.think, 5.0), (latency.transport, 2.0), (latency.total, 10.0)];
    assert!(expected.iter().all(|(found, expected)| (found - expected).abs() < 0.01), "{latency:?}");
}

#[test]
fn a_compressed_image_arrives_whole() {
    let (server, _) = server();
    let vision = Vision { encoding: Encoding::Qoi, ..Vision { region: [250, 130], ..Vision::square(0) } };
    let mut game = bot(&server).sees(vision).connect().unwrap();
    until("connecté", || server.is_connected());
    let view = server.view(SCREEN, FOCAL).unwrap();
    let color = |index: usize| (index % 250) as u8 ^ (index / 750) as u8;
    let truth = Truth { on_target: Some(Zone::Arm), targets: Vec::new() };
    server.set_rules(Rules { truth: true, ..Rules::default() });
    for id in 1..=3 {
        server.show(Picture { truth: Some(truth.clone()), ..picture(id, view.image) }, |pixels| {
            pixels.iter_mut().enumerate().for_each(|(index, byte)| *byte = color(index));
        });
        let frame = game.next_frame().unwrap().unwrap();
        assert_eq!((frame.id(), frame.width(), frame.height()), (id, 250, 130));
        assert!(frame.pixels().iter().enumerate().all(|(index, byte)| *byte == color(index)));
        assert_eq!(frame.truth(), Some(&truth));
    }
}

#[test]
fn the_vision_can_change_during_the_game() {
    let (server, _) = server();
    let mut game: Game = bot(&server).connect().unwrap();
    show(&server, 1);
    assert_eq!(game.next_frame().unwrap().unwrap().width(), 16);
    game.sees(Vision::square(32)).unwrap();
    until("la nouvelle vue", || server.view(SCREEN, FOCAL).is_some_and(|view| view.image.width == 32));
}

#[test]
fn remote_programs_can_be_allowed_while_the_game_runs() {
    let (server, _) = server();
    let port = server.address().port();
    assert!(server.address().ip().is_loopback());
    let mut game = bot(&server).connect().unwrap();
    server.set_remote(true).unwrap();
    assert!(server.address().ip().is_unspecified());
    assert_eq!(server.address().port(), port);
    server.set_remote(false).unwrap();
    assert!(server.address().ip().is_loopback());
    // Un programme de cette machine n'est pas concerné.
    show(&server, 1);
    assert_eq!(game.next_frame().unwrap().unwrap().id(), 1);
}

#[test]
fn a_taken_port_is_explained() {
    let (server, _) = server();
    let error = Server::open(server.address().port(), false, || 0.0).err().unwrap();
    assert!(error.to_string().contains("déjà pris"), "{error}");
}

#[test]
fn the_answer_of_the_game_can_be_read_by_any_language() {
    let (server, _) = server();
    let mut raw = Raw::connect(&server);
    wire::write_json(&mut raw.0, Kind::Hello, &Raw::hello("Essai")).unwrap();
    let (kind, body) = raw.next();
    assert_eq!(kind, Kind::Welcome);
    let welcome: Welcome = serde_json::from_slice(&body).unwrap();
    assert_eq!((welcome.protocol, welcome.rules), (PROTOCOL, Rules::default()));
}
