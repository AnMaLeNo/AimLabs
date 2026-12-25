//! Une arme en main : ses réglages, ses gestes, et la vitesse à laquelle les jouer.

use std::path::Path;

use crate::Reason;
use crate::catalog::{Clip, Held, Motion};
use crate::glb::Glb;
use crate::resolve::{rotation, source::weapon_models};
use crate::site::{ClipSheet, Page, Sheet, Xyz};

/// Les clips du site sont écrits à 24 images par seconde, quelle que soit la cadence des animations : 60 le plus souvent,
/// parfois 24, 30 ou 120. D'où les vitesses auxquelles les jouer.
const USUAL_SPEEDS: [f32; 4] = [1.0, 1.25, MOST_USUAL_SPEED, 5.0];
const MOST_USUAL_SPEED: f32 = 60.0 / 24.0;
/// Un clip plus court n'est pas un mouvement mais une pose.
const STILL_SECONDS: f32 = 0.1;

/// Ce qu'il faut pour tenir l'arme que décrit `sheet`, dans la page des bras qui la tiennent.
pub(super) fn held(dir: &Path, page: &Page, sheet: &Sheet, weapon: &Glb) -> Result<Held, Reason> {
    let gestures = Gestures::open(dir, page, sheet)?;
    let key = |kind: &str| sheet.keybinds.iter().find(|key| key.kind.starts_with(kind));
    let bound = |kind: &str| {
        let gesture = key(kind).and_then(|key| key.animation.as_deref());
        gesture.map(|name| gestures.motion(name)).transpose()
    };
    let blows = key("CLICK_MELEE").map(|key| key.sequence.as_slice()).unwrap_or_default();
    let fire = match blows {
        [] => vec![bound("CLICK")?.ok_or("le site ne dit pas comment elle tire")?],
        blows => blows.iter().map(|name| gestures.motion(name)).collect::<Result<_, _>>()?,
    };
    let settings = &sheet.settings;
    let facing_forward = Xyz { x: 0.0, y: 90.0, z: 0.0 };
    let turned = settings.first_person.as_ref().and_then(|settings| settings.rotation).unwrap_or(facing_forward);
    let muzzle = ["MuzzlePoint_Silencer", "MuzzlePoint"].into_iter().find(|name| weapon.node_named(name).is_ok());
    Ok(Held {
        rotation: rotation(turned),
        muzzle: muzzle.map(str::to_owned),
        fire_rate: settings.fire_rate.ok_or("le site ne donne pas sa cadence")?,
        automatic: settings.automatic_weapon,
        equip_seconds: settings.equip_length.ok_or("le site ne donne pas le temps qu'il faut pour la sortir")?,
        reload_seconds: settings.reload_length,
        idle: gestures.motion(&gestures.idle.name)?,
        equip: bound("KEYBOARD_EQUIP")?.ok_or("le site ne dit pas comment la sortir")?,
        fire,
        reload: bound("KEYBOARD_RELOAD")?,
        inspect: bound("KEYBOARD_INSPECT")?.ok_or("le site ne dit pas comment l'inspecter")?,
    })
}

struct Gestures<'a> {
    page: &'a Page,
    idle: &'a ClipSheet,
    has_spares: bool,
    /// Les fichiers qui portent des clips, celui de l'arme d'abord.
    files: Vec<(String, Glb)>,
}

impl<'a> Gestures<'a> {
    fn open(dir: &Path, page: &'a Page, sheet: &Sheet) -> Result<Self, Reason> {
        let files = weapon_models(page)?.into_iter().map(|source| {
            let glb = Glb::open(dir.join(&source.file))?;
            Ok((source.file, glb))
        });
        let idle = page.gestures.iter().find(|clip| clip.is_held_default);
        Ok(Self {
            page,
            idle: idle.ok_or("le site ne dit pas comment la tenir")?,
            has_spares: !sheet.spares.is_empty(),
            files: files.collect::<Result<_, Reason>>()?,
        })
    }

    /// Le geste `name` : ce clip des bras, et celui de l'arme qui va avec.
    fn motion(&self, name: &str) -> Result<Motion, Reason> {
        let sheet = self.page.gestures.iter().find(|clip| clip.name == name);
        let sheet = sheet.ok_or_else(|| format!("le site ne décrit pas le geste « {name} »"))?;
        let [weapon_name, resting_name] =
            [sheet, self.idle].map(|clip| clip.weapon_anim_name.as_deref().unwrap_or("Idle"));
        let (arms, weapon) = (self.clip(name)?, self.clip(weapon_name)?);

        let (seconds, speeds) = if weapon_name == resting_name {
            // L'arme reste en attente, à son propre rythme.
            let (seconds, [arms_speed, _]) = pace([arms.seconds; 2], sheet.sequence_length);
            (seconds, [arms_speed, pace([weapon.seconds; 2], self.idle.sequence_length).1[1]])
        } else {
            pace([arms.seconds, weapon.seconds], sheet.sequence_length)
        };
        let [arms_speed, weapon_speed] = speeds.map(|speed| (speed * 1e3).round() / 1e3);
        Ok(Motion {
            seconds,
            arms: Clip { file: arms.file, name: name.to_owned(), speed: arms_speed },
            weapon: Clip { file: weapon.file, name: weapon_name.to_owned(), speed: weapon_speed },
            spares: self.has_spares && !sheet.hides_spares,
        })
    }

    /// Un clip, là où il se trouve vraiment : la page se trompe parfois de fichier.
    fn clip(&self, name: &str) -> Result<Written, Reason> {
        let found = self.files.iter().find_map(|(file, glb)| {
            let seconds = glb.seconds(&glb.clip(name).ok()?);
            Some(Written { file: file.clone(), seconds })
        });
        found.ok_or_else(|| format!("aucun de ses fichiers n'a l'animation « {name} »").into())
    }
}

/// Un clip tel que son fichier le contient.
struct Written {
    file: String,
    seconds: f32,
}

/// La durée d'un geste et la vitesse de ses deux clips, d'après leurs longueurs écrites et la durée que veut le site.
///
/// Un clip dont la fin ne bouge plus a été raccourci à l'export. Ramené à la durée voulue il serait ralenti, et la main ne
/// suivrait plus la pièce qu'elle manœuvre ; on le reconnaît à ce que sa vitesse n'a rien d'habituel, et il prend celle
/// de l'autre.
fn pace(written: [f32; 2], wanted: Option<f32>) -> (f32, [f32; 2]) {
    let longest = written[0].max(written[1]);
    let Some(wanted) = wanted.filter(|&seconds| seconds > 0.0 && longest > STILL_SECONDS) else {
        return (longest, [1.0; 2]);
    };
    let is_usual = |speed: f32| USUAL_SPEEDS.iter().any(|usual| (speed / usual - 1.0).abs() < 0.01);
    let speeds = written.map(|seconds| seconds / wanted);
    let fastest = speeds[0].max(speeds[1]);
    match speeds.map(is_usual) {
        [true, true] => (wanted, speeds),
        [true, false] => (wanted, [speeds[0]; 2]),
        [false, true] => (wanted, [speeds[1]; 2]),
        // Moins de 24 images par seconde : c'est la durée voulue qui est fausse.
        [false, false] if fastest < 1.0 => (longest / MOST_USUAL_SPEED, [MOST_USUAL_SPEED; 2]),
        [false, false] => (wanted, [fastest; 2]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_pace(written: [f32; 2], wanted: f32, expected: (f32, [f32; 2])) {
        let (seconds, speeds) = pace(written, Some(wanted));
        let close = |found: f32, expected: f32| (found - expected).abs() < 0.02;
        assert!(close(seconds, expected.0), "{seconds} s");
        assert!(close(speeds[0], expected.1[0]) && close(speeds[1], expected.1[1]), "{speeds:?}");
    }

    #[test]
    fn a_shortened_clip_keeps_up_with_the_other() {
        // Vandal, sortir l'arme : les bras ne bougent plus après 2,917 s écrites sur 4,125.
        assert_pace([2.917, 4.125], 1.65, (1.65, [2.5, 2.5]));
    }

    #[test]
    fn two_clips_written_at_different_rates_each_keep_theirs() {
        // Bucky, sortir l'arme : le clip de l'arme est écrit en temps réel.
        assert_pace([3.333, 1.333], 1.333, (1.333, [2.5, 1.0]));
    }

    #[test]
    fn a_duration_that_would_be_slow_motion_is_not_believed() {
        // Frenzy, tirer : le site donne la durée d'un autre geste.
        assert_pace([0.833, 0.833], 1.333, (0.333, [2.5, 2.5]));
    }

    #[test]
    fn a_pose_plays_at_its_own_speed() {
        assert_eq!(pace([0.042, 0.042], Some(2.7)), (0.042, [1.0, 1.0]));
        assert_eq!(pace([0.042, 0.0], None), (0.042, [1.0, 1.0]));
    }
}
