// IMAGEs: una imagen puesta sobre su cuadrilátero. Las posiciones como en lines.wgsl (dos f32 cada una, el centro
// de la vista también).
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

// El vértice lleva la posición y la coordenada de textura (uv).
struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// Coloca el vértice como en lines.wgsl y le pasa la coordenada de textura.
@vertex
fn vs(@location(0) hi: vec2<f32>, @location(1) lo: vec2<f32>, @location(2) uv: vec2<f32>) -> Out {
    var o: Out;
    let d = (hi - view.center_hi) + (lo - view.center_lo);
    o.pos = vec4<f32>(d * view.scale, 0.0, 1.0);
    o.uv = uv;
    return o;
}

// El fragmento toma el color de la imagen y lo pinta opaco.
@fragment
fn fs(i: Out) -> @location(0) vec4<f32> {
    let c = textureSample(picture, picture_sampler, i.uv);
    return vec4<f32>(c.rgb, 1.0);
}
