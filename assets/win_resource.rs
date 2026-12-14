//! Emit standard numeric Win32 resources on both GNU and MSVC hosts, without requiring rc.exe.
use std::{env, fs, path::Path};
fn word(b: &mut Vec<u8>, x: u16) {
    b.extend(x.to_le_bytes())
}
fn dword(b: &mut Vec<u8>, x: u32) {
    b.extend(x.to_le_bytes())
}
fn align(b: &mut Vec<u8>) {
    b.resize(b.len().next_multiple_of(4), 0)
}
fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}
fn resource(out: &mut Vec<u8>, kind: u16, id: u16, payload: &[u8]) {
    dword(out, payload.len() as u32);
    dword(out, 32);
    for w in [0xffff, kind, 0xffff, id] {
        word(out, w);
    }
    dword(out, 0);
    word(out, if kind == 0 { 0 } else { 0x30 });
    word(out, 0);
    dword(out, 0);
    dword(out, 0);
    out.extend(payload);
    align(out);
}
fn block(name: &str, text: bool, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut v = vec![0, 0];
    word(
        &mut v,
        (if text { value.len() / 2 } else { value.len() }) as u16,
    );
    word(&mut v, text as u16);
    v.extend(wide(name));
    align(&mut v);
    v.extend(value);
    for c in children {
        align(&mut v);
        v.extend(c);
    }
    let len = v.len() as u16;
    v[0..2].copy_from_slice(&len.to_le_bytes());
    v
}
fn version() -> Vec<u8> {
    let v = env!("CARGO_PKG_VERSION");
    let num = |s: &str| s.parse::<u32>().unwrap();
    let ms = num(env!("CARGO_PKG_VERSION_MAJOR")) << 16 | num(env!("CARGO_PKG_VERSION_MINOR"));
    let ls = num(env!("CARGO_PKG_VERSION_PATCH")) << 16;
    let fields = [
        ("FileDescription", "PvPlayer"),
        ("ProductName", "PvPlayer"),
        ("ProductVersion", v),
        ("FileVersion", v),
        ("OriginalFilename", "PvPlayer.exe"),
        ("InternalName", "PvPlayer"),
        ("Comments", "Rust + libmpv"),
    ]
    .map(|(k, s)| block(k, true, &wide(s), &[]));
    let strings = block(
        "StringFileInfo",
        true,
        &[],
        &[block("040904B0", true, &[], &fields)],
    );
    let vars = block(
        "VarFileInfo",
        true,
        &[],
        &[block("Translation", false, &[9, 4, 176, 4], &[])],
    );
    let info = [
        0xfeef04bdu32,
        0x10000,
        ms,
        ls,
        ms,
        ls,
        0x3f,
        0,
        0x40004,
        1,
        0,
        0,
        0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect::<Vec<_>>();
    block("VS_VERSION_INFO", false, &info, &[strings, vars])
}
// GNU ld consumes a COFF resource object. The directory has numeric keys
// (type -> id -> language), with one RVA relocation per resource payload.
fn gnu_resources(entries: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
    fn field(buf: &mut [u8], at: usize, val: u32) {
        buf[at..at + 4].copy_from_slice(&val.to_le_bytes());
    }
    fn table(data: &mut Vec<u8>, count: usize) -> usize {
        let base = data.len();
        data.resize(base + 16 + count * 8, 0);
        data[base + 14..base + 16].copy_from_slice(&(count as u16).to_le_bytes());
        base
    }
    let mut data = vec![];
    let mut reloc = vec![];
    let types = entries.chunk_by(|a, b| a.0 == b.0);
    table(&mut data, types.clone().count());
    for (i, group) in types.enumerate() {
        let dir = table(&mut data, group.len());
        field(&mut data, 16 + 8 * i, group[0].0 as u32);
        field(&mut data, 20 + 8 * i, dir as u32 | 0x80000000);
        for (j, (_, id, payload)) in group.iter().enumerate() {
            let lang = table(&mut data, 1);
            field(&mut data, dir + 16 + 8 * j, *id as u32);
            field(&mut data, dir + 20 + 8 * j, lang as u32 | 0x80000000);
            let leaf = data.len() as u32;
            field(&mut data, lang + 20, leaf);
            dword(&mut data, leaf + 16);
            dword(&mut data, payload.len() as u32);
            data.extend([0; 8]);
            data.extend(payload);
            align(&mut data);
            dword(&mut reloc, leaf);
            dword(&mut reloc, 0);
            word(&mut reloc, 3); // IMAGE_REL_AMD64_ADDR32NB
        }
    }
    let mut obj = vec![0; 60];
    field(&mut obj, 0, 0x00018664); // AMD64, one section
    field(&mut obj, 8, (60 + data.len() + reloc.len()) as u32);
    field(&mut obj, 12, 1);
    obj[20..25].copy_from_slice(b".rsrc");
    field(&mut obj, 36, data.len() as u32);
    field(&mut obj, 40, 60);
    field(&mut obj, 44, 60 + data.len() as u32);
    field(&mut obj, 52, entries.len() as u32);
    field(&mut obj, 56, 0x40300040);
    obj.extend(data);
    obj.extend(reloc);
    obj.extend(b".rsrc\0\0\0");
    dword(&mut obj, 0);
    word(&mut obj, 1);
    word(&mut obj, 0);
    word(&mut obj, 3);
    dword(&mut obj, 4);
    obj
}
pub fn embed(out: &Path) {
    let path = "assets/PvPlayer.ico";
    println!("cargo:rerun-if-changed={path}");
    let bytes = fs::read(path).unwrap();
    let mut group = bytes[..6].to_vec();
    let mut items = vec![];
    let count = u16::from_le_bytes([bytes[4], bytes[5]]);
    for i in 0..count {
        let p = 6 + 16 * i as usize;
        let size = |j: usize| u32::from_le_bytes(bytes[j..j + 4].try_into().unwrap()) as usize;
        let offset = size(p + 12);
        items.push((3, i + 1, bytes[offset..offset + size(p + 8)].to_vec()));
        group.extend(&bytes[p..p + 12]);
        word(&mut group, i + 1);
    }
    items.push((14, 101, group));
    items.push((16, 1, version()));
    // Enable layered child windows for the preview plane on Windows 8+.
    items.push((
        24,
        1,
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}"/>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
</assembly>"#
            .to_vec(),
    ));
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=pvplayer=/MANIFEST:NO");
    }
    let (name, res) = if env::var("TARGET").unwrap() == "x86_64-pc-windows-gnu" {
        (out.join("pvplayer.o"), gnu_resources(&items))
    } else {
        let mut b = vec![];
        resource(&mut b, 0, 0, &[]);
        for (kind, id, data) in items {
            resource(&mut b, kind, id, &data);
        }
        (out.join("pvplayer.res"), b)
    };
    fs::write(&name, res).unwrap();
    println!("cargo:rustc-link-arg-bin=pvplayer={}", name.display());
}
