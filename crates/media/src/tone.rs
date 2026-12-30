// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! HDR for still pictures made on the CPU, such as those of the seek bar. Playing video does the
//! same on the GPU (`video.wgsl` of `medium-render`), so both must change together.

use crate::frame::{Layout, Transfer};

/// The brightness that SDR white stands for, in cd/m², after ITU-R BT.2408.
const WHITE: f32 = 203.0;

const PQ_M1: f32 = 2610.0 / 16384.0;
const PQ_M2: f32 = 2523.0 / 4096.0 * 128.0;
const PQ_C1: f32 = 3424.0 / 4096.0;
const PQ_C2: f32 = 2413.0 / 4096.0 * 32.0;
const PQ_C3: f32 = 2392.0 / 4096.0 * 32.0;

/// The brightness of a PQ value, in cd/m² (SMPTE ST 2084).
fn from_pq(value: f32) -> f32 {
    let power = value.powf(1.0 / PQ_M2);
    let part = (power - PQ_C1).max(0.0) / (PQ_C2 - PQ_C3 * power);
    10_000.0 * part.powf(1.0 / PQ_M1)
}

fn to_pq(nits: f32) -> f32 {
    let power = (nits / 10_000.0).powf(PQ_M1);
    ((PQ_C1 + PQ_C2 * power) / (1.0 + PQ_C3 * power)).powf(PQ_M2)
}

/// The light of the scene for an HLG value, from 0 to 1 (ARIB STD-B67).
fn from_hlg(value: f32) -> f32 {
    let (a, b, c) = (0.178_832_77, 0.284_668_9, 0.559_910_7);
    if value <= 0.5 {
        value * value / 3.0
    } else {
        (((value - c) / a).exp() + b) / 12.0
    }
}

/// The part to multiply light by, so that `peak` becomes SDR white (ITU-R BT.2390).
fn compression(nits: f32, peak: f32) -> f32 {
    if peak <= WHITE || nits <= 0.0 {
        return 1.0;
    }
    let top = to_pq(peak);
    let value = (to_pq(nits) / top).min(1.0);
    let limit = to_pq(WHITE) / top;
    let knee = 1.5 * limit - 0.5;
    if value < knee {
        return 1.0;
    }
    let t = (value - knee) / (1.0 - knee);
    let (t2, t3) = (t * t, t * t * t);
    let curved = (2.0 * t3 - 3.0 * t2 + 1.0) * knee
        + (t3 - 2.0 * t2 + t) * (1.0 - knee)
        + (-2.0 * t3 + 3.0 * t2) * limit;
    from_pq(curved * top) / nits
}

/// Turns the red, green, blue and opacity of an HDR picture into those of an SDR one.
pub(crate) fn map(pixels: &mut [u8], layout: &Layout) {
    if layout.transfer == Transfer::Sdr {
        return;
    }
    let is_hlg = layout.transfer == Transfer::Hlg;
    let decoded: [f32; 256] = std::array::from_fn(|i| {
        let value = i as f32 / 255.0;
        if is_hlg {
            from_hlg(value)
        } else {
            from_pq(value)
        }
    });
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let mut light = [0, 1, 2].map(|i| decoded[usize::from(pixel[i])]);
        if is_hlg {
            // From the light of the scene to that of a display of 1000 cd/m².
            let brightness = 0.2627 * light[0] + 0.6780 * light[1] + 0.0593 * light[2];
            let gain = 1000.0 * brightness.powf(0.2);
            light = light.map(|part| part * gain);
        }
        // By the brightest part, which keeps the hue.
        let brightest = light[0].max(light[1]).max(light[2]);
        let factor = compression(brightest, layout.peak) / WHITE;
        let [r, g, b] = light.map(|part| part * factor);
        let narrow = if layout.wide {
            [
                1.6605 * r - 0.5876 * g - 0.0728 * b,
                -0.1246 * r + 1.1329 * g - 0.0083 * b,
                -0.0182 * r - 0.1006 * g + 1.1187 * b,
            ]
        } else {
            [r, g, b]
        };
        for (stored, part) in pixel.iter_mut().zip(narrow) {
            *stored = (part.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
        }
    }
}
