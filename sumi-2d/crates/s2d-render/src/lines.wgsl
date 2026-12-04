// The drawing's lines and fills. Positions come as two f32 each (the value and what f32 lost of it), and so does
// the view's center, so that the subtraction keeps the precision of f64 far from the origin.
struct View {
    center_hi: vec2<f32>,
    center_lo: vec2<f32>,
    // world → clip
    scale: vec2<f32>,
    // 1: on paper, where white is drawn black (Gambas' GetGBColor)
    paper: f32,
    // pixels per mm of line width; 0: widths are not shown
    px_per_mm: f32,
    // pixels → clip (2 / size)
    pixel: vec2<f32>,
};
@group(0) @binding(0) var<uniform> view: View;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs(@location(0) hi: vec2<f32>, @location(1) lo: vec2<f32>, @location(2) color: vec4<f32>) -> Out {
    var o: Out;
    let d = (hi - view.center_hi) + (lo - view.center_lo);
    o.pos = vec4<f32>(d * view.scale, 0.0, 1.0);
    var c = color;
    if (view.paper > 0.5 && c.r > 0.99 && c.g > 0.99 && c.b > 0.99) {
        c = vec4<f32>(0.0, 0.0, 0.0, c.a);
    }
    o.color = c;
    return o;
}

// Wide lines (Gambas' wide.vert): each segment is an instance of two triangles whose corners move sideways, in
// pixels, half the width; each end is stretched half the width too, so that joints are covered.
const SIDE = array<f32, 6>(1.0, -1.0, 1.0, -1.0, -1.0, 1.0);
const AT_B = array<f32, 6>(0.0, 0.0, 1.0, 0.0, 1.0, 1.0);

@vertex
fn vs_wide(@builtin(vertex_index) k: u32, @location(0) a_hi: vec2<f32>, @location(1) a_lo: vec2<f32>,
           @location(2) b_hi: vec2<f32>, @location(3) b_lo: vec2<f32>, @location(4) color: vec4<f32>,
           @location(5) width: f32) -> Out {
    var o: Out;
    let pa = ((a_hi - view.center_hi) + (a_lo - view.center_lo)) * view.scale;
    let pb = ((b_hi - view.center_hi) + (b_lo - view.center_lo)) * view.scale;
    // the direction in pixels
    var d = (pb - pa) / view.pixel;
    let l = length(d);
    d = select(vec2<f32>(1.0, 0.0), d / l, l > 0.0);
    let hw = max(width * view.px_per_mm, 1.0) * 0.5;
    let n = vec2<f32>(-d.y, d.x) * SIDE[k] * hw;
    let at_b = AT_B[k];
    let e = d * hw * (2.0 * at_b - 1.0);
    let p = mix(pa, pb, at_b) + (n + e) * view.pixel;
    o.pos = vec4<f32>(p, 0.0, 1.0);
    var c = color;
    if (view.paper > 0.5 && c.r > 0.99 && c.g > 0.99 && c.b > 0.99) {
        c = vec4<f32>(0.0, 0.0, 0.0, c.a);
    }
    o.color = c;
    return o;
}

@fragment
fn fs(i: Out) -> @location(0) vec4<f32> {
    return i.color;
}
