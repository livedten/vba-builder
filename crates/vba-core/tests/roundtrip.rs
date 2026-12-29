use std::{
    fs,
    io::Write,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use vba_core::{Kind, compression, extract, inspect, rebuild};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "vba-builder-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn record(data: &mut Vec<u8>, id: u16, body: &[u8]) {
    data.extend(id.to_le_bytes());
    data.extend((body.len() as u32).to_le_bytes());
    data.extend(body);
}
fn unicode(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

// Literal-only fixture encoding for small test inputs; not a production compressor.
fn compressed(data: &[u8]) -> Vec<u8> {
    assert!(!data.is_empty() && data.len() < 3500);
    let mut body = Vec::new();
    for group in data.chunks(8) {
        body.push(0);
        body.extend(group);
    }
    let hdr = 0xb000 | ((body.len() - 1) as u16);
    let mut result = vec![1];
    result.extend(hdr.to_le_bytes());
    result.extend(body);
    result
}

fn directory() -> Vec<u8> {
    let mut b = Vec::new();
    record(&mut b, 1, &3u32.to_le_bytes());
    record(&mut b, 2, &0x409u32.to_le_bytes());
    record(&mut b, 0x14, &0x409u32.to_le_bytes());
    record(&mut b, 3, &1251u16.to_le_bytes());
    record(&mut b, 4, b"Demo");
    for id in [5, 0x40, 6, 0x3d] {
        record(&mut b, id, &[]);
    }
    for id in [7, 8] {
        record(&mut b, id, &[0; 4]);
    }
    record(&mut b, 9, &1u32.to_le_bytes());
    b.extend(0u16.to_le_bytes());
    for id in [0x0c, 0x3c] {
        record(&mut b, id, &[]);
    }
    record(&mut b, 0x0f, &3u16.to_le_bytes());
    record(&mut b, 0x13, &0xffffu16.to_le_bytes());
    for (name, kind) in [("Main", 0x21), ("Options", 0x22), ("Dialog", 0x22)] {
        record(&mut b, 0x19, name.as_bytes());
        record(&mut b, 0x47, &unicode(name));
        record(&mut b, 0x1a, name.as_bytes());
        record(&mut b, 0x32, &unicode(name));
        record(&mut b, 0x1c, &[]);
        record(&mut b, 0x48, &[]);
        record(&mut b, 0x31, &4u32.to_le_bytes());
        record(&mut b, 0x1e, &[0; 4]);
        record(&mut b, 0x2c, &[0; 2]);
        record(&mut b, kind, &[]);
        record(&mut b, 0x2b, &[]);
    }
    record(&mut b, 0x10, &[]);
    b
}

#[test]
fn metadata_truncation() {
    let data = directory();
    assert_eq!(vba_core::dir::parse(&data).unwrap().modules.len(), 3);
    for i in 0..data.len() {
        assert!(
            vba_core::dir::parse(&data[..i]).is_err(),
            "accepted prefix length {i}"
        );
    }
}

#[test]
fn inspect_extract_without_modifying_input() {
    let temp = Temp::new();
    let input = temp.0.join("demo.bin");
    fixture(&input, 0, false);
    let before = fs::read(&input).unwrap();
    let project = inspect(&input).unwrap();
    assert_eq!(project.sources.len(), 3);
    assert_eq!(project.sources[0].kind, Kind::Standard);
    assert_eq!(project.sources[1].kind, Kind::Class);
    assert_eq!(project.sources[2].kind, Kind::Form);
    let out = temp.0.join("export");
    extract(&project, &out).unwrap();
    assert!(out.join("0001_Main.bas").is_file());
    assert!(out.join("0002_Options.cls.txt").is_file());
    assert!(out.join("0003_Dialog.frm.txt").is_file());
    assert!(extract(&project, &out).is_err());
    assert_eq!(fs::read(input).unwrap(), before);
}

// Synthetic MS-OVBA protection-state record, not a password.
fn protection(state: u8) -> String {
    let (mut previous, mut last, mut plain) = (2u8, 0u8, 0u8);
    let mut bytes = vec![0u8, 2, 0];
    for value in [4, 0, 0, 0, state, 0, 0, 0] {
        let v = value ^ previous.wrapping_add(plain);
        bytes.push(v);
        previous = last;
        last = v;
        plain = value;
    }
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

fn fixture(input: &std::path::Path, state: u8, signed: bool) {
    let mut c = cfb::create(input).unwrap();
    c.create_storage("/apc").unwrap();
    c.create_storage("/apc/VBA").unwrap();
    c.create_stream("/apc/PROJECT")
        .unwrap()
        .write_all(
            format!(
                "Module=Main\r\nClass=Options\r\nBaseClass=Dialog\r\nCMG=\"{}\"\r\n",
                protection(state)
            )
            .as_bytes(),
        )
        .unwrap();
    c.create_stream("/apc/VBA/dir")
        .unwrap()
        .write_all(&compressed(&directory()))
        .unwrap();
    for name in ["Main", "Options", "Dialog"] {
        let code = format!("Attribute VB_Name = \"{name}\"\r\nOption Explicit\r\n");
        let mut stream = c.create_stream(format!("/apc/VBA/{name}")).unwrap();
        stream.write_all(&[0xAA; 4]).unwrap();
        stream.write_all(&compressed(code.as_bytes())).unwrap();
    }
    c.create_stream("/apc/VBA/_VBA_PROJECT")
        .unwrap()
        .write_all(&[0xcc, 0x61, 0x99, 0, 0, 1, 0, 77, 88])
        .unwrap();
    c.create_stream("/apc/VBA/__SRP_0")
        .unwrap()
        .write_all(b"old cache")
        .unwrap();
    c.create_storage("/apc/Dialog").unwrap();
    c.create_stream("/apc/Dialog/f")
        .unwrap()
        .write_all(b"designer data")
        .unwrap();
    if signed {
        c.create_stream("/apc/Signature")
            .unwrap()
            .write_all(b"signature data")
            .unwrap();
    }
}

#[test]
fn compression_roundtrips_and_limits() {
    for size in [
        0, 1, 15, 16, 17, 255, 256, 257, 4095, 4096, 4097, 8193, 65535,
    ] {
        let data = (0..size)
            .map(|p| b"Option Explicit\r\n"[p % 17])
            .collect::<Vec<_>>();
        let packed = compression::compress(&data).unwrap();
        assert_eq!(compression::decompress(&packed, data.len()).unwrap(), data);
    }
    let mut n = 123456789u32;
    let random: Vec<_> = (0..8192)
        .map(|_| {
            n ^= n << 13;
            n ^= n >> 17;
            n ^= n << 5;
            n as u8
        })
        .collect();
    let packed = compression::compress(&random).unwrap();
    assert_eq!(
        compression::decompress(&packed, random.len()).unwrap(),
        random
    );
    assert!(compression::compress(&random[..4095]).is_err());
}

#[test]
fn rebuild_multiple_components_and_preserve_designer() {
    use std::io::Read;
    let temp = Temp::new();
    let input = temp.0.join("template.swp");
    fixture(&input, 0, false);
    let before = fs::read(&input).unwrap();
    let original = inspect(&input).unwrap();
    let sources = temp.0.join("sources");
    extract(&original, &sources).unwrap();
    let code = "Attribute VB_Name = \"Main\"\r\nOption Explicit\r\n' Привет\r\n";
    fs::write(sources.join("0001_Main.bas"), code).unwrap();
    let form = "Attribute VB_Name = \"Dialog\"\r\nOption Explicit\r\n' New form code\r\n";
    fs::write(sources.join("0003_Dialog.frm.txt"), form).unwrap();
    let output = temp.0.join("new.swp");
    let report = rebuild::build(&input, &sources, &output).unwrap();
    assert_eq!(report.modules, 3);
    assert_eq!(report.changed, 2);
    assert_eq!(report.removed_cache_streams, 1);
    let new = inspect(&output).unwrap();
    assert_eq!(new.sources[0].text, code);
    assert_eq!(new.sources[1].text, original.sources[1].text);
    assert_eq!(new.sources[2].text, form);
    assert!(new.directory.modules.iter().all(|m| m.offset == 0));
    let mut c = cfb::open(&output).unwrap();
    let mut data = Vec::new();
    c.open_stream("/apc/Dialog/f")
        .unwrap()
        .read_to_end(&mut data)
        .unwrap();
    assert_eq!(data, b"designer data");
    assert!(!c.is_stream("/apc/VBA/__SRP_0"));
    assert_eq!(fs::read(&input).unwrap(), before);
    assert!(rebuild::build(&input, &sources, &output).is_err());
}

#[test]
fn rebuild_protection_signatures_and_errors() {
    let temp = Temp::new();
    let input = temp.0.join("template.swp");
    let signed = temp.0.join("signed.swp");
    let locked = temp.0.join("locked.swp");
    fixture(&input, 0, false);
    fixture(&signed, 0, true);
    fixture(&locked, 4, false);
    let source = temp.0.join("Main.bas");
    let output = temp.0.join("output.swp");
    fs::write(
        &source,
        "Attribute VB_Name = \"Main\"\nOption Explicit\n' okay\n",
    )
    .unwrap();
    assert!(rebuild::replace(&signed, "Main", &source, &output).is_err());
    assert!(rebuild::replace(&locked, "Main", &source, &output).is_err());
    assert!(!output.exists());
    fs::write(&source, "Attribute VB_Name = \"Other\"\nOption Explicit\n").unwrap();
    assert!(rebuild::replace(&input, "Main", &source, &output).is_err());
    fs::write(&source, "Attribute VB_Name = \"Main\"\n' 😀\n").unwrap();
    assert!(rebuild::replace(&input, "Main", &source, &output).is_err());
    assert!(!output.exists());
    fs::write(&source, "Attribute VB_Name = \"Main\"\n' okay\n").unwrap();
    assert_eq!(
        rebuild::replace(&input, "Main", &source, &output)
            .unwrap()
            .changed,
        1
    );
}
