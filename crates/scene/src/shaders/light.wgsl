// Le soleil, ses ombres, le ciel, le brouillard, et le passage aux couleurs de l'écran.

@group(1) @binding(0) var shadow_map: texture_depth_2d;
@group(1) @binding(1) var shadow_sampler: sampler_comparison;

// Part du soleil qui arrive en ce point. Neuf lectures pondérées, réparties pour en valoir vingt-cinq (Castaño, « Shadow
// Mapping Summary »).
fn sunlit(world: vec3f, normal: vec3f) -> f32 {
    let grazing = 1.0 - saturate(dot(normal, view.toward_sun));
    let lifted = world + normal * view.shadow_cell * (0.6 + 1.6 * grazing);
    let place = (view.shadow_from_world * vec4f(lifted, 1.0)).xyz;
    if (any(place.xy < view.shadow_bounds.xy) || any(place.xy > view.shadow_bounds.zw)) {
        return 1.0;
    }
    let size = vec2f(textureDimensions(shadow_map));
    let cell = place.xy * size;
    let corner = floor(cell + 0.5);
    let s = cell + 0.5 - corner;
    let near = 4.0 - 3.0 * s;
    let far = 1.0 + 3.0 * s;
    let u = array(-2.0 + (3.0 - 2.0 * s.x) / near.x, (3.0 + s.x) / 7.0, 2.0 + s.x / far.x);
    let v = array(-2.0 + (3.0 - 2.0 * s.y) / near.y, (3.0 + s.y) / 7.0, 2.0 + s.y / far.y);
    let wide = array(near.x, 7.0, far.x);
    let tall = array(near.y, 7.0, far.y);
    var light = 0.0;
    for (var row = 0; row < 3; row++) {
        for (var column = 0; column < 3; column++) {
            let at = clamp((corner - 0.5 + vec2f(u[column], v[row])) / size, view.shadow_bounds.xy, view.shadow_bounds.zw);
            light += wide[column] * tall[row] * textureSampleCompareLevel(shadow_map, shadow_sampler, at, min(place.z, 1.0));
        }
    }
    return light / 144.0;
}

// Le ciel dans cette direction.
fn sky(direction: vec3f) -> vec3f {
    return mix(view.horizon, view.zenith, sqrt(saturate(direction.y)));
}

// La lumière du ciel et du sol que reçoit une surface.
fn ambient(normal: vec3f) -> vec3f {
    return mix(view.ambient_below, view.ambient_above, 0.5 + 0.5 * normal.y);
}

fn fogged(color: vec3f, world: vec3f) -> vec3f {
    return mix(view.horizon, color, exp(-view.fog * distance(world, view.eye)));
}

// De la lumière à la couleur de l'écran, par la courbe ACES ajustée par Stephen Hill (à l'exposition 0,6, une lumière de 1 y
// entre telle quelle, comme dans three.js), puis un grain d'un demi-niveau qui efface les bandes des dégradés.
fn shown(light: vec3f, pixel: vec2f) -> vec3f {
    let exposed = mat3x3f(
        0.59719, 0.07600, 0.02840,
        0.35458, 0.90834, 0.13383,
        0.04823, 0.01566, 0.83777,
    ) * (light * view.exposure / 0.6);
    let curved = (exposed * (exposed + 0.0245786) - 0.000090537) / (exposed * (0.983729 * exposed + 0.4329510) + 0.238081);
    let color = saturate(mat3x3f(
        1.60475, -0.10208, -0.00327,
        -0.53108, 1.10813, -0.07276,
        -0.07367, -0.00605, 1.07602,
    ) * curved);
    let grain = fract(52.9829189 * fract(dot(pixel, vec2f(0.06711056, 0.00583715)))) - 0.5;
    return color + grain / 255.0 * 2.0 * sqrt(color);
}
