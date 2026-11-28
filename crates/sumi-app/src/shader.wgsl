// sumi-designer's 3D view: lit triangles with their colour, and edge lines. Plans clip at heights.

struct U {
    vp: mat4x4<f32>,
    // xyz: towards the light (world)
    light: vec4<f32>,
    // x, y: the heights drawn (plans: base and cut); z: 1 = unlit (plans); w: alpha of the faces (X-ray)
    clip: vec4<f32>,
    // rgb mixed in by a: selection and hover
    tint: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: U;

struct VI {
    @location(0) pos: vec3<f32>,
    @location(1) n: vec4<f32>,
    @location(2) c: vec4<f32>,
};

struct VO {
    @builtin(position) p: vec4<f32>,
    @location(0) n: vec3<f32>,
    @location(1) c: vec4<f32>,
    @location(2) y: f32,
};

@vertex
fn vs(v: VI) -> VO {
    var o: VO;
    o.p = u.vp * vec4<f32>(v.pos, 1.0);
    o.n = v.n.xyz;
    o.c = v.c;
    o.y = v.pos.y;
    return o;
}

@fragment
fn fs_tri(i: VO) -> @location(0) vec4<f32> {
    if (i.y < u.clip.x || i.y > u.clip.y) {
        discard;
    }
    // colours are sRGB: light in linear and write sRGB back
    var c = pow(i.c.rgb, vec3<f32>(2.2));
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
    if (i.y < u.clip.x || i.y > u.clip.y) {
        discard;
    }
    return vec4<f32>(mix(i.c.rgb, u.tint.rgb, u.tint.a), 1.0);
}
