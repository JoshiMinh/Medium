// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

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
    // 1 for HLG, 0 for PQ. Only HDR reads this.
    hlg: f32,
    // Which part of the picture to draw: what is at the top left of the viewport, and the ways from
    // there to the top right and to the bottom left.
    start: vec2f,
    across: vec2f,
    down: vec2f,
    // The brightest the HDR picture gets, in cd/m².
    peak: f32,
    // 1 if it has the primaries of BT.2020.
    wide: f32,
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

// Red, green and blue as the file stores them.
fn stored_rgb(corner: Corner) -> vec3f {
    let at = corner.at * params.used;
    // Stay half a sample inside, or unused memory shows at the right and bottom edges. Colour
    // samples are twice as large.
    let light = textureSample(first, smooth_sampler, min(at, params.used - params.pixel * 0.5)).r;
    let color_at = min(at, params.used - params.pixel);
    let pair = textureSample(second, smooth_sampler, color_at).rg;
    let single = textureSample(third, smooth_sampler, color_at).r;
    let stored = vec4f(light, pair.r, select(single, pair.g, params.together > 0.5), 1.0);
    return vec3f(dot(params.red, stored), dot(params.green, stored), dot(params.blue, stored));
}

@fragment fn video(corner: Corner) -> @location(0) vec4f {
    return vec4f(stored_rgb(corner), 1.0);
}

// What follows maps HDR to SDR. `tone.rs` of medium-media does the same for still pictures, so
// both must change together.

// The brightness that SDR white stands for, in cd/m2, after ITU-R BT.2408.
const WHITE: f32 = 203.0;

const PQ_M1: f32 = 0.1593017578125;
const PQ_M2: f32 = 78.84375;
const PQ_C1: f32 = 0.8359375;
const PQ_C2: f32 = 18.8515625;
const PQ_C3: f32 = 18.6875;

// The brightness of PQ values, in cd/m2 (SMPTE ST 2084).
fn from_pq(value: vec3f) -> vec3f {
    let power = pow(value, vec3f(1.0 / PQ_M2));
    let part = max(power - PQ_C1, vec3f(0.0)) / (PQ_C2 - PQ_C3 * power);
    return 10000.0 * pow(part, vec3f(1.0 / PQ_M1));
}

fn to_pq(nits: f32) -> f32 {
    let power = pow(nits / 10000.0, PQ_M1);
    return pow((PQ_C1 + PQ_C2 * power) / (1.0 + PQ_C3 * power), PQ_M2);
}

// The light on a display of 1000 cd/m2 for HLG values (ARIB STD-B67).
fn from_hlg(value: vec3f) -> vec3f {
    let low = value * value / 3.0;
    let high = (exp((value - 0.5599107) / 0.17883277) + 0.2846689) / 12.0;
    let scene = select(high, low, value <= vec3f(0.5));
    let brightness = dot(scene, vec3f(0.2627, 0.6780, 0.0593));
    return 1000.0 * pow(brightness, 0.2) * scene;
}

// The part to multiply light by, so that the peak becomes SDR white (ITU-R BT.2390).
fn compression(nits: f32) -> f32 {
    if params.peak <= WHITE || nits <= 0.0 {
        return 1.0;
    }
    let top = to_pq(params.peak);
    let value = min(to_pq(nits) / top, 1.0);
    let limit = to_pq(WHITE) / top;
    let knee = 1.5 * limit - 0.5;
    if value < knee {
        return 1.0;
    }
    let t = (value - knee) / (1.0 - knee);
    let t2 = t * t;
    let t3 = t2 * t;
    let curved = (2.0 * t3 - 3.0 * t2 + 1.0) * knee
        + (t3 - 2.0 * t2 + t) * (1.0 - knee)
        + (-2.0 * t3 + 3.0 * t2) * limit;
    return from_pq(vec3f(curved * top)).x / nits;
}

@fragment fn hdr(corner: Corner) -> @location(0) vec4f {
    let value = clamp(stored_rgb(corner), vec3f(0.0), vec3f(1.0));
    var light: vec3f;
    if params.hlg > 0.5 {
        light = from_hlg(value);
    } else {
        light = from_pq(value);
    }
    // By the brightest part, which keeps the hue.
    let brightest = max(light.r, max(light.g, light.b));
    light *= compression(brightest) / WHITE;
    if params.wide > 0.5 {
        light = vec3f(
            dot(light, vec3f(1.6605, -0.5876, -0.0728)),
            dot(light, vec3f(-0.1246, 1.1329, -0.0083)),
            dot(light, vec3f(-0.0182, -0.1006, 1.1187)),
        );
    }
    return vec4f(pow(clamp(light, vec3f(0.0), vec3f(1.0)), vec3f(1.0 / 2.2)), 1.0);
}

// Pictures from image files are red, green and blue already, multiplied by their opacity.
@fragment fn image(corner: Corner) -> @location(0) vec4f {
    return textureSample(first, smooth_sampler, corner.at);
}
