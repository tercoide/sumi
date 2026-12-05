// IMAGEs: a picture laid on its quad. Positions as in lines.wgsl (two f32 each, the view's center too).
struct View {
    center_hi: vec2<f32>,
    center_lo: vec2<f32>,
    scale: vec2<f32>,
    paper: f32,
    px_per_mm: f32,
    pixel: vec2<f32>,
};
@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var picture_sampler: sampler;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@location(0) hi: vec2<f32>, @location(1) lo: vec2<f32>, @location(2) uv: vec2<f32>) -> Out {
    var o: Out;
    let d = (hi - view.center_hi) + (lo - view.center_lo);
    o.pos = vec4<f32>(d * view.scale, 0.0, 1.0);
    o.uv = uv;
    return o;
}

@fragment
fn fs(i: Out) -> @location(0) vec4<f32> {
    let c = textureSample(picture, picture_sampler, i.uv);
    return vec4<f32>(c.rgb, 1.0);
}
