//! Quatre images de 384 pixels de côté, telles que le jeu les montre : quelqu'un de près (« pres »), quelqu'un à 58 m
//! (« loin »), quelqu'un dont un mur cache la tête (« cache »), et deux personnes l'une devant l'autre (« deux »).
//! `aimlabs-training` les redessine : `cargo run --release -p aimlabs-training --example pictures`.

/// Le carré de `side` pixels au milieu d'une de ces images.
pub fn picture(name: &str, side: u32) -> Vec<u8> {
    let path = format!("{}/tests/images/{name}.png", env!("CARGO_MANIFEST_DIR"));
    let whole = image::open(path).expect("une image des tests").to_rgb8();
    let edge = (whole.width() - side) / 2;
    image::imageops::crop_imm(&whole, edge, edge, side, side).to_image().into_raw()
}
