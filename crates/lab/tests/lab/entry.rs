//! Qui peut entrer. Ce serveur lance des programmes : ni une page web quelconque, ni une autre machine sans le code ne
//! doivent pouvoir lui parler.

use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use aimlabs_core::control::GameCommand;
use aimlabs_core::settings::Network;
use aimlabs_lab::api::LabInfo;
use aimlabs_lab::network_addresses;

use crate::client::{Answer, Client};
use crate::world::{World, eventually};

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

    let wrong = format!("{}0", &code[1..]);
    for wrong in [&*wrong, &code[1..], &format!("{code}0"), ""] {
        assert_eq!(phone.get(&format!("/?code={wrong}")).status, 401, "{wrong:?}");
        assert_refused("un mauvais témoin", &phone.having("Cookie", Some(&format!("aimlabs-code={wrong}"))), 401);
    }
    // Le code n'ouvre qu'en arrivant par un lien, pas en commandant.
    assert_eq!(phone.post(&format!("/api/bots/stop?code={code}")).status, 401);

    // Le lien affiché pose un témoin et enlève le code de l'adresse ; recopié en majuscules, il marche aussi.
    let entered = phone.get(&format!("/?code={}", code.to_uppercase()));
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
    while there.listen() {}
    eventually("la porte du réseau est fermée", || {
        TcpStream::connect_timeout(&phone.address, Duration::from_millis(200)).is_err()
    });
    here.until("l'interface locale apprend qu'il n'y a plus d'adresse", |page| page.lab.remote_urls.is_empty());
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
