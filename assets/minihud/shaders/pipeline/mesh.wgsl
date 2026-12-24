// The faces and outlines of block-based shapes (`src/voxel.rs`). `head[0]` is the mesh count and
// the eye from the camera's brick, `head[1]` that brick; each mesh is four vec4s: lower corner and
// whether it is a lattice, upper corner and half the line width, colour, line colour.

fn linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

// The place of a brick among the cells, or -1.
fn brick_at(b: vec3<i32>, mesh: u32) -> i32 {
    let p = b + vec3<i32>(head[1].xyz);
    var h = (bitcast<u32>(p.x) * 73856093u) ^ (bitcast<u32>(p.y) * 19349663u) ^ (bitcast<u32>(p.z) * 83492791u);
    h ^= mesh * 2654435769u;
    h ^= h >> 15u;
    let q = vec3<f32>(p);
    for (var n = 0u; n < 64u; n++) {
        let s = slots[(h + n) & 65535u];
        if s.w == 0.0 {
            return -1;
        }
        let w = u32(s.w) - 1u;
        if (w >> 16u) == mesh && all(s.xyz == q) {
            return i32(w & 65535u);
        }
    }
    return -1;
}

fn word(brick: i32, cell: vec3<i32>) -> u32 {
    let l = vec3<u32>(cell & vec3<i32>(3));
    let v = bitcast<u32>(cells[u32(brick) * 16u + l.y + l.z * 4u][l.x]);
    return (v & 0x7fffffu) | (((v >> 24u) & 0x3fu) << 23u) | ((v >> 31u) << 29u);
}

struct Traced { color: vec4<f32>, t: f32 }

fn trace(i: u32, eye: vec3<f32>, ray: vec3<f32>, limit: f32, pixel: f32) -> Traced {
    let at = 2u + i * 4u;
    let lo = head[at].xyz;
    let hi = head[at + 1u].xyz;
    let lattice = head[at].w > 0.5;
    let half_line = head[at + 1u].w;
    // A lattice has no fill: its colour is how far it is off the blocks.
    let o = eye - select(vec3<f32>(0.0), head[at + 2u].rgb, lattice);
    let fill = vec4<f32>(linear(head[at + 2u].rgb), head[at + 2u].a);
    let line = vec4<f32>(linear(head[at + 3u].rgb), head[at + 3u].a);
    var out = Traced(vec4<f32>(0.0), 3.0e38);
    let inverse = 1.0 / select(ray, vec3<f32>(1.0e-6), abs(ray) < vec3<f32>(1.0e-6));
    let t0 = (lo - 0.01 - o) * inverse;
    let t1 = (hi + 0.01 - o) * inverse;
    let ta = min(t0, t1);
    let tb = max(t0, t1);
    var t = max(max(ta.x, max(ta.y, ta.z)), 0.0);
    let end = min(min(tb.x, min(tb.y, tb.z)), limit);
    if t > end {
        return out;
    }
    let step = vec3<i32>(sign(ray));
    var cell = vec3<i32>(floor(o + ray * t));
    var brick = cell >> vec3<u32>(2u);
    var place = select(brick_at(brick, i), 0, lattice);
    for (var n = 0; n < 1400; n++) {
        if !lattice && place < 0 {
            // An empty brick: on to its last block.
            let base = vec3<f32>(brick * 4);
            let tm = (base + vec3<f32>(max(step, vec3<i32>(0)) * 4) - o) * inverse;
            let leave = min(tm.x, min(tm.y, tm.z));
            let p = vec3<i32>(floor(o + ray * leave));
            var last = clamp(p, brick * 4, brick * 4 + 3);
            for (var a = 0u; a < 3u; a++) {
                if tm[a] == leave {
                    last[a] = brick[a] * 4 + select(0, 3, step[a] > 0);
                }
            }
            cell = last;
        }
        let bound = vec3<f32>(cell + max(step, vec3<i32>(0)));
        let tm = (bound - o) * inverse;
        var k = 0u;
        if tm.y < tm.x && tm.y <= tm.z {
            k = 1u;
        } else if tm.z < tm.x && tm.z < tm.y {
            k = 2u;
        }
        t = max(tm[k], t);
        if t > end {
            break;
        }
        var next = cell;
        next[k] += step[k];
        let next_brick = next >> vec3<u32>(2u);
        var next_place = place;
        if !lattice && any(next_brick != brick) {
            next_place = brick_at(next_brick, i);
        }
        // The side left through and the one entered: down, up, north, south, west, east.
        let first = select(select(2u, 0u, k == 1u), 4u, k == 0u);
        let ahead = select(0u, 1u, step[k] > 0);
        var bits = 0u;
        var filled = false;
        if lattice {
            bits = 15u;
        } else {
            if place >= 0 {
                let w = word(place, cell);
                let side = first + ahead;
                filled = ((w >> side) & 1u) != 0u;
                bits = (w >> (6u + side * 4u)) & 15u;
            }
            if next_place >= 0 {
                let w = word(next_place, next);
                let side = first + 1u - ahead;
                filled = filled || ((w >> side) & 1u) != 0u;
                bits |= (w >> (6u + side * 4u)) & 15u;
            }
        }
        if filled || bits != 0u {
            let q = o + ray * t - vec3<f32>(cell);
            let uv = select(select(q.xy, q.xz, k == 1u), q.yz, k == 0u);
            let w = half_line * pixel * t;
            let on = ((bits & 1u) != 0u && uv.x < w) || ((bits & 2u) != 0u && 1.0 - uv.x < w)
                || ((bits & 4u) != 0u && uv.y < w) || ((bits & 8u) != 0u && 1.0 - uv.y < w);
            if filled || on {
                let c = select(fill, line, on);
                out.t = min(out.t, t);
                out.color += (1.0 - out.color.a) * vec4<f32>(c.rgb * c.a, c.a);
                if out.color.a > 0.995 {
                    break;
                }
            }
        }
        cell = next;
        brick = next_brick;
        place = next_place;
    }
    return out;
}

fn trace_all(o: vec3<f32>, ray: vec3<f32>, limit: f32, pixel: f32) -> Traced {
    var out = Traced(vec4<f32>(0.0), 3.0e38);
    let count = u32(head[0].x);
    for (var i = 0u; i < count; i++) {
        let one = trace(i, o, ray, limit, pixel);
        if one.t < out.t {
            out = Traced(one.color + (1.0 - one.color.a) * out.color, one.t);
        } else {
            out.color += (1.0 - out.color.a) * one.color;
        }
    }
    return out;
}

fn pipeline_fragment(input: PipelineInput) -> PipelineSurface {
    let ray = normalize(input.position - frame.eye);
    let pixel = length(fwidth(ray)) * 0.7071;
    // The shapes' depth offset: a face on a block's face is drawn over it.
    let found = trace_all(head[0].yzw, ray, pipeline_scene_distance(input) * 1.0005 + 0.003, pixel);
    if found.color.a <= 0.0 {
        discard;
    }
    return PipelineSurface(vec4<f32>(found.color.rgb / found.color.a, found.color.a), frame.eye + ray * (found.t * 0.999 - 0.004));
}
