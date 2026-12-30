// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Prints the `[Registry]` section of the Windows installer, which offers Medium for the core
//! extensions of the format registry. `packaging/windows/build.ps1` runs it.
//!
//! Windows does not let an installer make a program the default. These entries make Medium show up
//! under "Open with" and in the Default apps settings, where the user chooses it.
//!
//! With the argument `store`, it prints instead the file types of the manifest of the Microsoft
//! Store package, for `packaging/windows/store.ps1`.
//!
//! With the argument `desktop`, it prints instead the entry by which the desktops of Linux show
//! Medium and offer it for its files. `packaging/unix/package-linux.sh` runs it.

use medium_core::formats::{FORMATS, Kind};
use medium_core::{PRODUCT_NAME, THUMBNAILS_CLASS};

/// The key under which Windows looks for the maker of thumbnails.
const THUMBNAIL_HANDLER: &str = "{{e357fccd-a995-4576-b01f-234630154e96}";
/// The maker of thumbnails of pictures that comes with Windows.
const WINDOWS_PICTURES: &str = "{{C7657C4A-9F68-40fa-A4DF-96BC08EB3551}";

fn main() {
    if std::env::args().any(|argument| argument == "desktop") {
        desktop_entry();
        return;
    }
    if std::env::args().any(|argument| argument == "store") {
        store_types();
        return;
    }
    let name = PRODUCT_NAME;
    let program = "medium.exe";
    // Inno Setup writes a quote inside a text as two quotes.
    let open = format!(r#""""{{app}}\{program}"" ""%1""""#);
    let own = format!(r"Software\{name}");
    let capabilities = format!(r"{own}\Capabilities");
    let application = format!(r"Software\Classes\Applications\{program}");

    println!("[Registry]");
    key(&own, "uninsdeletekeyifempty");
    value(
        &capabilities,
        "ApplicationName",
        &quoted(name),
        "uninsdeletekey",
    );
    let description = quoted("Videos, music and pictures");
    value(&capabilities, "ApplicationDescription", &description, "");
    let registered = quoted(&capabilities);
    value(
        r"Software\RegisteredApplications",
        name,
        &registered,
        "uninsdeletevalue",
    );
    value(
        &application,
        "FriendlyAppName",
        &quoted(name),
        "uninsdeletekey",
    );
    value(&format!(r"{application}\shell\open\command"), "", &open, "");

    // Inno Setup writes an opening brace twice.
    let guid = format!("{:032X}", THUMBNAILS_CLASS);
    let ours = format!(
        "{{{{{}-{}-{}-{}-{}}}",
        &guid[..8],
        &guid[8..12],
        &guid[12..16],
        &guid[16..20],
        &guid[20..]
    );
    let class = format!(r"Software\Classes\CLSID\{ours}");
    value(
        &class,
        "",
        &quoted(&format!("{name} thumbnails")),
        "uninsdeletekey",
    );
    let server = format!(r"{class}\InprocServer32");
    value(&server, "", &quoted(r"{app}\medium_thumbnails.dll"), "");
    value(&server, "ThreadingModel", &quoted("Apartment"), "");
    // The logo without its tile, as the icon of files and in the corner of their thumbnails.
    let file_icon = quoted(r"{app}\medium-file.ico");

    for format in FORMATS {
        for extension in format.core {
            let id = format!("{name}.{extension}");
            let class = format!(r"Software\Classes\{id}");
            let title = quoted(&format!("{} file", format.name));
            value(&class, "", &title, "uninsdeletekey");
            value(&format!(r"{class}\DefaultIcon"), "", &file_icon, "");
            value(&class, "TypeOverlay", &file_icon, "");
            // Who draws the thumbnails of pictures: Windows for those it can, otherwise we.
            if format.kind == Kind::Picture {
                let drawer = match format.mime {
                    "image/svg+xml" => ours.as_str(),
                    _ => WINDOWS_PICTURES,
                };
                let handler = format!(r"{class}\ShellEx\{THUMBNAIL_HANDLER}");
                value(&handler, "", &quoted(drawer), "");
            }
            value(&format!(r"{class}\shell\open\command"), "", &open, "");

            let dotted = format!(".{extension}");
            let offered = format!(r"Software\Classes\{dotted}\OpenWithProgids");
            value(&offered, &id, &quoted(""), "uninsdeletevalue");
            let associations = format!(r"{capabilities}\FileAssociations");
            value(&associations, &dotted, &quoted(&id), "");
            let supported = format!(r"{application}\SupportedTypes");
            value(&supported, &dotted, &quoted(""), "");
        }
    }
}

/// One association for each kind, as a package may name an extension only once.
fn store_types() {
    for (kind, id) in [
        (Kind::Video, "video"),
        (Kind::Audio, "audio"),
        (Kind::Picture, "picture"),
    ] {
        println!(r#"<uap:Extension Category="windows.fileTypeAssociation">"#);
        println!(r#"  <uap:FileTypeAssociation Name="medium-{id}">"#);
        println!(r"    <uap:Logo>assets\FileLogo.png</uap:Logo>");
        println!("    <uap:SupportedFileTypes>");
        for format in FORMATS.iter().filter(|format| format.kind == kind) {
            for extension in format.core {
                println!("      <uap:FileType>.{extension}</uap:FileType>");
            }
        }
        println!("    </uap:SupportedFileTypes>");
        println!("  </uap:FileTypeAssociation>");
        println!("</uap:Extension>");
    }
}

fn desktop_entry() {
    let core = FORMATS.iter().filter(|format| !format.core.is_empty());
    let mut types: Vec<&str> = core.map(|format| format.mime).collect();
    types.sort_unstable();
    types.dedup();
    println!("[Desktop Entry]");
    println!("Type=Application");
    println!("Name={PRODUCT_NAME}");
    println!("Comment=Videos, music and pictures");
    println!("Exec={} %f", PRODUCT_NAME.to_lowercase());
    println!("Icon={}", PRODUCT_NAME.to_lowercase());
    println!("Terminal=false");
    println!("Categories=AudioVideo;Player;Graphics;Viewer;");
    println!("MimeType={};", types.join(";"));
}

fn quoted(text: &str) -> String {
    format!("\"{text}\"")
}

/// One value of a key. An empty name is the key's own value.
fn value(key: &str, name: &str, data: &str, flags: &str) {
    let flags = match flags {
        "" => String::new(),
        flags => format!("; Flags: {flags}"),
    };
    println!(
        "Root: HKA; Subkey: \"{key}\"; ValueType: string; ValueName: \"{name}\"; \
         ValueData: {data}{flags}"
    );
}

/// A key without values of its own, for what happens to it on removal.
fn key(key: &str, flags: &str) {
    println!("Root: HKA; Subkey: \"{key}\"; Flags: {flags}");
}
