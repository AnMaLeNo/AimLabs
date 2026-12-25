//! Le tramage : pour chaque point d'une grille, la surface la plus proche.

use glam::{Vec2, Vec3};

/// Où sont les points : tant par pixel dans chaque sens, et où tombe le premier de chaque ligne et de chaque colonne.
#[derive(Clone, Copy)]
pub struct Grid {
    /// Côté de l'image, en pixels.
    pub side: usize,
    pub columns: usize,
    pub rows: usize,
    /// Le premier point de la ligne `n` est à `left[n % rows]` pixel du bord, et la première ligne à `top` pixel du haut.
    pub left: [f32; 4],
    pub top: f32,
}

pub struct Canvas<T> {
    grid: Grid,
    /// L'inverse de la profondeur, nul où il n'y a rien.
    nearness: Vec<f32>,
    painted: Vec<T>,
}

impl<T: Copy + Default> Canvas<T> {
    pub fn new(grid: Grid) -> Self {
        let points = grid.side * grid.columns * grid.side * grid.rows;
        Self { grid, nearness: vec![0.0; points], painted: vec![T::default(); points] }
    }

    /// Un triangle vu de face quand ses coins tournent dans le sens inverse des aiguilles d'une montre. Un coin : sa place
    /// dans l'image, en pixels, et l'inverse de sa profondeur.
    pub fn triangle(&mut self, corners: [Vec3; 3], paint: impl FnOnce() -> T) {
        let [a, c, b] = corners.map(Vec3::truncate);
        let area = (b - a).perp_dot(c - a);
        if area <= 0.0 {
            return;
        }
        let Grid { side, columns, rows, left, top } = self.grid;
        let (low, high) = (a.min(b).min(c), a.max(b).max(c));
        let last = |count: usize| (side * count) as f32 - 1.0;
        let first_row = ((low.y - top) * rows as f32).ceil().max(0.0);
        let last_row = ((high.y - top) * rows as f32).floor().min(last(rows));
        if first_row > last_row || high.x < 0.0 || low.x > side as f32 {
            return;
        }
        let near = Vec3::new(corners[0].z, corners[2].z, corners[1].z) / area;
        // Ce que gagne chaque produit d'un point au suivant.
        let step = Vec3::new(b.y - c.y, c.y - a.y, a.y - b.y) / columns as f32;
        let mut paint = Some(paint);
        let mut color = T::default();
        for y in first_row as usize..=last_row as usize {
            let shift = left[y % rows];
            let first = ((low.x - shift) * columns as f32).ceil().max(0.0);
            let last = ((high.x - shift) * columns as f32).floor().min(last(columns));
            if first > last {
                continue;
            }
            let point = Vec2::new(first / columns as f32 + shift, y as f32 / rows as f32 + top);
            let mut inside =
                Vec3::new((c - b).perp_dot(point - b), (a - c).perp_dot(point - c), (b - a).perp_dot(point - a));
            let row = y * side * columns;
            for x in first as usize..=last as usize {
                if inside.min_element() >= 0.0 {
                    let nearness = inside.dot(near);
                    if nearness > self.nearness[row + x] {
                        if let Some(paint) = paint.take() {
                            color = paint();
                        }
                        self.nearness[row + x] = nearness;
                        self.painted[row + x] = color;
                    }
                }
                inside += step;
            }
        }
    }

    /// Ce qui est peint en ce point, s'il y a quelque chose.
    pub fn at(&self, index: usize) -> Option<T> {
        (self.nearness[index] > 0.0).then(|| self.painted[index])
    }

    pub fn into_painted(self) -> Vec<T> {
        self.painted
    }
}
