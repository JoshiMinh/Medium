// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;

use winit::window::Window;

/// Opens the system's dialog to choose a file, and returns at once. Each filter has a name and
/// extensions. `answer` runs on another thread, with nothing if the user chose none. Must be
/// called on the window's thread.
pub fn choose_file(
    window: &Window,
    filters: &[(String, Vec<&str>)],
    answer: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
    let mut dialog = rfd::AsyncFileDialog::new().set_parent(window);
    for (name, extensions) in filters {
        dialog = dialog.add_filter(name, extensions);
    }
    let chosen = dialog.pick_file();
    std::thread::spawn(move || {
        let file = pollster::block_on(chosen);
        answer(file.map(|file| file.path().into()));
    });
}

/// The same for a folder.
pub fn choose_folder(window: &Window, answer: impl FnOnce(Option<PathBuf>) + Send + 'static) {
    let chosen = rfd::AsyncFileDialog::new().set_parent(window).pick_folder();
    std::thread::spawn(move || {
        let folder = pollster::block_on(chosen);
        answer(folder.map(|folder| folder.path().into()));
    });
}

/// The same for any number of files. `answer` gets none if the user chose none.
pub fn choose_files(
    window: &Window,
    filters: &[(String, Vec<&str>)],
    answer: impl FnOnce(Vec<PathBuf>) + Send + 'static,
) {
    let mut dialog = rfd::AsyncFileDialog::new().set_parent(window);
    for (name, extensions) in filters {
        dialog = dialog.add_filter(name, extensions);
    }
    let chosen = dialog.pick_files();
    std::thread::spawn(move || {
        let files = pollster::block_on(chosen).unwrap_or_default();
        answer(files.iter().map(|file| file.path().into()).collect());
    });
}
