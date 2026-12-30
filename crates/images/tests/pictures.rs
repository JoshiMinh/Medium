// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Decodes real files of every supported format.

use std::path::PathBuf;

use medium_images::{Image, Images, decoded_size};

fn all(path: PathBuf, most: usize) -> Vec<(Image, f64)> {
    let mut images = Images::open(&path).unwrap();
    std::iter::from_fn(|| images.next_image().unwrap())
        .take(most)
        .collect()
}

/// Writes a file for one test and returns its path.
fn write(name: &str, data: &[u8]) -> PathBuf {
    let path = std::env::temp_dir().join(format!("medium-{}-{name}", std::process::id()));
    std::fs::write(&path, data).unwrap();
    path
}

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * image.width + x) * 4) as usize;
    image.pixels[at..at + 4].try_into().unwrap()
}

#[test]
fn still_pictures_look_the_same_in_every_format() {
    let recipes = test_media::STILLS
        .iter()
        .chain(&test_media::EXTENDED_STILLS);
    let images = recipes.map(|recipe| {
        let images = all(recipe.file().expect("make the test file"), usize::MAX);
        assert_eq!(images.len(), 1, "{}", recipe.name);
        let (image, _) = images.into_iter().next().unwrap();
        assert_eq!((image.width, image.height), (300, 200), "{}", recipe.name);
        assert_eq!(image.pixels.len(), 300 * 200 * 4);
        (recipe.name, image)
    });
    let images: Vec<_> = images.collect();
    let png = &images[0].1;
    assert!(pixel(png, 0, 0) != pixel(png, 60, 0), "there are bars");
    for (name, image) in &images {
        let differences = png.pixels.iter().zip(&image.pixels);
        let total: u64 = differences.map(|(a, b)| a.abs_diff(*b) as u64).sum();
        let average = total as f64 / png.pixels.len() as f64;
        println!("{name}: {average:.3} steps from PNG on average");
        assert!(average < 1.5, "{name}");
    }
}

#[test]
fn moving_pictures_repeat() {
    for recipe in &test_media::MOVING {
        let images = all(recipe.file().expect("make the test file"), 12);
        assert_eq!(images.len(), 12, "{}", recipe.name);
        for (i, (image, duration)) in images.iter().enumerate() {
            let expected = (i % 5 * 50) as u8;
            let found = pixel(image, 10, 10)[0];
            assert!(found.abs_diff(expected) < 8, "{} {i}: {found}", recipe.name);
            assert!((duration - 0.2).abs() < 0.001, "{} {duration}", recipe.name);
        }
    }
}

/// Adds the note of a camera that was held sideways to a JPEG file.
#[test]
fn photos_are_turned_upright() {
    let mut data = std::fs::read(test_media::STILLS[1].file().unwrap()).unwrap();
    let exif =
        b"\xFF\xE1\x00\x22Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    let straight = all(test_media::STILLS[1].file().unwrap(), 1).remove(0).0;
    data.splice(2..2, exif.iter().copied());
    let path = write("turned.jpg", &data);
    let turned = all(path.clone(), 1).remove(0).0;
    std::fs::remove_file(path).unwrap();
    assert_eq!((turned.width, turned.height), (200, 300));
    // Turned right by a quarter, the lower left corner becomes the upper left.
    assert_eq!(pixel(&turned, 0, 0), pixel(&straight, 0, 199));
}

#[test]
fn damaged_files_are_errors_or_partly_visible() {
    for recipe in test_media::STILLS.iter().chain(&test_media::MOVING) {
        let data = std::fs::read(recipe.file().unwrap()).unwrap();
        for length in [0, 3, 12, 40, data.len() / 2, data.len() - 1] {
            let path = write(&format!("cut-{length}-{}", recipe.name), &data[..length]);
            // Whatever happens, it must end without a panic.
            let result = Images::open(&path).and_then(|mut images| images.next_image());
            std::fs::remove_file(path).unwrap();
            println!(
                "{} cut to {length}: {:?}",
                recipe.name,
                result.map(|i| i.is_some())
            );
        }
    }
}

#[test]
fn pictures_too_large_for_a_gpu_are_reduced() {
    let side = medium_images::LARGEST_SIDE;
    let path = write("wide.png", b"");
    let grey = image::RgbaImage::from_pixel(side * 2, 10, image::Rgba([90, 90, 90, 255]));
    grey.save(&path).unwrap();
    let reduced = all(path.clone(), 1).remove(0).0;
    std::fs::remove_file(path).unwrap();
    assert_eq!((reduced.width, reduced.height), (side, 5));
    assert_eq!(pixel(&reduced, side - 1, 4), [90, 90, 90, 255]);
}

#[test]
fn the_size_is_known_without_decoding() {
    let recipes = test_media::STILLS.iter().chain(&test_media::MOVING);
    for recipe in recipes.chain(&test_media::EXTENDED_STILLS) {
        let file = recipe.file().unwrap();
        let pixels = all(file.clone(), 1).remove(0).0.pixels;
        assert_eq!(decoded_size(&file), Some(pixels.len() as u64), "{file:?}");
    }
    assert_eq!(decoded_size(&write("size.png", b"nothing")), None);
}

#[test]
fn other_files_are_refused() {
    let path = write("words.png", b"only words");
    assert!(Images::open(&path).is_err());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn icons_open() {
    let icon = all(test_media::ICON.file().unwrap(), 1).remove(0).0;
    assert_eq!((icon.width, icon.height), (48, 48));
    let [red, green, blue, opacity] = pixel(&icon, 20, 20);
    assert!(red > 250 && green < 5 && blue < 5 && opacity == 255);
}

fn draw(name: &str, content: &str) -> Result<Image, String> {
    let text = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20">{content}</svg>"#
    );
    let path = write(name, text.as_bytes());
    let image = Images::open(&path).and_then(|mut images| images.next_image());
    std::fs::remove_file(path).unwrap();
    image.map(|image| image.unwrap().0)
}

const WHITE: [u8; 4] = [255; 4];

#[test]
fn vector_drawings_are_sharp_and_on_white() {
    let half = r##"<rect width="20" height="20" fill="#00f"/>"##;
    let image = draw("half.svg", half).unwrap();
    assert_eq!((image.width, image.height), (2560, 1280));
    assert_eq!(pixel(&image, 1279, 700), [0, 0, 255, 255]);
    assert_eq!(pixel(&image, 1280, 700), WHITE);
    let words = r#"<text x="2" y="15" font-size="15">Medium</text>"#;
    let image = draw("words.svg", words).unwrap();
    assert!(image.pixels.iter().any(|value| *value < 50), "text shows");
}

#[test]
fn compressed_drawings_open_but_do_not_grow_without_end() {
    use std::io::Write;
    let compress = |text: &str, spaces: usize| {
        let mut file = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        file.write_all(text.as_bytes()).unwrap();
        let block = vec![b' '; 1 << 20];
        for _ in 0..spaces {
            file.write_all(&block).unwrap();
        }
        file.finish().unwrap()
    };
    let text = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"></svg>"#;
    let path = write("small.svgz", &compress(text, 0));
    assert_eq!(all(path.clone(), 9).len(), 1);
    std::fs::remove_file(path).unwrap();
    let path = write("bomb.svgz", &compress(text, 70));
    let problem = Images::open(&path).err().unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(problem, "the file is too large");
}

/// Otherwise a drawing could reach files and servers of its choice.
#[test]
fn drawings_never_open_other_files() {
    let secret = write("secret.png", b"");
    let red = image::RgbaImage::from_pixel(40, 20, image::Rgba([255, 0, 0, 255]));
    red.save(&secret).unwrap();
    let name = secret.file_name().unwrap().to_str().unwrap();
    for link in [name, secret.to_str().unwrap()] {
        let content = format!(r#"<image href="{link}" width="40" height="20"/>"#);
        let image = draw("link.svg", &content).unwrap();
        assert!(image.pixels.iter().all(|value| *value == 255), "{link}");
    }
    std::fs::remove_file(secret).unwrap();
}

#[test]
fn hostile_drawings_do_not_end_the_program() {
    for depth in [900, 100_000] {
        let nested = "<g>".repeat(depth) + &"</g>".repeat(depth);
        let result = draw(&format!("deep-{depth}.svg"), &nested);
        println!("{depth} levels: {:?}", result.map(|i| i.width));
    }
    let itself = r##"<g id="a"><use href="#a"/></g>"##;
    println!("in itself: {:?}", draw("loop.svg", itself).map(|i| i.width));
}

#[test]
fn pictures_with_one_channel_open() {
    for recipe in &test_media::GREY_STILLS {
        let image = all(recipe.file().expect("make the test file"), 1)
            .remove(0)
            .0;
        assert_eq!((image.width, image.height), (30, 20), "{}", recipe.name);
        assert_eq!(pixel(&image, 3, 10), [255; 4], "{}", recipe.name);
        assert_eq!(pixel(&image, 26, 10), [0, 0, 0, 255], "{}", recipe.name);
    }
}

#[test]
fn light_is_coded_for_the_screen_and_keeps_its_opacity() {
    let file = test_media::CLEAR_EXR.file().expect("make the test file");
    let [red, green, blue, opacity] = pixel(&all(file, 1).remove(0).0, 5, 5);
    // The colour itself has a quarter of the light, which sRGB codes as 137. Multiplied by the
    // opacity again, that is 69.
    assert_eq!(opacity, 128);
    assert!(red.abs_diff(69) <= 1, "{red}");
    assert_eq!((red, red), (green, blue));
}

/// Opens a file made by hand.
fn open(name: &str, data: &[u8]) -> Result<Image, String> {
    let path = write(name, data);
    let image = Images::open(&path).and_then(|mut images| images.next_image());
    if let Ok(Some((image, _))) = &image {
        assert_eq!(
            decoded_size(&path),
            Some(image.pixels.len() as u64),
            "{name}"
        );
    }
    std::fs::remove_file(path).unwrap();
    image.map(|image| image.unwrap().0)
}

fn numbers(values: &[u32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

/// A DDS file: the kind of its pixels as the header says it, then the pixels.
fn dds(width: u32, height: u32, kind: [u32; 7], dx10: &[u32], pixels: &[u8]) -> Vec<u8> {
    // Size of the header, which fields count, height, width, then pitch, depth, smaller copies
    // and 11 unused numbers. The kind of pixel is 32 bytes, and 5 numbers follow it.
    let mut data = b"DDS ".to_vec();
    data.extend(numbers(&[124, 0x1007, height, width]));
    data.extend([0; 14 * 4]);
    data.extend(numbers(&[32]));
    data.extend(numbers(&kind));
    data.extend(numbers(&[0x1000, 0, 0, 0, 0]));
    data.extend(numbers(dx10));
    data.extend(pixels);
    data
}

fn four_letters(letters: &[u8; 4]) -> [u32; 7] {
    [4, u32::from_le_bytes(*letters), 0, 0, 0, 0, 0]
}

/// Blue, green, red and a fourth byte, each in its own byte.
fn bgra(flags: u32, opacity_mask: u32) -> [u32; 7] {
    [flags, 0, 32, 0xFF_0000, 0xFF00, 0xFF, opacity_mask]
}

#[test]
fn textures_open_compressed_and_not() {
    let pixels = [30, 20, 10, 40].repeat(16);
    // With opacity, and without, where the fourth byte means nothing.
    let image = open("a.dds", &dds(4, 4, bgra(0x41, 0xFF00_0000), &[], &pixels)).unwrap();
    assert_eq!(pixel(&image, 3, 3), [2, 3, 5, 40]);
    let image = open("x.dds", &dds(4, 4, bgra(0x40, 0), &[], &pixels)).unwrap();
    assert_eq!(pixel(&image, 3, 3), [10, 20, 30, 255]);
    // A block of 4 by 4 pixels in the oldest compression: two colours, then which one each takes.
    let red = [0x00, 0xF8, 0x00, 0x00, 0, 0, 0, 0];
    let image = open("1.dds", &dds(4, 4, four_letters(b"DXT1"), &[], &red)).unwrap();
    assert_eq!(pixel(&image, 2, 2), [255, 0, 0, 255]);
    // And in the newest, BC7, which the DX10 part of a header names. Mode 6: the mode, two ends of
    // red, green, blue and opacity in 7 bits each, a last bit for each end, and where each pixel
    // lies between them.
    let ends = [127, 127, 0, 0, 0, 0, 127, 127];
    let mut block: u128 = 1 << 6;
    for (i, end) in ends.iter().enumerate() {
        block |= end << (7 + 7 * i);
    }
    block |= 0b11 << 63;
    let data = dds(
        4,
        4,
        four_letters(b"DX10"),
        &[98, 3, 0, 1, 0],
        &block.to_le_bytes(),
    );
    let image = open("7.dds", &data).unwrap();
    assert_eq!(pixel(&image, 1, 1), [255, 1, 1, 255]);
}

/// A cursor of the given pictures: side, hot spot and the file of each.
fn cursor(pictures: &[(u8, u16, Vec<u8>)]) -> Vec<u8> {
    let mut data = vec![0, 0, 2, 0, pictures.len() as u8, 0];
    let mut at = 6 + 16 * pictures.len() as u32;
    for (side, spot, picture) in pictures {
        data.extend([*side, *side, 0, 0]);
        data.extend([*spot, *spot].iter().flat_map(|value| value.to_le_bytes()));
        data.extend(numbers(&[picture.len() as u32, at]));
        at += picture.len() as u32;
    }
    for (_, _, picture) in pictures {
        data.extend(picture);
    }
    data
}

/// A square of one colour as cursors store it: a BMP without its first header, twice as high for
/// the mask that follows.
fn bitmap(side: u32, blue_green_red_opacity: [u8; 4]) -> Vec<u8> {
    let mut data = numbers(&[40, side, side * 2]);
    data.extend([1, 0, 32, 0]);
    data.extend([0; 6 * 4]);
    data.extend(blue_green_red_opacity.repeat((side * side) as usize));
    data.extend(vec![0; (side.div_ceil(32) * 4 * side) as usize]);
    data
}

#[test]
fn cursors_show_their_largest_picture_wherever_the_hot_spot_is() {
    // The small one has the hot spot that reads as the higher colour depth.
    let small = (16, 15, bitmap(16, [255, 0, 0, 255]));
    let large = (32, 0, bitmap(32, [0, 0, 255, 255]));
    let image = open("two.cur", &cursor(&[small, large])).unwrap();
    assert_eq!((image.width, image.height), (32, 32));
    assert_eq!(pixel(&image, 5, 5), [255, 0, 0, 255]);
    assert!(open("none.cur", &cursor(&[])).is_err());
}

/// Cuts and changes files of the extended formats every way that is cheap to try.
#[test]
fn damaged_extended_files_do_not_end_the_program() {
    let recipes = test_media::EXTENDED_STILLS
        .iter()
        .chain(&test_media::GREY_STILLS);
    let mut samples: Vec<(String, Vec<u8>)> = recipes
        .map(|recipe| {
            let data = std::fs::read(recipe.file().expect("make the test file")).unwrap();
            (recipe.name.into(), data)
        })
        .collect();
    let pixels = [30, 20, 10, 40].repeat(16);
    samples.push((
        "made.dds".into(),
        dds(4, 4, bgra(0x41, 0xFF00_0000), &[], &pixels),
    ));
    let block = [0; 16];
    let data = dds(4, 4, four_letters(b"DX10"), &[98, 3, 0, 1, 0], &block);
    samples.push(("made-7.dds".into(), data));
    samples.push((
        "made.cur".into(),
        cursor(&[(16, 0, bitmap(16, [1, 2, 3, 4]))]),
    ));
    // At the same time, since writing the thousands of files is what takes long.
    std::thread::scope(|scope| {
        for (name, data) in &samples {
            scope.spawn(move || damage(name, data));
        }
    });
}

fn damage(name: &str, data: &[u8]) {
    let try_one = |data: &[u8]| {
        let path = write(&format!("damaged-{name}"), data);
        // Whatever happens, it must end.
        let _ = Images::open(&path).and_then(|mut images| images.next_image());
        decoded_size(&path);
        std::fs::remove_file(path).unwrap();
    };
    for length in [0, 3, 12, 20, 40, 130, data.len() / 2, data.len() - 1] {
        try_one(&data[..length.min(data.len())]);
    }
    // The headers, where sizes and kinds are.
    for at in 0..data.len().min(160) {
        for value in [0, 1, 0x7F, 0xFF] {
            let mut damaged = data.to_vec();
            damaged[at] = value;
            try_one(&damaged);
        }
    }
}

#[test]
fn pictures_that_claim_to_be_huge_are_refused() {
    let huge = 100_000;
    let texture = dds(huge, huge, bgra(0x41, 0xFF00_0000), &[], &[0; 64]);
    assert!(open("huge.dds", &texture).is_err());
    let mut qoi = b"qoif".to_vec();
    qoi.extend([huge.to_be_bytes(), huge.to_be_bytes()].concat());
    qoi.extend([4, 0]);
    assert!(open("huge.qoi", &qoi).is_err());
    assert!(open("huge.ppm", b"P6\n100000 100000\n255\n").is_err());
    assert!(open("empty.ppm", b"P6\n0 0\n255\n").is_err());
    // TGA says its size in 2 bytes each, so 65535 is the most.
    let mut tga = [0; 18];
    (tga[2], tga[16]) = (2, 32);
    tga[12..16].fill(0xFF);
    assert!(open("huge.tga", &tga).is_err());
}
