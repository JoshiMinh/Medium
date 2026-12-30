// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Measures the release build against the targets in docs/PLAN.md and prints a table:
//!
//! ```text
//! cargo run --release -p bench -- [--minutes N] [--gpu NAME]...
//! ```
//!
//! The window stays off the desktop and the sound is muted. Close other programs first, because
//! they compete for the same GPU. The plan asks for 10 minutes; the default is 1.
//!
//! Compare only runs with the main display on the same GPU. To show a window of one GPU on a display
//! of another, Windows loads both drivers. That makes starts slower and takes more memory.

mod process;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use process::{Usage, usage};
use test_media::{H264, HEVC_10_BIT, PHOTO, Recipe, number};

/// Starts are repeated, and the slowest one counts.
const REPEATS: usize = 5;

/// The length of `HEVC_10_BIT`.
const SECONDS_OF_4K: u32 = 10;

struct Bench {
    program: PathBuf,
    /// None is the one the app chooses, which has the main display.
    gpu: Option<String>,
    rows: Vec<[String; 4]>,
}

/// What one run of the app printed, and what it used between two moments.
struct Run {
    text: String,
    most: Usage,
    /// Share of all processor cores, in percent.
    processor: f64,
}

impl Run {
    fn number(&self, name: &str) -> Result<f64, String> {
        number(&self.text, name).ok_or(format!("no {name} in: {}", self.text))
    }
}

impl Bench {
    fn new(program: &Path, gpu: Option<String>) -> Self {
        Self {
            program: program.into(),
            gpu,
            rows: Vec::new(),
        }
    }

    fn name(&self) -> &str {
        self.gpu.as_deref().unwrap_or("the app's choice")
    }

    /// Runs the app for some seconds. What it uses is measured from `settled` on.
    fn run(&self, arguments: &[&str], settled: f64, seconds: f64) -> Result<Run, String> {
        let child = Command::new(&self.program)
            .args(["--background", "--stats"])
            .args(self.gpu.iter().flat_map(|gpu| ["--gpu", gpu]))
            .args(["--exit-after", &seconds.to_string()])
            .args(arguments)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("start the app: {e}"))?;
        let start = Instant::now();
        std::thread::sleep(Duration::from_secs_f64(settled));
        let first = (Instant::now(), usage(&child).unwrap_or_default());
        let (mut last, mut most) = (first, first.1);
        // Stops before the app closes and frees its memory.
        while start.elapsed().as_secs_f64() < seconds - 0.3 {
            std::thread::sleep(Duration::from_millis(100));
            let Some(now) = usage(&child) else { break };
            most.unshared = most.unshared.max(now.unshared);
            most.total = most.total.max(now.total);
            last = (Instant::now(), now);
        }
        let busy = last.1.processor.saturating_sub(first.1.processor);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let time = (last.0 - first.0).as_secs_f64().max(0.001) * cores as f64;
        // The few lines fit into the pipe, so reading them this late can't block the app.
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(format!("the app failed: {}", output.status));
        }
        Ok(Run {
            text: String::from_utf8_lossy(&output.stdout).into_owned(),
            most,
            processor: busy.as_secs_f64() / time * 100.0,
        })
    }

    fn row(&mut self, name: &str, target: &str, found: String, is_met: Option<bool>) {
        let verdict = match is_met {
            Some(true) => "met",
            Some(false) => "**missed**",
            None => "",
        };
        println!("{}: {name}: {found} {verdict}", self.name());
        self.rows
            .push([name.into(), target.into(), found, verdict.into()]);
    }

    /// Measures a time in several runs.
    fn time(
        &mut self,
        name: &str,
        most: f64,
        value: &str,
        arguments: &[&str],
        seconds: f64,
    ) -> Result<(), String> {
        let mut times = Vec::new();
        for _ in 0..REPEATS {
            times.push(self.run(arguments, 0.0, seconds)?.number(value)?);
        }
        times.sort_by(f64::total_cmp);
        let (fastest, slowest) = (times[0], times[REPEATS - 1]);
        let found = format!("{fastest:.0} to {slowest:.0} ms");
        let is_met = Some(slowest < most);
        self.row(name, &format!("under {most} ms"), found, is_met);
        Ok(())
    }

    fn memory(&mut self, name: &str, most: Option<f64>, usage: Usage) {
        let mb = |bytes: usize| bytes as f64 / (1 << 20) as f64;
        let (unshared, total) = (mb(usage.unshared), mb(usage.total));
        let target = most.map_or("none".into(), |most| format!("under {most} MB"));
        let found = format!("{total:.0} MB, {unshared:.0} MB of it not shared");
        self.row(name, &target, found, most.map(|most| total < most));
    }

    fn measure(&mut self, minutes: f64) -> Result<(), String> {
        let (video, photo) = (path(&H264)?, path(&PHOTO)?);
        let open = format!("Open={video}");
        self.time("Window visible", 400.0, "window", &[], 1.0)?;
        self.time("Video, app closed", 600.0, "first picture", &[&video], 1.2)?;
        let later = ["--at", "1", &open];
        let name = "Video, app already open";
        self.time(name, 150.0, "opening the file", &later, 1.8)?;
        let name = "24 MP JPEG, app closed";
        self.time(name, 500.0, "first picture", &[&photo], 1.3)?;
        let files = ["1.jpg", "2.jpg", "3.jpg"].map(|name| (name, &PHOTO));
        let photos = test_media::folder("photos", &files)?;
        let first = photos.join("1.jpg");
        let next = [&first.to_string_lossy(), "--at", "1.5", "Next"];
        let name = "Next 24 MP JPEG in the folder";
        self.time(name, 50.0, "opening the file", &next, 2.2)?;
        let seek = [&video, "--at", "1", "Go to=6"];
        let name = "Seek to keyframe, 1080p";
        self.time(name, 50.0, "slowest seek", &seek, 1.7)?;

        let idle = self.run(&[], 2.0, 5.0)?;
        // The tests check this only for development builds.
        let compiled = idle.number("compiled shaders")?;
        let name = "Shaders compiled at the start";
        self.row(name, "0", compiled.to_string(), Some(compiled == 0.0));
        self.memory("Memory, idle", Some(100.0), idle.most);
        let pause = [&video, "--at", "1", "Play or pause"];
        let viewing = self.run(&[&first.to_string_lossy()], 2.0, 4.0)?;
        self.memory("Memory, 24 MP JPEG in a folder", None, viewing.most);
        let paused = self.run(&pause, 2.0, 5.0)?;
        let found = format!("{:.2}%", paused.processor);
        self.row("Processor, paused", "close to 0", found, None);
        let playing = self.run(&[&video], 1.5, 7.0)?;
        self.memory("Memory, 1080p60", Some(200.0), playing.most);
        let found = format!("{:.1}%", playing.processor);
        self.row("Processor, 1080p60", "none", found, None);

        // Two more repetitions, so the end of the file is not part of the measurement.
        let times = (minutes * 60.0 / SECONDS_OF_4K as f64).ceil() as u32 + 2;
        let long = HEVC_10_BIT.repeated(times)?;
        let long = long.to_string_lossy();
        let run = self.run(&[&long], 2.0, minutes * 60.0 + 1.0)?;
        let shown = run.number("shown")?;
        let dropped = run.number("dropped")?;
        let found = format!("{dropped} of {}", shown + dropped);
        let name = format!("Dropped, 4K60 10-bit, {minutes} min");
        self.row(&name, "0", found, Some(dropped == 0.0));
        let found = format!("{:.1}%", run.processor);
        let is_met = Some(run.processor < 5.0);
        self.row("Processor, 4K60", "under 5%", found, is_met);
        let latest = run.number("latest picture")?;
        let name = "Latest picture after its sound";
        self.row(name, "20 ms", format!("{latest} ms"), Some(latest < 20.0));
        let gaps = run.number("sound gaps")?;
        self.row(
            "Gaps in the sound",
            "0",
            gaps.to_string(),
            Some(gaps == 0.0),
        );
        let silent = run.number("without sound")? / 1e3;
        let found = format!("{silent:.1} s");
        self.row(
            "Time without a sound device",
            "0",
            found,
            Some(silent == 0.0),
        );
        let gap = run.number("longest gap")?;
        let name = "Longest time between pictures";
        self.row(name, "none", format!("{gap} ms"), None);
        self.memory("Memory, 4K60", None, run.most);
        Ok(())
    }

    fn print(&self) {
        println!("\n### {}\n", self.name());
        println!("| Measure | Target | Found | |\n|---|---|---|---|");
        for [name, target, found, verdict] in &self.rows {
            println!("| {name} | {target} | {found} | {verdict} |");
        }
    }
}

fn path(recipe: &Recipe) -> Result<String, String> {
    Ok(recipe.file()?.to_string_lossy().into_owned())
}

fn main() -> Result<(), String> {
    let (mut minutes, mut gpus) = (1.0, Vec::new());
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        let value = arguments.next();
        match (argument.as_str(), value) {
            ("--minutes", Some(value)) => minutes = value.parse().map_err(|_| "--minutes N")?,
            ("--gpu", Some(name)) => gpus.push(name),
            _ => return Err("use: bench [--minutes N] [--gpu NAME]...".into()),
        }
    }
    if gpus.is_empty() {
        gpus = ["NVIDIA", "Intel"].map(String::from).into();
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let built = Command::new(env!("CARGO"))
        .args(["build", "--release", "-p", "medium"])
        .current_dir(&root)
        .status()
        .map_err(|e| e.to_string())?;
    if !built.success() {
        return Err("the app does not build".into());
    }
    let program = format!("target/release/medium{}", std::env::consts::EXE_SUFFIX);
    let program = root.join(program);
    let chosen = Bench::new(&program, None).run(&[], 0.0, 0.5)?.text;
    let display = chosen.lines().find_map(|line| line.strip_prefix("gpu: "));
    let display = display.ok_or("the app names no GPU")?;
    println!("The main display is on: {display}");
    let mut finished = Vec::new();
    // One after the other: two GPUs at once disturb each other.
    for gpu in gpus {
        let mut bench = Bench::new(&program, Some(gpu));
        bench.measure(minutes)?;
        finished.push(bench);
    }
    finished.iter().for_each(Bench::print);
    Ok(())
}
