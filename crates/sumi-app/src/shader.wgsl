// sumi-designer's 3D view: lit triangles with their colour, and edge lines. Plans clip at heights.

struct U {
    vp: mat4x4<f32>,
    // xyz: towards the light (world); w: 1 = textured faces show their texture
    light: vec4<f32>,
    // x, y: the heights drawn (plans: base and cut); z: 1 = unlit (plans); w: alpha of the faces (X-ray)
    clip: vec4<f32>,
    // rgb mixed in by a: selection and hover
    tint: vec4<f32>,
    // xyz the eye, w the light it carries (inside views)
    eye: vec4<f32>,
    // x the haze's density, y 1 = the sun's shadows
    look: vec4<f32>,
    // the sun's view-projection (its shadow map)
    shadow_vp: mat4x4<f32>,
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
@group(1) @binding(3) var shadow_map: texture_depth_2d;
@group(1) @binding(4) var shadow_samp: sampler_comparison;

// The shadow map's pass: depth only, from the sun
@vertex
fn vs_shadow(v: VI) -> @builtin(position) vec4<f32> {
    return u.vp * vec4<f32>(v.pos, 1.0);
}

// How much of the sun reaches w: 1 lit, 0 in shadow (3 x 3 filtered)
fn sunlit(w: vec3<f32>, n: vec3<f32>) -> f32 {
    let p = u.shadow_vp * vec4<f32>(w + n * 0.02, 1.0);
    let q = p.xyz / p.w;
    let uv = vec2<f32>(q.x * 0.5 + 0.5, 0.5 - q.y * 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || q.z > 1.0) {
        return 1.0;
    }
    let texel = 1.0 / 4096.0;
    var s = 0.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            s += textureSampleCompareLevel(shadow_map, shadow_samp, uv + vec2<f32>(f32(dx), f32(dy)) * texel, q.z);
        }
    }
    return s / 9.0;
}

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
        // winding isn't reliable: the normal turned toward the eye (as Gambas' shaders do)
        var n = normalize(i.n + vec3<f32>(0.0, 1e-6, 0.0));
        let to_eye = u.eye.xyz - i.w;
        let dist = length(to_eye);
        let v = to_eye / max(dist, 1e-4);
        if (dot(n, v) < 0.0) {
            n = -n;
        }
        // the sun, fixed in the world (from the north-west, ~50 degrees up)
        var sun = max(dot(n, u.light.xyz), 0.0);
        if (u.look.y > 0.5 && sun > 0.0) {
            sun = sun * sunlit(i.w, n);
        }
        // the sky and the ground: bluish from above, warm from below
        let hemi = mix(vec3<f32>(0.30, 0.27, 0.24), vec3<f32>(0.58, 0.64, 0.74), n.y * 0.5 + 0.5);
        // a weaker, cooler fill from the other side (south-east, low): faces in the shade still read as planes
        let fill = max(dot(n, normalize(vec3<f32>(0.55, 0.3, 0.78))), 0.0);
        // a soft light from the eye, so rooms seen from inside aren't dark
        let head = max(dot(n, v), 0.0) * u.eye.w;
        var lit = c * (hemi * 0.7 + vec3<f32>(1.0, 0.95, 0.86) * sun * 1.0 + vec3<f32>(0.55, 0.62, 0.75) * fill * 0.5 + vec3<f32>(head * 0.55));
        // filmic (ACES fitted): bright faces keep their colour instead of burning white
        lit = clamp((lit * (2.51 * lit + 0.03)) / (lit * (2.43 * lit + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
        // the haze of distance on big projects
        let haze = 1.0 - exp(-dist * u.look.x);
        c = mix(lit, vec3<f32>(0.0, 0.0, 0.0), haze * 0.6);
    }
    c = mix(c, pow(u.tint.rgb, vec3<f32>(2.2)), u.tint.a);
    // the face's own transparency (glass) times the view's (X-ray, see-through)
    return vec4<f32>(pow(c, vec3<f32>(1.0 / 2.2)), u.clip.w * i.c.a);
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
