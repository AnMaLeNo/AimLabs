// Les personnages sans leur surface : l'ombre qu'ils portent, et les zones de leur corps pour le studio.

struct Shape {
    @location(0) position: vec3f,
    @location(1) zone: u32,
    @location(2) bones: vec4u,
    @location(3) weights: vec4f,
    @builtin(instance_index) instance: u32,
}

fn standing(shape: Shape, instance: Instance) -> vec4f {
    let bones = carried(instance.first_joint, shape.bones, shape.weights);
    return vec4f(place(instance.placement, vec4f(place(bones, vec4f(shape.position, 1.0)), 1.0)), 1.0);
}

// La carte des ombres entière est l'écran ; chaque vue n'en dessine que sa partie.
fn on_shadow_map(world: vec4f) -> vec4f {
    let place = view.shadow_from_world * world;
    return vec4f(place.x * 2.0 - 1.0, 1.0 - place.y * 2.0, place.z, 1.0);
}

@vertex
fn shadow_vertex(shape: Shape) -> @builtin(position) vec4f {
    return on_shadow_map(standing(shape, instances[shape.instance]));
}

@vertex
fn wall_shadow_vertex(@builtin(vertex_index) index: u32, @builtin(instance_index) wall: u32) -> @builtin(position) vec4f {
    return on_shadow_map(vec4f(wall_at(index, wall).world, 1.0));
}

struct Zone {
    @builtin(position) clip: vec4f,
    // La zone du premier sommet est celle du triangle : les triangles sont rangés pour cela.
    @location(0) @interpolate(flat, first) zone: u32,
    @location(1) @interpolate(flat, first) figure: u32,
}

@vertex
fn zone_vertex(shape: Shape) -> Zone {
    let instance = instances[shape.instance];
    return Zone(view.clip_from_world * standing(shape, instance), shape.zone, instance.figure);
}

@fragment
fn zone_fragment(in: Zone) -> @location(0) vec2u {
    return vec2u(in.zone, in.figure);
}

// Les bras et l'arme du joueur cachent ce qui est derrière.
@vertex
fn hands_zone_vertex(shape: Shape) -> @builtin(position) vec4f {
    return view.clip_from_hands * standing(shape, instances[shape.instance]);
}

// Ils ne sont à aucun personnage, mais le détecteur doit apprendre à ne pas les prendre pour quelqu'un : `HANDS` dans `mesh.rs`.
@fragment
fn hands_zone_fragment() -> @location(0) vec2u {
    return vec2u(4u, 0u);
}

// Le décor n'est à personne.
@fragment
fn nobody_fragment() -> @location(0) vec2u {
    return vec2u(0u, 0u);
}
