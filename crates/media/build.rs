// Copyright © 2026 StackBase Inc. All rights reserved.

//! Generates the FFmpeg bindings. FFMPEG_DIR must point at an LGPL shared build with headers.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    println!("cargo:rerun-if-changed=wrapper.h");
    println!("cargo:rerun-if-changed=build.rs");
    let folder = std::env::var("FFMPEG_DIR")
        .expect("set FFMPEG_DIR to the folder of an LGPL shared FFmpeg build");
    println!("cargo:rustc-link-search=native={folder}/lib");
    for library in ["avcodec", "avformat", "avutil", "swresample", "swscale"] {
        println!("cargo:rustc-link-lib={library}");
    }
    let mut builder = bindgen::Builder::default()
        .header("wrapper.h")
        .clang_arg(format!("-I{folder}/include"))
        .allowlist_function("av_.*|avcodec_.*|avformat_.*|swr_.*|sws_.*")
        .allowlist_type("AV.*")
        .allowlist_var("AV_.*|AVFMT_.*|AVSEEK_.*|MEDIUM_.*")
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
