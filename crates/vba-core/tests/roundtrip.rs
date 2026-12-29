use std::{
    fs,
    io::Write,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use vba_core::{Kind, extract, inspect};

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
    {
        let mut c = cfb::create(&input).unwrap();
        c.create_storage("/apc").unwrap();
        c.create_storage("/apc/VBA").unwrap();
        c.create_stream("/apc/PROJECT")
            .unwrap()
            .write_all(b"Module=Main\r\nClass=Options\r\nBaseClass=Dialog\r\n")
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
    }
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
