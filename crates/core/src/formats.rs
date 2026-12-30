// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The format registry: every kind of file the app opens. Decoder choice, open dialogs, folder
//! browsing, and later file associations and packaging, all read it.
//!
//! Files are recognised by content first, so a wrongly named file still opens. The extension
//! decides only where the content can't: a Matroska file starts the same with or without video.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use Kind::*;
use Pattern::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Video,
    Audio,
    Picture,
}

/// Bytes that a file of some format contains near its start.
#[derive(Clone, Copy, Debug)]
pub enum Pattern {
    /// Exactly at this position.
    At(usize, &'static [u8]),
    /// Anywhere in the part we read.
    Contains(&'static [u8]),
}

#[derive(Debug)]
pub struct Format {
    pub name: &'static str,
    pub kind: Kind,
    /// Tested on every change and offered as file associations.
    pub core: &'static [&'static str],
    /// Played by the same code but tested less often.
    pub extended: &'static [&'static str],
    pub mime: &'static str,
    /// Any one of these is enough. All patterns inside one must match.
    pub signatures: &'static [&'static [Pattern]],
}

impl Format {
    pub fn extensions(&self) -> impl Iterator<Item = &'static str> {
        self.core.iter().chain(self.extended).copied()
    }

    fn has_extension(&self, extension: &str) -> bool {
        self.extensions().any(|e| e.eq_ignore_ascii_case(extension))
    }

    /// How many bytes of the best matching signature were found. 0 means no match.
    fn score(&self, head: &[u8]) -> usize {
        let score = |signature: &&[Pattern]| {
            let found = |pattern: &Pattern| match *pattern {
                At(at, bytes) => head.get(at..).is_some_and(|rest| rest.starts_with(bytes)),
                Contains(bytes) => head.windows(bytes.len()).any(|part| part == bytes),
            };
            let length = |pattern: &Pattern| match pattern {
                At(_, bytes) | Contains(bytes) => bytes.len(),
            };
            if signature.iter().all(found) {
                signature.iter().map(length).sum()
            } else {
                0
            }
        };
        self.signatures.iter().map(score).max().unwrap_or(0)
    }
}

const fn format(
    name: &'static str,
    kind: Kind,
    core: &'static [&'static str],
    extended: &'static [&'static str],
    mime: &'static str,
    signatures: &'static [&'static [Pattern]],
) -> Format {
    Format {
        name,
        kind,
        core,
        extended,
        mime,
        signatures,
    }
}

const EBML: Pattern = At(0, b"\x1A\x45\xDF\xA3");
const ASF: Pattern = At(0, b"\x30\x26\xB2\x75\x8E\x66\xCF\x11");
const RIFF: Pattern = At(0, b"RIFF");
const OGG: Pattern = At(0, b"OggS");
const MP4: Pattern = At(4, b"ftyp");
const JPEG: Pattern = At(0, b"\xFF\xD8\xFF");
const TIFF_LITTLE: Pattern = At(0, b"II*\0");
const TIFF_BIG: Pattern = At(0, b"MM\0*");

/// Where two formats match equally well and the extension fits neither, the first one wins.
#[rustfmt::skip]
pub const FORMATS: &[Format] = &[
    // Video
    format("MP4", Video, &["mp4", "m4v"], &["f4v"], "video/mp4", &[&[MP4]]),
    format("QuickTime", Video, &["mov"], &["qt"], "video/quicktime", &[
        &[At(4, b"ftypqt  ")], &[At(4, b"moov")], &[At(4, b"mdat")], &[At(4, b"wide")], &[At(4, b"free")],
    ]),
    format("3GPP", Video, &["3gp", "3g2"], &[], "video/3gpp", &[&[At(4, b"ftyp3g")]]),
    format("Matroska", Video, &["mkv"], &[], "video/matroska", &[&[EBML, Contains(b"matroska")]]),
    format("WebM", Video, &["webm"], &[], "video/webm", &[&[EBML, Contains(b"webm")]]),
    format("AVI", Video, &["avi"], &["divx"], "video/x-msvideo", &[&[RIFF, At(8, b"AVI ")]]),
    format("Windows Media Video", Video, &["wmv", "asf"], &["dvr-ms"], "video/x-ms-wmv", &[&[ASF]]),
    format("Flash Video", Video, &["flv"], &[], "video/x-flv", &[&[At(0, b"FLV\x01")]]),
    format("MPEG transport stream", Video, &["ts", "m2ts", "mts"], &[], "video/mp2t", &[
        &[At(0, b"G"), At(188, b"G"), At(376, b"G")],
        &[At(4, b"G"), At(196, b"G"), At(388, b"G")],
    ]),
    format("MPEG program stream", Video, &["mpg", "mpeg", "vob"], &[], "video/mpeg", &[&[At(0, b"\0\0\x01\xBA")]]),
    format("MPEG video", Video, &[], &["m1v", "m2v", "mpv"], "video/mpeg", &[&[At(0, b"\0\0\x01\xB3")]]),
    format("Ogg video", Video, &["ogv"], &["ogm"], "video/ogg", &[
        &[OGG, Contains(b"\x80theora")], &[OGG, Contains(b"\x01video")],
    ]),
    format("MXF", Video, &[], &["mxf"], "application/mxf", &[&[At(0, b"\x06\x0E\x2B\x34\x02\x05\x01\x01")]]),
    format("DV", Video, &[], &["dv"], "video/dv", &[&[At(0, b"\x1F\x07\x00")]]),
    format("RealMedia", Video, &[], &["rm", "rmvb"], "application/vnd.rn-realmedia", &[&[At(0, b".RMF")]]),
    format("Windows Recorded TV", Video, &[], &["wtv"], "video/x-ms-wtv", &[&[At(0, b"\xB7\xD8\x00\x20\x37\x49\xDA\x11")]]),
    format("YUV4MPEG", Video, &[], &["y4m"], "video/x-yuv4mpeg", &[&[At(0, b"YUV4MPEG2")]]),
    format("IVF", Video, &[], &["ivf"], "video/x-ivf", &[&[At(0, b"DKIF")]]),
    format("AV1 stream", Video, &[], &["obu"], "video/av1", &[&[At(0, b"\x12\x00\x0A")]]),
    format("H.264 stream", Video, &[], &["h264"], "video/h264", &[
        &[At(0, b"\0\0\0\x01\x67")], &[At(0, b"\0\0\0\x01\x09")], &[At(0, b"\0\0\x01\x67")],
    ]),
    format("HEVC stream", Video, &[], &["hevc"], "video/h265", &[
        &[At(0, b"\0\0\0\x01\x40\x01")], &[At(0, b"\0\0\0\x01\x46\x01")], &[At(0, b"\0\0\x01\x40\x01")],
    ]),
    format("NUT", Video, &[], &["nut"], "video/x-nut", &[&[At(0, b"nut/multimedia container")]]),
    format("GXF", Video, &[], &["gxf"], "application/gxf", &[&[At(0, b"\0\0\0\0\x01\xBC")]]),
    format("AMV", Video, &[], &["amv"], "video/x-amv", &[&[RIFF, At(8, b"AMV ")]]),
    format("Bink", Video, &[], &["bik"], "video/vnd.radgamettools.bink", &[&[At(0, b"BIK")], &[At(0, b"KB2")]]),
    format("Smacker", Video, &[], &["smk"], "video/vnd.radgamettools.smacker", &[&[At(0, b"SMK2")], &[At(0, b"SMK4")]]),

    // Audio
    // The second byte of an MPEG audio frame holds the version and layer.
    format("MP3", Audio, &["mp3"], &[], "audio/mpeg", &[
        &[At(0, b"ID3")], &[At(0, b"\xFF\xFB")], &[At(0, b"\xFF\xFA")], &[At(0, b"\xFF\xF3")],
        &[At(0, b"\xFF\xF2")], &[At(0, b"\xFF\xE3")], &[At(0, b"\xFF\xE2")],
    ]),
    format("MP2", Audio, &[], &["mp2"], "audio/mpeg", &[
        &[At(0, b"ID3")], &[At(0, b"\xFF\xFD")], &[At(0, b"\xFF\xFC")], &[At(0, b"\xFF\xF5")], &[At(0, b"\xFF\xF4")],
    ]),
    format("AAC", Audio, &["aac"], &[], "audio/aac", &[
        &[At(0, b"ID3")], &[At(0, b"\xFF\xF1")], &[At(0, b"\xFF\xF9")], &[At(0, b"\xFF\xF0")], &[At(0, b"\xFF\xF8")],
    ]),
    // Many M4A files say only that they are MP4.
    format("MP4 audio", Audio, &["m4a", "m4b"], &["alac"], "audio/mp4", &[
        &[MP4], &[At(4, b"ftypM4A ")], &[At(4, b"ftypM4B ")],
    ]),
    format("Matroska audio", Audio, &["mka"], &[], "audio/matroska", &[&[EBML, Contains(b"matroska")]]),
    format("FLAC", Audio, &["flac"], &[], "audio/flac", &[&[At(0, b"fLaC")], &[At(0, b"ID3")]]),
    format("WAV", Audio, &["wav"], &["rf64"], "audio/wav", &[
        &[RIFF, At(8, b"WAVE")], &[At(0, b"RF64"), At(8, b"WAVE")],
    ]),
    format("Wave64", Audio, &[], &["w64"], "audio/x-w64", &[&[At(0, b"riff\x2E\x91\xCF\x11")]]),
    format("Windows Media Audio", Audio, &["wma"], &[], "audio/x-ms-wma", &[&[ASF]]),
    format("Ogg audio", Audio, &["ogg", "oga", "opus"], &["spx"], "audio/ogg", &[&[OGG]]),
    format("AIFF", Audio, &["aiff", "aif"], &[], "audio/aiff", &[
        &[At(0, b"FORM"), At(8, b"AIFF")], &[At(0, b"FORM"), At(8, b"AIFC")],
    ]),
    format("Dolby Digital", Audio, &["ac3"], &["eac3"], "audio/ac3", &[&[At(0, b"\x0B\x77")]]),
    format("DTS", Audio, &[], &["dts"], "audio/vnd.dts", &[&[At(0, b"\x7F\xFE\x80\x01")], &[At(0, b"DTSHDHDR")]]),
    format("Dolby TrueHD", Audio, &[], &["thd"], "audio/vnd.dolby.mlp", &[&[At(4, b"\xF8\x72\x6F\xBA")]]),
    format("Monkey's Audio", Audio, &[], &["ape"], "audio/x-ape", &[&[At(0, b"MAC ")]]),
    format("WavPack", Audio, &[], &["wv"], "audio/x-wavpack", &[&[At(0, b"wvpk")]]),
    format("True Audio", Audio, &[], &["tta"], "audio/x-tta", &[&[At(0, b"TTA1")], &[At(0, b"ID3")]]),
    format("TAK", Audio, &[], &["tak"], "audio/x-tak", &[&[At(0, b"tBaK")]]),
    format("Musepack", Audio, &[], &["mpc"], "audio/x-musepack", &[&[At(0, b"MPCK")], &[At(0, b"MP+")]]),
    format("Core Audio", Audio, &[], &["caf"], "audio/x-caf", &[&[At(0, b"caff")]]),
    format("AU", Audio, &[], &["au"], "audio/basic", &[&[At(0, b".snd")]]),
    format("AMR", Audio, &[], &["amr", "awb"], "audio/amr", &[&[At(0, b"#!AMR")]]),
    format("DSF", Audio, &[], &["dsf"], "audio/x-dsf", &[&[At(0, b"DSD ")]]),
    format("DSDIFF", Audio, &[], &["dff"], "audio/x-dff", &[&[At(0, b"FRM8"), At(12, b"DSD ")]]),
    format("RealAudio", Audio, &[], &["ra"], "audio/vnd.rn-realaudio", &[&[At(0, b".ra\xFD")], &[At(0, b".RMF")]]),
    format("Creative Voice", Audio, &[], &["voc"], "audio/x-voc", &[&[At(0, b"Creative Voice File\x1A")]]),
    format("Shorten", Audio, &[], &["shn"], "audio/x-shorten", &[&[At(0, b"ajkg")]]),

    // Pictures
    format("JPEG", Picture, &["jpg", "jpeg", "jfif"], &[], "image/jpeg", &[&[JPEG]]),
    format("PNG", Picture, &["png", "apng"], &[], "image/png", &[&[At(0, b"\x89PNG\r\n\x1A\n")]]),
    format("GIF", Picture, &["gif"], &[], "image/gif", &[&[At(0, b"GIF87a")], &[At(0, b"GIF89a")]]),
    format("WebP", Picture, &["webp"], &[], "image/webp", &[&[RIFF, At(8, b"WEBP")]]),
    format("AVIF", Picture, &["avif"], &[], "image/avif", &[
        &[At(4, b"ftypavif")], &[At(4, b"ftypavis")], &[At(4, b"ftypmif1"), Contains(b"avif")],
    ]),
    format("BMP", Picture, &["bmp"], &[], "image/bmp", &[&[At(0, b"BM"), At(6, b"\0\0\0\0")]]),
    format("TIFF", Picture, &["tif", "tiff"], &[], "image/tiff", &[&[TIFF_LITTLE], &[TIFF_BIG]]),
    format("Icon", Picture, &["ico"], &[], "image/vnd.microsoft.icon", &[&[At(0, b"\0\0\x01\0")]]),
    // The compressed form, svgz, looks like any other gzip file, so only its name tells.
    format("SVG", Picture, &["svg", "svgz"], &[], "image/svg+xml", &[&[Contains(b"<svg")]]),
    format("JPEG XL", Picture, &["jxl"], &[], "image/jxl", &[
        &[At(0, b"\xFF\x0A")], &[At(0, b"\0\0\0\x0CJXL \r\n\x87\n")],
    ]),
    format("HEIF", Picture, &[], &["heic", "heif"], "image/heif", &[
        &[At(4, b"ftypheic")], &[At(4, b"ftypheix")], &[At(4, b"ftypmif1")], &[At(4, b"ftypmsf1")],
    ]),
    format("JPEG 2000", Picture, &[], &["jp2", "j2k"], "image/jp2", &[
        &[At(0, b"\0\0\0\x0CjP  \r\n\x87\n")], &[At(0, b"\xFF\x4F\xFF\x51")],
    ]),
    format("QOI", Picture, &[], &["qoi"], "image/qoi", &[&[At(0, b"qoif")]]),
    format("Cursor", Picture, &[], &["cur"], "image/x-win-bitmap", &[&[At(0, b"\0\0\x02\0")]]),
    format("TGA", Picture, &[], &["tga"], "image/x-tga", &[&[At(0, b"\0\0\x02\0")], &[At(0, b"\0\0\x0A\0")]]),
    format("DDS", Picture, &[], &["dds"], "image/vnd-ms.dds", &[&[At(0, b"DDS ")]]),
    format("OpenEXR", Picture, &[], &["exr"], "image/x-exr", &[&[At(0, b"\x76\x2F\x31\x01")]]),
    format("Radiance HDR", Picture, &[], &["hdr"], "image/vnd.radiance", &[&[At(0, b"#?RADIANCE")], &[At(0, b"#?RGBE")]]),
    format("Netpbm", Picture, &[], &["pnm", "ppm", "pgm", "pbm"], "image/x-portable-anymap", &[
        &[At(0, b"P1\n")], &[At(0, b"P2\n")], &[At(0, b"P3\n")], &[At(0, b"P4\n")], &[At(0, b"P5\n")], &[At(0, b"P6\n")],
    ]),
    format("PCX", Picture, &[], &["pcx"], "image/vnd.zbrush.pcx", &[&[At(0, b"\x0A\x05\x01")]]),
    // Most cameras write a TIFF file with their own contents.
    format("Camera RAW", Picture, &[], &[
        "dng", "cr2", "cr3", "nef", "nrw", "arw", "sr2", "orf", "rw2", "raf", "pef", "srw", "3fr", "iiq", "x3f",
    ], "image/x-dcraw", &[
        &[TIFF_LITTLE], &[TIFF_BIG], &[TIFF_LITTLE, At(8, b"CR")], &[At(4, b"ftypcrx ")], &[At(0, b"IIRO")],
        &[At(0, b"IIRS")], &[At(0, b"MMOR")], &[At(0, b"IIU\0")], &[At(0, b"FUJIFILMCCD-RAW")], &[At(0, b"FOVb")],
    ]),
    // Listed after JPEG because it is a row of JPEG pictures.
    format("Motion JPEG", Video, &[], &["mjpeg"], "video/x-motion-jpeg", &[&[JPEG]]),
];

/// Every extension of one kind, or of all.
pub fn extensions(kind: Option<Kind>) -> Vec<&'static str> {
    let formats = FORMATS.iter();
    let wanted = formats.filter(|format| kind.is_none_or(|kind| format.kind == kind));
    wanted.flat_map(Format::extensions).collect()
}

/// What a file seems to be, by its name alone. Opening it may tell otherwise.
pub fn kind_of(path: &Path) -> Option<Kind> {
    let extension = path.extension()?.to_str()?;
    let format = FORMATS.iter().find(|f| f.has_extension(extension))?;
    Some(format.kind)
}

/// Files with nothing but subtitles. They open beside a video, not on their own. Those that consist
/// of drawings, as on discs, come last.
pub const SUBTITLES: &[&str] = &[
    "srt", "ass", "ssa", "vtt", "smi", "ttml", "dfxp", "sbv", "sub", "idx", "sup",
];

const DRAWN_SUBTITLES: &[&str] = &["sub", "idx", "sup"];

fn is_one_of(path: &Path, extensions: &[&str]) -> bool {
    let extension = path.extension().and_then(|e| e.to_str());
    extension.is_some_and(|e| extensions.iter().any(|other| other.eq_ignore_ascii_case(e)))
}

/// Files with the words of a song. They lie beside it, with its name.
pub const LYRICS: &[&str] = &["lrc"];

/// Whether a tag of a file holds the words of a song, by its name as FFmpeg reports it: from ID3,
/// MP4, Vorbis comments, APE and Windows Media.
pub fn is_lyrics_tag(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    // ID3 adds the language, as in `lyrics-eng`.
    name.starts_with("lyrics-")
        || ["lyrics", "unsyncedlyrics", "unsynced lyrics", "wm/lyrics"].contains(&&*name)
}

/// Lists of files to play one after the other.
pub const PLAYLISTS: &[&str] = &["m3u", "m3u8", "pls", "xspf", "cue", "wpl", "asx", "zpl"];

pub fn is_playlist(path: &Path) -> bool {
    is_one_of(path, PLAYLISTS)
}

pub fn is_subtitles(path: &Path) -> bool {
    is_one_of(path, SUBTITLES)
}

pub fn has_drawn_subtitles(path: &Path) -> bool {
    is_one_of(path, DRAWN_SUBTITLES)
}

/// How much of a file `identify` needs.
const HEAD: u64 = 4096;

/// Finds the format from the first bytes of a file and its extension.
pub fn identify(head: &[u8], extension: &str) -> Option<&'static Format> {
    let best = FORMATS.iter().map(|f| f.score(head)).max()?;
    let by_name = |f: &&Format| f.has_extension(extension);
    if best == 0 {
        return FORMATS.iter().find(by_name);
    }
    let candidates = || FORMATS.iter().filter(|f| f.score(head) == best);
    candidates().find(by_name).or_else(|| candidates().next())
}

pub fn identify_file(path: &Path) -> io::Result<Option<&'static Format>> {
    let mut head = Vec::new();
    File::open(path)?.take(HEAD).read_to_end(&mut head)?;
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    Ok(identify(&head, &extension))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn name(head: &[u8], extension: &str) -> &'static str {
        identify(head, extension).map_or("unknown", |f| f.name)
    }

    #[test]
    fn extensions_are_unique_and_lower_case() {
        let mut seen = BTreeSet::new();
        for extension in FORMATS.iter().flat_map(Format::extensions) {
            assert!(seen.insert(extension), "{extension} is listed twice");
            assert_eq!(extension, extension.to_lowercase());
        }
    }

    /// The registry must hold exactly what section 5 of the plan promises for 1.0.
    #[test]
    fn matches_the_plan() {
        let plan = include_str!("../../../docs/PLAN.md");
        let mut section = "";
        let (mut core, mut extended) = (BTreeSet::new(), BTreeSet::new());
        for line in plan.lines() {
            if let Some(title) = line.strip_prefix("### ") {
                section = title;
            }
            if !["Video", "Audio", "Pictures"].contains(&section) {
                continue;
            }
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            let [_, tier, list, _] = cells[..] else {
                continue;
            };
            let target = match tier {
                "Core" => &mut core,
                "Extended" | "Camera RAW" => &mut extended,
                _ => continue,
            };
            // Notes such as "(subject to section 9)" follow the extension.
            target.extend(list.split(", ").filter_map(|e| e.split(' ').next()));
        }
        assert!(
            core.len() > 40 && extended.len() > 60,
            "read the plan wrongly"
        );
        let ours = |list: fn(&Format) -> &'static [&'static str]| -> BTreeSet<&str> {
            FORMATS.iter().flat_map(list).copied().collect()
        };
        assert_eq!(ours(|f| f.core), core);
        assert_eq!(ours(|f| f.extended), extended);

        let line = plan.lines().find_map(|l| l.strip_prefix("| Subtitles | "));
        let list = line.unwrap().split(';').next().unwrap();
        let promised: BTreeSet<&str> = list.split([',', '/']).map(str::trim).collect();
        assert_eq!(SUBTITLES.iter().copied().collect::<BTreeSet<_>>(), promised);
        assert!(DRAWN_SUBTITLES.iter().all(|e| SUBTITLES.contains(e)));

        // Section 2 has a row of the same name.
        let list = plan.lines().find_map(|l| {
            let row = l.strip_prefix("| Lyrics | ")?;
            row.strip_suffix(", embedded tags |")
        });
        let list = list.unwrap();
        assert_eq!(list.split(", ").collect::<Vec<_>>(), LYRICS);

        let line = plan.lines().find_map(|l| l.strip_prefix("| Playlists | "));
        let list = line
            .unwrap()
            .split(" so ")
            .next()
            .unwrap()
            .replace(" and ", ", ");
        let letters = |word: &str| word.replace(|c: char| !c.is_ascii_alphanumeric(), "");
        let promised: BTreeSet<String> = list.split([',', ';']).map(letters).collect();
        let ours = PLAYLISTS.iter().map(|e| e.to_string());
        assert_eq!(
            ours.chain([String::new()]).collect::<BTreeSet<_>>(),
            promised
        );

        let others: Vec<_> = SUBTITLES.iter().chain(PLAYLISTS).collect();
        for extension in FORMATS.iter().flat_map(Format::extensions) {
            assert!(!others.contains(&&extension), "{extension}");
        }
    }

    #[test]
    fn knows_the_tags_with_lyrics() {
        for name in [
            "lyrics",
            "LYRICS",
            "lyrics-eng",
            "UNSYNCEDLYRICS",
            "WM/Lyrics",
        ] {
            assert!(is_lyrics_tag(name), "{name}");
        }
        for name in ["", "title", "lyricist", "lyrics_by", "comment"] {
            assert!(!is_lyrics_tag(name), "{name}");
        }
    }

    #[test]
    fn content_beats_a_wrong_name() {
        assert_eq!(name(b"\x89PNG\r\n\x1A\n....", "jpg"), "PNG");
        assert_eq!(name(b"fLaC....", "mp3"), "FLAC");
        assert_eq!(name(b"\0\0\0\x20ftypisom....", "txt"), "MP4");
        assert_eq!(name(b"\0\0\0\x20ftypavif....", "mp4"), "AVIF");
        assert_eq!(name(b"\0\0\0\x20ftypmif1....mif1avif", "mp4"), "AVIF");
        assert_eq!(name(b"\x1A\x45\xDF\xA3....\x42\x82\x84webm", "mkv"), "WebM");
        assert_eq!(name(b"RIFF....WEBPVP8 ", "avi"), "WebP");
        assert_eq!(name(b"OggS....\x80theora", "ogg"), "Ogg video");
    }

    #[test]
    fn the_name_decides_between_equal_matches() {
        let matroska = b"\x1A\x45\xDF\xA3....\x42\x82\x88matroska";
        assert_eq!(name(matroska, "mkv"), "Matroska");
        assert_eq!(name(matroska, "MKA"), "Matroska audio");
        assert_eq!(name(matroska, ""), "Matroska");
        assert_eq!(name(b"\0\0\0\x20ftypmp42", "m4a"), "MP4 audio");
        assert_eq!(name(b"\0\0\0\x20ftypM4A ", "mp4"), "MP4 audio");
        assert_eq!(name(b"II*\0\x08\0\0\0", "dng"), "Camera RAW");
        assert_eq!(name(b"II*\0\x08\0\0\0", "tif"), "TIFF");
        assert_eq!(name(b"ID3\x04", "flac"), "FLAC");
        assert_eq!(name(b"ID3\x04", ""), "MP3");
    }

    #[test]
    fn the_name_is_the_last_resort() {
        assert_eq!(name(b"\x1F\x8B", "svgz"), "SVG");
        assert_eq!(name(b"", "mp4"), "MP4");
        assert_eq!(name(b"hello", "txt"), "unknown");
        assert_eq!(name(b"", ""), "unknown");
    }

    /// Two or more signatures of one format may overlap, but no format may hide another's.
    #[test]
    fn every_signature_finds_its_format() {
        for format in FORMATS {
            for signature in format.signatures {
                let mut head = vec![b'.'; 512];
                let mut free = 64;
                for pattern in *signature {
                    let (at, bytes) = match *pattern {
                        At(at, bytes) => (at, bytes),
                        Contains(bytes) => (std::mem::replace(&mut free, 128), bytes),
                    };
                    head[at..at + bytes.len()].copy_from_slice(bytes);
                }
                let extension = format.extensions().next().unwrap();
                assert_eq!(name(&head, extension), format.name, "{signature:?}");
            }
        }
    }
}
