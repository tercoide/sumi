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
    // metallic, roughness, the normal map's scale, 1 = it has a normal map
    pbr: vec4<f32>,
    // x: 1 = on the vertices' UVs (a mesh Asset's own), y: alpha below it is cut away (0: not cut)
    uv: vec4<f32>,
};
@group(1) @binding(0) var maps: texture_2d_array<f32>;
@group(1) @binding(5) var normals: texture_2d_array<f32>;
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
    @location(4) uv: vec2<f32>,
};

struct VO {
    @builtin(position) p: vec4<f32>,
    @location(0) n: vec3<f32>,
    @location(1) c: vec4<f32>,
    @location(2) w: vec3<f32>,
    @location(3) @interpolate(flat) t: u32,
    @location(4) uv: vec2<f32>,
};

@vertex
fn vs(v: VI) -> VO {
    var o: VO;
    o.p = u.vp * vec4<f32>(v.pos, 1.0);
    o.n = v.n.xyz;
    o.c = v.c;
    o.w = v.pos;
    o.t = v.t;
    o.uv = v.uv;
    return o;
}

fn place(uv: vec2<f32>, p: vec4<f32>) -> vec2<f32> {
    let q = uv * p.x;
    let c = cos(p.y);
    let s = sin(p.y);
    return vec2<f32>(c * q.x - s * q.y, s * q.x + c * q.y) + p.zw;
}

// The texture seen from the three axes, blended by the normal, or on the vertex's UVs when it is a mesh Asset's
// own (linear colour, and the map's alpha on UVs)
fn triplanar(w: vec3<f32>, n: vec3<f32>, t: u32, uv: vec2<f32>) -> vec4<f32> {
    let k = max(t, 1u) - 1u;
    let p = tex[k].place;
    var b = pow(abs(n), vec3<f32>(4.0));
    b = b / max(b.x + b.y + b.z, 1e-5);
    let x = textureSample(maps, samp, place(vec2<f32>(w.z, -w.y), p), k).rgb;
    let y = textureSample(maps, samp, place(vec2<f32>(w.x, w.z), p), k).rgb;
    let z = textureSample(maps, samp, place(vec2<f32>(w.x, -w.y), p), k).rgb;
    let m = textureSample(maps, samp, uv, k);
    let f = tex[k].factor;
    if (tex[k].uv.x > 0.5) {
        return vec4<f32>(m.rgb * f.rgb, m.a);
    }
    return vec4<f32>((x * b.x + y * b.y + z * b.z) * f.rgb, 1.0);
}

// The normal map seen from the three axes (whiteout blend), around the surface normal n
fn triplanar_normal(w: vec3<f32>, n: vec3<f32>, t: u32) -> vec3<f32> {
    let k = max(t, 1u) - 1u;
    let p = tex[k].place;
    var b = pow(abs(n), vec3<f32>(4.0));
    b = b / max(b.x + b.y + b.z, 1e-5);
    let s = tex[k].pbr.z;
    var tx = textureSample(normals, samp, place(vec2<f32>(w.z, -w.y), p), k).xyz * 2.0 - 1.0;
    var ty = textureSample(normals, samp, place(vec2<f32>(w.x, w.z), p), k).xyz * 2.0 - 1.0;
    var tz = textureSample(normals, samp, place(vec2<f32>(w.x, -w.y), p), k).xyz * 2.0 - 1.0;
    tx = vec3<f32>(tx.xy * s, tx.z);
    ty = vec3<f32>(ty.xy * s, ty.z);
    tz = vec3<f32>(tz.xy * s, tz.z);
    // each projection's tangent space laid on the world axes (v runs down the image on the walls)
    let nx = vec3<f32>(tx.xy + vec2<f32>(n.z, -n.y), abs(tx.z) * n.x);
    let ny = vec3<f32>(ty.xy + n.xz, abs(ty.z) * n.y);
    let nz = vec3<f32>(tz.xy + vec2<f32>(n.x, -n.y), abs(tz.z) * n.z);
    let wx = vec3<f32>(nx.z, -nx.y, nx.x);
    let wy = vec3<f32>(ny.x, ny.z, ny.y);
    let wz = vec3<f32>(nz.x, -nz.y, nz.z);
    return normalize(wx * b.x + wy * b.y + wz * b.z);
}

// Cook-Torrance (GGX, Smith, Schlick with F0 0.04 for dielectrics): the sun's specular
fn specular(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, base: vec3<f32>, metal: f32, rough: f32) -> vec3<f32> {
    let h = normalize(v + l);
    let a = max(rough * rough, 0.002);
    let nh = max(dot(n, h), 0.0);
    let nv = max(dot(n, v), 1e-4);
    let nl = max(dot(n, l), 0.0);
    let d = a * a / (3.14159 * pow(nh * nh * (a * a - 1.0) + 1.0, 2.0));
    let k = (rough + 1.0) * (rough + 1.0) / 8.0;
    let g = (nv / (nv * (1.0 - k) + k)) * (nl / (nl * (1.0 - k) + k));
    let f0 = mix(vec3<f32>(0.04), base, metal);
    let f = f0 + (1.0 - f0) * pow(1.0 - max(dot(h, v), 0.0), 5.0);
    return d * g * f / (4.0 * nv * max(nl, 1e-4)) * nl;
}

@fragment
fn fs_tri(i: VO) -> @location(0) vec4<f32> {
    // sampled before any branch (implicit derivatives need uniform control flow)
    let sampled = triplanar(i.w, i.n, i.t, i.uv);
    let textured = sampled.rgb;
    let geo_n = normalize(i.n + vec3<f32>(0.0, 1e-6, 0.0));
    let mapped_n = triplanar_normal(i.w, geo_n, i.t);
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
        // a cut-out (leaves): where its map is clear there is nothing
        let cut = tex[i.t - 1u].uv.y;
        if (cut > 0.0 && sampled.a < cut) {
            discard;
        }
    }
    if (u.clip.z < 0.5) {
        // winding isn't reliable: the normal turned toward the eye (as Gambas' shaders do)
        var n = geo_n;
        let to_eye = u.eye.xyz - i.w;
        let dist = length(to_eye);
        let v = to_eye / max(dist, 1e-4);
        let pbr_on = u.light.w > 0.5 && i.t > 0u;
        var pbr = vec4<f32>(0.0, 1.0, 1.0, 0.0);
        if (pbr_on) {
            pbr = tex[i.t - 1u].pbr;
            if (pbr.w > 0.5) {
                n = mapped_n;
            }
        }
        if (dot(geo_n, v) < 0.0) {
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
        // a metal's colour is its reflection, not a diffuse one
        let diffuse = c * (1.0 - pbr.x);
        var lit = diffuse * (hemi * 0.7 + vec3<f32>(1.0, 0.95, 0.86) * sun * 1.0 + vec3<f32>(0.55, 0.62, 0.75) * fill * 0.5 + vec3<f32>(head * 0.55));
        if (pbr_on) {
            // the sun's highlight, and the sky in the reflection (rougher: dimmer and more even)
            var spec = vec3<f32>(0.0);
            if (sun > 0.0) {
                spec = specular(n, v, u.light.xyz, c, pbr.x, pbr.y) * vec3<f32>(1.0, 0.95, 0.86) * (sun / max(dot(n, u.light.xyz), 1e-4));
            }
            let r = reflect(-v, n);
            let sky = mix(vec3<f32>(0.30, 0.27, 0.24), vec3<f32>(0.58, 0.64, 0.74), r.y * 0.5 + 0.5);
            let f0 = mix(vec3<f32>(0.04), c, pbr.x);
            let fres = f0 + (max(vec3<f32>(1.0 - pbr.y), f0) - f0) * pow(1.0 - max(dot(n, v), 0.0), 5.0);
            lit = lit + spec + sky * fres * (1.0 - pbr.y * 0.7);
        }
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

// The depth alone (OpenGL's occlusion): nothing where the scene's faces have nothing
@fragment
fn fs_depth(i: VO) {
    let k = max(i.t, 1u) - 1u;
    // sampled before any branch, as in fs_tri
    let a = textureSample(maps, samp, i.uv, k).a;
    if (i.w.y < u.clip.x || i.w.y > u.clip.y) {
        discard;
    }
    if (u.light.w > 0.5 && i.t > 0u && tex[k].uv.x > 0.5 && tex[k].uv.y > 0.0 && a < tex[k].uv.y) {
        discard;
    }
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

// ---- ambient occlusion: from the scene's depth, after it is drawn ----

struct AoParams {
    // P00, P11, P22, P32 of the perspective projection
    proj: vec4<f32>,
    // strength, radius (m)
    look: vec4<f32>,
};

@group(0) @binding(0) var ao_depth: texture_depth_multisampled_2d;
@group(0) @binding(1) var ao_color: texture_2d<f32>;
@group(0) @binding(2) var<uniform> ao: AoParams;
@group(0) @binding(3) var ao_raw: texture_2d<f32>;

// The depth at pixel q (on OpenGL this and ao_depth's declaration are replaced: see `gl_source`)
fn depth_at(q: vec2<i32>) -> f32 { return textureLoad(ao_depth, q, 0); }

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

// The point of the view at pixel q (eye space: x right, y up, looking down -z)
fn eye_at(q: vec2<i32>, size: vec2<f32>) -> vec3<f32> {
    let d = depth_at(q);
    let lin = ao.proj.w / (d + ao.proj.z);
    let ndc = vec2<f32>((f32(q.x) + 0.5) / size.x * 2.0 - 1.0, 1.0 - (f32(q.y) + 0.5) / size.y * 2.0);
    return vec3<f32>(ndc.x * lin / ao.proj.x, ndc.y * lin / ao.proj.y, -lin);
}

@fragment
fn fs_ao(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let q = vec2<i32>(pos.xy);
    let d = depth_at(q);
    if (ao.look.x <= 0.0 || d >= 1.0) {
        return vec4<f32>(1.0);
    }
    let dims = vec2<i32>(textureDimensions(ao_depth));
    let size = vec2<f32>(dims);
    let p = eye_at(q, size);
    // the normal from the neighbours (the nearer one each way, so edges don't bleed)
    let px = eye_at(min(q + vec2<i32>(1, 0), dims - 1), size);
    let nx = eye_at(max(q - vec2<i32>(1, 0), vec2<i32>(0)), size);
    let py = eye_at(min(q + vec2<i32>(0, 1), dims - 1), size);
    let ny = eye_at(max(q - vec2<i32>(0, 1), vec2<i32>(0)), size);
    let dx = select(p - nx, px - p, abs(px.z - p.z) < abs(p.z - nx.z));
    let dy = select(p - ny, py - p, abs(py.z - p.z) < abs(p.z - ny.z));
    var n = normalize(cross(dy, dx));
    if (dot(n, -p) < 0.0) {
        n = -n;
    }
    // samples in the hemisphere over the point, turned per pixel (interleaved gradient noise)
    // a 4 x 4 pattern, which the blur after averages away
    let noise = (f32((q.x & 3) * 4 + (q.y & 3)) + 0.5) / 16.0;
    let r = ao.look.y;
    var occ = 0.0;
    let count = 16;
    for (var k = 0; k < count; k++) {
        let fk = f32(k);
        let a = (fk + noise) * 2.39996;
        let h = (fk + 0.5) / f32(count);
        let rr = sqrt(1.0 - h * h);
        var dir = vec3<f32>(cos(a) * rr, sin(a) * rr, h);
        // to the hemisphere around n
        let t = normalize(select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(n.x) > 0.9) - n * dot(n, select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(n.x) > 0.9)));
        let b = cross(n, t);
        let scale = mix(0.15, 1.0, fract((fk + noise) * 0.618));
        let s = p + (t * dir.x + b * dir.y + n * dir.z) * r * scale;
        // where it falls on the screen, and what the view has there
        let ndc = vec2<f32>(s.x * ao.proj.x / -s.z, s.y * ao.proj.y / -s.z);
        let sq = vec2<i32>(i32((ndc.x * 0.5 + 0.5) * size.x), i32((0.5 - ndc.y * 0.5) * size.y));
        if (sq.x < 0 || sq.y < 0 || sq.x >= dims.x || sq.y >= dims.y) {
            continue;
        }
        let sd = depth_at(sq);
        if (sd >= 1.0) {
            continue;
        }
        let scene = -(ao.proj.w / (sd + ao.proj.z));
        // occluded: something nearer the eye than the sample, within the radius
        let range = smoothstep(0.0, 1.0, r / max(abs(p.z - scene), 1e-4));
        occ += select(0.0, 1.0, scene >= s.z + 0.02) * range;
    }
    return vec4<f32>(vec3<f32>(1.0 - occ / f32(count)), 1.0);
}

// The occlusion averaged over 4 x 4 pixels of about the same depth, laid on the scene
@fragment
fn fs_comp(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let q = vec2<i32>(pos.xy);
    let c = textureLoad(ao_color, q, 0);
    let d = depth_at(q);
    if (ao.look.x <= 0.0 || d >= 1.0) {
        return c;
    }
    let dims = vec2<i32>(textureDimensions(ao_raw));
    let lin = ao.proj.w / (d + ao.proj.z);
    var sum = 0.0;
    var w = 0.0;
    for (var j = -2; j < 2; j++) {
        for (var i = -2; i < 2; i++) {
            let s = clamp(q + vec2<i32>(i, j), vec2<i32>(0), dims - 1);
            let sd = depth_at(s);
            let sl = ao.proj.w / (sd + ao.proj.z);
            let k = select(0.0, 1.0, abs(sl - lin) < 0.05 * lin + 0.02);
            sum += textureLoad(ao_raw, s, 0).r * k;
            w += k;
        }
    }
    let a = select(1.0, sum / w, w > 0.0);
    return vec4<f32>(c.rgb * mix(1.0, a, ao.look.x), c.a);
}
