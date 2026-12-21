// MonoView screen: draws one captured window, read from the `pixels` buffer.
//
// pixels[0]      : header, x = width, y = height (u32 bits); width 0 means "no signal".
// pixels[1 ...]  : the image, row by row from the top left, one RGBA8 pixel per u32
//                  (4 pixels per vec4), as `unpack4x8unorm` reads them.
// The quad's uv run (0, 0) top left to (1, 1) bottom right.

fn monoview_to_linear(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + vec3(0.055)) / 1.055, vec3(2.4));
    return select(high, low, c <= vec3(0.04045));
}

fn pipeline_fragment(input: PipelineInput) -> vec4<f32> {
    // The back of the panel: a dark casing.
    if (!input.front_facing) {
        return vec4(vec3(0.02), 1.0);
    }
    let header = pixels[0];
    let w = bitcast<u32>(header.x);
    let h = bitcast<u32>(header.y);
    let uv = clamp(input.uv, vec2(0.0), vec2(0.99999));
    if (w == 0u || h == 0u) {
        // No signal: dark grey with slow moving scan lines.
        let line = 0.5 + 0.5 * sin(uv.y * 120.0 - frame.time * 3.0);
        return vec4(vec3(0.015 + 0.01 * line), 1.0);
    }
    let x = min(u32(uv.x * f32(w)), w - 1u);
    let y = min(u32(uv.y * f32(h)), h - 1u);
    let index = y * w + x;
    let packed = pixels[1u + index / 4u];
    let word = bitcast<u32>(packed[index % 4u]);
    let rgba = unpack4x8unorm(word);
    return vec4(monoview_to_linear(rgba.rgb), 1.0);
}
