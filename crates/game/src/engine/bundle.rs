//! Tout le travail d'une image part à la carte graphique en un seul envoi.
//!
//! Bevy en ferait deux : son travail, puis un tampon vide, là où il rangerait ses captures d'écran. Avec la découpe du
//! programme de visée, trois. Un envoi coûte pourtant au processeur, et parfois cher : mesuré sur une RTX 3080 (pilote
//! 595), un envoi sur 512 le retient 1,7 ms, même vide. Ici, Bevy remet son travail au jeu, qui l'envoie avec le sien.

use bevy::app::App;
use bevy::ecs::prelude::*;
use bevy::ecs::schedule::ScheduleCleanupPolicy;
use bevy::render::renderer::{PendingCommandBuffers, RenderGraph, RenderGraphSystems, render_system};
use bevy::render::{Render, RenderApp, RenderSystems};
use wgpu::CommandBuffer;

/// Sur une puce Apple, c'est la carte graphique qu'on attend : elle reçoit l'image dès que Bevy l'a préparée, la découpe
/// ensuite. Mesuré : grouper lui ferait perdre 0,02 ms, et un envoi de plus ne lui coûte rien.
const BUNDLES: bool = !cfg!(target_os = "macos");

/// Ce que Bevy a préparé, pas encore envoyé.
#[derive(Resource, Default)]
struct Held(Vec<CommandBuffer>);

/// À appeler une fois tous les greffons installés.
pub fn hold(app: &mut App) {
    let render = app.sub_app_mut(RenderApp);
    render.init_resource::<Held>();
    if BUNDLES {
        render.add_systems(RenderGraph, keep.after(RenderGraphSystems::Render).before(RenderGraphSystems::Submit));
    }
    let removed = render.world_mut().schedule_scope(Render, |world, schedule| {
        schedule.remove_systems_in_set(render_system, world, ScheduleCleanupPolicy::RemoveSystemsOnly)
    });
    // Si Bevy ne l'a plus sous ce nom, il garde sa façon de faire : un envoi vide de plus par image.
    if removed.is_ok_and(|count| count > 0) {
        render.add_systems(Render, draw.in_set(RenderSystems::Render));
    }
}

/// Le travail de l'image que Bevy vient de préparer.
pub fn take(app: &mut App) -> Vec<CommandBuffer> {
    std::mem::take(&mut app.sub_app_mut(RenderApp).world_mut().resource_mut::<Held>().0)
}

fn keep(mut pending: ResMut<PendingCommandBuffers>, mut held: ResMut<Held>) {
    if !pending.is_empty() {
        held.0.extend(pending.finish());
    }
}

/// Ce que fait `render_system`, sans l'envoi vide ni les fenêtres : celle du jeu n'est pas à Bevy.
fn draw(world: &mut World) {
    world.run_schedule(RenderGraph);
}
