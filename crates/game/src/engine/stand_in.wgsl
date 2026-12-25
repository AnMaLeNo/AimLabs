// PROVISOIRE : un décor de fortune en attendant `aimlabs-scene`.
struct View { eye: vec4<f32>, right: vec4<f32>, up: vec4<f32>, ahead: vec4<f32>, size: vec4<f32>, count: vec4<u32> }
struct Body { feet: vec4<f32>, look: vec4<f32> }
@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> bodies: array<Body, 64>;

@vertex fn all(@builtin(vertex_index) c: u32) -> @builtin(position) vec4<f32> {
    return vec4(f32(c & 1u) * 4.0 - 1.0, f32(c >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}
fn box(o: vec3<f32>, d: vec3<f32>, c: vec3<f32>, h: vec3<f32>) -> f32 {
    let a = (c - sign(d) * h - o) / d; let b = (c + sign(d) * h - o) / d;
    let n = max(a.x, max(a.y, a.z)); let f = min(b.x, min(b.y, b.z));
    return select(1e9, n, n > 0.0 && n < f);
}
fn ball(o: vec3<f32>, d: vec3<f32>, c: vec3<f32>, r: f32) -> f32 {
    let q = o - c; let b = dot(q, d); let k = b * b - dot(q, q) + r * r;
    return select(1e9, -b - sqrt(max(k, 0.0)), k > 0.0 && b < 0.0);
}
fn hash(p: vec3<f32>) -> f32 { return fract(sin(dot(floor(p * 40.0), vec3(12.9, 78.2, 37.7))) * 43758.5); }
@fragment fn paint(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let p = (at.xy - view.size.xy / 2.0) / view.size.z;
    let d = normalize(view.ahead.xyz + view.right.xyz * p.x - view.up.xyz * p.y);
    let o = view.eye.xyz;
    var color = mix(vec3(0.24, 0.34, 0.55), vec3(0.05, 0.10, 0.32), clamp(d.y * 1.6, 0.0, 1.0));
    var near = 1e8;
    if (d.y < 0.0) {
        near = -o.y / d.y; let g = o + d * near; let l = abs(fract(g.xz) - 0.5);
        let line = max(l.x, l.y) > 0.485;
        color = mix(select(vec3(0.06, 0.065, 0.07), vec3(0.16, 0.17, 0.19), line), vec3(0.24, 0.34, 0.55), 1.0 - exp(-near * 0.02));
    }
    for (var i = 0u; i < view.count.x; i++) {
        let b = bodies[i];
        if (b.look.w > 0.5) {
            let t = box(o, d, b.feet.xyz, b.look.xyz);
            if (t < near) { near = t; color = vec3(0.05, 0.08, 0.14); }
            continue;
        }
        let t1 = box(o, d, b.feet.xyz + vec3(0.0, 0.72, 0.0), vec3(0.24, 0.72, 0.15));
        let t2 = ball(o, d, b.feet.xyz + vec3(0.0, 1.62, 0.0), 0.17);
        let t = min(t1, t2);
        if (t < near) {
            near = t; let g = o + d * t; let n = hash(g);
            color = select(vec3(0.02, 0.10, 0.12), vec3(0.45, 0.25, 0.15), t2 < t1) * (0.3 + 1.2 * n) + b.look.x * vec3(0.6, 0.0, 0.0);
        }
    }
    return vec4(color, 1.0);
}
