// L'image du programme de visée : un rectangle de l'écran, réduit s'il le faut, en trois octets par pixel, sans trou.
//
// Rangés ainsi, les octets lus par le processeur sont déjà ceux que le pont envoie. Quatre pixels font douze octets, donc
// trois mots : chaque appel s'en charge d'un groupe.

struct Cut {
    // Coin supérieur gauche et taille du rectangle, en pixels de l'écran.
    origin: vec2<u32>,
    region: vec2<u32>,
    // Taille de l'image à livrer.
    image: vec2<u32>,
}

@group(0) @binding(0) var<uniform> cut: Cut;
// La même texture deux fois : ses octets tels quels, et la lumière qu'ils représentent.
@group(0) @binding(1) var bytes: texture_2d<f32>;
@group(0) @binding(2) var light: texture_2d<f32>;
@group(0) @binding(3) var<storage, read_write> packed: array<u32>;

const GROUP = 64u;
// Une dimension d'appel ne dépasse pas 65 535 groupes : au-delà, on passe à la ligne.
const ROW = 1024u;

// La moyenne de la lumière sur la surface que couvre ce pixel : ce qu'un écran moins fin aurait montré. Les bords du
// carré de pixels couverts comptent pour leur part, au pixel près en nombres entiers.
fn averaged(at: vec2<u32>) -> vec3<f32> {
    // En unités où un pixel de l'écran mesure `cut.image` et un pixel livré `cut.region`.
    let start = at * cut.region;
    let end = start + cut.region;
    var sum = vec3(0.0);
    for (var y = start.y / cut.image.y; y * cut.image.y < end.y; y++) {
        let height = min(end.y, (y + 1u) * cut.image.y) - max(start.y, y * cut.image.y);
        for (var x = start.x / cut.image.x; x * cut.image.x < end.x; x++) {
            let width = min(end.x, (x + 1u) * cut.image.x) - max(start.x, x * cut.image.x);
            sum += textureLoad(light, cut.origin + vec2(x, y), 0).rgb * f32(width * height);
        }
    }
    let mean = sum / f32(cut.region.x * cut.region.y);
    return select(1.055 * pow(mean, vec3(1.0 / 2.4)) - 0.055, mean * 12.92, mean <= vec3(0.0031308));
}

// Le pixel numéro `index`, en octets.
fn pixel(index: u32) -> vec3<u32> {
    if (index >= cut.image.x * cut.image.y) {
        return vec3(0u);
    }
    let at = vec2(index % cut.image.x, index / cut.image.x);
    var color: vec3<f32>;
    if (all(cut.image == cut.region)) {
        color = textureLoad(bytes, cut.origin + at, 0).rgb;
    } else {
        color = averaged(at);
    }
    return vec3<u32>(round(saturate(color) * 255.0));
}

@compute @workgroup_size(GROUP)
fn pack(@builtin(global_invocation_id) id: vec3<u32>) {
    let four = id.y * ROW * GROUP + id.x;
    if (four * 4u >= cut.image.x * cut.image.y) {
        return;
    }
    let a = pixel(four * 4u);
    let b = pixel(four * 4u + 1u);
    let c = pixel(four * 4u + 2u);
    let d = pixel(four * 4u + 3u);
    packed[four * 3u] = a.r | (a.g << 8u) | (a.b << 16u) | (b.r << 24u);
    packed[four * 3u + 1u] = b.g | (b.b << 8u) | (c.r << 16u) | (c.g << 24u);
    packed[four * 3u + 2u] = c.b | (d.r << 8u) | (d.g << 16u) | (d.b << 24u);
}
