// Les personnages, les bras et les armes : des triangles portés par des os, et de quoi leur surface est faite.

struct Material {
    tint: vec3f,
    opacity: f32,
    glow: vec3f,
    metallic: f32,
    roughness: f32,
}

@group(2) @binding(0) var<uniform> material: Material;
@group(2) @binding(1) var material_sampler: sampler;
// La couleur ; en alpha, la transparence d'un calque, ou l'occlusion d'une surface pleine.
@group(2) @binding(2) var color_map: texture_2d<f32>;
// La normale en x et y, la rugosité, le métal.
@group(2) @binding(3) var relief_map: texture_2d<f32>;
@group(2) @binding(4) var glow_map: texture_2d<f32>;

struct Vertex {
    @location(0) position: vec3f,
    @location(1) zone: u32,
    @location(2) bones: vec4u,
    @location(3) weights: vec4f,
    @location(4) normal: vec4f,
    // Le sens du relief en x ; en w, celui de y.
    @location(5) tangent: vec4f,
    // Le relief se lit avec les premières coordonnées, la couleur avec les secondes : seuls les motifs les distinguent.
    @location(6) uv: vec4f,
    @builtin(instance_index) instance: u32,
}

struct Fragment {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) tangent: vec4f,
    @location(3) uv: vec4f,
    @location(4) @interpolate(flat) flash: f32,
}

fn placed(vertex: Vertex) -> Fragment {
    let instance = instances[vertex.instance];
    let bones = carried(instance.first_joint, vertex.bones, vertex.weights);
    var out: Fragment;
    out.world = place(instance.placement, vec4f(place(bones, vec4f(vertex.position, 1.0)), 1.0));
    out.normal = place(instance.placement, vec4f(place(bones, vec4f(vertex.normal.xyz, 0.0)), 0.0));
    out.tangent = vec4f(place(instance.placement, vec4f(place(bones, vec4f(vertex.tangent.xyz, 0.0)), 0.0)), vertex.tangent.w);
    out.uv = vertex.uv;
    out.flash = instance.flash;
    return out;
}

@vertex
fn world_vertex(vertex: Vertex) -> Fragment {
    var out = placed(vertex);
    out.clip = view.clip_from_world * vec4f(out.world, 1.0);
    return out;
}

@vertex
fn hands_vertex(vertex: Vertex) -> Fragment {
    var out = placed(vertex);
    out.clip = view.clip_from_hands * vec4f(out.world, 1.0);
    return out;
}

// Ce que la surface renvoie des alentours dans cette direction : plus elle est rugueuse, plus le reflet est flou. Le ciel
// blanchit du côté du soleil, et le reflet perd presque toute sa teinte : au bleu du ciel, l'or serait vert.
fn reflected(direction: vec3f, roughness: f32) -> vec3f {
    let above = smoothstep(-0.05 - roughness, 0.05 + roughness, direction.y);
    let sunward = 0.5 + 0.5 * dot(direction, view.toward_sun);
    let haze = 0.3 * view.sun * pow(sunward, 3.0);
    let blurred = mix(view.ambient_below, haze + 0.5 * mix(sky(direction), view.ambient_above, max(roughness, 0.4)), above);
    // Poli, c'est un miroir : le sol y est sombre, l'horizon clair, et le soleil y fait une tache.
    let ground = 0.5 * (view.ground_light + view.ground_dark) * (view.sun * view.toward_sun.y + view.ambient_above);
    let sharp = mix(ground, 1.2 * sky(direction) + view.sun * pow(sunward, 24.0), above);
    let around = mix(sharp, blurred, smoothstep(0.1, 0.35, roughness));
    return mix(vec3f(dot(around, vec3f(0.2126, 0.7152, 0.0722))), around, 0.1);
}

// Ce que renvoie une surface vue de face, puis de biais (Karis, « Physically Based Shading on Mobile »).
fn mirror(f0: vec3f, roughness: f32, facing: f32) -> vec3f {
    let r = roughness * vec4f(-1.0, -0.0275, -0.572, 0.022) + vec4f(1.0, 0.0425, 1.04, -0.04);
    let a = min(r.x * r.x, exp2(-9.28 * facing)) * r.x + r.y;
    return f0 * (-1.04 * a + r.z) + (1.04 * a + r.w);
}

// Le reflet du soleil : distribution GGX, ombrage de Smith, Fresnel de Schlick.
fn sun_glint(f0: vec3f, roughness: f32, normal: vec3f, to_eye: vec3f, facing: f32, to_sun: f32) -> vec3f {
    let half_way = normalize(to_eye + view.toward_sun);
    let n_h = saturate(dot(normal, half_way));
    let v_h = saturate(dot(to_eye, half_way));
    let a = roughness * roughness;
    let spread = (n_h * n_h) * (a * a - 1.0) + 1.0;
    let concentration = a * a / (spread * spread);
    let shading = 0.5 / mix(2.0 * to_sun * facing, to_sun + facing, a);
    return (f0 + (1.0 - f0) * pow(1.0 - v_h, 5.0)) * concentration * shading;
}

struct Surface {
    color: vec3f,
    metallic: f32,
    roughness: f32,
    occlusion: f32,
    normal: vec3f,
}

// `matte` : la part de couleur propre, laissée à celui qui mélange ; `shine` : les reflets, qui ne sont pas transparents.
struct Lit {
    matte: vec3f,
    shine: vec3f,
}

fn lit(surface: Surface, world: vec3f, smooth_normal: vec3f) -> Lit {
    let to_eye = normalize(view.eye - world);
    let facing = max(abs(dot(surface.normal, to_eye)), 1e-3);
    let to_sun = saturate(dot(surface.normal, view.toward_sun));
    let f0 = mix(vec3f(0.04), surface.color, surface.metallic);
    let own = surface.color * (1.0 - surface.metallic);
    let sun = view.sun * to_sun * sunlit(world, smooth_normal);
    let matte = own * (sun + ambient(surface.normal) * surface.occlusion);
    let glint = sun_glint(f0, surface.roughness, surface.normal, to_eye, facing, to_sun);
    let mirrored = reflected(reflect(-to_eye, surface.normal), surface.roughness);
    let shine = sun * glint + mirrored * mirror(f0, surface.roughness, facing) * surface.occlusion;
    return Lit(matte, shine);
}

fn surface_at(in: Fragment, front: bool, color: vec4f, occlusion: f32) -> Surface {
    let relief = textureSample(relief_map, material_sampler, in.uv.xy);
    let side = select(-1.0, 1.0, front);
    let normal = normalize(in.normal) * side;
    let tangent = normalize(in.tangent.xyz - normal * dot(normal, in.tangent.xyz));
    let across = cross(normal, tangent) * in.tangent.w * side;
    let slope = relief.xy * 2.0 - 1.0;
    let steep = sqrt(max(1.0 - dot(slope, slope), 0.0));
    return Surface(
        color.rgb * material.tint,
        relief.w * material.metallic,
        clamp(relief.z * material.roughness, 0.09, 1.0),
        occlusion,
        normalize(tangent * slope.x + across * slope.y + normal * steep),
    );
}

const HIT_COLOR = vec3f(1.0, 0.02, 0.01);

@fragment
fn solid_fragment(in: Fragment, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    let color = textureSample(color_map, material_sampler, in.uv.zw);
    let surface = surface_at(in, front, color, color.a);
    let light = lit(surface, in.world, normalize(in.normal) * select(-1.0, 1.0, front));
    var total = light.matte + light.shine;
    if (any(material.glow > vec3f(0.0))) {
        total += material.glow * textureSample(glow_map, material_sampler, in.uv.zw).rgb;
    }
    let out = shown(fogged(total, in.world));
    return vec4f(mix(out, HIT_COLOR, in.flash), 1.0);
}

// Un calque, qui n'existe que là où sa couleur est opaque, ou une vitre : lisse, elle garde ses reflets en laissant voir
// derrière. La couleur sort déjà multipliée par son opacité.
@fragment
fn clear_fragment(in: Fragment, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    let color = textureSample(color_map, material_sampler, in.uv.zw);
    let surface = surface_at(in, front, color, 1.0);
    let light = lit(surface, in.world, normalize(in.normal) * select(-1.0, 1.0, front));
    let opaque = shown(fogged(light.matte + light.shine, in.world));
    let mirrored = shown(light.shine) * (1.0 - surface.roughness);
    let out = mix(mirrored, opaque, material.opacity) * color.a;
    let opacity = color.a * material.opacity;
    return vec4f(mix(out, HIT_COLOR * opacity, in.flash), opacity);
}
