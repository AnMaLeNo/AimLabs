//! Ce qu'on vérifie de chaque demande avant de l'écouter, WebSocket compris.
//!
//! Ce serveur lance des programmes sur la machine. Deux attaques passent par le navigateur de la personne elle-même :
//!
//! * une page web quelconque envoie une demande à `127.0.0.1` : son `Origin` n'est pas le nôtre. Une image ou un script
//!   n'en ont pas, mais le navigateur dit alors dans `Sec-Fetch-Site` que la demande vient d'ailleurs ;
//! * elle fait pointer son propre nom vers `127.0.0.1` (« DNS rebinding »), ce qui la rend « de la même origine » que
//!   nous : son `Host` est ce nom, pas une adresse de cette machine.
//!
//! Le port de `Host` n'est pas comparé au nôtre : il ne protège de rien de plus, et un tunnel SSH ou `npm run dev` en ont
//! un autre.

use std::net::IpAddr;

use axum::extract::{Request, State};
use axum::http::header::{self, HeaderMap, HeaderName, HeaderValue};
use axum::http::uri::Authority;
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};

use super::code::Code;
use super::pages::{self, Given};
use crate::error::ApiError;

/// D'où viennent les demandes qui passent par une porte.
#[derive(Clone)]
pub enum Reach {
    /// De cette machine seule.
    Local,
    /// Du réseau : il faut le code.
    Network(Code),
}

/// Le témoin qu'un navigateur a donné le bon code.
const COOKIE: &str = "aimlabs-code";
/// Un an : le code, lui, ne change que si on le demande.
const COOKIE_SECONDS: u32 = 365 * 24 * 3600;

pub async fn check(State(reach): State<Reach>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let api = path == "/api" || path.starts_with("/api/");
    let mut response = match entry(&reach, &request, api) {
        Ok(()) => next.run(request).await,
        Err(Refused::Stranger(why)) => ApiError::new(StatusCode::FORBIDDEN, why).into_response(),
        Err(Refused::Closed(Given::Outdated)) if api => {
            let why = "Le code a changé : entre le nouveau, que le jeu affiche dans ses réglages.";
            ApiError::new(StatusCode::UNAUTHORIZED, why).into_response()
        }
        Err(Refused::Closed(_)) if api => {
            ApiError::new(StatusCode::UNAUTHORIZED, "Il faut le code affiché par le jeu.").into_response()
        }
        Err(Refused::Closed(given)) => pages::ask_for_code(given),
        // Le code quitte l'adresse, où l'historique et les captures d'écran le montreraient.
        Err(Refused::CodeGiven(code)) => ([pass(&code)], Redirect::to("/")).into_response(),
    };
    if api && (response.status().is_client_error() || response.status().is_server_error()) {
        response = in_json(response).await;
    }
    harden(response.headers_mut());
    response
}

const ELSEWHERE: &str = "Cette demande vient d'une autre page que l'interface.";

enum Refused {
    /// La demande ne vient pas de notre interface.
    Stranger(&'static str),
    /// Il manque le code, ou ce n'est pas le bon.
    Closed(Given),
    /// Le bon code, dans l'adresse : il passe dans un témoin.
    CodeGiven(Code),
}

fn entry(reach: &Reach, request: &Request, api: bool) -> Result<(), Refused> {
    let headers = request.headers();
    let host = only(headers, header::HOST).filter(|host| is_ours(reach, host));
    let host = host.ok_or(Refused::Stranger("Ouvre l'interface par l'adresse que donne le jeu."))?;
    if headers.contains_key(header::ORIGIN) {
        let ours = only(headers, header::ORIGIN)
            .and_then(|origin| origin.strip_prefix("http://"))
            .is_some_and(|origin| origin.eq_ignore_ascii_case(host));
        if !ours {
            return Err(Refused::Stranger(ELSEWHERE));
        }
    } else if api {
        // Un lien vers l'interface peut venir de n'importe où ; une demande à l'API, seulement d'elle.
        let site = only(headers, HeaderName::from_static("sec-fetch-site"));
        if site.is_some_and(|site| !["same-origin", "none"].contains(&site)) {
            return Err(Refused::Stranger(ELSEWHERE));
        }
    }
    let Reach::Network(code) = reach else { return Ok(()) };
    if cookies(headers, COOKIE).any(|given| code.is(given)) {
        return Ok(());
    }
    let mut parameters = request.uri().query().unwrap_or_default().split('&');
    // Un formulaire écrit « + » les espaces qu'on a pu copier avec le code.
    let given = parameters.find_map(|parameter| parameter.strip_prefix("code="));
    let given = given.map(|given| given.replace('+', "").to_ascii_lowercase());
    Err(match given {
        Some(given) if request.method() == Method::GET && code.is(&given) => Refused::CodeGiven(code.clone()),
        Some(_) => Refused::Closed(Given::Wrong),
        None if cookies(headers, COOKIE).next().is_some() => Refused::Closed(Given::Outdated),
        None => Refused::Closed(Given::Nothing),
    })
}

/// `host` désigne-t-il cette machine sans passer par un nom que quelqu'un d'autre pourrait faire pointer ici ?
fn is_ours(reach: &Reach, host: &str) -> bool {
    let Ok(authority) = host.parse::<Authority>() else { return false };
    let name = authority.host();
    let address = name.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>();
    // `Authority` admet aussi « utilisateur@machine », qu'aucun navigateur n'écrit ici.
    !host.contains('@')
        && match (reach, address) {
            (Reach::Local, Ok(address)) => address.is_loopback(),
            (Reach::Local, Err(_)) => name.eq_ignore_ascii_case("localhost"),
            (Reach::Network(_), Ok(address)) => !address.is_unspecified(),
            (Reach::Network(_), Err(_)) => false,
        }
}

/// La valeur d'un en-tête qui doit n'y être qu'une fois.
fn only(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    values.next().is_none().then(|| value.to_str().ok()).flatten()
}

/// Les valeurs d'un témoin : un navigateur peut en avoir plusieurs du même nom.
pub fn cookies<'a>(headers: &'a HeaderMap, name: &'a str) -> impl Iterator<Item = &'a str> {
    let values = headers.get_all(header::COOKIE).iter().filter_map(|value| value.to_str().ok());
    values
        .flat_map(|value| value.split(';'))
        .filter_map(move |cookie| cookie.trim().strip_prefix(name)?.strip_prefix('='))
}

/// Le témoin que ce navigateur rendra à chaque demande : il a donné le bon code.
pub fn pass(code: &Code) -> (HeaderName, String) {
    // `Lax` et non `Strict` : ouvert depuis un message, le lien arrive d'un autre site, et `Strict` retiendrait le témoin
    // juste après l'avoir posé.
    let code = code.as_str();
    (header::SET_COOKIE, format!("{COOKIE}={code}; Path=/; Max-Age={COOKIE_SECONDS}; HttpOnly; SameSite=Lax"))
}

/// Une erreur née hors de nos fonctions (une adresse inconnue, une demande illisible) prend la forme des autres.
async fn in_json(response: Response) -> Response {
    let json = HeaderValue::from_static("application/json");
    if response.headers().get(header::CONTENT_TYPE) == Some(&json) {
        return response;
    }
    let status = response.status();
    let what = match status {
        StatusCode::NOT_FOUND => "Cette adresse n'existe pas",
        StatusCode::METHOD_NOT_ALLOWED => "Cette adresse ne s'utilise pas ainsi",
        StatusCode::REQUEST_TIMEOUT => "La suite de cette demande n'est pas arrivée",
        StatusCode::PAYLOAD_TOO_LARGE => "Cette demande est trop longue",
        StatusCode::UNSUPPORTED_MEDIA_TYPE => "Une demande s'envoie en JSON",
        _ => "Cette demande est illisible",
    };
    let details = axum::body::to_bytes(response.into_body(), 4096).await.unwrap_or_default();
    let details = String::from_utf8_lossy(&details);
    let message = if details.is_empty() { format!("{what}.") } else { format!("{what} : {details}") };
    ApiError::new(status, message).into_response()
}

/// Ce que le navigateur doit s'interdire avec nos réponses.
fn harden(headers: &mut HeaderMap) {
    // Aucune autre page ne peut mettre l'interface dans un cadre, pour faire cliquer dessus sans le savoir.
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("frame-ancestors 'none'; base-uri 'none'; object-src 'none'"),
    );
    // Ni lire nos réponses comme une image ou un script.
    headers.insert(HeaderName::from_static("cross-origin-resource-policy"), HeaderValue::from_static("same-origin"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_nobody_can_redirect_are_ours() {
        let network = Reach::Network(code());
        for (host, local, remote) in [
            ("127.0.0.1:4646", true, true),
            ("localhost:4646", true, false),
            ("LocalHost:5173", true, false),
            ("[::1]:4646", true, true),
            ("127.1.2.3", true, true),
            ("192.168.1.10:4646", false, true),
            ("[2a01:e0a::1]:4646", false, true),
            ("0.0.0.0:4646", false, false),
            ("evil.example:4646", false, false),
            ("localhost.evil.example:4646", false, false),
            ("127.0.0.1.evil.example", false, false),
            ("localhost.", false, false),
            ("evil.example@127.0.0.1:4646", false, false),
            ("agent-pc:4646", false, false),
            ("", false, false),
            ("127.0.0.1:4646/x", false, false),
        ] {
            assert_eq!((is_ours(&Reach::Local, host), is_ours(&network, host)), (local, remote), "{host:?}");
        }
    }

    #[test]
    fn a_cookie_is_found_among_others() {
        let mut headers = HeaderMap::new();
        headers.append(header::COOKIE, HeaderValue::from_static("a=1; aimlabs-code=x;aimlabs-codex=no"));
        headers.append(header::COOKIE, HeaderValue::from_static("aimlabs-code=y"));
        assert_eq!(cookies(&headers, COOKIE).collect::<Vec<_>>(), ["x", "y"]);
    }

    fn code() -> Code {
        let scratch = tempfile::tempdir().unwrap();
        let disk = crate::disk::Disk::open(scratch.path().into(), Default::default()).unwrap();
        Code::open(&disk).unwrap()
    }
}
