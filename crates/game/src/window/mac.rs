//! Ce que winit ne dit pas sous macOS : les mouvements bruts de la souris, la touche Verr. Maj, Échap quand l'interface a
//! le clavier ; et ce qui manque au menu de l'application.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSMenu, NSMenuItem, NSView,
};
use objc2_core_graphics::{CGEvent, CGEventField};
use objc2_foundation::{NSString, ns_string};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

const CAPS_LOCK: u16 = 57;
const ESCAPE: u16 = 53;
/// La touche à gauche du 1 sur un clavier européen, `kVK_ISO_Section` : « @ » sur un français, « § » sur un anglais.
pub const SECTION: u16 = 0x0a;

/// Un évènement que winit ne rapporte pas, ou pas tel quel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Native {
    /// En points de souris, vers la droite et vers le bas, avant l'accélération du système.
    Moved {
        right: f64,
        down: f64,
    },
    CapsLock,
    /// Enfoncée, où que soit le clavier dans notre fenêtre.
    Escape,
}

/// Regarde passer les évènements de l'application. N'en retient qu'un : Échap tenue, qui rouvrirait ce qu'elle vient de
/// fermer.
pub struct Natives {
    heard: Rc<RefCell<Vec<Native>>>,
    /// La dernière touche enfoncée ou relâchée, par son numéro.
    key: Rc<Cell<u16>>,
    monitor: Option<Retained<AnyObject>>,
}

impl Natives {
    pub fn watch() -> Self {
        adapt_menu();
        // Sinon macOS fond en un seul les mouvements qui attendent, et n'additionne que ceux qu'il a accélérés : mesuré, un
        // tiers des mouvements bruts se perdait.
        NSEvent::setMouseCoalescingEnabled(false);
        let (heard, key) = (Rc::new(RefCell::new(Vec::new())), Rc::new(Cell::new(0)));
        let (hears, notes) = (heard.clone(), key.clone());
        let locked = Cell::new(is_locked(NSEvent::modifierFlags_class()));
        let block = RcBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY : AppKit prête l'évènement le temps de cet appel.
            let seen = unsafe { event.as_ref() };
            if [NSEventType::KeyDown, NSEventType::KeyUp, NSEventType::FlagsChanged].contains(&seen.r#type()) {
                notes.set(seen.keyCode());
            }
            hears.borrow_mut().extend(translate(seen, &locked));
            let held = seen.r#type() == NSEventType::KeyDown && seen.keyCode() == ESCAPE && seen.isARepeat();
            if held { std::ptr::null_mut() } else { event.as_ptr() }
        });
        let mask = NSEventMask::KeyDown
            | NSEventMask::KeyUp
            | NSEventMask::FlagsChanged
            | NSEventMask::MouseMoved
            | NSEventMask::LeftMouseDragged
            | NSEventMask::RightMouseDragged
            | NSEventMask::OtherMouseDragged;
        // SAFETY : le bloc rend l'évènement qu'il a reçu, donc un pointeur valide, ou rien, ce qui est permis.
        let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block) };
        Self { heard, key, monitor }
    }

    pub fn take(&self) -> Vec<Native> {
        self.heard.take()
    }

    /// La touche que winit annonce, à sa vraie place. Il prend [`SECTION`] pour `Backquote`, que la page distingue : la
    /// choisir dans l'interface ne ferait rien en jeu.
    pub fn placed(&self, key: PhysicalKey) -> PhysicalKey {
        let section = key == PhysicalKey::Code(KeyCode::Backquote) && self.key.get() == SECTION;
        if section { PhysicalKey::Code(KeyCode::IntlBackslash) } else { key }
    }
}

impl Drop for Natives {
    fn drop(&mut self) {
        if let Some(monitor) = self.monitor.take() {
            // SAFETY : c'est bien ce que `addLocalMonitorForEventsMatchingMask_handler` a rendu, une seule fois.
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
    }
}

/// `locked` : Verr. Maj était allumée au dernier évènement.
fn translate(event: &NSEvent, locked: &Cell<bool>) -> Option<Native> {
    let lock = is_locked(event.modifierFlags());
    let turned = locked.replace(lock) != lock;
    match event.r#type() {
        NSEventType::KeyDown => (event.keyCode() == ESCAPE && !event.isARepeat()).then_some(Native::Escape),
        NSEventType::KeyUp => None,
        // macOS n'en dit pas l'appui, seulement que le voyant change ; winit, rien du tout.
        NSEventType::FlagsChanged => (event.keyCode() == CAPS_LOCK && turned).then_some(Native::CapsLock),
        _ => {
            let source = event.CGEvent();
            let raw = |field| CGEvent::integer_value_field(source.as_deref(), field) as f64;
            let (right, down) = (
                raw(CGEventField::EventUnacceleratedPointerMovementX),
                raw(CGEventField::EventUnacceleratedPointerMovementY),
            );
            // Une souris simulée (bureau à distance) n'a pas de mouvement brut : celui qu'elle annonce est le bon.
            let (right, down) =
                if (right, down) == (0.0, 0.0) { (event.deltaX(), event.deltaY()) } else { (right, down) };
            Some(Native::Moved { right, down })
        }
    }
}

fn is_locked(flags: NSEventModifierFlags) -> bool {
    flags.contains(NSEventModifierFlags::CapsLock)
}

/// Le menu que winit donne à l'application, complété.
fn adapt_menu() {
    let Some(main) = MainThreadMarker::new() else { return };
    let Some(bar) = NSApplication::sharedApplication(main).mainMenu() else { return };
    // « Quitter » arrêterait le programme sur-le-champ, sans rien garder : fermer la fenêtre le quitte proprement.
    for item in bar.itemArray().iter().filter_map(|holder| holder.submenu()).flat_map(|menu| menu.itemArray()) {
        if item.action() == Some(sel!(terminate:)) {
            // SAFETY : une action d'AppKit, que reçoit notre fenêtre.
            unsafe { item.setAction(Some(sel!(performClose:))) };
        }
    }
    // wry rend au menu les raccourcis de la page : sans ces entrées, ni copier ni coller.
    let edit = NSMenu::initWithTitle(NSMenu::alloc(main), ns_string!("Édition"));
    for (title, action, key) in [
        ("Annuler", sel!(undo:), "z"),
        ("Rétablir", sel!(redo:), "Z"),
        ("Couper", sel!(cut:), "x"),
        ("Copier", sel!(copy:), "c"),
        ("Coller", sel!(paste:), "v"),
        ("Tout sélectionner", sel!(selectAll:), "a"),
    ] {
        let (title, key) = (NSString::from_str(title), NSString::from_str(key));
        // SAFETY : des actions d'AppKit, que reçoit la vue qui a le clavier.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(main), &title, Some(action), &key)
        };
        edit.addItem(&item);
    }
    let holder = NSMenuItem::new(main);
    holder.setSubmenu(Some(&edit));
    bar.addItem(&holder);
}

/// Le clavier va au jeu, pas à l'interface.
pub fn game_has_keyboard(window: &Window) -> bool {
    let Ok(handle) = window.window_handle() else { return false };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return false };
    // SAFETY : la vue de winit, qui vit autant que la fenêtre, lue du fil principal.
    let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
    let first = view.window().and_then(|window| window.firstResponder());
    first.is_some_and(|first| std::ptr::eq(Retained::as_ptr(&first).cast(), view))
}
