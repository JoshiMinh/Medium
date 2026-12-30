// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What the releases on GitHub say about newer versions. Nothing here touches the network.

use serde_json::Value;

use crate::PRODUCT_NAME;

/// Describes the newest release that is neither a draft nor a preview.
pub const LATEST: &str = "https://api.github.com/repos/JoshiMinh/Medium/releases/latest";

/// Where a person downloads it.
pub const DOWNLOAD_PAGE: &str = "https://github.com/JoshiMinh/Medium/releases/latest";

/// Every file of a release starts with this.
const FILES: &str = "https://github.com/JoshiMinh/Medium/releases/download/";

/// What is known about newer versions.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    /// Nobody has looked yet.
    #[default]
    Unknown,
    /// This system can't update.
    Unsupported,
    /// The Microsoft Store updates this copy.
    Store,
    Checking,
    UpToDate,
    /// A newer version that this copy can't install by itself.
    Available(String),
    Downloading(String),
    /// Downloaded and checked. `failed` says that installing it did not work before.
    Ready {
        version: String,
        failed: bool,
    },
    /// Why the check or the download did not work.
    Failed(String),
}

#[derive(Debug, PartialEq)]
pub struct Release {
    /// Such as "1.2.0".
    pub version: String,
    /// Nothing if the release has no installer that can be checked.
    pub setup: Option<Setup>,
}

#[derive(Debug, PartialEq)]
pub struct Setup {
    pub name: String,
    pub address: String,
    pub size: u64,
    pub sha256: [u8; 32],
}

/// Three numbers, with or without "v" in front.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let version = version.strip_prefix('v').unwrap_or(version);
    let mut parts = version.split('.').map(|part| {
        let is_number = part.bytes().all(|b| b.is_ascii_digit());
        is_number.then(|| part.parse().ok()).flatten()
    });
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

/// Reads "sha256:" and 64 hexadecimal digits, as GitHub writes them.
fn digest(text: &str) -> Option<[u8; 32]> {
    let hex = text.strip_prefix("sha256:")?;
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut digest = [0; 32];
    for (at, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[at * 2..at * 2 + 2], 16).ok()?;
    }
    Some(digest)
}

/// The release that `LATEST` describes, if it is newer than the running version.
pub fn newer(answer: &[u8], running: &str) -> Result<Option<Release>, String> {
    let release: Value = serde_json::from_slice(answer).map_err(|_| "the answer is not valid")?;
    let tag = release["tag_name"].as_str().ok_or("there is no release")?;
    let (Some(found), Some(running)) = (numbers(tag), numbers(running)) else {
        return Ok(None);
    };
    let is_final = release["draft"] != true && release["prerelease"] != true;
    if found <= running || !is_final {
        return Ok(None);
    }
    let version = found.map(|number| number.to_string()).join(".");
    // Built from numbers only, so it can't lead out of a folder.
    let name = format!("{PRODUCT_NAME}-{version}-setup.exe");
    let assets = release["assets"].as_array();
    let setup = assets.into_iter().flatten().find_map(|asset| {
        let address = asset["browser_download_url"].as_str()?;
        let is_ours = asset["name"] == name.as_str() && address.starts_with(FILES);
        is_ours.then_some(())?;
        Some(Setup {
            name: name.clone(),
            address: address.into(),
            size: asset["size"].as_u64()?,
            sha256: digest(asset["digest"].as_str()?)?,
        })
    });
    Ok(Some(Release { version, setup }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(tag: &str, more: &str, address: &str, digest: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}"{more},"assets":[
            {{"name":"Medium-1.2.0-portable.zip","size":9,"browser_download_url":"{FILES}v1.2.0/a"}},
            {{"name":"Medium-1.2.0-setup.exe","size":7,"digest":"{digest}",
              "browser_download_url":"{address}"}}]}}"#
        )
    }

    #[test]
    fn only_a_newer_final_release_counts() {
        let digest = format!("sha256:{}", "0a".repeat(32));
        let address = format!("{FILES}v1.2.0/Medium-1.2.0-setup.exe");
        let found = |answer: String, running| newer(answer.as_bytes(), running).unwrap();
        let release = found(answer("v1.2.0", "", &address, &digest), "1.1.9").unwrap();
        assert_eq!(release.version, "1.2.0");
        let setup = release.setup.unwrap();
        assert_eq!((setup.size, setup.sha256), (7, [10; 32]));
        assert_eq!(setup.name, "Medium-1.2.0-setup.exe");
        for running in ["1.2.0", "1.10.0", "2.0.0"] {
            assert_eq!(
                found(answer("v1.2.0", "", &address, &digest), running),
                None
            );
        }
        for more in [r#","draft":true"#, r#","prerelease":true"#] {
            assert_eq!(
                found(answer("v1.2.0", more, &address, &digest), "1.0.0"),
                None
            );
        }
        assert_eq!(
            found(answer("v1.2.0-rc1", "", &address, &digest), "1.0.0"),
            None
        );
    }

    #[test]
    fn a_setup_that_cant_be_checked_is_not_taken() {
        let good = format!("sha256:{}", "ff".repeat(32));
        let address = format!("{FILES}v1.2.0/Medium-1.2.0-setup.exe");
        for (address, digest) in [
            (address.as_str(), ""),
            (address.as_str(), "sha256:abc"),
            (address.as_str(), "md5:abc"),
            ("https://example.com/Medium-1.2.0-setup.exe", good.as_str()),
        ] {
            let answer = answer("v1.2.0", "", address, digest);
            let release = newer(answer.as_bytes(), "1.0.0").unwrap().unwrap();
            assert_eq!(release.setup, None, "{address} {digest}");
        }
        assert!(newer(b"<html>", "1.0.0").is_err());
        assert!(newer(br#"{"message":"rate limit"}"#, "1.0.0").is_err());
    }
}
