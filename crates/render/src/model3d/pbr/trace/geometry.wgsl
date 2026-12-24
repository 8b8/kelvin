struct Panel {
    center: vec4f,
    u: vec4f,
    v: vec4f,
    emission: vec4f,
};

struct Frame {
    eye: mat4x4f,
    lens: vec4f,
    plane: vec4f,
    board: vec4f,
    mask: array<vec4f, 2>,
    silk: array<vec4f, 2>,
    layers: array<vec4f, 2>,
    finish: vec4f,
    body: vec4f,
    boardz: vec4f,
    floor: vec4f,
    sky: vec4f,
    lights: array<Panel, 3>,
    tree: vec4u,
    tile: vec4u,
};

struct Node {
    lo: vec3f,
    next: u32,
    hi: vec3f,
    first: u32,
};

struct Object {
    inv: mat4x4f,
    root: u32,
    end: u32,
    opacity: f32,
    first: u32,
};

struct Triangle {
    a: vec3f,
    material: u32,
    b: vec3f,
    color: u32,
    c: vec3f,
    na: u32,
    nb: u32,
    nc: u32,
    cb: u32,
    cc: u32,
    edge: vec4u,
};

struct Pixel {
    light: vec4f,
    color: vec4f,
    normal: vec4f,
};

@group(0) @binding(0) var<uniform> f: Frame;
@group(0) @binding(2) var<storage, read> triangles: array<Triangle>;
@group(0) @binding(3) var<storage, read> objects: array<Object>;
@group(0) @binding(4) var<storage, read_write> film: array<Pixel>;
@group(0) @binding(5) var surface: texture_2d_array<f32>;
@group(0) @binding(6) var slope: texture_2d_array<f32>;
@group(0) @binding(7) var linear: sampler;

const MISS = 0xffffffffu;
const GROUND = 0xfffffffeu;
const PI = 3.14159265;

struct Hit {
    t: f32,
    index: u32,
    object: u32,
    uv: vec2f,
};

fn hash(x: u32) -> u32 {
    var h = x * 747796405u + 2891336453u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    return h ^ (h >> 22u);
}

var<private> seed: u32;
var<private> sample_id: u32;

fn rand() -> f32 {
    seed += 1u;
    return f32(hash(seed) >> 8u) * (1.0 / 16777216.0);
}

fn sequence(step: vec2f) -> vec2f {
    return fract(vec2f(rand(), rand()) + f32(sample_id) * step);
}

fn reciprocal(d: vec3f) -> vec3f {
    return 1.0 / select(d, vec3f(1e-20), abs(d) < vec3f(1e-20));
}

fn ground(o: vec3f, d: vec3f, distance: f32) -> Hit {
    var hit = Hit(distance, MISS, 0u, vec2f(0.0));
    let plane = (f.plane.x - o.z) * reciprocal(d).z;
    if d.z * f.plane.y < 0.0 && plane > 0.000001 && plane < distance {
        hit.t = plane;
        hit.index = GROUND;
    }
    return hit;
}

struct Material {
    n: vec3f,
    geometric: vec3f,
    base: vec3f,
    f0: vec3f,
    rough: f32,
    buried: vec3f,
};

fn srgb(c: vec3f) -> vec3f {
    return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}

fn grain(mm: vec3f) -> f32 {
    let p = bitcast<vec3u>(vec3i(floor(mm * 27.0)));
    return f32(hash(p.x ^ hash(p.y ^ hash(p.z))) >> 8u) / 16777216.0 - 0.5;
}

fn visible(tri: Triangle, opacity: f32, shadow: bool) -> bool {
    let kind = tri.material & 255u;
    if kind != 3u && kind != 7u { return true; }
    let alpha = unpack4x8unorm(tri.color).w;
    let coverage = select(alpha, 1.0, kind == 7u && !shadow && alpha > 0.0);
    return rand() < opacity * coverage;
}

fn material(hit: Hit, pos: vec3f, view: vec3f) -> Material {
    let up = vec3f(0.0, 0.0, f.plane.y);
    if hit.index == GROUND {
        return Material(up, up, f.floor.rgb, vec3f(min(0.025, f.floor.g * 0.35)), f.floor.w, vec3f(0.0));
    }
    let tri = triangles[hit.index];
    let obj = objects[hit.object];
    let weights = vec3f(1.0 - hit.uv.x - hit.uv.y, hit.uv);
    let local = unpack4x8snorm(tri.na).xyz * weights.x + unpack4x8snorm(tri.nb).xyz * weights.y + unpack4x8snorm(tri.nc).xyz * weights.z;
    let normals = transpose(mat3x3f(obj.inv[0].xyz, obj.inv[1].xyz, obj.inv[2].xyz));
    var geo = normalize(normals * cross(tri.b - tri.a, tri.c - tri.a));
    geo = faceForward(geo, -view, geo);
    var n = normalize(normals * local);
    n = faceForward(n, -view, n);
    if dot(local, local) < 1e-7 || dot(n, geo) < 0.1 { n = geo; }
    let mm = pos / f.plane.z;
    let fleck = grain(mm);
    if tri.material == 4u {
        return Material(n, geo, vec3f(0.0), mix(vec3f(0.71, 0.71, 0.72), f.finish.rgb, 0.065), 0.205 + fleck * 0.055, vec3f(0.0));
    }
    if tri.material == 6u {
        return Material(n, geo, vec3f(0.75), vec3f(0.035), 0.51, vec3f(0.0));
    }
    if tri.material == 5u {
        return Material(n, geo, vec3f(0.33, 0.32, 0.30), vec3f(0.027), 0.66, vec3f(0.0));
    }
    if tri.material == 2u {
        let depth = min(f.boardz.x - pos.z, pos.z - f.boardz.y) / f.plane.z;
        let cavity = smoothstep(0.0, 0.5, depth);
        return Material(n, geo, vec3f(0.0), f.finish.rgb * (1.0 - 0.69 * cavity), f.finish.w + cavity * 0.14, vec3f(0.0));
    }
    if tri.material == 1u {
        let core = srgb(f.body.rgb);
        let uv = (pos.xy - f.board.xy) / f.board.zw * vec2f(1.0, -1.0) + vec2f(0.0, 1.0);
        if abs(geo.z) < 0.5 {
            let depth = vec2f(f.boardz.x - pos.z, pos.z - f.boardz.y) / f.plane.z;
            let face = select(1u, 0u, depth.x < depth.y);
            let dist = max(0.0, depth[face]);
            let opening = textureSampleLevel(surface, linear, uv, i32(face), 0.0).g;
            let coating = (1.0 - smoothstep(0.018, 0.055, dist)) * f.layers[face].y * (1.0 - opening);
            let milling = sin(dot(mm.xy, vec2f(57.0, 67.0)) + 0.35 * sin(5.0 * mm.z));
            let scatter = exp(-dist * 2.4);
            let warp = sin(dot(mm.xy, vec2f(17.0, 13.0)));
            let glass = cos(36.0 * mm.z + 0.54 * warp);
            let cut = mix(core, vec3f(0.42, 0.40, 0.22), 0.84) * (0.75 + 0.30 * scatter + fleck * 0.26 + 0.065 * milling + glass * (0.12 + 0.06 * warp));
            return Material(n, geo, mix(cut, srgb(f.mask[face].rgb), coating), vec3f(0.04), 0.63, vec3f(0.0));
        }
        let side = select(1u, 0u, local.z > 0.0);
        let layer = textureSampleLevel(surface, linear, uv, i32(side), 0.0).rgb;
        let bump = textureSampleLevel(slope, linear, uv, i32(side), 0.0).rg;
        let copper = layer.r * f.layers[side].x;
        let opening = max(layer.g, 1.0 - f.layers[side].y);
        let ink = smoothstep(0.06, 0.94, layer.b + 0.24 * fleck) * f.layers[side].z * (1.0 - opening);
        let weave = sin(mm.xy * vec2f(10.83, 7.66)) * (1.0 - copper);
        let bare = opening * (1.0 - copper);
        n = normalize(n + vec3f((-bump * 1.47 + weave * 0.008 + fleck * 0.011) * (1.0 - 0.72 * bare), 0.0));
        let dye = srgb(f.mask[side].rgb);
        let path = 0.5 + 0.5 / sqrt(1.0 - 0.42 * (1.0 - pow(max(dot(n, view), 0.0), 2.0)));
        let transmittance = pow(max(dye, vec3f(0.0001)), vec3f(path * mix(0.89, 0.46, copper)));
        let fabric = weave.x * weave.y * 0.035 + fleck * 0.018;
        let laminate = dye * 0.40 + transmittance * core * 0.26;
        let plated = dye * 0.52 + transmittance * vec3f(0.30, 0.37, 0.31);
        let mask = mix(laminate, plated, copper) * (1.0 + fabric);
        let base = mix(mix(mask, core, opening), srgb(f.silk[side].rgb) * 0.86, ink);
        let metal = copper * opening;
        let buried = transmittance * vec3f(0.932, 0.623, 0.522) * copper * (1.0 - opening) * (1.0 - ink);
        let rough = mix(mix(f.sky.w - 0.035 * copper, 0.62, max(ink, opening)), f.finish.w, metal);
        return Material(n, geo, base * (1.0 - metal), mix(vec3f(0.045), f.finish.rgb, metal), rough + 0.028 * fleck, buried);
    }
    let params = unpack4x8unorm(tri.material);
    let area = length(cross(tri.b - tri.a, tri.c - tri.a));
    let altitudes = area / max(vec3f(1e-7), vec3f(length(tri.c - tri.b), length(tri.a - tri.c), length(tri.b - tri.a)));
    var rounded = n;
    for (var k = 0u; k < 3u; k++) {
        let bevel = 1.0 - smoothstep(0.0, min(mix(0.14, 0.05, params.y), altitudes[k] * 0.25), weights[k] * altitudes[k]);
        if tri.edge[k] != 0u && bevel > 0.0 {
            var other = normalize(normals * unpack4x8snorm(tri.edge[k]).xyz);
            if dot(normals * cross(tri.b - tri.a, tri.c - tri.a), geo) < 0.0 { other = -other; }
            rounded += bevel * other;
        }
    }
    if dot(rounded, view) > 0.0 { n = normalize(rounded); }
    let c = unpack4x8unorm(tri.color) * weights.x + unpack4x8unorm(tri.cb) * weights.y + unpack4x8unorm(tri.cc) * weights.z;
    var base = srgb(c.rgb);
    let ceramic = c.r > c.g && c.g > c.b && c.r - c.b > 0.08 && params.y < 0.5;
    let mould = params.y < 0.5 && params.z > 0.4;
    let dark = mould && max(c.r, max(c.g, c.b)) < 0.35;
    let batch = grain(obj.inv[3].xyz);
    if mould {
        let fine = vec3f(fleck, grain(mm + 0.61), grain(mm + 0.33));
        let peel = vec3f(grain(mm * 0.43), grain(mm * 0.43 + 0.9), grain(mm * 0.43 + 1.4));
        n = normalize(n + fine * 0.13 + peel * select(0.037, 0.105, ceramic));
        base *= 1.0 + 0.26 * fleck + 0.072 * batch + 0.075 * peel.y;
    }
    let conductor = select(vec3f(0.71, 0.71, 0.72), vec3f(1.0, 0.766, 0.306), c.r - c.b > 0.22);
    var rough = select(mix(params.z, 0.22, params.w), 0.265, ceramic);
    if dark { rough = 0.41; }
    if params.y > 0.5 && c.r - c.b <= 0.22 {
        let brush = (obj.inv * vec4f(pos, 1.0)).xyz;
        let streak = grain(brush * vec3f(0.11, 2.3, 2.3));
        n = normalize(n + normalize(normals[1]) * streak * 0.026);
        rough = max(rough, 0.26);
    }
    let variation = select(0.0, batch * 0.1, mould);
    return Material(n, geo, base * (1.0 - params.y) * (1.0 + fleck * 0.12), mix(vec3f(0.04), conductor, params.y), rough + variation + fleck * 0.075, vec3f(0.0));
}
