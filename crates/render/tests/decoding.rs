// Copyright © 2026 StackBase Inc. All rights reserved.

//! Decodes real files, draws them, and compares every pixel with software decoding. Opens no
//! window.

mod common;

use std::collections::VecDeque;

use common::{Decoding, Player, compare, gpus, values};
use medium_media::Pixels;
use medium_render::{Compositor, Screen, compiled_shaders};
use test_media::Recipe;

/// Compares frames on every GPU, and checks which decoder was used.
fn expect(recipe: &Recipe, frames: usize, decoder: &str) {
    for gpu in gpus() {
        assert_eq!(
            compare(&gpu, gpu.decoder_device(), recipe, frames),
            Ok(decoder)
        );
    }
}

#[test]
fn h264_matches_software() {
    expect(&test_media::H264, 15, "DX12");
}

#[test]
fn av1_matches_software() {
    expect(&test_media::AV1, 15, "DX12");
}

#[test]
fn hevc_10_bit_matches_software() {
    expect(&test_media::HEVC_10_BIT, 6, "DX12");
}

#[test]
fn formats_without_hardware_support_match_software() {
    for recipe in [
        &test_media::MPEG4,
        &test_media::PACKED_RGB,
        &test_media::YUV444_10_BIT,
    ] {
        expect(recipe, 10, "software");
    }
}

/// Seeks forwards and backwards while frames from before are still in use.
#[test]
fn a_seek_matches_software() {
    for (recipe, times) in [
        (&test_media::H264, [7.9, 2.05, 5.0]),
        (&test_media::HEVC_10_BIT, [7.9, 2.05, 4.2]),
        (&test_media::AV1, [1.5, 0.2, 1.0]),
    ] {
        let mut reference = Player::open(recipe, Decoding::Software);
        let expected = times.map(|time| {
            let frame = reference.seek(time);
            (frame.time, values(&frame))
        });
        for gpu in gpus() {
            let mut player = Player::open(recipe, Decoding::Hardware(gpu.decoder_device()));
            let mut in_use: Vec<_> = (0..4).map(|_| player.next().unwrap()).collect();
            for (time, expected) in times.iter().zip(&expected) {
                let frame = player.seek(*time);
                let found = (frame.time, values(&frame.into_memory().unwrap()));
                let is_same = found == *expected;
                assert!(is_same, "{} at {time} on {}", recipe.name, gpu.name());
                in_use.remove(0);
                in_use.push(player.next().unwrap());
            }
            assert_eq!(player.decoder.name(), "DX12");
        }
    }
}

/// Changes the decoder at several points, with frames still in use, as a real failure would.
#[test]
fn changing_the_decoder_loses_and_repeats_nothing() {
    for gpu in gpus() {
        let mut reference = Player::open(&test_media::H264, Decoding::Software);
        let expected: Vec<f64> = std::iter::from_fn(|| reference.next())
            .map(|f| f.time)
            .collect();
        assert_eq!(expected.len(), 600);
        // 0 is before the first frame, 119 to 121 are around a keyframe.
        for (first, second) in [(0, 1), (7, 119), (120, 121), (250, 599)] {
            let mut player =
                Player::open(&test_media::H264, Decoding::Hardware(gpu.decoder_device()));
            let mut in_use = VecDeque::new();
            let mut names = vec![player.decoder.name()];
            let mut times = Vec::new();
            loop {
                if times.len() == [first, second, usize::MAX][names.len() - 1] {
                    player.decoder.use_next_decoder("test").unwrap();
                    names.push(player.decoder.name());
                }
                let Some(frame) = player.next() else { break };
                times.push(frame.time);
                in_use.push_back(frame);
                if in_use.len() > 4 {
                    in_use.pop_front();
                }
            }
            assert_eq!(names, ["DX12", "DX11", "software"]);
            assert_eq!(times, expected, "changed at {first} and {second}");
        }
    }
}

/// Hardware pictures must arrive on the renderer's GPU, not through normal memory.
#[test]
fn hardware_pictures_stay_on_the_gpu() {
    for gpu in gpus() {
        let frame = Player::open(&test_media::H264, Decoding::Hardware(gpu.decoder_device()))
            .next()
            .unwrap();
        assert!(matches!(frame.pixels(), Pixels::Gpu(_)), "{}", gpu.name());
    }
}

/// If this fails, run `cargo run -p medium-render --example record-shaders`.
#[test]
fn every_shader_is_built_in() {
    // Other tests in this process draw to other formats, but with the same shaders.
    for gpu in gpus() {
        Compositor::new(&gpu, Screen::FORMAT);
    }
    assert_eq!(compiled_shaders(), 0);
}
