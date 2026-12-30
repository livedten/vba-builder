//! Build an MSVC icon resource directly from the original text pixel master.
//! No RC executable or new build dependency is required.
#[path = "src/icon_asset.rs"]
mod icon_asset;
fn u16le(out: &mut Vec<u8>, value: u16) {
    out.extend(value.to_le_bytes());
}
fn u32le(out: &mut Vec<u8>, value: u32) {
    out.extend(value.to_le_bytes());
}
fn align(out: &mut Vec<u8>) {
    while out.len() % 4 != 0 {
        out.push(0);
    }
}
// Win32 .res resource record: numbered type/name, DWORD-aligned payload.
fn resource(out: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    u32le(out, data.len() as u32);
    u32le(out, 32);
    u16le(out, 0xffff);
    u16le(out, kind);
    u16le(out, 0xffff);
    u16le(out, name);
    u32le(out, 0);
    u16le(out, if kind == 0 { 0 } else { 0x1030 });
    u16le(out, 0);
    u32le(out, 0);
    u32le(out, 0);
    out.extend(data);
    align(out);
}
fn dib(size: usize) -> Vec<u8> {
    let source = icon_asset::rgba(size);
    let stride = size.div_ceil(32) * 4;
    let mut data = Vec::new();
    u32le(&mut data, 40);
    u32le(&mut data, size as u32);
    u32le(&mut data, (size * 2) as u32);
    u16le(&mut data, 1);
    u16le(&mut data, 32);
    u32le(&mut data, 0);
    u32le(&mut data, (size * size * 4) as u32);
    for _ in 0..4 {
        u32le(&mut data, 0);
    }
    for y in (0..size).rev() {
        for p in source[y * size * 4..(y + 1) * size * 4].chunks_exact(4) {
            data.extend([p[2], p[1], p[0], p[3]]);
        }
    }
    for y in (0..size).rev() {
        let mut row = vec![0; stride];
        for x in 0..size {
            if source[(y * size + x) * 4 + 3] == 0 {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        data.extend(row);
    }
    data
}
fn make_res() -> Vec<u8> {
    let sizes = [16usize, 32, 48, 64, 128, 256];
    let mut output = Vec::new();
    resource(&mut output, 0, 0, &[]);
    let mut group = Vec::new();
    u16le(&mut group, 0);
    u16le(&mut group, 1);
    u16le(&mut group, sizes.len() as u16);
    for (i, size) in sizes.into_iter().enumerate() {
        let data = dib(size);
        let id = (i + 1) as u16;
        resource(&mut output, 3, id, &data);
        group.extend([size as u8, size as u8, 0, 0]);
        u16le(&mut group, 1);
        u16le(&mut group, 32);
        u32le(&mut group, data.len() as u32);
        u16le(&mut group, id);
    }
    resource(&mut output, 14, 1, &group);
    output
}
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.txt");
    println!("cargo:rerun-if-changed=src/icon_asset.rs");
    let target = std::env::var("TARGET").expect("Cargo TARGET");
    if target.ends_with("windows-msvc") {
        let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo OUT_DIR"))
            .join("vba-builder.res");
        std::fs::write(&path, make_res()).expect("write icon resource");
        println!(
            "cargo:rustc-link-arg-bin=vba-builder-gui={}",
            path.display()
        );
    }
}
