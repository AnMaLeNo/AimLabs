// Le décor : le ciel, le sol quadrillé, les murs.

// Les trois coins d'un triangle qui couvre tout l'écran.
fn screen_corner(index: u32) -> vec2f {
    return vec2f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0);
}

@vertex
fn sky_vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(screen_corner(index), 0.0, 1.0);
}

@fragment
fn sky_fragment(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    return vec4f(shown(sky(normalize(ray_at(pixel.xy))), pixel.xy), 1.0);
}

const TILE: f32 = 2.0;
const LINE: f32 = 0.03;

// Le même triangle, à la profondeur du sol. Elle est nulle à l'horizon et négative au-dessus : la carte graphique y coupe le
// triangle, et le sol va jusqu'à l'infini.
@vertex
fn ground_vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = screen_corner(index);
    return vec4f(corner, dot(view.ground_depth, vec3f(corner, 1.0)), 1.0);
}

@fragment
fn ground_fragment(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let ray = ray_at(pixel.xy);
    // De l'œil à ce point du sol. L'infini de l'horizon est ramené à mille kilomètres de profondeur : tout y est déjà fondu.
    let depth = 1.0 / max(-ray.y / view.eye.y, 1e-6);
    let way = ray.xz * depth;
    let place = (view.eye.xz + way) / TILE;
    // Le motif est moyenné sur ce que couvre le pixel : au loin il se fond en une teinte, sans moirage.
    let to_the_right = depth * (view.across.xz + way * view.across.y / view.eye.y);
    let to_the_bottom = depth * (view.down.xz + way * view.down.y / view.eye.y);
    let footprint = max(abs(to_the_right), abs(to_the_bottom)) / TILE;
    let phase = 2.0 * (abs(fract((place - 0.5 * footprint) * 0.5) - 0.5) - abs(fract((place + 0.5 * footprint) * 0.5) - 0.5));
    let tiles = phase / footprint;
    let checker = 0.5 - 0.5 * tiles.x * tiles.y;
    let covered = lines_over(place, footprint);
    let on_line = covered.x + covered.y - covered.x * covered.y;

    let tint = mix(mix(view.ground_light, view.ground_dark, checker), view.ground_lines, on_line);
    let world = vec3f(view.eye.x + way.x, 0.0, view.eye.z + way.y);
    let up = vec3f(0.0, 1.0, 0.0);
    let light = view.sun * saturate(view.toward_sun.y) * sunlit(world, up) + view.ambient_above;
    return vec4f(shown(fogged(tint * light, world), pixel.xy), 1.0);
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
