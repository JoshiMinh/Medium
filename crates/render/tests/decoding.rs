// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Decodes real files, draws them, and compares every pixel with software decoding. Opens no
//! window.

mod common;

use std::collections::VecDeque;

use common::{Decoding, FORMAT, Player, compare, draw, draw_covered, gpus, values};
use medium_images::Image;
use medium_media::Pixels;
use medium_render::{Compositor, Content, Lens, Overlay, Room, Screen, Shape, compiled_shaders};
use test_media::Recipe;
use test_media::captions::{Codec, video};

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

#[test]
fn hardware_keeps_closed_captions() {
    let file = video(Codec::H264, "mp4").unwrap();
    let read = |decoding| {
        let mut player = Player::open_file(&file, decoding);
        let frames = std::iter::from_fn(|| player.next());
        let captions: Vec<_> = frames
            .map(|frame| frame.captions().map(<[u8]>::to_vec))
            .collect();
        (captions, player.decoder.name())
    };
    let (expected, _) = read(Decoding::Software);
    assert!(expected.len() == 100 && expected.iter().all(Option::is_some));
    for gpu in gpus() {
        let (found, decoder) = read(Decoding::Hardware(gpu.decoder_device()));
        assert_eq!((decoder, &found), ("DX12", &expected), "{}", gpu.name());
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

/// An image with one value for red, green, blue and opacity per pixel.
fn image(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Image {
    let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
    Image {
        width,
        height,
        pixels: pixels.flat_map(|(x, y)| pixel(x, y)).collect(),
    }
}

#[test]
fn images_are_drawn_exactly() {
    for gpu in gpus() {
        let mut compositor = Compositor::new(&gpu, FORMAT);
        let colours = image(300, 200, |x, y| [x as u8, y as u8, (x ^ y) as u8, 255]);
        let expected: Vec<u8> = colours.pixels.clone();
        // Twice, because the second one reuses the texture.
        for _ in 0..2 {
            let content = Content::Image(colours.clone());
            let drawn = draw(&gpu, &mut compositor, content, (300, 200)).unwrap();
            let drawn: Vec<u8> = drawn.iter().map(|v| (v * 255.0).round() as u8).collect();
            assert!(drawn == expected, "{}", gpu.name());
        }
    }
}

fn bytes(drawn: &[f32]) -> Vec<u8> {
    drawn.iter().map(|v| (v * 255.0).round() as u8).collect()
}

/// At full size, the window shows a part of the picture without changing any pixel.
#[test]
fn enlarged_and_turned_images_are_drawn_exactly() {
    let window = (120, 80);
    let colours = image(300, 200, |x, y| [x as u8, y as u8, (x ^ y) as u8, 255]);
    let room = Room {
        shape: Shape::image(300, 200),
        window,
    };
    let mut full = Lens::default();
    full.zoom_to(&room, 1.0, None);
    full.move_by(&room, [50.0, -30.0]);
    let mut turned = Lens::default();
    turned.turn(1);
    turned.zoom_to(&room, 1.0, None);
    let mut double = Lens::default();
    double.zoom_to(&room, 2.0, None);
    double.move_by(&room, [1e9; 2]);
    for gpu in gpus() {
        let mut compositor = Compositor::new(&gpu, FORMAT);
        let mut look = |lens: &Lens| {
            let content = Content::Image(colours.clone());
            let drawn = draw_covered(&gpu, &mut compositor, content, lens, (None, None), window);
            bytes(&drawn.unwrap())
        };
        // The middle of the picture is at 150, 100 and moved to the right and up.
        let expected = image(120, 80, |x, y| {
            let (x, y) = (x + 90 - 50, y + 60 + 30);
            [x as u8, y as u8, (x ^ y) as u8, 255]
        });
        assert!(look(&full) == expected.pixels, "{}", gpu.name());
        // Now 200 by 300, and its left edge is at the top.
        let expected = image(120, 80, |x, y| {
            let (x, y) = (y + 110, 199 - (x + 40));
            [x as u8, y as u8, (x ^ y) as u8, 255]
        });
        assert!(look(&turned) == expected.pixels, "{}", gpu.name());
        // The top left corner, where red counts the columns.
        let red = look(&double);
        let red = |x: usize| red[x * 4] as i32;
        assert!((red(0), red(1)) == (0, 0) && (red(101) - 50).abs() <= 1);
    }
}

/// Phones store upright videos lying on their side.
#[test]
fn upright_videos_are_turned() {
    for gpu in gpus() {
        for device in [gpu.decoder_device(), None] {
            let mut player = Player::open(&test_media::UPRIGHT, Decoding::Hardware(device));
            let frame = player.next().unwrap();
            assert_eq!((frame.layout.width, frame.layout.height), (640, 360));
            assert_eq!(frame.layout.orientation, 6);
            let mut compositor = Compositor::new(&gpu, FORMAT);
            let size = (400, 640);
            let drawn = draw(&gpu, &mut compositor, Content::Video(frame), size).unwrap();
            let at = |x: usize, y: usize| [0, 2].map(|c| drawn[(y * 400 + x) * 4 + c].round());
            // Red was on the left and is at the top now. There is black at both sides.
            assert_eq!(at(200, 10), [1.0, 0.0]);
            assert_eq!(at(200, 630), [0.0, 1.0]);
            assert_eq!((at(10, 320), at(390, 320)), ([0.0; 2], [0.0; 2]));
        }
    }
}

/// The layer covers the whole target, also where the picture leaves it black.
#[test]
fn a_layer_lies_over_the_picture() {
    let size = wgpu::Extent3d {
        width: 40,
        height: 10,
        depth_or_array_layers: 1,
    };
    for gpu in gpus() {
        let layer = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        // Half of a red that is half transparent, then nothing.
        let half = |x: u32| if x < 20 { [128, 0, 0, 128] } else { [0; 4] };
        let pixels = image(40, 10, |x, _| half(x)).pixels;
        let rows = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(160),
            rows_per_image: None,
        };
        gpu.queue
            .write_texture(layer.as_image_copy(), &pixels, rows, size);
        let mut compositor = Compositor::new(&gpu, FORMAT);
        let white = Content::Image(image(10, 10, |_, _| [255; 4]));
        let lens = Lens::default();
        let over = (None, Some(&layer));
        let drawn = draw_covered(&gpu, &mut compositor, white, &lens, over, (40, 10));
        let drawn = drawn.unwrap();
        let red = |x: usize| [0, 1, 2].map(|c| (drawn[x * 4 + c] * 255.0).round());
        // The picture is from 15 to 25.
        assert_eq!(red(5), [128.0, 0.0, 0.0]);
        assert_eq!(red(17), [255.0, 127.0, 127.0]);
        assert_eq!(red(22), [255.0; 3]);
        assert_eq!(red(35), [0.0; 3]);
    }
}

/// Each pixel of an overlay is one of the window, at the right place of the picture.
#[test]
fn an_overlay_lies_on_the_picture() {
    let pixel = |x: u32, y: u32| [x as u8 * 20, y as u8 * 30, 0, 255];
    let overlay = Overlay {
        // The picture is drawn from 20 to 80, with 60 by 40 pixels.
        place: [6.0 / 60.0, 4.0 / 40.0, 10.0 / 60.0, 5.0 / 40.0],
        width: 10,
        height: 5,
        pixels: image(10, 5, pixel).pixels,
    };
    let expected = image(100, 40, |x, y| match (x, y) {
        (26..36, 4..9) => pixel(x - 26, y - 4),
        (20..80, _) => [0, 0, 255, 255],
        _ => [0, 0, 0, 255],
    });
    for gpu in gpus() {
        let mut compositor = Compositor::new(&gpu, FORMAT);
        let blue = Content::Image(image(30, 20, |_, _| [0, 0, 255, 255]));
        let over = (Some(&overlay), None);
        // Small pictures don't grow by themselves.
        let mut lens = Lens::default();
        let room = Room {
            shape: Shape::image(30, 20),
            window: (100, 40),
        };
        lens.zoom_to(&room, 2.0, None);
        // An earlier one must leave nothing behind.
        compositor.prepare_overlay(&Overlay {
            place: [0.0; 4],
            width: 60,
            height: 40,
            pixels: vec![255; 60 * 40 * 4],
        });
        let drawn = draw_covered(&gpu, &mut compositor, blue, &lens, over, (100, 40));
        assert!(bytes(&drawn.unwrap()) == expected.pixels, "{}", gpu.name());
    }
}

/// Without smaller versions, single black and white pixels would flicker or turn into stripes.
#[test]
fn large_images_are_reduced_smoothly() {
    for gpu in gpus() {
        let mut compositor = Compositor::new(&gpu, FORMAT);
        let checks = image(3000, 2000, |x, y| {
            let value = ((x ^ y) as u8 & 1) * 255;
            [value, value, value, 255]
        });
        let drawn = draw(&gpu, &mut compositor, Content::Image(checks), (333, 222)).unwrap();
        for pixel in drawn.chunks(4) {
            assert!(
                (pixel[0] - 0.5).abs() < 0.02,
                "{} on {}",
                pixel[0],
                gpu.name()
            );
        }
    }
}

/// The longest side a GPU can hold.
#[test]
fn very_large_images_can_be_drawn() {
    let side = medium_images::LARGEST_SIDE;
    for gpu in gpus() {
        let mut compositor = Compositor::new(&gpu, FORMAT);
        let grey = Image {
            width: side,
            height: side / 2,
            pixels: vec![128; (side * side * 2) as usize],
        };
        let drawn = draw(&gpu, &mut compositor, Content::Image(grey), (256, 128)).unwrap();
        assert!(drawn.iter().all(|v| (v - 128.0 / 255.0).abs() < 0.005));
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

/// If this fails, run `cargo run -p medium-ui --example record-shaders`.
#[test]
fn every_shader_is_built_in() {
    // Other tests in this process draw to other formats, but with the same shaders.
    for gpu in gpus() {
        Compositor::new(&gpu, Screen::FORMAT);
    }
    assert_eq!(compiled_shaders(), 0);
}
