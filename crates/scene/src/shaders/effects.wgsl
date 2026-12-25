// Ce que laisse un tir : la traînée de la balle, l'éclair au bout du canon, la marque sur le décor.

struct Sprite {
    // La traînée va d'un point à l'autre ; l'éclair et la marque sont au premier.
    start: vec3f,
    // Demi-largeur, en mètres.
    size: f32,
    // La marque : ce qui sort de la surface. L'éclair : de combien il est tourné, en x.
    end: vec3f,
    kind: u32,
    // De 1 à 0 tant qu'elle s'efface.
    strength: f32,
}

const STREAK = 0u;
const BLAZE = 1u;

@group(0) @binding(3) var<storage, read> sprites: array<Sprite>;

struct SpriteVertex {
    @builtin(position) clip: vec4f,
    @location(0) place: vec2f,
    @location(1) @interpolate(flat) kind: u32,
    @location(2) @interpolate(flat) strength: f32,
}

@vertex
fn sprite_vertex(@builtin(vertex_index) index: u32, @builtin(instance_index) instance: u32) -> SpriteVertex {
    let sprite = sprites[instance];
    let corner = vec2f(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0;
    var world: vec3f;
    if (sprite.kind == STREAK) {
        let point = select(sprite.start, sprite.end, corner.y > 0.0);
        let across = normalize(cross(sprite.end - sprite.start, point - view.eye));
        // Au moins un demi-millième de la distance de part et d'autre, soit un demi-pixel : elle se voit jusqu'au bout.
        world = point + across * corner.x * max(sprite.size, 0.0006 * distance(point, view.eye));
    } else if (sprite.kind == BLAZE) {
        let turn = mat2x2f(cos(sprite.end.x), sin(sprite.end.x), -sin(sprite.end.x), cos(sprite.end.x)) * corner;
        world = sprite.start + (normalize(view.across) * turn.x - normalize(view.down) * turn.y) * sprite.size;
    } else {
        let normal = sprite.end;
        let along = normalize(cross(normal, select(vec3f(0.0, 1.0, 0.0), vec3f(1.0, 0.0, 0.0), abs(normal.y) > 0.9)));
        world = sprite.start + (along * corner.x + cross(normal, along) * corner.y) * sprite.size;
    }
    return SpriteVertex(view.clip_from_world * vec4f(world, 1.0), corner, sprite.kind, sprite.strength);
}

// La couleur sort déjà multipliée par son opacité : une lumière en a une nulle, elle s'ajoute.
@fragment
fn sprite_fragment(in: SpriteVertex) -> @location(0) vec4f {
    let from_middle = length(in.place);
    if (in.kind == STREAK) {
        let across = 1.0 - in.place.x * in.place.x;
        let along = 0.15 + 0.85 * smoothstep(-1.0, 1.0, in.place.y);
        return vec4f(vec3f(1.0, 0.72, 0.30) * across * along * in.strength * 0.8, 0.0);
    }
    if (in.kind == BLAZE) {
        let angle = atan2(in.place.y, in.place.x);
        let rays = pow(abs(cos(angle * 2.5)), 6.0) * saturate(1.0 - from_middle);
        let heart = exp(-9.0 * from_middle * from_middle) * smoothstep(1.0, 0.8, from_middle);
        let light = vec3f(1.0, 0.55, 0.16) * rays * rays + vec3f(1.0, 0.82, 0.50) * heart;
        return vec4f(light * in.strength, 0.0);
    }
    let hole = smoothstep(0.42, 0.30, from_middle);
    let soot = 0.45 * smoothstep(1.0, 0.25, from_middle);
    let opacity = max(hole * 0.95, soot) * in.strength;
    return vec4f(vec3f(0.006) * opacity, opacity);
}
