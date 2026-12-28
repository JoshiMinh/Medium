# Third-party code

## i-slint-renderer-femtovg

| | |
|---|---|
| Source | [i-slint-renderer-femtovg 1.19.1](https://crates.io/crates/i-slint-renderer-femtovg/1.19.1) from crates.io |
| Licence | the [Slint royalty-free licence](i-slint-renderer-femtovg/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md), which allows changes (section 2) |
| Changed files | `Cargo.toml`: one line, and `itemrenderer.rs`: one place in `draw_glyph_run` |
| Left out | `Cargo.lock` and Cargo's `.cargo-ok` marker |

**Why:** the renderer asks for every graphics backend that wgpu has, so Vulkan and OpenGL are built into the Windows program, which only uses DirectX 12.

**Change:** its dependency on wgpu has `default-features = false`. `crates/render/Cargo.toml` asks for the backend of each system instead.

**Second change:** text is drawn twice, the second time faintly. The renderer blends the edges of letters without any correction, so at 100% display scaling small text looks soft. Look for `Medium` in `itemrenderer.rs`. Remove it if femtovg learns to correct the contrast of text.

**When to remove the first:** when Slint stops asking for wgpu's default features. A Slint update means copying the new version here and making both changes again.

## wgpu-hal

| | |
|---|---|
| Source | [wgpu-hal 30.0.2](https://crates.io/crates/wgpu-hal/30.0.2) from crates.io |
| Licence | MIT or Apache-2.0, texts in `wgpu-hal/LICENSE.MIT` and `wgpu-hal/LICENSE.APACHE` |
| Changed files | in `wgpu-hal/src/dx12`: `instance.rs`, `device.rs`, `mod.rs`, and the new `shader_store.rs` |
| Left out | `Cargo.lock` and Cargo's `.cargo-ok` marker |

There are two changes. Without them, wgpu behaves as published.

### 1. Open only one GPU

**Why:** on Windows, wgpu starts every GPU in the machine before choosing one. On the reference laptop, video then appears 45 to 90 ms later on NVIDIA and 210 to 290 ms later on Intel.

**Change:** a new public function, `enumerate_adapters_by_luid`, opens only the GPU with the given Windows ID.

**When to remove it:** wgpu added its own version on 2026-12-11 ([commit 130849771c](https://github.com/gfx-rs/wgpu/commit/130849771c), [issue 9932](https://github.com/gfx-rs/wgpu/issues/9932)). It is not in 31.0.1. Once Slint supports a wgpu release that includes it, switch `open_one` in `crates/render/src/gpu/windows.rs` to wgpu's option.

### 2. Use shaders compiled in advance

**Why:** wgpu compiles every shader at every start. Slint's main shader alone takes 160 to 200 ms with DXC, and longer with the compiler that is part of Windows.

**Change:** before compiling a shader, wgpu asks the app for a compiled one through `SHADER_STORE`. It also reports each shader it did compile, so the app can record it. The key is the full shader source plus the compiler settings, so an outdated shader is never used. `crates/render/src/gpu/shaders.rs` is our side of it.

**When to remove it:** when wgpu can store DX12 pipelines or shaders itself. The request is open as [issue 8526](https://github.com/gfx-rs/wgpu/issues/8526).

### Updating

A wgpu 30 update means copying the new version here and making the remaining changes again. Look for `Medium` in the changed files. After any wgpu or Slint update, rebuild the compiled shaders with `cargo run -p medium-ui --example record-shaders`.

When neither change is needed, delete `third_party/wgpu-hal` and its lines under `[patch.crates-io]` in `Cargo.toml` and `prototypes/Cargo.toml`.
