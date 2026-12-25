//! L'interface construite (`web/dist`), embarquée dans le programme, et les deux pages qui la remplacent parfois.

use axum::body::Body;
use axum::extract::{Path, RawQuery};
use axum::http::header::{self, HeaderMap};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use rust_embed::{EmbeddedFile, RustEmbed};

use super::guard::cookies;

/// En développement, les fichiers sont relus sur le disque à chaque demande.
#[derive(RustEmbed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct Interface;

/// L'adresse qu'ouvre la fenêtre du jeu : un témoin retient ensuite que la page est dedans.
pub const EMBEDDED: &str = "/?embedded";
const EMBEDDED_COOKIE: &str = "aimlabs-embedded";

/// La page est affichée dans la fenêtre du jeu.
pub fn is_embedded(headers: &HeaderMap) -> bool {
    cookies(headers, EMBEDDED_COOKIE).next().is_some()
}

pub async fn index(RawQuery(query): RawQuery) -> Response {
    if query.as_deref() == EMBEDDED.strip_prefix("/?") {
        let cookie = format!("{EMBEDDED_COOKIE}=1; Path=/; HttpOnly; SameSite=Lax");
        return ([(header::SET_COOKIE, cookie)], Redirect::to("/")).into_response();
    }
    answer("index.html", Interface::get)
}

pub async fn file(Path(path): Path<String>) -> Response {
    answer(&path, Interface::get)
}

/// Une adresse qui n'est pas un fichier est une page de l'interface, qui se débrouille avec.
fn answer(path: &str, get: impl Fn(&str) -> Option<EmbeddedFile>) -> Response {
    // En développement, les fichiers viennent du disque, et `rust-embed` y suit les liens symboliques hors du dossier.
    let inside = path.split(['/', '\\']).all(|part| part != "..");
    let (path, file) = match get(path).filter(|_| inside) {
        Some(file) => (path, file),
        None => match get("index.html") {
            Some(index) => ("index.html", index),
            None => return not_built(),
        },
    };
    let mime = file.metadata.mimetype();
    let mime = if mime.starts_with("text/") { format!("{mime}; charset=utf-8") } else { mime.to_owned() };
    let caching = if has_fingerprint(path) { "private, max-age=31536000, immutable" } else { "no-cache" };
    ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, caching.into())], Body::from(file.data)).into_response()
}

/// Vite met dans `assets/` ce qu'il produit, avec une empreinte du contenu dans le nom (`index-DxW2kQ9a.js`) : un tel
/// fichier ne change jamais.
fn has_fingerprint(path: &str) -> bool {
    let name = path.strip_prefix("assets/").and_then(|name| name.rsplit_once('.'));
    let is_print = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_';
    name.and_then(|(stem, _)| stem.len().checked_sub(9).and_then(|start| stem.get(start..)))
        .is_some_and(|end| end.starts_with('-') && end.bytes().all(is_print))
}

fn not_built() -> Response {
    let then = if cfg!(debug_assertions) { "puis recharge cette page" } else { "puis recompile le jeu" };
    let text = format!(
        "<h1>L'interface n'est pas construite</h1>
<p>Dans le dossier <code>web</code> du dépôt :</p>
<pre>npm install
npm run build</pre>
<p>{then}.</p>"
    );
    page(StatusCode::SERVICE_UNAVAILABLE, &text)
}

/// Ce qu'une autre machine a donné en guise de code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Given {
    Nothing,
    Wrong,
    /// Il était bon, et ne l'est plus.
    Outdated,
}

/// Un formulaire sans adresse revient ici même, le code dans l'adresse : c'est la même entrée que le lien du jeu.
pub fn ask_for_code(given: Given) -> Response {
    let (title, text) = match given {
        Given::Nothing => {
            ("Il faut un code", "Le jeu l'affiche dans ses réglages, avec l'adresse à ouvrir depuis une autre machine.")
        }
        Given::Wrong => {
            ("Ce code n'est pas le bon", "Recopie celui que le jeu affiche dans ses réglages, à la fin de l'adresse.")
        }
        Given::Outdated => {
            ("Le code a changé", "Entre le nouveau : le jeu l'affiche dans ses réglages, à la fin de l'adresse.")
        }
    };
    page(
        StatusCode::UNAUTHORIZED,
        &format!(
            r#"<h1>{title}</h1>
<p>{text}</p>
<form><input name="code" autofocus autocomplete="off" autocapitalize="none" spellcheck="false" aria-label="Code">
<button>Ouvrir</button></form>"#
        ),
    )
}

fn page(status: StatusCode, body: &str) -> Response {
    let html = format!(
        r#"<!doctype html>
<html lang="fr">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>AimLabs</title>
<style>
  :root {{ color-scheme: dark; font: 17px/1.5 system-ui, sans-serif; }}
  body {{ max-width: 30rem; margin: 20vh auto; padding: 0 1.5rem; }}
  h1 {{ font-size: 1.4rem; }}
  input, button {{ font: inherit; padding: .4rem .7rem; }}
</style>
{body}
</html>"#
    );
    let mut response = (status, Html(html)).into_response();
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une interface construite, sans la construire : le vrai type ne se fabrique qu'en lisant un fichier.
    fn built(path: &str) -> Option<EmbeddedFile> {
        let scratch = tempfile::tempdir().unwrap();
        let content = match path {
            "index.html" => "<!doctype html>",
            "assets/index-DxW2kQ9a.js" | "assets/mire.js" => "export {}",
            "assets/index-B_x-12Zz.css" => "body {}",
            "reticle.svg" => "<svg/>",
            _ => return None,
        };
        let file = scratch.path().join(path.rsplit('/').next().unwrap());
        std::fs::write(&file, content).unwrap();
        rust_embed::utils::read_file_from_fs(&file).ok()
    }

    fn told(path: &str) -> (StatusCode, String, String) {
        let response = answer(path, built);
        let header = |name| response.headers()[name].to_str().unwrap().to_owned();
        (response.status(), header(header::CONTENT_TYPE), header(header::CACHE_CONTROL))
    }

    #[test]
    fn each_file_has_its_type_and_only_a_fingerprint_is_kept_for_long() {
        let forever = "private, max-age=31536000, immutable";
        for (path, mime, caching) in [
            ("index.html", "text/html; charset=utf-8", "no-cache"),
            ("assets/index-DxW2kQ9a.js", "text/javascript; charset=utf-8", forever),
            ("assets/index-B_x-12Zz.css", "text/css; charset=utf-8", forever),
            ("assets/mire.js", "text/javascript; charset=utf-8", "no-cache"),
            ("reticle.svg", "image/svg+xml", "no-cache"),
        ] {
            assert_eq!(told(path), (StatusCode::OK, mime.into(), caching.into()), "{path}");
        }
    }

    #[test]
    fn any_other_address_is_a_page_of_the_interface() {
        for path in ["resultats/1kvp5f0x7q", "reglages", "assets/disparu-DxW2kQ9a.js"] {
            assert_eq!(told(path), (StatusCode::OK, "text/html; charset=utf-8".into(), "no-cache".into()));
        }
    }

    #[test]
    fn without_an_interface_the_page_says_how_to_build_it() {
        assert_eq!(answer("index.html", |_| None).status(), StatusCode::SERVICE_UNAVAILABLE);
    }
}
