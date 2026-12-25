//! Le fichier d'un modèle.

use aimlabs_detector::{Card, Error, Model};

#[test]
fn a_model_survives_a_trip_to_the_disk() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("sous-dossier/copie.safetensors");
    for name in Model::BUILTIN {
        let model = Model::builtin(name).unwrap();
        assert_eq!(model.card().name, name);
        model.save(&path).unwrap();
        assert_eq!(Model::open(&path).unwrap(), model);
        assert_eq!(&Card::read(&path).unwrap(), model.card());
    }
}

#[test]
fn a_file_that_is_not_a_model_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("autre");
    assert!(matches!(Model::open(&path), Err(Error::File { .. })), "un fichier absent");

    std::fs::write(&path, "bonjour, je ne suis pas un modèle").unwrap();
    assert!(matches!(Model::open(&path), Err(Error::BadModel { .. })));
    assert!(matches!(Card::read(&path), Err(Error::BadModel { .. } | Error::File { .. })));

    Model::builtin("petit").unwrap().save(&path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
    assert!(matches!(Model::open(&path), Err(Error::BadModel { .. })), "un téléchargement interrompu");
}

#[test]
fn a_model_is_found_by_its_name_among_those_trained_here() {
    let folder = tempfile::tempdir().unwrap();
    let mine = Model::builtin("petit").unwrap();
    mine.save(folder.path().join("mien.safetensors")).unwrap();
    assert_eq!(Model::find("mien", folder.path()).unwrap(), mine);
    assert_eq!(Model::find("grand", folder.path()).unwrap().card().name, "grand");
    assert!(matches!(Model::find("autre", folder.path()), Err(Error::NoSuchModel { .. })));
}

#[test]
fn an_unknown_name_is_answered_with_the_known_ones() {
    let error = Model::builtin("moyen").unwrap_err().to_string();
    assert!(Model::BUILTIN.iter().all(|name| error.contains(name)), "{error}");
}
