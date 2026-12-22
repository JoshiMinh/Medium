// Copyright © 2026 StackBase Inc. All rights reserved.
//
// Generates FFmpeg bindings. FFMPEG_DIR must point at an LGPL shared build with headers.

use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    println!("cargo:rerun-if-changed=wrapper.h");
    let dir = env::var("FFMPEG_DIR").expect("set FFMPEG_DIR to an LGPL shared FFmpeg build");
    println!("cargo:rustc-link-search=native={dir}/lib");
    for lib in ["avcodec", "avformat", "avutil"] {
        println!("cargo:rustc-link-lib={lib}");
    }
    let mut builder = bindgen::Builder::default()
        .header("wrapper.h")
        .clang_arg(format!("-I{dir}/include"))
        .allowlist_function("av_.*|avcodec_.*|avformat_.*")
        .allowlist_type("AV.*")
        .allowlist_var("AV_.*")
        .layout_tests(false);
    // Direct3D types come from the `windows` crate; only their size matters here.
    for (name, ty) in [
        ("ID3D12Device", "::core::ffi::c_void"),
        ("ID3D12VideoDevice", "::core::ffi::c_void"),
        ("ID3D12Resource", "::core::ffi::c_void"),
        ("ID3D12Fence", "::core::ffi::c_void"),
        ("HANDLE", "*mut ::core::ffi::c_void"),
        ("D3D12_RESOURCE_FLAGS", "i32"),
        ("D3D12_HEAP_FLAGS", "i32"),
        ("DXGI_FORMAT", "i32"),
    ] {
        builder = builder.blocklist_type(name).raw_line(format!("pub type {name} = {ty};"));
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("ff.rs");
    builder.generate().expect("bindgen").write_to_file(out).expect("write bindings");
}
