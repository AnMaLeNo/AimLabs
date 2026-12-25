//! Des échantillons dessinés en quelques lignes : des bonshommes sombres sur un mur clair.

use aimlabs_detector::train::{Mark, Sample};

/// Un bonhomme par `(x, y, hauteur)` : le sommet de son crâne, en pixels. Le premier est devant.
pub fn drawing(side: usize, people: &[(f32, f32, f32)]) -> Sample {
    let points = side * Sample::DENSITY;
    let at = |point: usize| point as f32 / Sample::DENSITY as f32;
    let shown = |x: f32, y: f32| {
        people.iter().enumerate().find_map(|(index, (left, top, height))| {
            let (x, y) = ((x - left) / height, (y - top) / height);
            let head = (x / 0.09).hypot((y - 0.11) / 0.11) < 1.0;
            let body = x.abs() < 0.16 && (0.24..1.0).contains(&y);
            match (head, body) {
                (true, _) => Some(Mark::head(index as u8)),
                (_, true) => Some(Mark::body(index as u8)),
                _ => None,
            }
        })
    };
    let marks: Vec<Mark> =
        (0..points * points).map(|index| shown(at(index % points), at(index / points)).unwrap_or_default()).collect();
    // Un pixel mélange les seize points qu'il couvre.
    let mut rgb = Vec::with_capacity(3 * side * side);
    for index in 0..side * side {
        let (x, y) = (index % side * Sample::DENSITY, index / side * Sample::DENSITY);
        let mut sum = [0.0; 3];
        for point in 0..Sample::DENSITY * Sample::DENSITY {
            let mark = marks[(y + point / Sample::DENSITY) * points + x + point % Sample::DENSITY];
            let color = match mark {
                Mark::NOTHING => [205.0, 210.0, 190.0 + 0.2 * at(y)],
                mark if mark.is_head() => [150.0, 90.0, 70.0],
                _ => [40.0, 50.0, 90.0],
            };
            sum.iter_mut().zip(color).for_each(|(sum, channel)| *sum += channel);
        }
        rgb.extend(sum.map(|channel| (channel / (Sample::DENSITY * Sample::DENSITY) as f32) as u8));
    }
    Sample::new(side, rgb, &marks, vec![15.0; people.len()])
}

/// Un bonhomme quelque part, le même pour le même numéro.
pub fn someone(side: usize, number: u32) -> Sample {
    let spread = |step: f32| (number as f32 * step).fract();
    let height = 24.0 + 20.0 * spread(0.618);
    let x = side as f32 * (0.25 + 0.5 * spread(0.377));
    let y = (side as f32 - height) * spread(0.754);
    drawing(side, &[(x, y, height)])
}
