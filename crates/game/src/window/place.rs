//! La place de la fenêtre, d'une partie à l'autre.
//!
//! Tout se compte dans l'unité où le système range ses écrans côte à côte : des points sous macOS, des pixels ailleurs.
//! Dans l'autre, les mêmes nombres ne désigneraient pas le même endroit dès que deux écrans n'ont pas la même densité.

use aimlabs_core::settings::WindowPlace;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize, Position, Size};
use winit::event_loop::ActiveEventLoop;
use winit::monitor::MonitorHandle;
use winit::window::{Window, WindowAttributes};

const POINTS: bool = cfg!(target_os = "macos");

/// Le milieu de la barre de titre, sous le haut de la fenêtre : par là, on peut encore l'attraper.
const TITLE_BAR: f64 = 12.0;

/// Où est la fenêtre. Rien tant que c'est le système qui en décide : plein écran, agrandie ou réduite.
pub fn of(window: &Window) -> Option<WindowPlace> {
    // Sous macOS, une fenêtre « agrandie » n'est qu'une fenêtre ordinaire, à une taille qu'on lui a donnée.
    let maximized = !cfg!(target_os = "macos") && window.is_maximized();
    let size = window.inner_size();
    if window.fullscreen().is_some() || maximized || size.width == 0 || size.height == 0 {
        return None;
    }
    let scale = window.scale_factor();
    let corner = window.outer_position().ok();
    Some(if POINTS {
        let size: LogicalSize<f64> = size.to_logical(scale);
        let corner = corner.map(|corner| corner.to_logical::<f64>(scale));
        let corner = corner.map(|corner| [corner.x.round() as i32, corner.y.round() as i32]);
        WindowPlace { corner, size: [size.width.round() as u32, size.height.round() as u32] }
    } else {
        WindowPlace { corner: corner.map(|corner| [corner.x, corner.y]), size: size.into() }
    })
}

/// Cette place, si les écrans d'aujourd'hui peuvent encore la donner. Sans son coin si aucun ne le montre plus : un écran
/// débranché n'emporte pas la fenêtre avec lui.
pub fn still_there(place: WindowPlace, events: &ActiveEventLoop) -> Option<WindowPlace> {
    on(place, &events.available_monitors().map(|screen| area(&screen)).collect::<Vec<_>>())
}

/// Donne sa place à la fenêtre qui va s'ouvrir.
pub fn give(shape: WindowAttributes, place: WindowPlace) -> WindowAttributes {
    let [width, height] = place.size;
    let size: Size =
        if POINTS { LogicalSize::new(width, height).into() } else { PhysicalSize::new(width, height).into() };
    let shape = shape.with_inner_size(size);
    if let Some(corner) = corner(place) { shape.with_position(corner) } else { shape }
}

/// macOS prend la place demandée à l'ouverture pour celle du contenu : la fenêtre remonterait d'une barre de titre à chaque
/// fois. Une fois ouverte, elle se pose exactement.
pub fn settle(window: &Window, place: WindowPlace) {
    if let Some(corner) = corner(place).filter(|_| POINTS && window.fullscreen().is_none()) {
        window.set_outer_position(corner);
    }
}

fn corner(place: WindowPlace) -> Option<Position> {
    let [x, y] = place.corner?;
    Some(if POINTS { LogicalPosition::new(x, y).into() } else { PhysicalPosition::new(x, y).into() })
}

/// Un écran sur le bureau : son coin en haut à gauche, sa largeur et sa hauteur.
type Area = [f64; 4];

fn area(screen: &MonitorHandle) -> Area {
    let scale = if POINTS { screen.scale_factor() } else { 1.0 };
    let (corner, size) = (screen.position(), screen.size());
    [f64::from(corner.x), f64::from(corner.y), f64::from(size.width), f64::from(size.height)].map(|side| side / scale)
}

fn on(place: WindowPlace, screens: &[Area]) -> Option<WindowPlace> {
    let [width, height] = place.size.map(f64::from);
    let shows = |[left, top, wide, tall]: &Area, [x, y]: [i32; 2]| {
        let handle = [f64::from(x) + width / 2.0, f64::from(y) + TITLE_BAR];
        (*left..left + wide).contains(&handle[0]) && (*top..top + tall).contains(&handle[1])
    };
    let corner = place.corner.filter(|corner| screens.iter().any(|screen| shows(screen, *corner)));
    let fits = screens.iter().any(|[_, _, wide, tall]| *wide >= width && *tall >= height);
    fits.then_some(WindowPlace { corner, ..place })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_comes_back_only_where_a_screen_still_shows_it() {
        let laptop = [0.0, 0.0, 1470.0, 956.0];
        // L'autre écran est au-dessus : ses hauteurs sont négatives.
        let above = [-553.0, -1440.0, 2560.0, 1440.0];
        let place = |x, y| WindowPlace { corner: Some([x, y]), size: [1280, 720] };
        let centered = WindowPlace { corner: None, size: [1280, 720] };
        assert_eq!(on(place(95, 76), &[laptop]), Some(place(95, 76)));
        assert_eq!(on(place(295, -908), &[laptop, above]), Some(place(295, -908)));
        assert_eq!(on(place(295, -908), &[laptop]), Some(centered), "l'écran du dessus est débranché");
        assert_eq!(on(place(-600, 100), &[laptop]), Some(place(-600, 100)), "elle dépasse, mais s'attrape encore");
        assert_eq!(on(place(-700, 100), &[laptop]), Some(centered));
        assert_eq!(on(centered, &[laptop]), Some(centered), "Wayland ne dit pas où elle est");
        let wide = WindowPlace { corner: Some([-400, -1300]), size: [2400, 1300] };
        assert_eq!(on(wide, &[laptop, above]), Some(wide));
        assert_eq!(on(wide, &[laptop]), None, "elle ne tiendrait pas sur l'écran qui reste");
    }
}
