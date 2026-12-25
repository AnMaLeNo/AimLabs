//! Qui peut entrer. Ce serveur lance des programmes : ni une page web quelconque, ni une autre machine sans le code ne
//! doivent pouvoir lui parler.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use aimlabs_core::control::GameCommand;
use aimlabs_core::settings::Network;
use aimlabs_lab::api::LabInfo;
use aimlabs_lab::network_addresses;

use crate::client::{Answer, Client};
use crate::world::{World, alone, eventually};

/// Une de chaque façon de frapper : lire, commander, écouter, ouvrir la page.
fn knock(client: &Client) -> [Answer; 5] {
    let socket = |path| match client.socket(path) {
        Ok(_) => Answer { status: 101, headers: vec![], body: vec![] },
        Err(answer) => answer,
    };
    [client.get("/api/lab"), client.post("/api/bots/stop"), socket("/api/live"), socket("/api/vision"), client.get("/")]
}

#[track_caller]
fn assert_refused(what: &str, client: &Client, status: u16) {
    for (index, answer) in knock(client).iter().enumerate() {
        assert_eq!(answer.status, status, "{what}, demande {index}");
    }
}

#[track_caller]
fn assert_welcome(what: &str, client: &Client) {
    let [lab, stop, live, vision, page] = knock(client).map(|answer| answer.status);
    assert_eq!([lab, stop, live, vision], [200, 204, 101, 101], "{what}");
    // 503 : l'interface n'est pas construite, et la page le dit.
    assert!([200, 503].contains(&page), "{what} : {page}");
}

#[test]
fn this_machine_enters_by_its_own_names_only() {
    let world = World::new();
    let port = world.client.address.port();
    let named = |host: &str| world.client.having("Host", Some(host)).having("Origin", Some(&format!("http://{host}")));

    assert_welcome("l'adresse affichée", &world.client);
    assert_welcome("localhost", &named(&format!("localhost:{port}")));
    assert_welcome("un tunnel ou `npm run dev`, sur un autre port", &named("localhost:5173"));
    assert_welcome("un programme, qui n'a pas d'origine", &world.client.having("Origin", None));

    for (what, host) in [
        ("un nom que son propriétaire fait pointer ici", "rebind.example"),
        ("le même, avec notre port", &format!("rebind.example:{port}")),
        ("un nom qui commence comme le nôtre", "localhost.rebind.example"),
        ("une adresse déguisée en nom", "127.0.0.1.rebind.example"),
        ("une adresse du réseau", "192.168.1.10:4646"),
        ("« toutes les adresses »", "0.0.0.0:4646"),
        ("rien", ""),
    ] {
        assert_refused(what, &named(host), 403);
        assert_refused(what, &named(host).having("Origin", None), 403);
    }
    // hyper refuse de lui-même une demande HTTP/1.1 sans `Host`, ou en laisse le soin au labo : jamais un 200.
    let nameless = world.client.having("Host", None).get("/api/lab");
    assert!([400, 403].contains(&nameless.status), "{}", nameless.status);
    let mut double = world.client.clone();
    double.headers.push(("Host", "rebind.example".into()));
    assert!([400, 403].contains(&double.get("/api/lab").status));
}

#[test]
fn another_page_cannot_command_the_lab() {
    let world = World::new();
    let port = world.client.address.port();
    for (what, origin) in [
        ("une page web", "https://evil.example"),
        ("un autre serveur de cette machine", "http://127.0.0.1:3000"),
        ("le même port, sous un autre nom de cette machine", &format!("http://localhost:{port}")),
        ("notre adresse, en https", &format!("https://127.0.0.1:{port}")),
        ("un fichier local, un cadre isolé", "null"),
        ("rien", ""),
        ("deux origines", &format!("http://127.0.0.1:{port}, https://evil.example")),
    ] {
        assert_refused(what, &world.client.having("Origin", Some(origin)), 403);
    }
    let mut double = world.client.clone();
    double.headers.push(("Origin", "https://evil.example".into()));
    assert_refused("deux en-têtes Origin", &double, 403);
    // Une image ou un script d'une autre page n'ont pas d'origine, mais leur navigateur dit d'où ils viennent.
    for (site, status) in [("cross-site", 403), ("same-site", 403), ("same-origin", 200), ("none", 200)] {
        let browser = world.client.having("Origin", None).having("Sec-Fetch-Site", Some(site));
        assert_eq!(browser.get("/api/runs").status, status, "{site}");
        // Un lien vers l'interface, lui, peut venir de partout.
        assert_ne!(browser.get("/").status, 403, "{site}");
    }
    // Un formulaire d'une autre page n'a pas besoin de permission pour partir, mais n'envoie pas de JSON.
    let form = world.client.call("POST", "/api/game", Some(("text/plain", "{\"do\":\"quit\"}")));
    assert_eq!(form.status, 415);
}

#[test]
fn answers_cannot_be_framed_nor_read_from_elsewhere() {
    let world = World::new();
    for answer in [world.client.get("/"), world.client.get("/api/lab"), world.client.get("/api/nothing")] {
        assert!(answer.header("content-security-policy").contains("frame-ancestors 'none'"));
        assert_eq!(answer.header("cross-origin-resource-policy"), "same-origin");
        assert_eq!(answer.header("x-content-type-options"), "nosniff");
        assert_eq!(answer.header("access-control-allow-origin"), "");
    }
    assert_eq!(world.client.get("/api/lab").header("cache-control"), "no-store");
}

/// Ouvre l'interface au réseau comme le ferait la page, et rend une adresse affichée et son code. `None` : cette
/// machine n'est sur aucun réseau.
fn open_to_network(world: &World) -> Option<(Client, String)> {
    if network_addresses().is_empty() {
        eprintln!("cette machine n'a pas d'adresse sur un réseau : rien à essayer");
        return None;
    }
    let mut page = world.client.page();
    assert_eq!(page.lab.remote_urls, Vec::<String>::new());
    allow_network(world, true);
    page.until("les adresses sont annoncées", |page| !page.lab.remote_urls.is_empty());
    assert_eq!(page.lab, world.client.get("/api/lab").json::<LabInfo>());
    let (address, code) = page.lab.remote_urls[0].strip_prefix("http://").unwrap().split_once("/?code=").unwrap();
    let address: SocketAddr = address.parse().unwrap();
    assert!(!address.ip().is_loopback());
    Some((Client::at(address), code.to_owned()))
}

fn allow_network(world: &World, remote_lab: bool) {
    let command = GameCommand::SetNetwork(Network { remote_bots: false, remote_lab });
    world.client.send("POST", "/api/game", &command).done();
}

#[test]
fn another_machine_needs_the_code() {
    let world = World::new();
    let _game = world.attach();
    let Some((phone, code)) = open_to_network(&world) else { return };

    assert_refused("sans code", &phone, 401);
    phone.get("/api/lab").refusal(401);
    let page = phone.get("/reglages");
    assert_eq!((page.status, page.header("content-type")), (401, "text/html; charset=utf-8"));
    assert!(page.text().contains("<form>") && !page.text().contains(&code));

    assert!(page.text().contains("Il faut un code"));

    let wrong = format!("{}0", &code[1..]);
    for wrong in [&*wrong, &code[1..], &format!("{code}0"), ""] {
        let page = phone.get(&format!("/?code={wrong}"));
        assert_eq!(page.status, 401, "{wrong:?}");
        assert!(page.text().contains("Ce code n'est pas le bon") && page.text().contains("<form>"), "{wrong:?}");
        assert_refused("un mauvais témoin", &phone.having("Cookie", Some(&format!("aimlabs-code={wrong}"))), 401);
    }
    // Le code n'ouvre qu'en arrivant par un lien, pas en commandant.
    assert_eq!(phone.post(&format!("/api/bots/stop?code={code}")).status, 401);

    // Le lien affiché pose un témoin et enlève le code de l'adresse ; recopié en majuscules ou avec un espace, il marche
    // aussi.
    let entered = phone.get(&format!("/?code={}+", code.to_uppercase()));
    assert_eq!((entered.status, entered.header("location")), (303, "/"));
    let cookie = entered.header("set-cookie").to_owned();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Lax"), "{cookie}");
    let cookie = cookie.split(';').next().unwrap();
    let phone = phone.having("Cookie", Some(cookie));
    assert_welcome("avec le témoin", &phone);

    // Le témoin ne dispense pas du reste.
    assert_refused("une page web, dans ce navigateur", &phone.having("Origin", Some("https://evil.example")), 403);
    let rebound = phone.having("Host", Some("rebind.example")).having("Origin", Some("http://rebind.example"));
    assert_refused("un nom qui pointe ici", &rebound, 403);

    // Cette machine, elle, n'a toujours besoin de rien.
    assert_welcome("d'ici", &world.client);
}

#[test]
fn closing_the_network_sends_everyone_out() {
    let world = World::new();
    let _game = world.attach();
    let Some((phone, code)) = open_to_network(&world) else { return };
    let phone = phone.having("Cookie", Some(&format!("aimlabs-code={code}")));
    let mut there = phone.page();
    let mut here = world.client.page();

    allow_network(&world, false);
    there.sent_out();
    eventually("la porte du réseau est fermée", || {
        TcpStream::connect_timeout(&phone.address, Duration::from_millis(200)).is_err()
    });
    here.until("l'interface locale apprend qu'il n'y a plus d'adresse", |page| page.lab.remote_urls.is_empty());
}

/// Un code donné à quelqu'un ne se reprend qu'en en changeant.
#[test]
fn a_new_code_sends_out_everyone_but_the_one_who_asks() {
    let world = World::new();
    let _game = world.attach();
    let Some((stranger, old)) = open_to_network(&world) else { return };
    let entered = |code: &str| stranger.having("Cookie", Some(&format!("aimlabs-code={code}")));
    let (guest, owner) = (entered(&old), entered(&old));
    let mut there = guest.page();
    let mut here = world.client.page();
    let before = here.lab.remote_urls.clone();

    let changed = owner.post("/api/lab/code");
    changed.done();
    there.sent_out();
    here.until("le nouveau code est annoncé", |page| {
        !page.lab.remote_urls.is_empty() && page.lab.remote_urls.iter().all(|url| !url.ends_with(&old))
    });
    let new = here.lab.remote_urls[0].split_once("/?code=").unwrap().1.to_owned();
    // Seul le code change : une adresse notée quelque part reste bonne.
    let anew: Vec<String> = before.iter().map(|url| url.replace(&old, &new)).collect();
    assert_eq!(here.lab.remote_urls, anew);

    assert_refused("l'ancien témoin", &guest, 401);
    assert!(guest.get("/api/lab").refusal(401).contains("Le code a changé"));
    assert!(guest.get("/").text().contains("Le code a changé"));
    assert!(guest.get(&format!("/?code={old}")).text().contains("Ce code n'est pas le bon"));
    let cookie = changed.header("set-cookie").split(';').next().unwrap();
    assert_welcome("celui qui l'a demandé", &stranger.having("Cookie", Some(cookie)));

    // D'ici aussi ; un navigateur de cette machine n'a pas besoin du code, et ne le reçoit pas.
    let changed = world.client.post("/api/lab/code");
    changed.done();
    assert_eq!(changed.header("set-cookie"), "");
    here.until("un autre encore", |page| page.lab.remote_urls.iter().any(|url| !url.ends_with(&new)));
    assert_refused("le deuxième", &entered(&new), 401);
}

/// Sans le code, un voisin ne peut qu'ouvrir des connexions. Elles ne doivent rien prendre au jeu, ni fermer la porte aux
/// autres plus de quelques secondes.
#[test]
fn a_silent_crowd_does_not_hold_the_door() {
    // Seul, cet essai n'a que les descripteurs que le système donne d'habitude : sur un Mac, 256.
    alone("entry::a_silent_crowd_does_not_hold_the_door", &[], || {
        let world = World::new();
        let _game = world.attach();
        let Some((phone, code)) = open_to_network(&world) else { return };
        let phone = phone.having("Cookie", Some(&format!("aimlabs-code={code}")));
        let crowd: Vec<TcpStream> = (0..100).map(|_| TcpStream::connect(phone.address).unwrap()).collect();
        let start = Instant::now();
        // L'interface de cette machine ne s'en aperçoit pas.
        assert_welcome("d'ici", &world.client);
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
        // La centaine n'est pas entrée en entier : le téléphone attend qu'une place se libère, puis entre.
        phone.get("/api/lab").json::<LabInfo>();
        let waited = start.elapsed();
        assert!((Duration::from_secs(3)..Duration::from_secs(10)).contains(&waited), "{waited:?}");
        drop(crowd);
    });
}

/// Le navigateur de macOS perd la demande qu'il envoie sur une connexion que l'on ferme au même instant : aucune ne sert deux
/// fois.
#[test]
fn a_connection_serves_one_request() {
    let world = World::new();
    let mut stream = TcpStream::connect(world.client.address).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let start = Instant::now();
    stream.write_all(b"GET /api/lab HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: keep-alive\r\n\r\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    assert!(answer.to_ascii_lowercase().contains("connection: close"), "{answer}");
    assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
}

#[test]
fn a_request_that_does_not_come_is_not_awaited_for_long() {
    let world = World::new();
    let head = "POST /api/game HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\n";
    let answer_to = |said: String| {
        let mut stream = TcpStream::connect(world.client.address).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        stream.write_all(said.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    };
    std::thread::scope(|scope| {
        let answers = [
            ("rien", String::new(), ""),
            ("un en-tête sans fin", head.to_owned(), ""),
            ("un contenu sans suite", format!("{head}Content-Length: 20\r\n\r\n{{\"do\":"), "HTTP/1.1 408"),
        ]
        .map(|(what, said, expected)| (what, scope.spawn(|| answer_to(said)), expected));
        for (what, answer, expected) in answers {
            let answer = answer.join().unwrap();
            assert!(answer.starts_with(expected) && answer.is_empty() == expected.is_empty(), "{what} : {answer}");
        }
    });
}

#[test]
fn the_network_setting_and_the_code_survive_a_restart() {
    let world = World::new();
    let game = world.attach();
    let Some((_, code)) = open_to_network(&world) else { return };
    drop(game);
    let world = world.reopened();
    assert!(world.lab.settings().network.remote_lab);
    let mut page = world.client.page();
    page.until("les adresses reviennent", |page| !page.lab.remote_urls.is_empty());
    assert!(page.lab.remote_urls.iter().all(|url| url.ends_with(&code)), "{:?}", page.lab);
}
