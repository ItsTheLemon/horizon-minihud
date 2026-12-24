// `OverlayRendererSpawnableColumnHeights`: a flat box on each column's surface. `columns[0]` is
// the eye in its block (x, z) and its height, and the line width's half; `columns[1]` the first
// column from the camera's block, and the size; `columns[2]` the colour; then the heights.

fn linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

fn pipeline_fragment(input: PipelineInput) -> PipelineSurface {
    let ray = normalize(input.position - frame.eye);
    let pixel = length(fwidth(ray)) * 0.7071;
    let o = columns[0].xyz;
    let half_line = columns[0].w;
    let base = vec2<i32>(columns[1].xy);
    let size = i32(columns[1].z);
    let c = vec4<f32>(linear(columns[2].rgb), columns[2].a);
    let limit = pipeline_scene_distance(input) * 1.0005 + 0.003;
    let inverse = 1.0 / select(ray, vec3<f32>(1.0e-6), abs(ray) < vec3<f32>(1.0e-6));
    let low = vec2<f32>(base);
    let high = low + f32(size);
    let e0 = (low - o.xz) * inverse.xz;
    let e1 = (high - o.xz) * inverse.xz;
    var t = max(max(min(e0.x, e1.x), min(e0.y, e1.y)), 0.0) + 1.0e-4;
    let end = min(min(max(e0.x, e1.x), max(e0.y, e1.y)), limit);
    var color = vec4<f32>(0.0);
    var found = 3.0e38;
    let step = vec2<i32>(sign(ray.xz));
    var cell = vec2<i32>(floor(o.xz + ray.xz * t));
    for (var n = 0; n < 600 && t <= end; n++) {
        let place = cell - base;
        if all(place >= vec2<i32>(0)) && all(place < vec2<i32>(size)) {
            let index = u32(place.x * size + place.y);
            let y = columns[3u + index / 4u][index % 4u];
            let lo = vec3<f32>(f32(cell.x) + 0.25, y, f32(cell.y) + 0.25);
            let hi = lo + vec3<f32>(0.5, 0.09375, 0.5);
            let a = (lo - o) * inverse;
            let b = (hi - o) * inverse;
            let near = min(a, b);
            let far = max(a, b);
            let t_in = max(near.x, max(near.y, near.z));
            let t_out = min(far.x, min(far.y, far.z));
            if t_in <= t_out {
                for (var s = 0; s < 2; s++) {
                    let hit = select(t_out, t_in, s == 0);
                    if hit <= 0.0 || hit > limit {
                        continue;
                    }
                    let p = o + ray * hit;
                    let w = half_line * pixel * hit;
                    let d = min(abs(p - lo), abs(hi - p));
                    let close = vec3<u32>(d <= vec3<f32>(max(w, 1.0e-4)));
                    var v = c;
                    if close.x + close.y + close.z >= 2u {
                        v.a = 1.0;
                    } else if abs(p.y - lo.y) < 1.0e-3 {
                        // No bottom.
                        continue;
                    }
                    found = min(found, hit);
                    color += (1.0 - color.a) * vec4<f32>(v.rgb * v.a, v.a);
                }
            }
        }
        if color.a > 0.995 {
            break;
        }
        let tm = (vec2<f32>(cell + max(step, vec2<i32>(0))) - o.xz) * inverse.xz;
        if tm.x < tm.y {
            t = tm.x;
            cell.x += step.x;
        } else {
            t = tm.y;
            cell.y += step.y;
        }
    }
    if color.a <= 0.0 {
        discard;
    }
    return PipelineSurface(vec4<f32>(color.rgb / color.a, color.a), frame.eye + ray * (found * 0.999 - 0.004));
}
