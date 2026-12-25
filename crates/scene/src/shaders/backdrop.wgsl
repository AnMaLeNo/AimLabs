// Le décor : le ciel, le sol quadrillé, les murs.

struct SkyVertex {
    @builtin(position) clip: vec4f,
    @location(0) ray: vec3f,
}

// Un triangle qui couvre toute l'image, au plus loin.
@vertex
fn sky_vertex(@builtin(vertex_index) index: u32) -> SkyVertex {
    let corner = vec2f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0);
    return SkyVertex(vec4f(corner, 0.0, 1.0), view.forward + corner.x * view.right + corner.y * view.up);
}

@fragment
fn sky_fragment(in: SkyVertex) -> @location(0) vec4f {
    return vec4f(shown(sky(normalize(in.ray)), in.clip.xy), 1.0);
}

struct GroundVertex {
    @builtin(position) clip: vec4f,
    // Du pied de l'œil à ce point du sol : près de l'œil, les nombres restent petits, donc précis.
    @location(0) way: vec2f,
}

const GROUND_REACH: f32 = 4000.0;
const TILE: f32 = 2.0;
const LINE: f32 = 0.03;

@vertex
fn ground_vertex(@builtin(vertex_index) index: u32) -> GroundVertex {
    let way = (vec2f(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0) * GROUND_REACH;
    let world = vec3f(view.eye.x + way.x, 0.0, view.eye.z + way.y);
    return GroundVertex(view.clip_from_world * vec4f(world, 1.0), way);
}

@fragment
fn ground_fragment(in: GroundVertex) -> @location(0) vec4f {
    let place = (view.eye.xz + in.way) / TILE;
    // Le motif est moyenné sur ce que couvre le pixel : au loin il se fond en une teinte, sans moirage.
    let footprint = max(abs(dpdx(place)), abs(dpdy(place))) + 1e-4;
    let phase = 2.0 * (abs(fract((place - 0.5 * footprint) * 0.5) - 0.5) - abs(fract((place + 0.5 * footprint) * 0.5) - 0.5));
    let tiles = phase / footprint;
    let checker = 0.5 - 0.5 * tiles.x * tiles.y;
    let covered = lines_over(place, footprint);
    let on_line = covered.x + covered.y - covered.x * covered.y;

    let tint = mix(mix(view.ground_light, view.ground_dark, checker), view.ground_lines, on_line);
    let world = vec3f(view.eye.x + in.way.x, 0.0, view.eye.z + in.way.y);
    let up = vec3f(0.0, 1.0, 0.0);
    let light = view.sun * saturate(view.toward_sun.y) * sunlit(world, up) + view.ambient_above;
    return vec4f(shown(fogged(tint * light, world), in.clip.xy), 1.0);
}

// Part d'un pixel centré ici, large de `footprint`, que couvrent les lignes posées sur les entiers.
fn lines_over(place: vec2f, footprint: vec2f) -> vec2f {
    let thickness = vec2f(LINE / TILE);
    let start = place + 0.5 * (thickness - footprint);
    let end = place + 0.5 * (thickness + footprint);
    return ((floor(end) - floor(start)) * thickness + min(fract(end), thickness) - min(fract(start), thickness)) / footprint;
}

struct WallVertex {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) @interpolate(flat) normal: vec3f,
}

// Un sommet d'un cube d'un mètre, sans tampon : six faces de deux triangles.
fn wall_at(index: u32, wall: u32) -> WallVertex {
    let face = index / 6u;
    let axis = face / 2u;
    let side = f32(face % 2u) * 2.0 - 1.0;
    let corner = vec2f(f32((0x1au >> (index % 6u)) & 1u), f32((0x34u >> (index % 6u)) & 1u)) - 0.5;
    var normal = vec3f(0.0);
    normal[axis] = side;
    var point = normal * 0.5;
    point[(axis + 1u) % 3u] = corner.x;
    point[(axis + 2u) % 3u] = corner.y;
    let world = place(instances[wall].placement, vec4f(point, 1.0));
    return WallVertex(view.clip_from_world * vec4f(world, 1.0), world, normal);
}

@vertex
fn wall_vertex(@builtin(vertex_index) index: u32, @builtin(instance_index) wall: u32) -> WallVertex {
    return wall_at(index, wall);
}

@fragment
fn wall_fragment(in: WallVertex) -> @location(0) vec4f {
    let facing = saturate(dot(in.normal, view.toward_sun));
    let light = view.sun * facing * sunlit(in.world, in.normal) + ambient(in.normal);
    return vec4f(shown(fogged(view.walls * light, in.world), in.clip.xy), 1.0);
}
