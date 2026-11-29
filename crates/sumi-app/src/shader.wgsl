// sumi-designer's 3D view: lit triangles with their colour, and edge lines. Plans clip at heights.

struct U {
    vp: mat4x4<f32>,
    // xyz: towards the light (world); w: 1 = textured faces show their texture
    light: vec4<f32>,
    // x, y: the heights drawn (plans: base and cut); z: 1 = unlit (plans); w: alpha of the faces (X-ray)
    clip: vec4<f32>,
    // rgb mixed in by a: selection and hover
    tint: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: U;

// Textures (Gambas' triplanar placement): one layer each, with its params
struct TexParams {
    // 1 / tile size, rotation, offset u, v
    place: vec4<f32>,
    // linear RGBA
    factor: vec4<f32>,
};
@group(1) @binding(0) var maps: texture_2d_array<f32>;
@group(1) @binding(1) var samp: sampler;
@group(1) @binding(2) var<uniform> tex: array<TexParams, 128>;

struct VI {
    @location(0) pos: vec3<f32>,
    @location(1) n: vec4<f32>,
    @location(2) c: vec4<f32>,
    @location(3) t: u32,
};

struct VO {
    @builtin(position) p: vec4<f32>,
    @location(0) n: vec3<f32>,
    @location(1) c: vec4<f32>,
    @location(2) w: vec3<f32>,
    @location(3) @interpolate(flat) t: u32,
};

@vertex
fn vs(v: VI) -> VO {
    var o: VO;
    o.p = u.vp * vec4<f32>(v.pos, 1.0);
    o.n = v.n.xyz;
    o.c = v.c;
    o.w = v.pos;
    o.t = v.t;
    return o;
}

fn place(uv: vec2<f32>, p: vec4<f32>) -> vec2<f32> {
    let q = uv * p.x;
    let c = cos(p.y);
    let s = sin(p.y);
    return vec2<f32>(c * q.x - s * q.y, s * q.x + c * q.y) + p.zw;
}

// The texture seen from the three axes, blended by the normal (linear colour)
fn triplanar(w: vec3<f32>, n: vec3<f32>, t: u32) -> vec3<f32> {
    let k = max(t, 1u) - 1u;
    let p = tex[k].place;
    var b = pow(abs(n), vec3<f32>(4.0));
    b = b / max(b.x + b.y + b.z, 1e-5);
    let x = textureSample(maps, samp, place(vec2<f32>(w.z, -w.y), p), k).rgb;
    let y = textureSample(maps, samp, place(vec2<f32>(w.x, w.z), p), k).rgb;
    let z = textureSample(maps, samp, place(vec2<f32>(w.x, -w.y), p), k).rgb;
    return (x * b.x + y * b.y + z * b.z) * tex[k].factor.rgb;
}

@fragment
fn fs_tri(i: VO) -> @location(0) vec4<f32> {
    // sampled before any branch (implicit derivatives need uniform control flow)
    let textured = triplanar(i.w, i.n, i.t);
    if (i.w.y < u.clip.x || i.w.y > u.clip.y) {
        discard;
    }
    // hidden lines: the faces in the background colour (in the tint)
    if (u.light.w > 1.5 && u.light.w < 2.5) {
        return vec4<f32>(u.tint.rgb, 1.0);
    }
    // colours are sRGB: light in linear and write sRGB back
    var c = pow(i.c.rgb, vec3<f32>(2.2));
    if (u.light.w > 0.5 && i.t > 0u) {
        c = textured;
    }
    if (u.clip.z < 0.5) {
        // winding isn't reliable: light both sides (as Gambas' shaders do)
        let n = normalize(i.n + vec3<f32>(0.0, 1e-6, 0.0));
        let d = abs(dot(n, u.light.xyz));
        let sky = 0.5 + 0.5 * abs(n.y);
        c = c * (0.30 + 0.18 * sky + 0.55 * d);
    }
    c = mix(c, pow(u.tint.rgb, vec3<f32>(2.2)), u.tint.a);
    return vec4<f32>(pow(c, vec3<f32>(1.0 / 2.2)), u.clip.w);
}

@fragment
fn fs_line(i: VO) -> @location(0) vec4<f32> {
    if (i.w.y < u.clip.x || i.w.y > u.clip.y) {
        discard;
    }
    var c = i.c.rgb;
    // on the dark view without faces, dark edges become light (Gambas' wireframe and hidden lines)
    if (u.light.w > 1.5 && dot(c, vec3<f32>(0.3, 0.59, 0.11)) < 0.35 && max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b)) < 0.15) {
        c = vec3<f32>(0.88, 0.88, 0.88);
    }
    // see-through (X-ray, the rest around an installation): the edges fade with the faces
    let a = select(1.0, min(1.0, u.clip.w * 2.2), u.clip.w < 0.99);
    return vec4<f32>(mix(c, u.tint.rgb, u.tint.a), a);
}
