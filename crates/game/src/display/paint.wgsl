// L'écran du joueur : l'image de la partie, sans les bandes de ses dégradés, puis ce qu'on pose dessus.
//
// Tout se fait sur les octets sRGB, sans les convertir : ce qui ne change pas reste intact au bit près, et les transparences
// se mélangent comme dans un navigateur.

@group(0) @binding(0) var game: texture_2d<f32>;
@group(0) @binding(1) var letters: texture_2d<f32>;

@vertex
fn whole_screen(@builtin(vertex_index) corner: u32) -> @builtin(position) vec4<f32> {
    // Un seul triangle, deux fois plus grand que l'écran.
    return vec4(f32(corner & 1u) * 4.0 - 1.0, f32(corner >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

@fragment
fn game_pixel(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    // Entre deux niveaux, la trame allume le plus haut sur la part des pixels qu'il faut (Jimenez, « interleaved gradient
    // noise »). Une couleur qui tombe juste ne bouge pas.
    let screen = fract(52.9829189 * fract(dot(at.xy, vec2(0.06711056, 0.00583715))));
    let color = unbanded(vec2<i32>(at.xy));
    let below = floor(color);
    return vec4((below + select(vec3(0.0), vec3(1.0), color - below > vec3(screen))) / 255.0, 1.0);
}

// La couleur de ce pixel, en niveaux de 0 à 255 : entre deux niveaux, si c'est là que l'aurait mise un dégradé trop lent pour
// huit bits, dont on ne voit que les marches. C'est la moyenne de deux voisins opposés, s'ils ne s'écartent de lui que d'un
// niveau ; un aplat, un bord ou un détail ne changent pas.
//
// À la même distance pour tous, on verrait des marches plus petites : huit pixels côte à côte prennent chacun les leurs, dans
// huit directions, jusqu'au trente-deuxième de la hauteur. Les marches du ciel y perdent quatre cinquièmes de leur relief.
// D'autres voisins les effaceraient encore un peu mieux, mais chaque lecture coûte autant que tout le reste.
fn unbanded(pixel: vec2<i32>) -> vec3<f32> {
    let size = vec2<i32>(textureDimensions(game));
    let turn = TURNS[(pixel.x & 3) + 4 * (pixel.y & 1)];
    let way = vec2(cos(TAU * turn), sin(TAU * turn)) * turn * f32(size.y) / 32.0;
    // Au bord de l'image, ils se rapprochent ensemble : un seul des deux donnerait une autre couleur.
    let room = min(pixel, size - 1 - pixel);
    let gap = clamp(vec2<i32>(round(way)), -room, room);
    let here = levels(pixel);
    let one = levels(pixel + gap);
    let other = levels(pixel - gap);
    let gradual = max(abs(one - here), abs(other - here)) <= vec3(1.0);
    return select(here, (one + other) / 2.0, gradual);
}

const TAU = 6.2831853;
// Leur direction, en tours, et leur distance, en part de la plus grande.
const TURNS = array(0.0625, 0.5625, 0.1875, 0.6875, 0.8125, 0.3125, 0.9375, 0.4375);

fn levels(pixel: vec2<i32>) -> vec3<f32> {
    return round(textureLoad(game, pixel, 0).rgb * 255.0);
}

struct Shape {
    @location(0) frame: vec4<f32>,
    @location(1) place: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) halo: vec4<f32>,
    @location(4) kind: u32,
    @location(5) half_width: f32,
    @location(6) halo_width: f32,
}

struct Piece {
    @builtin(position) at: vec4<f32>,
    @location(0) @interpolate(flat) place: vec4<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) halo: vec4<f32>,
    @location(3) @interpolate(flat) kind: u32,
    @location(4) @interpolate(flat) widths: vec2<f32>,
    // Le pixel de la lettre, dans l'image des lettres.
    @location(5) letter: vec2<f32>,
}

@vertex
fn shape_corner(@builtin(vertex_index) corner: u32, shape: Shape) -> Piece {
    let inside = vec2(f32(corner & 1u), f32(corner >> 1u)) * shape.frame.zw;
    let screen = vec2<f32>(textureDimensions(game));
    let at = (shape.frame.xy + inside) / screen;
    var piece: Piece;
    piece.at = vec4(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0);
    piece.place = shape.place;
    piece.color = shape.color;
    piece.halo = shape.halo;
    piece.kind = shape.kind;
    piece.widths = vec2(shape.half_width, shape.halo_width);
    piece.letter = shape.place.xy + inside;
    return piece;
}

const LETTER = 0u;
const STROKE = 1u;

// Distance au bord d'un trait aux bouts carrés : négative dedans.
fn to_stroke(at: vec2<f32>, ends: vec4<f32>, half_width: f32) -> f32 {
    let middle = (ends.xy + ends.zw) / 2.0;
    let along = ends.zw - ends.xy;
    let extent = max(length(along), 1e-3);
    let way = along / extent;
    let from_middle = at - middle;
    let beyond = abs(vec2(dot(from_middle, way), dot(from_middle, vec2(-way.y, way.x)))) - vec2(extent / 2.0, half_width);
    return length(max(beyond, vec2(0.0))) + min(max(beyond.x, beyond.y), 0.0);
}

fn over(top: vec4<f32>, bottom: vec4<f32>) -> vec4<f32> {
    return top + bottom * (1.0 - top.a);
}

// Des couleurs déjà multipliées par leur opacité.
fn inked(color: vec4<f32>, ink: f32) -> vec4<f32> {
    return vec4(color.rgb, 1.0) * color.a * ink;
}

@fragment
fn shape_pixel(piece: Piece) -> @location(0) vec4<f32> {
    if (piece.kind == LETTER) {
        return inked(piece.color, textureLoad(letters, vec2<u32>(piece.letter), 0).r);
    }
    var gap: f32;
    if (piece.kind == STROKE) {
        gap = to_stroke(piece.at.xy, piece.place, piece.widths.x);
    } else {
        gap = abs(length(piece.at.xy - piece.place.xy) - piece.place.z) - piece.widths.x;
    }
    let body = inked(piece.color, clamp(0.5 - gap, 0.0, 1.0));
    let halo = inked(piece.halo, clamp(0.5 + piece.widths.y - gap, 0.0, 1.0));
    return over(body, halo);
}
