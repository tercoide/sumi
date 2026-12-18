// La vista 3D de sumi-designer: triángulos iluminados con su color, y líneas de aristas. Las plantas recortan por alturas.

struct U {
    vp: mat4x4<f32>,
    // xyz: hacia la luz (mundo); w: 1 = las caras con textura muestran su textura
    light: vec4<f32>,
    // x, y: las alturas dibujadas (plantas: base y corte); z: 1 = sin luz (plantas); w: alfa de las caras (Rayos X)
    clip: vec4<f32>,
    // rgb mezclado por a: selección y resaltado
    tint: vec4<f32>,
    // xyz el ojo, w la luz que lleva (vistas interiores)
    eye: vec4<f32>,
    // x la densidad de la neblina, y 1 = las sombras del sol, z el tiempo en segundos (lo que se mueve: agua, fuego)
    look: vec4<f32>,
    // el viento sobre lo que se mece: hacia dónde sopla (x, z), qué tan fuerte de 0 a 1, las ráfagas
    wind: vec4<f32>,
    // la vista-proyección del sol (su mapa de sombras)
    shadow_vp: mat4x4<f32>,
    // la inversa de vp, y la vista: ancho y alto en píxeles de una vista, 1 = dos vistas lado a lado
    inv_vp: mat4x4<f32>,
    view: vec4<f32>,
    // un plano [n, d]: lo que está detrás (n . p + d < 0) se corta (la vista en un espejo); cero = ninguno
    plane: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: U;

// La escena vista desde donde estuvo la cámara (el envMap de Gambas): lo que reflejan las superficies brillantes
struct ReflU {
    // xyz dónde se tomó, w: 1 = hay una
    center: vec4<f32>,
    // la caja de la escena (la captura se mueve a ella), w: los niveles de mip
    bmin: vec4<f32>,
    bmax: vec4<f32>,
};
@group(0) @binding(1) var env_cube: texture_cube<f32>;
@group(0) @binding(2) var env_csamp: sampler;
@group(0) @binding(3) var<uniform> refl: ReflU;

// Los espejos planos: la escena vista en cada plano (los planarMaps de Gambas)
struct MirrorU {
    // x: cuántos, y: los niveles de mip
    info: vec4<f32>,
    planes: array<vec4<f32>, 3>,
};
@group(0) @binding(6) var planar: texture_2d_array<f32>;
@group(0) @binding(8) var<uniform> mirrors: MirrorU;

// Texturas (la colocación triplanar de Gambas): una capa cada una, con sus parámetros
struct TexParams {
    // 1 / tamaño del mosaico, rotación, desplazamiento u, v
    place: vec4<f32>,
    // RGBA lineal
    factor: vec4<f32>,
    // metálico, rugosidad, la escala del mapa de normales, 1 = tiene un mapa de normales
    pbr: vec4<f32>,
    // x: 1 = sobre las UV de los vértices (el propio de un Asset de malla), y: el alfa por debajo se corta (0: no se corta),
    // z: el efecto (1 agua, 2 fuego)
    uv: vec4<f32>,
};
@group(1) @binding(0) var maps: texture_2d_array<f32>;
@group(1) @binding(5) var normals: texture_2d_array<f32>;
@group(1) @binding(1) var samp: sampler;
@group(1) @binding(2) var<uniform> tex: array<TexParams, 128>;
@group(1) @binding(3) var shadow_map: texture_depth_2d;
@group(1) @binding(4) var shadow_samp: sampler_comparison;

// El paso del mapa de sombras: sólo profundidad, desde el sol
// El viento sobre lo marcado para mecerse (el `swayed` de scenepbr.vert): `sway` es cuánto se mueve a todo viento, 0 en el pie
fn swayed(p: vec3<f32>, sway: f32) -> vec3<f32> {
    if (sway <= 0.0 || u.wind.z <= 0.0) {
        return p;
    }
    let dir = u.wind.xy;
    let wind = u.wind.z;
    let t = u.look.z;
    let speed = 0.6 + 2.0 * wind;
    let phase = dot(p.xz, dir) * 0.08;
    let front = smoothstep(0.6, 1.0, 0.5 + 0.5 * sin(phase * 1.5 - t * speed * 0.35));
    let lean = wind * (0.35 + 0.25 * sin(t * speed * 0.9 - phase) + 0.12 * sin(t * speed * 2.3 - phase * 2.0))
        + wind * u.wind.w * front * 0.5;
    let across = wind * 0.1 * sin(t * speed * 0.7 + phase * 3.0);
    var d = (vec3<f32>(dir.x, 0.0, dir.y) * lean + vec3<f32>(-dir.y, 0.0, dir.x) * across) * 0.06 * sway;
    let a = t * (6.0 + 4.0 * wind) + dot(p, vec3<f32>(3.1, 2.3, 2.7));
    d += vec3<f32>(sin(a), sin(a * 1.3 + 1.0), cos(a * 0.9)) * wind * 0.02 * min(sqrt(sway), 3.0);
    return p + d;
}

@vertex
fn vs_shadow(v: VI) -> @builtin(position) vec4<f32> {
    return u.vp * vec4<f32>(swayed(v.pos, v.n.w * 15.875), 1.0);
}

// Cuánto del sol llega a w: 1 iluminado, 0 en sombra (filtrado de 3 x 3)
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
    let pos = swayed(v.pos, v.n.w * 15.875);
    o.p = u.vp * vec4<f32>(pos, 1.0);
    o.n = v.n.xyz;
    o.c = v.c;
    o.w = pos;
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

// La textura vista desde los tres ejes, mezclada por la normal, o sobre las UV del vértice cuando es la propia de un Asset
// de malla (color lineal, y el alfa del mapa sobre UV)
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

// El mapa de normales visto desde los tres ejes (mezcla whiteout), alrededor de la normal de la superficie n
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
    // el espacio tangente de cada proyección puesto sobre los ejes del mundo (v baja por la imagen en las paredes)
    let nx = vec3<f32>(tx.xy + vec2<f32>(n.z, -n.y), abs(tx.z) * n.x);
    let ny = vec3<f32>(ty.xy + n.xz, abs(ty.z) * n.y);
    let nz = vec3<f32>(tz.xy + vec2<f32>(n.x, -n.y), abs(tz.z) * n.z);
    let wx = vec3<f32>(nx.z, -nx.y, nx.x);
    let wy = vec3<f32>(ny.x, ny.z, ny.y);
    let wz = vec3<f32>(nz.x, -nz.y, nz.z);
    return normalize(wx * b.x + wy * b.y + wz * b.z);
}

// Cook-Torrance (GGX, Smith, Schlick con F0 0,04 para dieléctricos): el especular del sol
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

// Ruido de valor sobre un plano, y la pendiente (dh/dx, dh/dz) de la superficie de una pileta: unas pocas olas que se cruzan
// sobre un oleaje lento, torcidas por el ruido para que no se repitan, y lo más fino que un píxel se desvanece (el scenepbr.frag de Gambas)
fn w_hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn w_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(w_hash(i), w_hash(i + vec2<f32>(1.0, 0.0)), f.x), mix(w_hash(i + vec2<f32>(0.0, 1.0)), w_hash(i + vec2<f32>(1.0, 1.0)), f.x), f.y);
}

fn water_slope(p0: vec2<f32>, t: f32, px: f32) -> vec2<f32> {
    let p = p0 + (vec2<f32>(w_noise(p0 * 0.9 + t * 0.07), w_noise(p0 * 0.9 + 7.3 - t * 0.06)) - 0.5) * 0.5;
    var s = vec2<f32>(0.0);
    var d = vec2<f32>(0.80, 0.60);
    s += d * cos(dot(d, p) * 7.0 + t * 2.1) * 0.050 * (1.0 - smoothstep(0.15, 0.45, px));
    d = vec2<f32>(-0.55, 0.83);
    s += d * cos(dot(d, p) * 12.5 - t * 2.9) * 0.045 * (1.0 - smoothstep(0.08, 0.25, px));
    d = vec2<f32>(0.26, -0.97);
    s += d * cos(dot(d, p) * 23.0 + t * 4.1) * 0.035 * (1.0 - smoothstep(0.045, 0.14, px));
    d = vec2<f32>(-0.94, -0.34);
    s += d * cos(dot(d, p) * 41.0 - t * 5.3) * 0.022 * (1.0 - smoothstep(0.025, 0.08, px));
    return s;
}

@fragment
fn fs_tri(i: VO) -> @location(0) vec4<f32> {
    // muestreado antes de cualquier rama (las derivadas implícitas necesitan flujo de control uniforme)
    // el tamaño de un píxel sobre la superficie, antes de cualquier rama (derivadas)
    let px = length(fwidth(i.w.xz));
    let sampled = triplanar(i.w, i.n, i.t, i.uv);
    let textured = sampled.rgb;
    let geo_n = normalize(i.n + vec3<f32>(0.0, 1e-6, 0.0));
    let mapped_n = triplanar_normal(i.w, geo_n, i.t);
    if (i.w.y < u.clip.x || i.w.y > u.clip.y) {
        discard;
    }
    if (any(u.plane.xyz != vec3<f32>(0.0)) && dot(u.plane.xyz, i.w) + u.plane.w < 0.0) {
        discard;
    }
    // líneas ocultas: las caras en el color de fondo (en el tinte)
    if (u.light.w > 1.5 && u.light.w < 2.5) {
        return vec4<f32>(u.tint.rgb, 1.0);
    }
    // los colores son sRGB: luz en lineal y se escribe sRGB de vuelta
    var c = pow(i.c.rgb, vec3<f32>(2.2));
    if (u.light.w > 0.5 && i.t > 0u) {
        c = textured;
        // un recorte (hojas): donde su mapa es transparente no hay nada
        let cut = tex[i.t - 1u].uv.y;
        if (cut > 0.0 && sampled.a < cut) {
            discard;
        }
    }
    // lo que una superficie transparente muestra de su reflejo es tan opaco como el reflejo (el vidrio igual refleja)
    var shine = vec3<f32>(0.0);
    if (u.clip.z < 0.5) {
        // el sentido de giro no es confiable: la normal se vuelve hacia el ojo (como hacen los shaders de Gambas)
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
        // agua: lo que está a nivel se mueve, y es lisa
        var effect = 0.0;
        if (pbr_on) {
            effect = tex[i.t - 1u].uv.z;
        }
        if (effect > 0.5 && effect < 1.5 && abs(geo_n.y) > 0.7) {
            let w = water_slope(i.w.xz, u.look.z, px);
            n = normalize(vec3<f32>(-w.x, select(-1.0, 1.0, n.y > 0.0), -w.y));
            pbr.y = 0.04;
        }
        // el sol, fijo en el mundo (desde el noroeste, ~50 grados arriba)
        var sun = max(dot(n, u.light.xyz), 0.0);
        if (u.look.y > 0.5 && sun > 0.0) {
            sun = sun * sunlit(i.w, n);
        }
        // el cielo y el suelo: azulado desde arriba, cálido desde abajo
        let hemi = mix(vec3<f32>(0.30, 0.27, 0.24), vec3<f32>(0.58, 0.64, 0.74), n.y * 0.5 + 0.5);
        // un relleno más débil y frío del otro lado (sudeste, bajo): las caras en sombra todavía se leen como planos
        let fill = max(dot(n, normalize(vec3<f32>(0.55, 0.3, 0.78))), 0.0);
        // una luz suave desde el ojo, para que las salas vistas desde adentro no queden oscuras
        let head = max(dot(n, v), 0.0) * u.eye.w;
        // el color de un metal es su reflejo, no uno difuso
        let diffuse = c * (1.0 - pbr.x);
        var lit = diffuse * (hemi * 0.7 + vec3<f32>(1.0, 0.95, 0.86) * sun * 1.0 + vec3<f32>(0.55, 0.62, 0.75) * fill * 0.5 + vec3<f32>(head * 0.55));
        if (pbr_on) {
            // el brillo del sol, y el cielo en el reflejo (más rugoso: más tenue y parejo)
            var spec = vec3<f32>(0.0);
            if (sun > 0.0) {
                spec = specular(n, v, u.light.xyz, c, pbr.x, pbr.y) * vec3<f32>(1.0, 0.95, 0.86) * (sun / max(dot(n, u.light.xyz), 1e-4));
            }
            let r = reflect(-v, n);
            var sky = mix(vec3<f32>(0.30, 0.27, 0.24), vec3<f32>(0.58, 0.64, 0.74), r.y * 0.5 + 0.5);
            if (refl.center.w > 0.5) {
                // la captura, movida a la caja de la escena (`reflected`)
                let rr = select(r, vec3<f32>(1e-4), abs(r) < vec3<f32>(1e-4));
                let t = max((refl.bmax.xyz - i.w) / rr, (refl.bmin.xyz - i.w) / rr);
                let dd = min(min(t.x, t.y), t.z);
                let dir = i.w + r * max(dd, 0.0) - refl.center.xyz;
                sky = pow(textureSampleLevel(env_cube, env_csamp, dir, pbr.y * refl.bmin.w).rgb, vec3<f32>(2.2));
            }
            // un espejo plano: lo que está en su plano muestra la escena reflejada en él (el agua la dobla un poco)
            for (var k = 0; k < 3; k++) {
                if (f32(k) >= mirrors.info.x) {
                    break;
                }
                let pl = mirrors.planes[k];
                if (abs(dot(pl.xyz, i.w) + pl.w) < 0.003 && abs(dot(pl.xyz, geo_n)) > 0.995) {
                    let shift = select(vec2<f32>(0.0), n.xz * 0.05, effect > 0.5 && effect < 1.5);
                    let uv = i.p.xy / u.view.xy + shift;
                    sky = pow(textureSampleLevel(planar, env_csamp, uv, k, pbr.y * mirrors.info.y).rgb, vec3<f32>(2.2));
                }
            }
            let f0 = mix(vec3<f32>(0.04), c, pbr.x);
            let fres = f0 + (max(vec3<f32>(1.0 - pbr.y), f0) - f0) * pow(1.0 - max(dot(n, v), 0.0), 5.0);
            lit = lit + spec + sky * fres * (1.0 - pbr.y * 0.7);
            shine = max(spec, sky * fres * (1.0 - pbr.y * 0.7));
        }
        // las brasas respiran
        if (effect > 1.5) {
            let e = w_noise(i.w.xz * 14.0 + u.look.z * 0.6) * 0.6 + w_noise(i.w.xz * 31.0 - u.look.z * 1.1) * 0.4;
            lit = lit + vec3<f32>(1.0, 0.38, 0.08) * (0.35 + 1.3 * e * e);
        }
        // fílmico (ACES ajustado): las caras brillantes conservan su color en lugar de quemarse a blanco
        lit = clamp((lit * (2.51 * lit + 0.03)) / (lit * (2.43 * lit + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
        // la neblina de la distancia en proyectos grandes
        let haze = 1.0 - exp(-dist * u.look.x);
        c = mix(lit, vec3<f32>(0.0, 0.0, 0.0), haze * 0.6);
    }
    // niebla: lo lejano se desvanece en lo que está detrás, el cielo o la foto hasta el horizonte
    if (u.look.w > 0.0 && u.clip.z < 0.5) {
        let fd = i.w - u.eye.xyz;
        var dir = normalize(fd);
        dir.y = max(dir.y, 0.03);
        c = mix(env_color(normalize(dir)), c, exp(-u.look.w * length(fd)));
    }
    c = mix(c, pow(u.tint.rgb, vec3<f32>(2.2)), u.tint.a);
    // la transparencia propia de la cara (vidrio) por la de la vista (Rayos X, transparente)
    var alpha = i.c.a;
    if (alpha < 0.999) {
        alpha = max(alpha, max(shine.r, max(shine.g, shine.b)));
    }
    return vec4<f32>(pow(c, vec3<f32>(1.0 / 2.2)), u.clip.w * alpha);
}

// Sólo la profundidad (la oclusión de OpenGL): nada donde las caras de la escena no tienen nada
@fragment
fn fs_depth(i: VO) {
    let k = max(i.t, 1u) - 1u;
    // muestreado antes de cualquier rama, como en fs_tri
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
    // en la vista oscura sin caras, las aristas oscuras pasan a claras (el alambre y las líneas ocultas de Gambas)
    if (u.light.w > 1.5 && dot(c, vec3<f32>(0.3, 0.59, 0.11)) < 0.35 && max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b)) < 0.15) {
        c = vec3<f32>(0.88, 0.88, 0.88);
    }
    // transparente (Rayos X, el resto alrededor de una instalación): las aristas se desvanecen con las caras
    let a = select(1.0, min(1.0, u.clip.w * 2.2), u.clip.w < 0.99);
    return vec4<f32>(mix(c, u.tint.rgb, u.tint.a), a);
}

// ---- oclusión ambiental: desde la profundidad de la escena, después de dibujarla ----

struct AoParams {
    // P00, P11, P22, P32 de la proyección en perspectiva
    proj: vec4<f32>,
    // fuerza, radio (m)
    look: vec4<f32>,
};

@group(0) @binding(0) var ao_depth: texture_depth_multisampled_2d;
@group(0) @binding(1) var ao_color: texture_2d<f32>;
@group(0) @binding(2) var<uniform> ao: AoParams;
@group(0) @binding(3) var ao_raw: texture_2d<f32>;

// La profundidad en el píxel q (en OpenGL ésta y la declaración de ao_depth se reemplazan: ver `gl_source`)
fn depth_at(q: vec2<i32>) -> f32 { return textureLoad(ao_depth, q, 0); }

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

// El punto de la vista en el píxel q (espacio del ojo: x a la derecha, y arriba, mirando hacia -z)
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
    // la normal desde los vecinos (el más cercano en cada sentido, para que las aristas no se corran)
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
    // muestras en el hemisferio sobre el punto, giradas por píxel (ruido de gradiente intercalado)
    // un patrón de 4 x 4, que el desenfoque posterior promedia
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
        // al hemisferio alrededor de n
        let t = normalize(select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(n.x) > 0.9) - n * dot(n, select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(n.x) > 0.9)));
        let b = cross(n, t);
        let scale = mix(0.15, 1.0, fract((fk + noise) * 0.618));
        let s = p + (t * dir.x + b * dir.y + n * dir.z) * r * scale;
        // dónde cae en la pantalla, y lo que la vista tiene allí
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
        // ocluido: algo más cerca del ojo que la muestra, dentro del radio
        let range = smoothstep(0.0, 1.0, r / max(abs(p.z - scene), 1e-4));
        occ += select(0.0, 1.0, scene >= s.z + 0.02) * range;
    }
    return vec4<f32>(vec3<f32>(1.0 - occ / f32(count)), 1.0);
}

// La oclusión promediada en 4 x 4 píxeles de más o menos la misma profundidad, puesta sobre la escena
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

// Las llamas de un fuego (el fire.frag de Gambas): luz sumada a lo largo del rayo por un volumen de ruido que sube, más angosto y
// más fino hacia arriba. Los cuadrados de cara a la cámara llevan el número del fuego en `t`.
struct Fires {
    // por fuego: (pie x, y, z, radio) y (altura, semilla, 0, 0)
    d: array<vec4<f32>, 64>,
};
@group(2) @binding(0) var<uniform> fires: Fires;

fn f_hash(p: vec3<f32>) -> f32 {
    return fract(sin(dot(p, vec3<f32>(127.1, 311.7, 74.7))) * 43758.5453);
}

fn f_noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    let a = mix(mix(f_hash(i), f_hash(i + vec3<f32>(1.0, 0.0, 0.0)), f.x), mix(f_hash(i + vec3<f32>(0.0, 1.0, 0.0)), f_hash(i + vec3<f32>(1.0, 1.0, 0.0)), f.x), f.y);
    let b = mix(mix(f_hash(i + vec3<f32>(0.0, 0.0, 1.0)), f_hash(i + vec3<f32>(1.0, 0.0, 1.0)), f.x), mix(f_hash(i + vec3<f32>(0.0, 1.0, 1.0)), f_hash(i + vec3<f32>(1.0, 1.0, 1.0)), f.x), f.y);
    return mix(a, b, f.z);
}

// cuánta llama hay en p, de 0 a 1
fn flame(p: vec3<f32>, base: vec3<f32>, size: vec2<f32>, time: f32, seed: f32) -> f32 {
    let q = (p - base) / vec3<f32>(size.x, size.y, size.x);
    if (q.y < 0.0 || q.y > 1.0) {
        return 0.0;
    }
    let s = vec3<f32>(q.x * 2.0, q.y * 2.4 - time * 2.0, q.z * 2.0) + seed;
    let n = f_noise(s) * 0.6 + f_noise(s * 2.3 + 11.0) * 0.4;
    let sway = f_noise(vec3<f32>(q.y * 1.5 - time * 0.9, seed, time * 0.35));
    let c = q.xz + (vec2<f32>(n, sway) - 0.5) * 0.6 * q.y;
    let width = mix(1.0, 0.35, q.y);
    let d = 1.25 - length(c) / width + (n - 0.5) * 2.2 - q.y * 1.15;
    return clamp(d * 1.5, 0.0, 1.0) * smoothstep(0.0, 0.05, q.y);
}

// su luz: blanco amarillento en el corazón y abajo, naranja, luego rojo donde se afina
fn flame_color(d: f32, y: f32) -> vec3<f32> {
    var c = mix(vec3<f32>(1.0, 0.16, 0.02), vec3<f32>(1.0, 0.55, 0.12), smoothstep(0.1, 0.6, d));
    c = mix(c, vec3<f32>(1.0, 0.85, 0.55), smoothstep(0.6, 1.0, d) * (1.0 - y));
    return c * d * (1.0 - 0.6 * y);
}

@fragment
fn fs_fire(i: VO) -> @location(0) vec4<f32> {
    let a = fires.d[i.t * 2u];
    let b = fires.d[i.t * 2u + 1u];
    let base = a.xyz;
    let size = vec2<f32>(a.w, b.x);
    let seed = b.y;
    let time = u.look.z;
    let eye = u.eye.xyz;
    let rd = normalize(i.w - eye);
    // el rayo por la esfera del cilindro: desde donde entra hasta donde sale
    let center = base + vec3<f32>(0.0, size.y * 0.5, 0.0);
    let reach = length(vec2<f32>(size.x, size.y * 0.5));
    let oc = eye - center;
    let bb = dot(oc, rd);
    var h = bb * bb - dot(oc, oc) + reach * reach;
    if (h <= 0.0) {
        discard;
    }
    h = sqrt(h);
    let t0 = max(-bb - h, 0.0);
    let t1 = -bb + h;
    if (t1 <= t0) {
        discard;
    }
    let dt = (t1 - t0) / 14.0;
    let jitter = f_hash(vec3<f32>(i.p.xy, time));
    var sum = vec3<f32>(0.0);
    for (var k = 0; k < 14; k++) {
        let p = eye + rd * (t0 + (f32(k) + jitter) * dt);
        let d = flame(p, base, size, time, seed);
        if (d > 0.0) {
            sum += flame_color(d, (p.y - base.y) / size.y) * dt;
        }
    }
    sum = sum * (8.0 / max(size.x, 0.05));
    if (max(sum.r, max(sum.g, sum.b)) <= 0.003) {
        discard;
    }
    sum = min(sum, vec3<f32>(1.0));
    return vec4<f32>(pow(sum, vec3<f32>(1.0 / 2.2)), 1.0);
}

// ---- pasto (grass.vert / grass.frag): una grilla pareja de briznas sobre un área, cada una desde su número de instancia ----
struct GrassU {
    // la esquina del área (x, z) y su tamaño
    area: vec4<f32>,
    // columnas, separación entre briznas, la altura del suelo, la altura de las briznas
    grid: vec4<f32>,
    // los metros en que se ralea en el borde del área, 1 = algo está parado en lugares de la máscara
    look: vec4<f32>,
    // x0, z0, 1 / ancho, 1 / profundidad de la máscara
    mask_box: vec4<f32>,
    // el color del pasto y el del suelo, lineales
    color: vec4<f32>,
    ground: vec4<f32>,
};
@group(2) @binding(1) var<uniform> grass: GrassU;
@group(2) @binding(2) var grass_mask: texture_2d<f32>;

struct GO {
    @builtin(position) p: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) w: vec3<f32>,
    @location(2) n: vec3<f32>,
    @location(3) shade: f32,
};

fn g_hash(p0: vec2<f32>) -> f32 {
    var p = fract(p0 * vec2<f32>(0.1031, 0.1030));
    p = p + dot(p, p.yx + 33.33);
    return fract((p.x + p.y) * p.x);
}

fn no_blade() -> GO {
    var o: GO;
    o.p = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    o.uv = vec2<f32>(0.0);
    o.w = vec3<f32>(0.0);
    o.n = vec3<f32>(0.0, 1.0, 0.0);
    o.shade = 0.0;
    return o;
}

@vertex
fn vs_grass(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> GO {
    var shape = array<vec2<f32>, 7>(
        vec2<f32>(-0.5, 0.0), vec2<f32>(0.5, 0.0), vec2<f32>(-0.42, 0.34), vec2<f32>(0.42, 0.34),
        vec2<f32>(-0.24, 0.68), vec2<f32>(0.24, 0.68), vec2<f32>(0.0, 1.0));
    let blade = shape[vi];
    let columns = u32(grass.grid.x);
    let spacing = grass.grid.y;
    let ground_y = grass.grid.z;
    let blade_h = grass.grid.w;
    let cell = vec2<f32>(f32(ii % columns), f32(ii / columns));
    let h1 = g_hash(cell);
    let h2 = g_hash(cell + 17.0);
    let h3 = g_hash(cell + 41.0);
    var h4 = g_hash(cell + 73.0);
    let h5 = g_hash(cell + 97.0);
    let origin = grass.area.xy;
    let size = grass.area.zw;
    let root = origin + (cell + vec2<f32>(h1, h2)) * spacing;
    if (root.x > origin.x + size.x || root.y > origin.y + size.y) {
        return no_blade();
    }
    let dist = length(vec3<f32>(root.x, ground_y, root.y) - u.eye.xyz);
    let keep = clamp(35.0 / dist, 0.08, 1.0);
    if (h5 > keep) {
        return no_blade();
    }
    if (grass.look.y > 0.5) {
        let m = (root - grass.mask_box.xy) * grass.mask_box.zw;
        if (m.x > 0.0 && m.x < 1.0 && m.y > 0.0 && m.y < 1.0) {
            let q = vec2<i32>(m * 512.0);
            if (textureLoad(grass_mask, q, 0).r > 0.5) {
                return no_blade();
            }
        }
    }
    var edge = 1.0;
    if (grass.look.x > 0.0) {
        let e = min(root - origin, origin + size - root);
        edge = smoothstep(0.0, grass.look.x, min(e.x, e.y));
        if (h4 > edge) {
            return no_blade();
        }
    }
    let height = blade_h * (0.65 + 0.7 * h3) * (0.5 + 0.5 * edge);
    var width = blade_h * 0.07 * (0.7 + 0.6 * h4) / keep;
    width = max(width, dist * 0.0012);
    let yaw = h1 * 6.2832;
    let across = vec2<f32>(cos(yaw), sin(yaw));
    let facing = vec2<f32>(-across.y, across.x);
    // las ondas que cruzan el campo, una ráfaga lenta sobre ellas, y el aleteo propio de cada brizna
    let wind_dir = u.wind.xy;
    let wind = u.wind.z;
    let time = u.look.z;
    let along = dot(root, wind_dir);
    let speed = 0.5 + 3.0 * wind;
    let wave = 0.5 + 0.25 * sin(along * 0.7 - time * speed) + 0.25 * sin(along * 1.9 + dot(root, facing * 0.3) - time * speed * 1.7);
    let front = 0.5 + 0.5 * sin(along * 0.13 + root.y * 0.05 - time * speed * 0.35);
    let gusts = u.wind.w * smoothstep(0.6, 1.0, front);
    let flutter = 0.06 * sin(time * (4.0 + 5.0 * h2) + h1 * 6.2832) * wind;
    let lean = min(wind * (0.25 + 0.55 * wave) + wind * gusts * 0.9 + flutter, 1.1);
    let t = blade.y;
    let rest = facing * (0.1 + 0.35 * h2) * height;
    let bend = wind_dir * lean * height + rest;
    var P = vec3<f32>(root.x, ground_y, root.y);
    let xz = P.xz + across * blade.x * width + bend * t * t;
    P = vec3<f32>(xz.x, P.y + height * t * (1.0 - 0.45 * min(lean, 1.0) * t), xz.y);
    var o: GO;
    o.uv = vec2<f32>(blade.x + 0.5, 1.0 - t);
    o.w = P;
    o.n = normalize(vec3<f32>(facing.x, 0.8, facing.y) + vec3<f32>(wind_dir.x, 0.0, wind_dir.y) * lean * t);
    o.shade = 0.75 + 0.5 * h4;
    o.p = u.vp * vec4<f32>(P, 1.0);
    return o;
}

@fragment
fn fs_grass(i: GO) -> @location(0) vec4<f32> {
    // un poco de luz y sombra a lo ancho de cada brizna, y más oscuro en la raíz, donde sale del suelo
    let across = 0.8 + 0.4 * (1.0 - abs(i.uv.x - 0.5) * 2.0);
    var base = grass.color.rgb * across * i.shade;
    let root = smoothstep(0.0, 0.7, 1.0 - i.uv.y);
    base = mix(grass.ground.rgb * 0.7, base, root);
    let n = normalize(i.n);
    var sun = 1.0;
    if (u.look.y > 0.5) {
        sun = sunlit(i.w, vec3<f32>(0.0, 1.0, 0.0));
    }
    let l = abs(dot(n, u.light.xyz));
    let hemi = vec3<f32>(0.45, 0.5, 0.58);
    let c = base * (hemi + vec3<f32>(1.0, 0.96, 0.88) * sun * (0.35 + 0.65 * l));
    let haze = 1.0 - exp(-length(i.w - u.eye.xyz) * u.look.x);
    return vec4<f32>(pow(mix(c, vec3<f32>(0.0), haze * 0.6), vec3<f32>(1.0 / 2.2)), 1.0);
}

// ---- el entorno detrás de la escena (el `environment` de post.frag): un cielo, o una foto de 360 grados ----
struct EnvU {
    // tipo (1 cielo, 2 foto), el giro (radianes), el arco que cubre la foto (radianes), su ancho / alto
    a: vec4<f32>,
    // la altura del horizonte en la foto (0 = su borde superior), las nubes de 0 a 1, la exposición como factor, 1 = colores lineales
    b: vec4<f32>,
    // hacia el sol, y la noche: 0 de día, 0,6 al atardecer, 1 de noche
    c: vec4<f32>,
};
@group(2) @binding(3) var<uniform> env: EnvU;
@group(2) @binding(4) var env_photo: texture_2d<f32>;
@group(2) @binding(5) var env_samp: sampler;

fn e_hash(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

fn e_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(e_hash(i), e_hash(i + vec2<f32>(1.0, 0.0)), f.x), mix(e_hash(i + vec2<f32>(0.0, 1.0)), e_hash(i + vec2<f32>(1.0, 1.0)), f.x), f.y);
}

fn e_fbm(p0: vec2<f32>) -> f32 {
    var p = p0;
    var v = 0.0;
    var a = 0.5;
    for (var i = 0; i < 5; i++) {
        v += a * e_noise(p);
        p = p * 2.03 + 17.0;
        a *= 0.5;
    }
    return v;
}

fn aces(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn sky_at(d: vec3<f32>) -> vec3<f32> {
    let clouds = env.b.y;
    let night = env.c.w;
    let sun_d = env.c.xyz;
    let sun = max(dot(d, sun_d), 0.0);
    var c = mix(vec3<f32>(0.75, 0.84, 0.95), vec3<f32>(0.18, 0.36, 0.68), pow(max(d.y, 0.0), 0.5));
    c += vec3<f32>(1.0, 0.9, 0.75) * (pow(sun, 8.0) * 0.15 + pow(sun, 900.0) * 4.0 * (1.0 - clouds));
    c = mix(c, vec3<f32>(0.6, 0.62, 0.66), clouds * clouds);
    if (d.y > 0.01 && clouds > 0.0) {
        let n = e_fbm(d.xz / (d.y + 0.15) * 1.2 + 3.0);
        let m = smoothstep(0.75 - clouds * 0.45, 0.95 - clouds * 0.3, n);
        c = mix(c, mix(vec3<f32>(1.0), vec3<f32>(0.55, 0.57, 0.6), clouds), m * smoothstep(0.01, 0.15, d.y));
    }
    c = mix(c, vec3<f32>(0.22, 0.21, 0.19), smoothstep(0.0, -0.05, d.y));
    if (night <= 0.0) {
        return c;
    }
    let up = max(d.y, 0.0);
    if (night < 0.99) {
        var dusk = mix(vec3<f32>(0.80, 0.40, 0.18), vec3<f32>(0.10, 0.14, 0.32), pow(up, 0.35)) * (1.0 - 0.6 * clouds);
        dusk = mix(dusk, vec3<f32>(0.06, 0.05, 0.05), smoothstep(0.0, -0.05, d.y));
        return mix(c, dusk, night / 0.6 * 0.85);
    }
    var dark = mix(vec3<f32>(0.010, 0.014, 0.030), vec3<f32>(0.002, 0.003, 0.008), pow(up, 0.5));
    let clear = (1.0 - clouds) * smoothstep(0.0, 0.2, d.y);
    let g = d * 200.0;
    let h = fract(sin(dot(floor(g), vec3<f32>(127.1, 311.7, 74.7))) * 43758.5453);
    if (h > 0.996) {
        dark += vec3<f32>(0.9, 0.95, 1.0) * smoothstep(0.5, 0.1, length(fract(g) - 0.5)) * (h - 0.996) * 250.0 * clear;
    }
    return mix(dark, vec3<f32>(0.004), smoothstep(0.0, -0.05, d.y));
}

// Lo que se ve en la dirección d (lineal): el cielo, o la foto
fn env_color(d: vec3<f32>) -> vec3<f32> {
    var c: vec3<f32>;
    if (env.a.x > 1.5) {
        // los mismos grados por píxel en ambos sentidos; pasados sus bordes sigue reflejada
        let span = env.a.z;
        var uv = vec2<f32>((atan2(d.z, d.x) + env.a.y) / span + 0.5, env.b.x - asin(clamp(d.y, -1.0, 1.0)) * env.a.w / span);
        if (span < 6.28) {
            uv.x = 1.0 - abs((uv.x - floor(uv.x / 2.0) * 2.0) - 1.0);
        }
        uv.y = 1.0 - abs((uv.y - floor(uv.y / 2.0) * 2.0) - 1.0);
        let p = textureSampleLevel(env_photo, env_samp, uv, 0.0).rgb;
        if (env.b.w > 0.5) {
            c = aces(p * env.b.z);
        } else {
            c = pow(clamp(p * env.b.z, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2));
        }
    } else {
        c = sky_at(d);
    }
    return c;
}

@fragment
fn fs_env(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    var x = pos.x;
    if (u.view.z > 0.5 && x >= u.view.x) {
        x = x - u.view.x;
    }
    let ndc = vec2<f32>(x / u.view.x * 2.0 - 1.0, 1.0 - pos.y / u.view.y * 2.0);
    let far = u.inv_vp * vec4<f32>(ndc, 1.0, 1.0);
    let d = normalize(far.xyz / far.w - u.eye.xyz);
    let c = env_color(d);
    return vec4<f32>(pow(c, vec3<f32>(1.0 / 2.2)), 1.0);
}

// ---- los niveles de mip de la captura: cada uno la mitad del anterior ----
@group(0) @binding(4) var bsrc: texture_2d<f32>;
@group(0) @binding(5) var bsamp: sampler;

@fragment
fn fs_blit(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = p.xy / (vec2<f32>(textureDimensions(bsrc)) * 0.5);
    return textureSampleLevel(bsrc, bsamp, uv, 0.0);
}
