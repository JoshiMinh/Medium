// Copyright © 2026 StackBase Inc. All rights reserved.

struct Params {
    red: vec4f,
    green: vec4f,
    blue: vec4f,
    // The used part of the textures. Decoders often allocate more.
    used: vec2f,
    // The size of one brightness pixel.
    pixel: vec2f,
    // 1 if the second texture holds both colour components.
    together: f32,
    // Which part of the picture to draw: what is at the top left of the viewport, and the ways from
    // there to the top right and to the bottom left.
    start: vec2f,
    across: vec2f,
    down: vec2f,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var first: texture_2d<f32>;
@group(0) @binding(2) var second: texture_2d<f32>;
@group(0) @binding(3) var third: texture_2d<f32>;
@group(0) @binding(4) var smooth_sampler: sampler;

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) at: vec2f,
}

// One triangle that covers the whole viewport.
@vertex fn corners(@builtin(vertex_index) i: u32) -> Corner {
    let place = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    let at = params.start + params.across * place.x + params.down * place.y;
    return Corner(vec4f(place.x * 2.0 - 1.0, 1.0 - place.y * 2.0, 0.0, 1.0), at);
}

@fragment fn video(corner: Corner) -> @location(0) vec4f {
    let at = corner.at * params.used;
    // Stay half a sample inside, or unused memory shows at the right and bottom edges. Colour
    // samples are twice as large.
    let light = textureSample(first, smooth_sampler, min(at, params.used - params.pixel * 0.5)).r;
    let color_at = min(at, params.used - params.pixel);
    let pair = textureSample(second, smooth_sampler, color_at).rg;
    let single = textureSample(third, smooth_sampler, color_at).r;
    let stored = vec4f(light, pair.r, select(single, pair.g, params.together > 0.5), 1.0);
    let rgb = vec3f(dot(params.red, stored), dot(params.green, stored), dot(params.blue, stored));
    return vec4f(rgb, 1.0);
}

// Pictures from image files are red, green and blue already, multiplied by their opacity.
@fragment fn image(corner: Corner) -> @location(0) vec4f {
    return textureSample(first, smooth_sampler, corner.at);
}
