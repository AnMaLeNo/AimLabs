//! Où prendre un fichier sur le site, et où le ranger.

use crate::Reason;
use crate::site::{ClipSheet, File, Page};

/// Dossier des modèles sur le site.
const UPLOADS: &str = "uploads/models/";

/// Un fichier à prendre sur le site, et sa place dans le dossier du catalogue.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Source {
    /// Relatif à la racine du site.
    pub url: String,
    /// Relatif au dossier du catalogue.
    pub file: String,
}

impl Source {
    /// Le chemin que donne une page, `../uploads/models/agents/jett/jett_cs.glb`. Il sert aussi à écrire sur le disque :
    /// rien d'autre que des noms ordinaires.
    fn new(path: &str) -> Result<Self, Reason> {
        let url = path.trim_start_matches("../");
        let is_ordinary = |name: &str| {
            let mut characters = name.chars();
            characters.next().is_some_and(|c| c.is_ascii_alphanumeric())
                && characters.all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        };
        let file = url.strip_prefix(UPLOADS).filter(|file| file.split('/').all(is_ordinary));
        let file = file.ok_or_else(|| format!("le site cite un fichier à un endroit inattendu ({path})"))?;
        Ok(Self { url: url.to_owned(), file: file.to_owned() })
    }

    /// Un fichier GLB, gardé tel quel.
    pub fn model(file: &File) -> Result<Self, Reason> {
        Self::new(&format!("{}{}", file.path, file.name))
    }

    /// Le fichier GLB d'un clip, s'il n'est pas dans celui de son modèle.
    fn clip(clip: &ClipSheet) -> Option<Result<Self, Reason>> {
        let (path, file) = clip.path.as_ref().zip(clip.file.as_ref())?;
        Some(Self::new(&format!("{path}{file}.glb")))
    }

    /// Une texture, gardée en WebP.
    pub fn texture(path: &str) -> Result<Self, Reason> {
        let source = Self::new(path)?;
        let stem = source.file.rsplit_once('.').map_or(source.file.as_str(), |(stem, _)| stem);
        Ok(Self { file: format!("{stem}.webp"), ..source })
    }
}

/// Les fichiers GLB dont un personnage a besoin.
pub(crate) fn agent_models(pages: &[Page; 2]) -> Result<Vec<Source>, Reason> {
    pages.iter().map(|page| Source::model(&page.model.model)).collect()
}

/// Les fichiers GLB dont une arme a besoin : le sien d'abord, puis ceux de ses gestes.
pub(crate) fn weapon_models(page: &Page) -> Result<Vec<Source>, Reason> {
    let sheet = page.weapon();
    let mut sources = vec![Source::model(&sheet.model)?];
    for source in page.gestures.iter().chain(&sheet.animations).filter_map(Source::clip) {
        let source = source?;
        if !sources.contains(&source) {
            sources.push(source);
        }
    }
    Ok(sources)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_texture_becomes_a_webp_at_the_same_place() {
        let source = Source::texture("../uploads/models/agents/jett/textures/df.png").unwrap();
        assert_eq!(source.url, "uploads/models/agents/jett/textures/df.png");
        assert_eq!(source.file, "agents/jett/textures/df.webp");
    }

    #[test]
    fn a_page_cannot_make_us_write_elsewhere() {
        for path in [
            "../uploads/models/../../secret.png",
            "../uploads/models//etc/passwd.png",
            "/uploads/models/agents/x.png",
            "https://ailleurs.example/uploads/models/x.png",
            "../uploads/models/agents\\..\\x.png",
            "../uploads/models/.cache/x.png",
        ] {
            assert!(Source::texture(path).is_err(), "{path}");
        }
    }
}
