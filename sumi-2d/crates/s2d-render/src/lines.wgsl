// Las líneas y rellenos del dibujo. Las posiciones llegan como dos f32 cada una (el valor y lo que el f32 perdió),
// igual que el centro de la vista, así la resta conserva la precisión de un f64 lejos del origen.
// Los datos de la vista de la llamada actual (los mismos que la estructura `Uniform` de lib.rs).
struct View {
    center_hi: vec2<f32>,
    center_lo: vec2<f32>,
    // mundo → recorte (clip)
    scale: vec2<f32>,
    // 1: sobre papel, donde el blanco se dibuja negro (el GetGBColor de Gambas)
    paper: f32,
    // píxeles por mm de ancho de línea; 0: no se muestran los anchos
    px_per_mm: f32,
    // píxeles → recorte (2 / tamaño)
    pixel: vec2<f32>,
};
@group(0) @binding(0) var<uniform> view: View;

// Lo que el vértice le pasa al fragmento: la posición en pantalla y el color.
struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

// Líneas finas, rellenos y puntos: resta el centro de la vista (en dos partes, para no perder precisión) y escala.
@vertex
fn vs(@location(0) hi: vec2<f32>, @location(1) lo: vec2<f32>, @location(2) color: vec4<f32>) -> Out {
    var o: Out;
    let d = (hi - view.center_hi) + (lo - view.center_lo);
    o.pos = vec4<f32>(d * view.scale, 0.0, 1.0);
    var c = color;
    // sobre papel, el blanco puro sale negro
    if (view.paper > 0.5 && c.r > 0.99 && c.g > 0.99 && c.b > 0.99) {
        c = vec4<f32>(0.0, 0.0, 0.0, c.a);
    }
    o.color = c;
    return o;
}

// Líneas anchas (el wide.vert de Gambas): cada segmento es una instancia de dos triángulos cuyas esquinas se
// mueven de lado, en píxeles, la mitad del ancho; cada extremo se alarga otra mitad del ancho, así se cubren las
// uniones.
// Para cada uno de los 6 vértices del segmento: de qué lado va, y si está en el extremo B.
const SIDE = array<f32, 6>(1.0, -1.0, 1.0, -1.0, -1.0, 1.0);
const AT_B = array<f32, 6>(0.0, 0.0, 1.0, 0.0, 1.0, 1.0);

@vertex
fn vs_wide(@builtin(vertex_index) k: u32, @location(0) a_hi: vec2<f32>, @location(1) a_lo: vec2<f32>,
           @location(2) b_hi: vec2<f32>, @location(3) b_lo: vec2<f32>, @location(4) color: vec4<f32>,
           @location(5) width: f32) -> Out {
    var o: Out;
    let pa = ((a_hi - view.center_hi) + (a_lo - view.center_lo)) * view.scale;
    let pb = ((b_hi - view.center_hi) + (b_lo - view.center_lo)) * view.scale;
    // la dirección en píxeles
    var d = (pb - pa) / view.pixel;
    let l = length(d);
    d = select(vec2<f32>(1.0, 0.0), d / l, l > 0.0);
    // mínimo un píxel de ancho
    let hw = max(width * view.px_per_mm, 1.0) * 0.5;
    // la normal (de lado) y la prolongación del extremo
    let n = vec2<f32>(-d.y, d.x) * SIDE[k] * hw;
    let at_b = AT_B[k];
    let e = d * hw * (2.0 * at_b - 1.0);
    let p = mix(pa, pb, at_b) + (n + e) * view.pixel;
    o.pos = vec4<f32>(p, 0.0, 1.0);
    var c = color;
    // sobre papel, el blanco puro sale negro
    if (view.paper > 0.5 && c.r > 0.99 && c.g > 0.99 && c.b > 0.99) {
        c = vec4<f32>(0.0, 0.0, 0.0, c.a);
    }
    o.color = c;
    return o;
}

// El fragmento sólo pinta el color que le tocó.
@fragment
fn fs(i: Out) -> @location(0) vec4<f32> {
    return i.color;
}
