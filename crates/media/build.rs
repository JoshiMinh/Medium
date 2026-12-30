// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Generates the FFmpeg bindings. FFMPEG_DIR must point at an LGPL shared build with headers.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    println!("cargo:rerun-if-changed=wrapper.h");
    println!("cargo:rerun-if-changed=build.rs");
    let folder = std::env::var("FFMPEG_DIR")
        .expect("set FFMPEG_DIR to the folder of an LGPL shared FFmpeg build");
    // Each needs some of those before it.
    let libraries = ["avutil", "swresample", "swscale", "avcodec", "avformat"];
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        make_import_libraries(&folder, &libraries);
    } else {
        println!("cargo:rustc-link-search=native={folder}/lib");
    }
    for library in libraries {
        println!("cargo:rustc-link-lib={library}");
    }
    let mut builder = bindgen::Builder::default()
        .header("wrapper.h")
        .clang_arg(format!("-I{folder}/include"))
        .allowlist_function("av_.*|avcodec_.*|avformat_.*|avsubtitle_.*|avio_.*|swr_.*|sws_.*")
        .allowlist_type("AV.*")
        .allowlist_var("AV_.*|AVIO_.*|AVFMT_.*|AVSEEK_.*|MEDIUM_.*")
        .prepend_enum_name(false)
        // Rust would run the C examples in the comments as tests.
        .generate_comments(false)
        .layout_tests(false);
    // Only the size of the Direct3D types matters here. The `windows` crate has the real ones.
    for (name, real) in [
        ("ID3D12Device", "::core::ffi::c_void"),
        ("ID3D12VideoDevice", "::core::ffi::c_void"),
        ("ID3D12Resource", "::core::ffi::c_void"),
        ("ID3D12Fence", "::core::ffi::c_void"),
        ("HANDLE", "*mut ::core::ffi::c_void"),
        ("D3D12_RESOURCE_FLAGS", "i32"),
        ("D3D12_HEAP_FLAGS", "i32"),
        ("DXGI_FORMAT", "i32"),
    ] {
        builder = builder
            .blocklist_type(name)
            .raw_line(format!("pub type {name} = {real};"));
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("ff.rs");
    builder
        .generate()
        .expect("read the FFmpeg headers")
        .write_to_file(out)
        .expect("write the bindings");
}

/// Programs that link the libraries shipped with FFmpeg must load its DLLs at every start. With
/// libraries made by Microsoft's tool, the app can load them when it first needs them. It learns
/// the names of the DLLs from here.
fn make_import_libraries(folder: &str, libraries: &[&str]) {
    let target = std::env::var("TARGET").unwrap();
    let machine = match target.starts_with("aarch64") {
        true => "arm64",
        false => "x64",
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let files = std::fs::read_dir(format!("{folder}/lib")).expect("read the FFmpeg libraries");
    let names = files.flatten().map(|file| file.file_name().into_string());
    let names: Vec<String> = names.flatten().collect();
    let mut dlls = Vec::new();
    for library in libraries {
        // For example avcodec-63.def, which lists the functions of avcodec-63.dll.
        let is_list = |name: &&String| {
            let version = name.strip_prefix(library).and_then(|n| n.strip_prefix('-'));
            version.is_some_and(|version| version.ends_with(".def"))
        };
        let list = names.iter().find(is_list).expect("find the .def files");
        let dll = list.replace(".def", ".dll");
        let status = find_msvc_tools::find(&target, "lib.exe")
            .expect("find lib.exe of Visual Studio")
            .args(["/nologo", "/wx"])
            .arg(format!("/machine:{machine}"))
            .arg(format!("/def:{folder}/lib/{list}"))
            .arg(format!("/name:{dll}"))
            .arg(format!(
                "/out:{}",
                out.join(library).with_extension("lib").display()
            ))
            .stdout(std::process::Stdio::null())
            .status()
            .expect("run lib.exe");
        assert!(status.success(), "lib.exe could not read {list}");
        dlls.push(dll);
    }
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:dlls={}", dlls.join(","));
    println!("cargo:rustc-env=FFMPEG_DLLS={}", dlls.join(","));
}
