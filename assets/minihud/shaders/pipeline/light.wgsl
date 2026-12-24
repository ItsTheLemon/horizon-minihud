// `OverlayRendererLightLevel` with `lightLevelRenderThrough`: a quad covers a 16x16 tile of one
// height, `uv` holds the tile's number (its 32s) and the place in it (8 more than the block).
// `light[0]`: facing, marker (1 square, 2 cross), marker size, half a line's width; `light[1]`: the
// two numbers' offsets; then 3 block, 3 sky and 4 marker colours; then 64 vectors a tile.

fn linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

fn cell(tile: u32, b: vec2<f32>) -> u32 {
    if any(b < vec2<f32>(0.0)) || any(b > vec2<f32>(15.0)) {
        return 0u;
    }
    let i = u32(b.x) * 16u + u32(b.y);
    return u32(light[12u + tile * 64u + i / 4u][i % 4u]);
}

fn over(under: vec4<f32>, c: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(c.rgb * c.a, c.a) + under * (1.0 - c.a);
}

fn pipeline_fragment(input: PipelineInput) -> vec4<f32> {
    let w = max(fwidth(input.uv), vec2<f32>(1.0e-6));
    let place = floor(input.uv / 32.0);
    let tile = u32(place.x) + u32(place.y) * 32u;
    let p = input.uv - place * 32.0 - 8.0;
    var color = vec4<f32>(0.0);

    let mark = cell(tile, floor(p)) >> 12u;
    if mark > 0u {
        let l = fract(p);
        let a = (1.0 - light[0].z) * 0.5;
        let b = 1.0 - a;
        let h = light[0].w * w;
        var on = false;
        if light[0].y < 1.5 {
            on = all(l >= a - h) && all(l <= b + h) && !(all(l > a + h) && all(l < b - h));
        } else {
            let d = min(abs(l.x - l.y), abs(l.x + l.y - 1.0)) * 0.7071;
            on = all(l >= vec2<f32>(a)) && all(l <= vec2<f32>(b)) && d <= max(h.x, h.y);
        }
        if on {
            let c = light[7u + mark];
            color = over(color, vec4<f32>(linear(c.rgb), c.a));
        }
    }
    for (var k = 0u; k < 2u; k++) {
        let q = p - select(light[1].zw, light[1].xy, k == 0u);
        let packed = cell(tile, floor(q));
        let kind = (packed >> (8u + k * 2u)) & 3u;
        if kind == 0u {
            continue;
        }
        let level = (packed >> (k * 4u)) & 15u;
        let l = fract(q);
        var uv = l;
        switch i32(light[0].x) {
            case 0: { uv = 1.0 - l; }
            case 1: { uv = vec2<f32>(1.0 - l.y, l.x); }
            case 3: { uv = vec2<f32>(l.y, 1.0 - l.x); }
            default: {}
        }
        let at = vec2<f32>(f32(level % 4u), f32(level / 4u)) + clamp(uv, vec2<f32>(0.0005), vec2<f32>(0.9995));
        let texel = pipeline_texture(at * 0.25);
        let c = light[1u + k * 3u + kind];
        color = over(color, vec4<f32>(linear(c.rgb) * texel.rgb, c.a * texel.a));
    }
    if color.a <= 0.0 {
        discard;
    }
    return vec4<f32>(color.rgb / color.a, color.a);
}
