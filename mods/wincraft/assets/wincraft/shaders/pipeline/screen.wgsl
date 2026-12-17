// WinCraft screen: draws one captured window, read from the `pixels` buffer, and the pointer
// over it.
//
// pixels[0]      : header. x = width, y = height (u32 bits; width 0 means "no signal"),
//                  z, w = the pointer's uv (f32), negative when there is none.
// pixels[1 ...]  : the image, row by row from the top left, one RGBA8 pixel per u32
//                  (4 pixels per vec4), as `unpack4x8unorm` reads them.
// The quad's uv run (0, 0) top left to (1, 1) bottom right.

fn wincraft_to_linear(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + vec3(0.055)) / 1.055, vec3(2.4));
    return select(high, low, c <= vec3(0.04045));
}

// How much of the pointer covers this point: 1 on its white body, 0.5 on its dark outline.
// An arrow, its tip at the pointer, about 1/40 of the picture's width tall.
fn wincraft_pointer(uv: vec2<f32>, pointer: vec2<f32>, size: vec2<f32>) -> f32 {
    if (pointer.x < 0.0) {
        return 0.0;
    }
    let scale = max(size.x, size.y) / 40.0;
    let p = (uv - pointer) * size / scale; // in arrow units, y down
    let body = p.x >= 0.0 && p.y >= 0.0 && p.x <= p.y * 0.6 && p.y <= 1.0;
    let outline = p.x >= -0.12 && p.y >= -0.12 && p.x <= p.y * 0.6 + 0.12 && p.y <= 1.12;
    return select(select(0.0, 0.5, outline), 1.0, body);
}

fn pipeline_fragment(input: PipelineInput) -> vec4<f32> {
    if (!input.front_facing) {
        return vec4(vec3(0.02), 1.0);
    }
    let header = pixels[0];
    let w = bitcast<u32>(header.x);
    let h = bitcast<u32>(header.y);
    let uv = clamp(input.uv, vec2(0.0), vec2(0.99999));
    if (w == 0u || h == 0u) {
        let line = 0.5 + 0.5 * sin(uv.y * 120.0 - frame.time * 3.0);
        return vec4(vec3(0.015 + 0.01 * line), 1.0);
    }
    let x = min(u32(uv.x * f32(w)), w - 1u);
    let y = min(u32(uv.y * f32(h)), h - 1u);
    let index = y * w + x;
    let packed = pixels[1u + index / 4u];
    let word = bitcast<u32>(packed[index % 4u]);
    var color = wincraft_to_linear(unpack4x8unorm(word).rgb);
    let pointer = wincraft_pointer(uv, header.zw, vec2(f32(w), f32(h)));
    if (pointer >= 1.0) {
        color = vec3(1.0);
    } else if (pointer > 0.0) {
        color = vec3(0.0);
    }
    return vec4(color, 1.0);
}
