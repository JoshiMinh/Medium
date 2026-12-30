// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The same change to many files: `--out-dir` in place of `-o`, and `*` in names, which the
//! terminals of Windows leave to the program.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

use super::{Tool, help};

/// Whether the command line asks for results in a folder.
pub fn is_asked_for(arguments: &[OsString]) -> bool {
    arguments
        .iter()
        .any(|a| a == "--out-dir" || a == "--to-format")
}

pub struct Batch {
    pub folder: PathBuf,
    pub tools: Vec<Tool>,
}

impl Batch {
    /// Turns one command line for many files into one tool for each.
    pub fn parse(arguments: &[OsString]) -> Result<Self, String> {
        let tool = arguments.first().and_then(|a| a.to_str()).unwrap_or("");
        let entry = help::find(tool).ok_or("unknown tool")?;
        let wrong = |why: &str| format!("{why}\nusage: medium {}", entry.usage);

        let (mut words, mut options) = (Vec::new(), Vec::new());
        let (mut folder, mut format) = (None, None);
        let mut rest = arguments[1..].iter();
        while let Some(argument) = rest.next() {
            let option = argument.to_str().filter(|text| text.starts_with('-'));
            let Some(option) = option else {
                words.push(argument.clone());
                continue;
            };
            let value = rest.next();
            let value = value.ok_or_else(|| wrong(&format!("{option} needs a value")))?;
            match option {
                "-o" => return Err(wrong("give either -o or --out-dir")),
                "--out-dir" => folder = Some(PathBuf::from(value)),
                "--to-format" => {
                    let text = value.to_str().map(|text| text.trim_start_matches('.'));
                    let text = text
                        .filter(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric()));
                    let text = text.ok_or_else(|| wrong("--to-format takes such as jpg or mp3"))?;
                    format = Some(text.to_ascii_lowercase());
                }
                _ => options.extend([argument.clone(), value.clone()]),
            }
        }
        let folder = folder.ok_or_else(|| wrong("--to-format goes with --out-dir FOLDER"))?;
        if tool == "convert" && format.is_none() {
            return Err(wrong("say which format, with --to-format"));
        }
        // Turning and flipping end with a word that is no file.
        let last = match tool {
            "rotate" | "flip" => words.pop(),
            _ => None,
        };

        let mut files = Vec::new();
        for word in &words {
            files.extend(expand(word)?);
        }
        if files.is_empty() {
            return Err(wrong("say which files"));
        }
        let mut tools = Vec::new();
        for file in files {
            let name = new_name(&file, format.as_deref())?;
            let mut one = vec![OsString::from(tool), file.into_os_string()];
            one.extend(last.clone());
            one.extend(options.iter().cloned());
            one.extend(["-o".into(), folder.join(name).into_os_string()]);
            tools.push(Tool::parse(&one)?);
        }
        Ok(Self { folder, tools })
    }
}

/// The name in the folder: that of the file, with another ending if one is asked for.
fn new_name(file: &Path, format: Option<&str>) -> Result<OsString, String> {
    let name = match format {
        Some(format) => file.file_stem().map(|stem| {
            let mut name = stem.to_os_string();
            name.push(".");
            name.push(format);
            name
        }),
        None => file.file_name().map(OsStr::to_os_string),
    };
    name.ok_or_else(|| format!("{} is not a file", file.display()))
}

/// The files that a word stands for. Only the name may hold `*` and `?`, not the folders.
fn expand(word: &OsStr) -> Result<Vec<PathBuf>, String> {
    let path = PathBuf::from(word);
    let pattern = path.file_name().and_then(OsStr::to_str);
    let pattern = pattern.filter(|name| name.contains(['*', '?']));
    let Some(pattern) = pattern.filter(|_| !path.exists()) else {
        return Ok(vec![path]);
    };
    let folder = path.parent().unwrap_or(Path::new(""));
    let search = match folder.as_os_str().is_empty() {
        true => Path::new("."),
        false => folder,
    };
    let entries = fs::read_dir(search).map_err(|e| format!("{}: {e}", search.display()))?;
    let mut found: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_dir()))
        .map(|entry| entry.file_name())
        .filter(|name| name.to_str().is_some_and(|name| matches(pattern, name)))
        .map(|name| folder.join(name))
        .collect();
    found.sort();
    match found.is_empty() {
        true => Err(format!("no file is called {}", path.display())),
        false => Ok(found),
    }
}

/// `*` stands for any letters and `?` for one. Large and small letters are the same, as Windows
/// has it. A hidden file has to be named with its dot.
fn matches(pattern: &str, name: &str) -> bool {
    if name.starts_with('.') && !pattern.starts_with('.') {
        return false;
    }
    let lower = |text: &str| {
        text.chars()
            .flat_map(char::to_lowercase)
            .collect::<Vec<_>>()
    };
    let (pattern, name) = (lower(pattern), lower(name));
    let (mut p, mut n) = (0, 0);
    // Where the last `*` was, and how much of the name it has taken.
    let mut star = None;
    while n < name.len() {
        if pattern.get(p) == Some(&'*') {
            star = Some((p, n));
            p += 1;
        } else if pattern.get(p).is_some_and(|&c| c == '?' || c == name[n]) {
            p += 1;
            n += 1;
        } else if let Some((at, taken)) = star {
            p = at + 1;
            n = taken + 1;
            star = Some((at, n));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Batch, String> {
        let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
        Batch::parse(&arguments)
    }

    #[test]
    fn names_with_stars_are_matched() {
        assert!(matches("*.png", "a.PNG"));
        assert!(matches("a?c*", "abcdef"));
        assert!(matches("*a*a*", "banana"));
        assert!(!matches("*.png", "a.jpg"));
        assert!(!matches("?", "ab"));
        assert!(!matches("*", ".hidden"));
    }

    #[test]
    fn each_file_gets_its_tool() {
        let batch = parse(&["rotate", "a.png", "x/b.png", "90", "--out-dir", "out"]).unwrap();
        let outputs: Vec<_> = batch.tools.iter().map(|t| t.output.clone()).collect();
        let out = Path::new("out");
        assert_eq!(outputs, [out.join("a.png"), out.join("b.png")]);
        let converted = parse(&[
            "convert",
            "a.png",
            "--to-format",
            ".JPG",
            "--out-dir",
            "out",
        ]);
        assert_eq!(converted.unwrap().tools[0].output, out.join("a.jpg"));
        for bad in [
            &["convert", "a.png", "--out-dir", "out"][..],
            &["convert", "a.png", "--to-format", "jpg"],
            &[
                "convert",
                "a.png",
                "--to-format",
                "../x",
                "--out-dir",
                "out",
            ],
            &["rotate", "90", "--out-dir", "out"],
            &["resize", "a.png", "--out-dir", "out"],
            &["resize", "a.png", "-o", "b.png", "--out-dir", "out"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
