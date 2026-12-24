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
    floor: vec4f,
    sky: vec4f,
    lights: array<Panel, 2>,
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
    id: u32,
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
};

struct Pixel {
    light: vec4f,
    color: vec4f,
    normal: vec4f,
};

@group(0) @binding(0) var<uniform> f: Frame;
@group(0) @binding(1) var<storage, read> nodes: array<Node>;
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

fn sequence() -> vec2f {
    return fract(vec2f(rand(), rand()) + f32(sample_id) * vec2f(0.754877666, 0.569840291));
}

fn reciprocal(d: vec3f) -> vec3f {
    return 1.0 / select(d, vec3f(1e-20), abs(d) < vec3f(1e-20));
}

fn inside(node: Node, o: vec3f, inv: vec3f, limit: f32) -> bool {
    let a = (node.lo - o) * inv;
    let b = (node.hi - o) * inv;
    let lo = min(a, b);
    let hi = max(a, b);
    return max(max(lo.x, lo.y), max(lo.z, 0.0)) <= min(min(hi.x, hi.y), min(hi.z, limit));
}

fn intersect(o: vec3f, d: vec3f, distance: f32, shadow: bool) -> Hit {
    var hit = Hit(distance, MISS, 0u, vec2f(0.0));
    let inv = reciprocal(d);
    let plane = (f.plane.x - o.z) * inv.z;
    if d.z * f.plane.y < 0.0 && plane > 0.000001 && plane < distance {
        hit.t = plane;
        hit.index = GROUND;
    }
    var top = f.tree.x;
    while top < f.tree.y {
        let node = nodes[top];
        if !inside(node, o, inv, hit.t) {
            top = node.next;
            continue;
        }
        top++;
        if node.first == 0u { continue; }
        let id = node.first >> 3u;
        let obj = objects[id];
        let origin = (obj.inv * vec4f(o, 1.0)).xyz;
        let dir = (obj.inv * vec4f(d, 0.0)).xyz;
        let local_inv = reciprocal(dir);
        var j = obj.root;
        while j < obj.end {
            let leaf = nodes[j];
            if !inside(leaf, origin, local_inv, hit.t) {
                j = leaf.next;
                continue;
            }
            j++;
            let count = leaf.first & 7u;
            for (var i = 0u; i < count; i++) {
                let k = (leaf.first >> 3u) + i;
                let tri = triangles[k];
                let e = tri.b - tri.a;
                let g = tri.c - tri.a;
                let p = cross(dir, g);
                let det = dot(e, p);
                if abs(det) < 1e-14 { continue; }
                let s = origin - tri.a;
                let u = dot(s, p) / det;
                if u < 0.0 || u > 1.0 { continue; }
                let q = cross(s, e);
                let v = dot(dir, q) / det;
                if v < 0.0 || u + v > 1.0 { continue; }
                let t = dot(g, q) / det;
                if t > 0.000001 && t < hit.t {
                    if (tri.material & 255u) == 3u && obj.opacity * unpack4x8unorm(tri.color).w < rand() { continue; }
                    hit = Hit(t, k, id, vec2f(u, v));
                    if shadow { return hit; }
                }
            }
        }
    }
    return hit;
}

struct Material {
    n: vec3f,
    geometric: vec3f,
    base: vec3f,
    f0: vec3f,
    rough: f32,
};

fn srgb(c: vec3f) -> vec3f {
    return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}

fn grain(mm: vec3f) -> f32 {
    let p = bitcast<vec3u>(vec3i(floor(mm * 27.0)));
    return f32(hash(p.x ^ hash(p.y ^ hash(p.z))) >> 8u) / 16777216.0 - 0.5;
}

fn material(hit: Hit, pos: vec3f, view: vec3f) -> Material {
    let up = vec3f(0.0, 0.0, f.plane.y);
    if hit.index == GROUND {
        return Material(up, up, f.floor.rgb, vec3f(0.025), f.floor.w);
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
    if tri.material == 2u {
        return Material(n, geo, vec3f(0.0), f.finish.rgb, f.finish.w);
    }
    if tri.material == 1u {
        let core = srgb(f.body.rgb);
        if abs(geo.z) < 0.5 {
            let cut = mix(core, vec3f(0.37, 0.26, 0.135), 0.72) * (1.0 + fleck * 0.29 + 0.065 * sin(mm.z * 39.27));
            return Material(n, geo, cut, vec3f(0.04), 0.68);
        }
        let side = select(1u, 0u, local.z > 0.0);
        let uv = (pos.xy - f.board.xy) / f.board.zw * vec2f(1.0, -1.0) + vec2f(0.0, 1.0);
        let layer = textureSampleLevel(surface, linear, uv, i32(side), 0.0).rgb;
        let bump = textureSampleLevel(slope, linear, uv, i32(side), 0.0).rg;
        let copper = layer.r * f.layers[side].x;
        let opening = max(layer.g, 1.0 - f.layers[side].y);
        let ink = layer.b * f.layers[side].z * (1.0 - opening);
        let weave = sin(mm.xy * vec2f(10.83, 7.66)) * (1.0 - copper);
        n = normalize(n + vec3f(-bump + weave * 0.008 + fleck * 0.011, 0.0));
        let dye = srgb(f.mask[side].rgb);
        let path = 0.5 + 0.5 / sqrt(1.0 - 0.42 * (1.0 - pow(max(dot(n, view), 0.0), 2.0)));
        let transmittance = pow(max(dye, vec3f(0.001)), vec3f(path * mix(0.79, 0.55, copper)));
        let under = mix(core, vec3f(0.932, 0.623, 0.522), copper);
        let mask = dye * 0.59 + transmittance * under * 0.46;
        let base = mix(mix(mask, core, opening), srgb(f.silk[side].rgb) * 0.86, ink);
        let metal = copper * opening;
        let rough = mix(mix(f.sky.w, 0.62, max(ink, opening)), f.finish.w, metal);
        return Material(n, geo, base * (1.0 - metal), mix(vec3f(0.043), f.finish.rgb, metal), rough + 0.055 * fleck);
    }
    let params = unpack4x8unorm(tri.material);
    let c = unpack4x8unorm(tri.color) * weights.x + unpack4x8unorm(tri.cb) * weights.y + unpack4x8unorm(tri.cc) * weights.z;
    let base = srgb(c.rgb);
    let conductor = select(vec3f(0.71, 0.71, 0.72), vec3f(1.0, 0.766, 0.306), c.r - c.b > 0.22);
    return Material(n, geo, base * (1.0 - params.y) * (1.0 + fleck * 0.12), mix(vec3f(0.04), conductor, params.y), mix(params.z, 0.22, params.w) + fleck * 0.075);
}
