// Copyright © 2026 StackBase Inc. All rights reserved.
//
// Phase 0 probe: what does opening each GPU cost, one after another or all at once?

use std::time::Instant;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::{D3D12CreateDevice, ID3D12Device};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1};
use windows::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};

fn working_set() -> f64 {
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut m, size_of_val(&m) as u32) }.unwrap();
    m.WorkingSetSize as f64 / 1e6
}

fn open(adapter: &IDXGIAdapter1) -> (Option<ID3D12Device>, String, f64) {
    let desc = unsafe { adapter.GetDesc1() }.unwrap();
    let name = String::from_utf16_lossy(&desc.Description);
    let t = Instant::now();
    let mut device = None;
    let _ = unsafe { D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_11_0, &mut device) };
    (device, name.trim_end_matches('\0').to_owned(), t.elapsed().as_secs_f64() * 1e3)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let parallel = args.iter().any(|a| a == "parallel");
    let only: Option<usize> = args.iter().find_map(|a| a.parse().ok());
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.unwrap();
    let mut adapters: Vec<_> = (0..).map_while(|i| unsafe { factory.EnumAdapters1(i) }.ok()).collect();
    if let Some(i) = only {
        adapters = vec![adapters.swap_remove(i)];
    }
    for adapter in &adapters {
        let name = String::from_utf16_lossy(&unsafe { adapter.GetDesc1() }.unwrap().Description);
        let displays = (0..).map_while(|i| unsafe { adapter.EnumOutputs(i) }.ok()).count();
        println!("  {displays} displays on {}", name.trim_end_matches('\0'));
    }
    let (t, before) = (Instant::now(), working_set());
    let opened: Vec<_> = if parallel {
        std::thread::scope(|s| {
            let threads: Vec<_> = adapters.iter().map(|a| s.spawn(move || open(a))).collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect()
        })
    } else {
        adapters.iter().map(open).collect()
    };
    let total = t.elapsed().as_secs_f64() * 1e3;
    for (device, name, ms) in &opened {
        println!("  {ms:>5.0} ms  {name}{}", if device.is_some() { "" } else { " (failed)" });
    }
    let again = Instant::now();
    adapters.iter().for_each(|a| drop(open(a)));
    println!("  {total:>5.0} ms  total, +{:.0} MB; reopening while held: {:.1} ms",
        working_set() - before, again.elapsed().as_secs_f64() * 1e3);
}
