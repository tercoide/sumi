// Lines of the drawing: positions relative to the drawing's origin, in drawing units.
struct View {
    // world → clip: (p - center) * scale
    center: vec2<f32>,
    scale: vec2<f32>,
};
@group(0) @binding(0) var<uniform> view: View;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs(@location(0) p: vec2<f32>, @location(1) color: vec4<f32>) -> Out {
    var o: Out;
    o.pos = vec4<f32>((p - view.center) * view.scale, 0.0, 1.0);
    o.color = color;
    return o;
}

@fragment
fn fs(i: Out) -> @location(0) vec4<f32> {
    return i.color;
}
