// Ce que tous les passages savent de la vue, et ce que la lumière y fait. Placé devant chaque autre shader.

struct View {
    clip_from_world: mat4x4f,
    // Pour les bras et l'arme, qui ont leur propre champ de vision.
    clip_from_hands: mat4x4f,
    // La place dans la carte des ombres en x et y, la profondeur en z.
    shadow_from_world: mat4x4f,
    // La partie de la carte qui revient à cette vue : un coin, le coin opposé.
    shadow_bounds: vec4f,
    // Le rayon qui part de l'œil par le coin de la texture, et ce qu'il gagne à chaque pixel vers la droite et vers le bas :
    // voir `ray_at`.
    first_ray: vec3f,
    // Côté d'une case de la carte des ombres, en mètres.
    shadow_cell: f32,
    across: vec3f,
    fog: f32,
    down: vec3f,
    exposure: f32,
    // La profondeur du sol, d'un bord à l'autre de l'écran : ce qu'elle gagne en x, en y, et ce qu'elle vaut au milieu.
    ground_depth: vec3f,
    eye: vec3f,
    toward_sun: vec3f,
    sun: vec3f,
    zenith: vec3f,
    horizon: vec3f,
    // La lumière que reçoit une surface tournée vers le haut, puis vers le bas, hors soleil.
    ambient_above: vec3f,
    ambient_below: vec3f,
    ground_light: vec3f,
    ground_dark: vec3f,
    ground_lines: vec3f,
    walls: vec3f,
}

// Un placement : trois lignes d'une matrice.
struct Placement {
    x: vec4f,
    y: vec4f,
    z: vec4f,
}

struct Instance {
    placement: Placement,
    first_joint: u32,
    // Le numéro du personnage dans la scène.
    figure: u32,
    // Part de rouge, quand il vient d'être touché.
    flash: f32,
    unused: u32,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<storage, read> instances: array<Instance>;
@group(0) @binding(2) var<storage, read> joints: array<Placement>;

// Le rayon qui part de l'œil et traverse ce pixel ; sa longueur est celle d'un mètre de profondeur. Il se calcule au lieu
// de s'interpoler : chaque carte graphique interpole à sa façon.
fn ray_at(pixel: vec2f) -> vec3f {
    return view.first_ray + pixel.x * view.across + pixel.y * view.down;
}

fn place(by: Placement, point: vec4f) -> vec3f {
    return vec3f(dot(by.x, point), dot(by.y, point), dot(by.z, point));
}

// Le placement d'un sommet : celui des os qui le portent, selon leur poids.
fn carried(first: u32, bones: vec4u, weights: vec4f) -> Placement {
    let a = joints[first + bones.x];
    let b = joints[first + bones.y];
    let c = joints[first + bones.z];
    let d = joints[first + bones.w];
    return Placement(
        a.x * weights.x + b.x * weights.y + c.x * weights.z + d.x * weights.w,
        a.y * weights.x + b.y * weights.y + c.y * weights.z + d.y * weights.w,
        a.z * weights.x + b.z * weights.y + c.z * weights.z + d.z * weights.w,
    );
}
