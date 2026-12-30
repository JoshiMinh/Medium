// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Losing the GPU affects everything in the program that uses it, so this test runs alone.

mod common;

use common::compare;
use medium_render::{Gpu, GpuChoice};

/// FFmpeg 9.0 can't decode this file with DX12 on NVIDIA, and Windows then takes the GPU away.
/// Opening it again and decoding apart from the renderer must give the right pictures.
#[test]
fn playback_survives_losing_the_gpu() {
    let recipe = &test_media::HEVC_NVIDIA;
    let choice = GpuChoice::Named("NVIDIA".into());
    let (Ok(gpu), Ok(_)) = (Gpu::open(&choice), recipe.file()) else {
        println!("skipped, needs an NVIDIA GPU");
        return;
    };
    assert_eq!(gpu.problem(), None);
    match compare(&gpu, gpu.decoder_device(), recipe, 6) {
        Ok(decoder) => println!("{decoder} can decode this file now"),
        Err(problem) => {
            println!("the GPU was lost: {problem}");
            drop(gpu);
            let gpu = Gpu::open(&choice).expect("open the GPU again");
            assert_eq!(gpu.problem(), None);
            assert_eq!(compare(&gpu, None, recipe, 6), Ok("DX11"));
            assert_eq!(gpu.problem(), None);
        }
    }
}
