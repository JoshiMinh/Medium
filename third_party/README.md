# Third-party code

## wgpu-hal

| | |
|---|---|
| Source | [wgpu-hal 30.0.2](https://crates.io/crates/wgpu-hal/30.0.2) from crates.io |
| Licence | MIT or Apache-2.0, texts in `wgpu-hal/LICENSE.MIT` and `wgpu-hal/LICENSE.APACHE` |
| Changed file | `wgpu-hal/src/dx12/instance.rs` |
| Left out | `Cargo.lock` and Cargo's `.cargo-ok` marker |

**Why:** on Windows, wgpu starts every GPU in the machine before choosing one. That slows our startup: on the reference laptop, video appears 45 to 90 ms later on NVIDIA and 210 to 290 ms later on Intel.

**Change:** a new public function, `enumerate_adapters_by_luid`, opens only the GPU with the given Windows ID. wgpu's normal behaviour is unchanged.

**When to remove it:** wgpu added its own version of this on 2026-12-11 ([commit 130849771c](https://github.com/gfx-rs/wgpu/commit/130849771c), [issue 9932](https://github.com/gfx-rs/wgpu/issues/9932)). It is not in 31.0.1. Once Slint supports a wgpu release that includes it:

1. Delete `third_party/wgpu-hal` and the `[patch.crates-io]` section in `prototypes/Cargo.toml`.
2. Switch `open_one_adapter` in `prototypes/hw-decode/src/lib.rs` to wgpu's option.

Until then, a wgpu 30 update means copying the new version here and making the same change again.
