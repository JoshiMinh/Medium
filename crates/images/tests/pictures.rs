// Copyright © 2026 StackBase Inc. All rights reserved.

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
    let images = test_media::STILLS.map(|recipe| {
        let images = all(recipe.file().expect("make the test file"), usize::MAX);
        assert_eq!(images.len(), 1, "{}", recipe.name);
        let (image, _) = images.into_iter().next().unwrap();
        assert_eq!((image.width, image.height), (300, 200), "{}", recipe.name);
        assert_eq!(image.pixels.len(), 300 * 200 * 4);
        (recipe.name, image)
    });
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
    for recipe in test_media::STILLS.iter().chain(&test_media::MOVING) {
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
