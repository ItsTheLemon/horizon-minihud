// The blocky spawn and despawn spheres (`ShapeSpawnSphere`), traced through the block grid so
// every face of any radius is drawn. `shapes[0]` is the count and the camera's place in its
// block; each shape is five vec4s: centre and radius, margin and modes, colour, line colour,
// layer range. Coordinates are blocks from the camera's block.

struct Sphere { c: vec3<f32>, r: f32, m: f32, quadrants: bool }

fn inside(s: Sphere, cell: vec3<i32>) -> bool {
    // `isPositionOnOrInsideRing`: the block's centre in x and z, its top in y, free to move
    // the margin around the centre.
    let p = vec3<f32>(cell) + vec3<f32>(0.5, 1.0, 0.5);
    let n = vec3<f32>(clamp(p.x, s.c.x - s.m, s.c.x + s.m), s.c.y, clamp(p.z, s.c.z - s.m, s.c.z + s.m));
    var d = p - n;
    if s.quadrants {
        // `Use Corner Quadrants`: a sphere at the block's corner of the margin, and the centre's.
        let corner = vec3<f32>(select(s.c.x + s.m, s.c.x - s.m, f32(cell.x) <= s.c.x), s.c.y,
            select(s.c.z + s.m, s.c.z - s.m, f32(cell.z) <= s.c.z));
        let e = p - corner;
        let middle = p - s.c;
        return dot(e, e) < s.r * s.r || dot(middle, middle) < s.r * s.r;
    }
    return dot(d, d) < s.r * s.r;
}

// Under the shell: inside with all six neighbours inside.
fn core_of(s: Sphere, c: vec3<i32>) -> bool {
    return inside(s, c) && inside(s, c + vec3<i32>(1, 0, 0)) && inside(s, c - vec3<i32>(1, 0, 0))
        && inside(s, c + vec3<i32>(0, 1, 0)) && inside(s, c - vec3<i32>(0, 1, 0))
        && inside(s, c + vec3<i32>(0, 0, 1)) && inside(s, c - vec3<i32>(0, 0, 1));
}

// Premultiplied colour of one shape along the ray and the distance of its first face.
struct Traced { color: vec4<f32>, t: f32 }

fn linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

fn trace(i: u32, o: vec3<f32>, ray: vec3<f32>, limit: f32, pixel: f32) -> Traced {
    let at = 1u + i * 5u;
    let s = Sphere(shapes[at].xyz, shapes[at].w, shapes[at + 1u].x, shapes[at + 4u].w > 0.5);
    let outer = shapes[at + 1u].y > 0.5;
    let inner = shapes[at + 1u].z > 0.5;
    let half_line = shapes[at + 1u].w;
    let fill = vec4<f32>(linear(shapes[at + 2u].rgb), shapes[at + 2u].a);
    let edge = vec4<f32>(linear(shapes[at + 3u].rgb), shapes[at + 3u].a);
    let axis = u32(shapes[at + 4u].x);
    let low = shapes[at + 4u].y;
    let high = shapes[at + 4u].z;

    var out = Traced(vec4<f32>(0.0), 3.0e38);
    var t = 0.0;
    var cell = vec3<i32>(floor(o));
    var in_now = inside(s, cell);
    var core_now = inner && core_of(s, cell);
    let step = vec3<i32>(sign(ray));
    let inverse = 1.0 / select(ray, vec3<f32>(1.0e-6), abs(ray) < vec3<f32>(1.0e-6));
    for (var n = 0; n < 700; n++) {
        let q = o + ray * t;
        let near = vec3<f32>(clamp(q.x, s.c.x - s.m, s.c.x + s.m), s.c.y, clamp(q.z, s.c.z - s.m, s.c.z + s.m));
        let d = distance(q, near);
        // Faces lie only between radius - 2.5 and radius + 1.5.
        let reach = select(0.0, 1.5 * s.m, s.quadrants);
        if d > s.r + 1.5 + reach && dot(ray, q - near) > 0.0 {
            break;
        }
        let gap = max(d - (s.r + 1.5 + reach), (s.r - 2.5 - reach) - d);
        if gap > 2.0 {
            t += gap;
            if t > limit {
                break;
            }
            cell = vec3<i32>(floor(o + ray * t));
            in_now = inside(s, cell);
            core_now = inner && core_of(s, cell);
            continue;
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
        if t > limit {
            break;
        }
        var next = cell;
        next[k] += step[k];
        let in_next = inside(s, next);
        let core_next = inner && core_of(s, next);
        // The layer range is checked on the shell block that owns the face.
        var hit = false;
        if outer && in_next != in_now {
            let owner = select(next, cell, in_now);
            let v = f32(owner[axis]);
            hit = v >= low && v <= high;
        }
        if inner && core_next != core_now {
            let owner = select(cell, next, core_now);
            let v = f32(owner[axis]);
            hit = hit || (v >= low && v <= high);
        }
        if hit {
            var c = fill;
            if half_line > 0.0 {
                let p = o + ray * t;
                var near_edge = 1.0;
                for (var a = 0u; a < 3u; a++) {
                    if a != k {
                        let f = fract(p[a]);
                        near_edge = min(near_edge, min(f, 1.0 - f));
                    }
                }
                if near_edge < half_line * pixel * t {
                    c = edge;
                }
            }
            out.t = min(out.t, t);
            out.color += (1.0 - out.color.a) * vec4<f32>(c.rgb * c.a, c.a);
            if out.color.a > 0.995 {
                break;
            }
        }
        cell = next;
        in_now = in_next;
        core_now = core_next;
    }
    return out;
}

// All the shapes, the nearer one's colour over the farther's.
fn trace_all(o: vec3<f32>, ray: vec3<f32>, limit: f32, pixel: f32) -> Traced {
    var out = Traced(vec4<f32>(0.0), 3.0e38);
    let count = u32(shapes[0].x);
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
    let found = trace_all(frame.eye + shapes[0].yzw, ray, pipeline_scene_distance(input), pixel);
    if found.color.a <= 0.0 {
        discard;
    }
    return PipelineSurface(vec4<f32>(found.color.rgb / found.color.a, found.color.a), frame.eye + ray * found.t);
}
