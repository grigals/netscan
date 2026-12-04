//! Puts the icon, version details and manifest into the program. Linkers take a compiled resource file as it is,
//! so it is written here and no resource compiler is needed.

use std::path::Path;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const RT_MANIFEST: u16 = 24;

/// Knows Windows 10 and 11, sharp on every screen, no administrator rights.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
  </application></compatibility>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
  </windowsSettings></application>
</assembly>
"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/netscan.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let ico = std::fs::read("assets/netscan.ico").expect("assets/netscan.ico");
    let u16_at = |i: usize| u16::from_le_bytes([ico[i], ico[i + 1]]);
    let u32_at =
        |i: usize| u32::from_le_bytes([ico[i], ico[i + 1], ico[i + 2], ico[i + 3]]) as usize;

    let mut res = Vec::new();
    resource(&mut res, 0, 0, &[]); // how every resource file starts
    let mut group = ico[..6].to_vec();
    for n in 0..u16_at(4) {
        // The group lists the pictures like the file does, but by number, not by place.
        let entry = 6 + 16 * usize::from(n);
        let (size, at) = (u32_at(entry + 8), u32_at(entry + 12));
        resource(&mut res, RT_ICON, n + 1, &ico[at..at + size]);
        group.extend(&ico[entry..entry + 12]);
        group.extend((n + 1).to_le_bytes());
    }
    resource(&mut res, RT_GROUP_ICON, 1, &group);
    resource(&mut res, RT_VERSION, 1, &version_details());
    resource(&mut res, RT_MANIFEST, 1, MANIFEST.as_bytes());

    let out = std::env::var("OUT_DIR").expect("OUT_DIR");
    let file = Path::new(&out).join("netscan.res");
    std::fs::write(&file, res).expect("netscan.res");
    println!("cargo:rustc-link-arg-bins={}", file.display());
}

fn resource(out: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    const US_ENGLISH: u16 = 0x409;
    let language = if kind == 0 { 0 } else { US_ENGLISH };
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for id in [kind, name] {
        out.extend([0xff, 0xff]); // a number follows, not text
        out.extend(id.to_le_bytes());
    }
    out.extend([0; 6]); // data version, memory flags
    out.extend(language.to_le_bytes());
    out.extend([0; 8]); // version, characteristics
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

/// What the Details tab of the file shows.
fn version_details() -> Vec<u8> {
    let env = |name: &str| std::env::var(name).unwrap_or_default();
    let part = |name: &str| env(name).parse::<u32>().unwrap_or_default();
    let version = env("CARGO_PKG_VERSION");
    let high = part("CARGO_PKG_VERSION_MAJOR") << 16 | part("CARGO_PKG_VERSION_MINOR");
    let low = part("CARGO_PKG_VERSION_PATCH") << 16;
    const WINDOWS: u32 = 0x0004_0004;
    const PROGRAM: u32 = 1;
    let fixed: Vec<u8> = [
        0xfeef_04bd,
        0x0001_0000,
        high,
        low,
        high,
        low,
        0x3f,
        0,
        WINDOWS,
        PROGRAM,
        0,
        0,
        0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect();
    let mut texts = Vec::new();
    for (key, text) in [
        ("FileDescription", "NetScan"), // Windows shows this as the program's name
        ("ProductName", "NetScan"),
        ("FileVersion", &version),
        ("ProductVersion", &version),
        ("OriginalFilename", "netscan.exe"),
        ("LegalCopyright", "Copyright (c) 2026 grigals. MIT licence."),
    ] {
        add(&mut texts, &block(key, Value::Text(text), &[]));
    }
    let table = block("040904b0", Value::None, &texts);
    let mut children = block("StringFileInfo", Value::None, &table);
    let language = block("Translation", Value::Bytes(&[0x09, 0x04, 0xb0, 0x04]), &[]);
    add(&mut children, &block("VarFileInfo", Value::None, &language));
    block("VS_VERSION_INFO", Value::Bytes(&fixed), &children)
}

enum Value<'a> {
    None,
    Text(&'a str),
    Bytes(&'a [u8]),
}

/// One part of the version details: lengths, its name, its value, the parts in it.
fn block(key: &str, value: Value, children: &[u8]) -> Vec<u8> {
    let wide = |s: &str| -> Vec<u8> {
        s.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    };
    let (bytes, length, is_text) = match value {
        Value::None => (Vec::new(), 0, 1u16),
        // Text counts in letters, everything else in bytes.
        Value::Text(t) => (wide(t), wide(t).len() / 2, 1),
        Value::Bytes(b) => (b.to_vec(), b.len(), 0),
    };
    let mut out = vec![0, 0];
    out.extend((length as u16).to_le_bytes());
    out.extend(is_text.to_le_bytes());
    out.extend(wide(key));
    add(&mut out, &bytes);
    add(&mut out, children);
    let total = (out.len() as u16).to_le_bytes();
    out[..2].copy_from_slice(&total);
    out
}

/// Every part starts at a multiple of four.
fn add(out: &mut Vec<u8>, part: &[u8]) {
    if !part.is_empty() {
        out.resize(out.len().next_multiple_of(4), 0);
        out.extend(part);
    }
}
