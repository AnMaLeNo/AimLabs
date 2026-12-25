//! Les mots du jeu, les mêmes que ceux de l'interface web (`web/src/domain/bench.ts`).

use aimlabs_core::bench::{AimHeight, BenchConfig, Case};
use aimlabs_core::control::BenchStep;

/// Un nombre à la française.
pub fn decimal(value: f32, decimals: usize) -> String {
    format!("{value:.decimals$}").replace('.', ",")
}

/// Sans décimale quand elle ne dit rien.
fn plain(value: f32) -> String {
    let text = decimal(value, 1);
    text.strip_suffix(",0").map(str::to_owned).unwrap_or(text)
}

pub fn percent(share: f32) -> String {
    format!("{} %", decimal(share * 100.0, 0))
}

pub fn duration(seconds: f32) -> String {
    let seconds = seconds.round() as u32;
    if seconds < 60 { format!("{seconds} s") } else { format!("{} min {:02}", seconds / 60, seconds % 60) }
}

pub fn bench(bench: &BenchConfig) -> &'static str {
    match bench {
        BenchConfig::Crossing(_) => "Traversée",
        BenchConfig::Situations(_) => "Situations de partie",
        BenchConfig::Aim(_) => "Visée",
    }
}

pub fn step(step: &BenchStep) -> String {
    match step {
        BenchStep::WaitingForBot => "En attente du bot".into(),
        BenchStep::Loading => "Chargement des modèles".into(),
        BenchStep::Settling => "Mise en place".into(),
        BenchStep::Crossing { height, distance, speed } => {
            format!("{} m, réticule sur {}, {} m/s", plain(*distance), self::height(*height), decimal(*speed, 1))
        }
        BenchStep::Situation { case, .. } => self::case(*case).into(),
        BenchStep::Acquisition { .. } => "La cible apparaît, il faut la rejoindre".into(),
        BenchStep::Tracking { speed, distance } => {
            format!("Suivi à {} m, {} m/s", plain(*distance), plain(*speed))
        }
    }
}

fn height(height: AimHeight) -> &'static str {
    match height {
        AimHeight::Head => "tête",
        AimHeight::Chest => "poitrine",
        AimHeight::Pelvis => "bassin",
        AimHeight::Knees => "genoux",
        AimHeight::Feet => "pieds",
    }
}

fn case(case: Case) -> &'static str {
    match case {
        Case::FlickSide => "Apparition de côté",
        Case::PeekHeld => "Sortie de mur attendue",
        Case::CrossHeld => "Passage gardé",
        Case::PeekOtherFar => "Sortie de mur, quelqu’un au loin",
        Case::PeekOtherNear => "Sortie de mur, quelqu’un à côté",
        Case::Sweep => "Balayage régulier",
        Case::SweepRamp => "Balayage qui change d’allure",
        Case::FlickThrough => "Coup de souris qui traverse",
        Case::PeekFar => "Sortie de mur à 30 m",
        Case::FlickFar => "Apparition de côté à 30 m",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_in_french() {
        assert_eq!((decimal(4.26, 1), plain(10.0), plain(2.5)), ("4,3".into(), "10".into(), "2,5".into()));
        assert_eq!((percent(0.336), duration(9.4), duration(75.0)), ("34 %".into(), "9 s".into(), "1 min 15".into()));
    }

    #[test]
    fn a_step_reads_as_a_sentence() {
        let step = step(&BenchStep::Crossing { height: AimHeight::Chest, distance: 10.0, speed: 12.0 });
        assert_eq!(step, "10 m, réticule sur poitrine, 12,0 m/s");
    }
}
