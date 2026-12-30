// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

use medium_media::{Chroma, Layout, Matrix};

/// How to get red, green and blue from three sampled texture values: each row multiplies the
/// values and adds its last number.
pub fn rows(layout: &Layout) -> [[f32; 4]; 3] {
    // A sampled value is between 0 and 1. This turns it into the stored code number.
    let largest = (1u32 << (layout.bytes * 8)) - 1;
    let code = largest as f64 / (1u32 << layout.shift) as f64;
    let depth = 1u32 << layout.depth;
    let unit = depth as f64 / 256.0; // One step of 8-bit video.
    let (black, light_span, middle, color_span) = if layout.full_range {
        let top = (depth - 1) as f64;
        (0.0, top, depth as f64 / 2.0, top)
    } else {
        (16.0 * unit, 219.0 * unit, 128.0 * unit, 224.0 * unit)
    };
    let light = [code / light_span, -black / light_span];
    let color = [code / color_span, -middle / color_span];

    let (red, blue) = match layout.matrix {
        Matrix::Rgb => {
            let row = |i: usize| {
                let mut row = [0.0; 4];
                row[i] = light[0] as f32;
                row[3] = light[1] as f32;
                row
            };
            return [row(0), row(1), row(2)];
        }
        Matrix::Bt601 => (0.299, 0.114),
        Matrix::Bt709 => (0.2126, 0.0722),
        Matrix::Bt2020 => (0.2627, 0.0593),
    };
    let green = 1.0 - red - blue;
    let row = |cb: f64, cr: f64| {
        let (cb, cr) = match layout.chroma {
            Chroma::None => (0.0, 0.0),
            _ => (cb, cr),
        };
        [
            light[0] as f32,
            (cb * color[0]) as f32,
            (cr * color[0]) as f32,
            (light[1] + (cb + cr) * color[1]) as f32,
        ]
    };
    let (for_red, for_blue) = (2.0 * (1.0 - red), 2.0 * (1.0 - blue));
    [
        row(0.0, for_red),
        row(-for_blue * blue / green, -for_red * red / green),
        row(for_blue, 0.0),
    ]
}

#[cfg(test)]
mod tests {
    use medium_media::Transfer;

    use super::*;

    const HD: Layout = Layout {
        width: 1920,
        height: 1080,
        pixel_shape: 1.0,
        orientation: 1,
        depth: 8,
        bytes: 1,
        shift: 0,
        chroma: Chroma::Separate,
        matrix: Matrix::Bt709,
        full_range: false,
        transfer: Transfer::Sdr,
        wide: false,
        peak: 0.0,
    };

    /// Converts stored values the way the shader does.
    fn convert(layout: &Layout, stored: [u32; 3]) -> [f32; 3] {
        let largest = ((1u32 << (layout.bytes * 8)) - 1) as f32;
        rows(layout).map(|row| {
            let sum: f32 = (0..3).map(|i| row[i] * stored[i] as f32 / largest).sum();
            sum + row[3]
        })
    }

    #[track_caller]
    fn assert_near(actual: [f32; 3], expected: [f32; 3]) {
        for (a, e) in actual.iter().zip(expected) {
            assert!((a - e).abs() < 0.004, "{actual:?} is not {expected:?}");
        }
    }

    #[test]
    fn black_and_white() {
        assert_near(convert(&HD, [16, 128, 128]), [0.0; 3]);
        assert_near(convert(&HD, [235, 128, 128]), [1.0; 3]);
        let full = Layout {
            full_range: true,
            ..HD
        };
        assert_near(convert(&full, [0, 128, 128]), [0.0; 3]);
        assert_near(convert(&full, [255, 128, 128]), [1.0; 3]);
    }

    /// Red in each standard, from its published luma weights.
    #[test]
    fn pure_red() {
        assert_near(convert(&HD, [63, 102, 240]), [1.0, 0.0, 0.0]);
        let sd = Layout {
            matrix: Matrix::Bt601,
            ..HD
        };
        assert_near(convert(&sd, [81, 90, 240]), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn ten_bits_in_the_top_or_bottom_of_sixteen() {
        let low = Layout {
            depth: 10,
            bytes: 2,
            ..HD
        };
        assert_near(convert(&low, [940, 512, 512]), [1.0; 3]);
        let high = Layout { shift: 6, ..low };
        assert_near(convert(&high, [940 << 6, 512 << 6, 512 << 6]), [1.0; 3]);
    }

    #[test]
    fn rgb_and_grey_pass_through() {
        let rgb = Layout {
            matrix: Matrix::Rgb,
            full_range: true,
            ..HD
        };
        assert_near(convert(&rgb, [255, 0, 51]), [1.0, 0.0, 0.2]);
        let grey = Layout {
            chroma: Chroma::None,
            full_range: true,
            ..HD
        };
        assert_near(convert(&grey, [51, 7, 99]), [0.2; 3]);
    }
}
