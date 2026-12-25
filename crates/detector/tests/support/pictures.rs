//! Quatre images de 384 pixels de côté, et ce qu'elles montrent.

/// Quelqu'un de près, quelqu'un à 58 m, quelqu'un dont un mur cache la tête, et deux personnes l'une devant l'autre.
pub const PICTURES: [&str; 4] = ["pres", "loin", "cache", "deux"];

/// Le carré de `side` pixels au milieu d'une de ces images.
pub fn picture(name: &str, side: u32) -> Vec<u8> {
    let path = format!("{}/tests/images/{name}.png", env!("CARGO_MANIFEST_DIR"));
    let whole = image::open(path).unwrap().to_rgb8();
    let edge = (whole.width() - side) / 2;
    image::imageops::crop_imm(&whole, edge, edge, side, side).to_image().into_raw()
}
