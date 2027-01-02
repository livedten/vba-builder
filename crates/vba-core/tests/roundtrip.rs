use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use vba_core::{Kind, compression, extract, inspect, rebuild};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        loop {
            let seq = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "vba-builder-test-{}-{stamp}-{seq}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot create test directory: {e}"),
            }
        }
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
                "Module=Main\r\nClass=Options\r\nBaseClass=Dialog\r\nCMG=\"{}\"\r\n\r\n[Workspace]\r\nMain=0, 0, 0, 0, C\r\n",
                protection(state)
            )
            .as_bytes(),
        )
        .unwrap();
    let mut wm = Vec::new();
    for name in ["Main", "Options", "Dialog"] {
        wm.extend(name.as_bytes());
        wm.push(0);
        wm.extend(unicode(name));
        wm.extend([0, 0]);
    }
    wm.extend([0, 0]);
    c.create_stream("/apc/PROJECTwm")
        .unwrap()
        .write_all(&wm)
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
fn unchanged_source_build_preserves_exact_template_bytes() {
    use vba_core::manifest;
    let temp = Temp::new();
    let input = temp.0.join("template.swp");
    fixture(&input, 0, false);
    let original = fs::read(&input).unwrap();
    let exported = temp.0.join("project");
    manifest::export_project(&input, &exported).unwrap();
    let output = temp.0.join("project-copy.swp");
    let report = manifest::build_project(&input, &exported, &output).unwrap();
    assert_eq!(report.changed, 0);
    assert_eq!(report.removed_cache_streams, 0);
    assert_eq!(fs::read(&output).unwrap(), original);
    let module = exported.join("modules/Main.bas");
    let text = fs::read_to_string(&module).unwrap();
    fs::write(&module, text.replace("\r\n", "\n")).unwrap();
    let output = temp.0.join("replace-copy.swp");
    let report = rebuild::replace(&input, "Main", &module, &output).unwrap();
    assert_eq!(report.changed, 0);
    assert_eq!(fs::read(&output).unwrap(), original);
    let flat = temp.0.join("flat");
    extract(&inspect(&input).unwrap(), &flat).unwrap();
    let output = temp.0.join("flat-copy.swp");
    assert_eq!(rebuild::build(&input, &flat, &output).unwrap().changed, 0);
    assert_eq!(fs::read(&output).unwrap(), original);
}

#[test]
fn changed_source_normalizes_project_and_module_cookies() {
    use std::io::Read;
    let temp = Temp::new();
    let input = temp.0.join("template.swp");
    fixture(&input, 0, false);
    edit_dir(&input, |raw| {
        let marker = [0x13, 0, 2, 0, 0, 0, 0xff, 0xff];
        let pos = raw.windows(marker.len()).position(|w| w == marker).unwrap();
        raw[pos + 6..pos + 8].copy_from_slice(&[0x34, 0x12]);
    });
    let module = temp.0.join("Main.bas");
    let source = inspect(&input).unwrap();
    fs::write(&module, source.sources[0].text.clone() + "' test\r\n").unwrap();
    let output = temp.0.join("changed.swp");
    assert_eq!(
        rebuild::replace(&input, "Main", &module, &output)
            .unwrap()
            .changed,
        1
    );
    let mut c = cfb::open(&output).unwrap();
    let mut compressed = vec![];
    c.open_stream("/apc/VBA/dir")
        .unwrap()
        .read_to_end(&mut compressed)
        .unwrap();
    let raw = compression::decompress(&compressed, 1024 * 1024).unwrap();
    let project_cookie = [0x13, 0, 2, 0, 0, 0, 0xff, 0xff];
    let module_cookie = [0x2c, 0, 2, 0, 0, 0, 0xff, 0xff];
    assert_eq!(raw.windows(8).filter(|w| *w == project_cookie).count(), 1);
    assert_eq!(raw.windows(8).filter(|w| *w == module_cookie).count(), 3);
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

#[test]
fn structural_add_rename_remove_roundtrip() {
    use std::io::Read;
    use vba_core::structure;
    let temp = Temp::new();
    let input = temp.0.join("template.swp");
    fixture(&input, 0, false);
    let original = fs::read(&input).unwrap();
    let old = inspect(&input).unwrap();
    let src = temp.0.join("Utils.bas");
    fs::write(
        &src,
        "Attribute VB_Name = \"Utils\"\nOption Explicit\n' Привет\n",
    )
    .unwrap();
    let added = temp.0.join("added.swp");
    let renamed = temp.0.join("renamed.swp");
    let removed = temp.0.join("removed.swp");
    assert_eq!(
        structure::add(&input, "Utils", &src, &added)
            .unwrap()
            .modules,
        4
    );
    let after_add = inspect(&added).unwrap();
    assert_eq!(after_add.sources[3].name, "Utils");
    assert_eq!(
        after_add.sources[3].text,
        "Attribute VB_Name = \"Utils\"\r\nOption Explicit\r\n' Привет\r\n"
    );
    assert_eq!(
        structure::rename(&added, "Utils", "Utilities", &renamed)
            .unwrap()
            .modules,
        4
    );
    let after_rename = inspect(&renamed).unwrap();
    assert_eq!(after_rename.sources[3].name, "Utilities");
    assert!(
        after_rename.sources[3]
            .text
            .starts_with("Attribute VB_Name = \"Utilities\"")
    );
    assert_eq!(
        structure::remove(&renamed, "Utilities", &removed)
            .unwrap()
            .modules,
        3
    );
    let final_p = inspect(&removed).unwrap();
    assert!(
        final_p
            .sources
            .iter()
            .zip(old.sources.iter())
            .all(|(a, b)| a.name == b.name && a.text == b.text && a.kind == b.kind)
    );
    let mut c = cfb::open(&removed).unwrap();
    let mut data = Vec::new();
    c.open_stream("/apc/Dialog/f")
        .unwrap()
        .read_to_end(&mut data)
        .unwrap();
    assert_eq!(data, b"designer data");
    assert!(!c.is_stream("/apc/VBA/Utilities"));
    assert!(!c.is_stream("/apc/VBA/Utils"));
    assert_eq!(fs::read(input).unwrap(), original);
}

#[test]
fn rename_existing_preserves_workspace_and_metadata() {
    use std::io::Read;
    let temp = Temp::new();
    let input = temp.0.join("original.swp");
    let output = temp.0.join("renamed.swp");
    fixture(&input, 0, false);
    vba_core::structure::rename(&input, "Main", "EntryPoint", &output).unwrap();
    let result = inspect(&output).unwrap();
    assert_eq!(result.sources[0].name, "EntryPoint");
    let mut c = cfb::open(&output).unwrap();
    let mut text = String::new();
    c.open_stream("/apc/PROJECT")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert!(text.contains("Module=EntryPoint\r\n"));
    assert!(text.contains("EntryPoint=0, 0, 0, 0, C\r\n"));
    assert!(!text.contains("Main="));
}

#[test]
fn structural_guards_no_output() {
    use vba_core::structure;
    let temp = Temp::new();
    let input = temp.0.join("template.swp");
    fixture(&input, 0, false);
    let output = temp.0.join("output.swp");
    let src = temp.0.join("source.bas");
    fs::write(&src, "Attribute VB_Name = \"Main\"\nOption Explicit\n").unwrap();
    assert!(structure::add(&input, "Main", &src, &output).is_err());
    assert!(structure::add(&input, "Bad/Name", &src, &output).is_err());
    assert!(structure::add(&input, "Different", &src, &output).is_err());
    assert!(structure::rename(&input, "Main", "Options", &output).is_err());
    assert!(structure::rename(&input, "Dialog", "Test", &output).is_err());
    assert!(structure::remove(&input, "Options", &output).is_err());
    assert!(!output.exists());
    let mut c = cfb::open_rw(&input).unwrap();
    let mut stream = c.open_stream("/apc/PROJECTwm").unwrap();
    stream.set_len(0).unwrap();
    stream.write_all(b"invalid").unwrap();
    drop(stream);
    drop(c);
    assert!(structure::rename(&input, "Main", "Test", &output).is_err());
    assert!(!output.exists());
}

#[test]
fn structural_preserves_native_alternate_order() {
    use std::io::Read;
    let temp = Temp::new();
    let input = temp.0.join("original.swp");
    let output = temp.0.join("renamed.swp");
    fixture(&input, 0, false);
    {
        let mut c = cfb::open_rw(&input).unwrap();
        let text = format!(
            "Class=Options\r\nModule=Main\r\nBaseClass=Dialog\r\nCMG=\"{}\"\r\n",
            protection(0)
        );
        let mut s = c.open_stream("/apc/PROJECT").unwrap();
        s.set_len(0).unwrap();
        s.write_all(text.as_bytes()).unwrap();
        drop(s);
        let mut wm = Vec::new();
        for name in ["Options", "Main", "Dialog"] {
            wm.extend(name.as_bytes());
            wm.push(0);
            wm.extend(unicode(name));
            wm.extend([0, 0]);
        }
        wm.extend([0, 0]);
        let mut s = c.open_stream("/apc/PROJECTwm").unwrap();
        s.set_len(0).unwrap();
        s.write_all(&wm).unwrap();
    }
    vba_core::structure::rename(&input, "Main", "EntryPoint", &output).unwrap();
    let p = inspect(&output).unwrap();
    assert_eq!(
        p.sources
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["EntryPoint", "Options", "Dialog"]
    );
    let mut c = cfb::open(&output).unwrap();
    let mut text = String::new();
    c.open_stream("/apc/PROJECT")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert!(text.starts_with("Class=Options\r\nModule=EntryPoint\r\nBaseClass=Dialog\r\n"));
    let mut wm = Vec::new();
    c.open_stream("/apc/PROJECTwm")
        .unwrap()
        .read_to_end(&mut wm)
        .unwrap();
    let mut expected = Vec::new();
    for name in ["Options", "EntryPoint", "Dialog"] {
        expected.extend(name.as_bytes());
        expected.push(0);
        expected.extend(unicode(name));
        expected.extend([0, 0]);
    }
    expected.extend([0, 0]);
    assert_eq!(wm, expected);
}

fn class_text(name: &str) -> String {
    format!(
        "VERSION 1.0 CLASS\r\nBEGIN\r\n  MultiUse = -1  'True\r\nEND\r\nAttribute VB_Name = \"{name}\"\r\nAttribute VB_GlobalNameSpace = False\r\nAttribute VB_Creatable = False\r\nAttribute VB_PredeclaredId = False\r\nAttribute VB_Exposed = False\r\nOption Explicit\r\n' Привет\r\n"
    )
}

#[test]
fn full_class_roundtrip_and_native_encoding() {
    use vba_core::{classfile, structure};
    let temp = Temp::new();
    let input = temp.0.join("template.swp");
    fixture(&input, 0, false);
    let source = temp.0.join("Settings.cls");
    let added = temp.0.join("added.swp");
    let renamed = temp.0.join("renamed.swp");
    let removed = temp.0.join("removed.swp");
    let expected = class_text("Settings");
    fs::write(&source, &expected).unwrap();
    structure::add_class(&input, "Settings", &source, &added, false).unwrap();
    let p = inspect(&added).unwrap();
    assert_eq!(p.sources[3].kind, Kind::Class);
    assert_eq!(classfile::render(&p.sources[3]).unwrap(), expected);
    let native = temp.0.join("native.cls");
    classfile::export(&added, "Settings", &native, true).unwrap();
    let bytes = fs::read(&native).unwrap();
    assert!(std::str::from_utf8(&bytes).is_err());
    let replaced = temp.0.join("replaced.swp");
    assert_eq!(
        rebuild::replace_class(&added, "Settings", &native, &replaced, true)
            .unwrap()
            .changed,
        0
    );
    structure::rename(&replaced, "Settings", "Configuration", &renamed).unwrap();
    assert!(
        inspect(&renamed).unwrap().sources[3]
            .text
            .starts_with("Attribute VB_Name = \"Configuration\"")
    );
    structure::remove(&renamed, "Configuration", &removed).unwrap();
    assert_eq!(inspect(&removed).unwrap().sources.len(), 3);
}

#[test]
fn class_guards_reject_nonordinary_header_or_attributes() {
    use vba_core::structure;
    let temp = Temp::new();
    let input = temp.0.join("template.swp");
    fixture(&input, 0, false);
    let output = temp.0.join("output.swp");
    let src = temp.0.join("Settings.cls");
    for invalid in [
        class_text("Other"),
        class_text("Settings").replace("MultiUse = -1", "MultiUse = 0"),
        class_text("Settings").replace("VB_Creatable = False", "VB_Creatable = True"),
    ] {
        fs::write(&src, invalid).unwrap();
        assert!(structure::add_class(&input, "Settings", &src, &output, false).is_err());
        assert!(!output.exists());
    }
}

#[test]
fn manifest_tree_and_rebuild() {
    use vba_core::{manifest, structure};
    let temp = Temp::new();
    let input = temp.0.join("template.swp");
    fixture(&input, 0, false);
    let source = temp.0.join("Settings.cls");
    fs::write(&source, class_text("Settings")).unwrap();
    let added = temp.0.join("added.swp");
    structure::add_class(&input, "Settings", &source, &added, false).unwrap();
    let folder = temp.0.join("project");
    let manifest = manifest::export_project(&added, &folder).unwrap();
    assert_eq!(manifest.components.len(), 4);
    assert_eq!(manifest.template_sha256.len(), 64);
    assert!(folder.join("modules/Main.bas").is_file());
    assert!(folder.join("forms/Dialog.frm.txt").is_file());
    assert!(folder.join("classes/Settings.cls").is_file());
    assert_eq!(
        fs::read_to_string(folder.join("classes/Settings.cls")).unwrap(),
        class_text("Settings")
    );
    fs::write(
        folder.join("classes/Settings.cls"),
        class_text("Settings").replace("Привет", "Изменено"),
    )
    .unwrap();
    let output = temp.0.join("output.swp");
    assert_eq!(
        manifest::build_project(&added, &folder, &output)
            .unwrap()
            .changed,
        1
    );
    assert!(
        inspect(&output).unwrap().sources[3]
            .text
            .contains("Изменено")
    );
    let other = temp.0.join("other.swp");
    assert!(manifest::build_project(&input, &folder, &other).is_err());
    assert!(!other.exists());
    let config = folder.join("vba-project.toml");
    let contents = fs::read_to_string(&config).unwrap();
    fs::write(&config, contents.replace("modules/Main.bas", "../Main.bas")).unwrap();
    assert!(manifest::build_project(&added, &folder, &other).is_err());
    assert!(!other.exists());
    fs::write(&config, &contents).unwrap();
    fs::write(folder.join("modules/extra.bas"), "Unexpected").unwrap();
    assert!(manifest::build_project(&added, &folder, &other).is_err());
    assert!(!other.exists());
}

#[test]
fn designer_snapshot_preserves_nested_streams_and_detects_changes() {
    use vba_core::forms;
    let temp = Temp::new();
    let input = temp.0.join("original.swp");
    fixture(&input, 0, false);
    {
        let mut c = cfb::open_rw(&input).unwrap();
        c.create_stream("/apc/Dialog/\u{3}VBFrame")
            .unwrap()
            .write_all(
                b"VERSION 5.00\r\nBegin {C62A69F0-16DC-11CE-9E98-00AA00574A4F} Dialog\r\nEnd\r\n",
            )
            .unwrap();
        c.create_storage("/apc/Dialog/i01").unwrap();
        c.set_state_bits("/apc/Dialog/i01", 123).unwrap();
        c.create_stream("/apc/Dialog/i01/o")
            .unwrap()
            .write_all(&[0, 0xff, 0x11, 0])
            .unwrap();
        c.create_storage("/apc/Dialog/empty").unwrap();
        c.create_stream("/apc/Dialog/i01/f").unwrap();
        c.flush().unwrap();
    }
    let before = fs::read(&input).unwrap();
    let bundle = temp.0.join("bundle");
    let manifest = forms::export(&input, "Dialog", &bundle).unwrap();
    assert_eq!(manifest.entries.len(), 7);
    assert!(
        manifest
            .entries
            .iter()
            .any(|e| e.path == ["i01", "o"] && e.length == 4)
    );
    assert!(
        manifest
            .entries
            .iter()
            .any(|e| e.path == ["i01"] && e.state_bits == 123)
    );
    assert!(
        manifest
            .entries
            .iter()
            .any(|e| e.path == ["empty"] && e.kind == "storage")
    );
    assert_eq!(forms::verify(&input, "Dialog", &bundle).unwrap(), manifest);
    assert!(forms::export(&input, "Dialog", &bundle).is_err());
    assert_eq!(fs::read(&input).unwrap(), before);
    let code = bundle.join("code.frm.txt");
    let text = fs::read_to_string(&code).unwrap() + "' changed\r\n";
    fs::write(&code, text).unwrap();
    let output = temp.0.join("rebuilt.swp");
    rebuild::replace(&input, "Dialog", &code, &output).unwrap();
    assert_eq!(forms::verify(&output, "Dialog", &bundle).unwrap(), manifest);

    let entry = manifest
        .entries
        .iter()
        .find(|e| e.path == ["i01", "o"])
        .unwrap();
    let blob = bundle.join("streams").join(entry.file.as_ref().unwrap());
    fs::write(&blob, [0, 0xff, 0x12, 0]).unwrap();
    assert!(forms::verify(&output, "Dialog", &bundle).is_err());
    fs::write(&blob, [0, 0xff, 0x11, 0]).unwrap();
    fs::write(bundle.join("streams/extra.bin"), b"unexpected").unwrap();
    assert!(forms::verify(&output, "Dialog", &bundle).is_err());
    fs::remove_file(bundle.join("streams/extra.bin")).unwrap();
    {
        let mut c = cfb::open_rw(&output).unwrap();
        c.set_state_bits("/apc/Dialog/i01", 124).unwrap();
        c.flush().unwrap();
    }
    assert!(forms::verify(&output, "Dialog", &bundle).is_err());
}

#[test]
fn designer_snapshot_requires_named_form_and_documented_streams() {
    let temp = Temp::new();
    let input = temp.0.join("original.swp");
    fixture(&input, 0, false);
    let out = temp.0.join("bundle");
    assert!(vba_core::forms::export(&input, "Main", &out).is_err());
    assert!(vba_core::forms::export(&input, "Dialog", &out).is_err());
    assert!(!out.exists());
}

#[test]
fn native_style_form_pair_roundtrip_and_guards() {
    use vba_core::vbeform;
    let temp = Temp::new();
    let input = temp.0.join("original.swp");
    fixture(&input, 0, false);
    {
        let mut c = cfb::open_rw(&input).unwrap();
        c.create_stream("/apc/Dialog/\u{3}VBFrame")
            .unwrap()
            .write_all(b"VERSION 5.00\r\nBegin {C62A69F0-16DC-11CE-9E98-00AA00574A4F} Dialog \r\n   Caption = \"Demo\"\r\n   ClientHeight = 1200\r\n   ClientLeft = 120\r\n   ClientTop = 465\r\n   ClientWidth = 2400.001\r\n   TypeInfoVer = 1\r\nEnd\r\n")
            .unwrap();
        c.create_stream("/apc/Dialog/\u{1}CompObj")
            .unwrap()
            .write_all(b"synthetic object header")
            .unwrap();
        c.create_stream("/apc/Dialog/o")
            .unwrap()
            .write_all(&[0x01, 0x02, 0xff])
            .unwrap();
        c.create_storage("/apc/Dialog/i01").unwrap();
        c.set_state_bits("/apc/Dialog/i01", 123).unwrap();
        c.create_stream("/apc/Dialog/i01/o")
            .unwrap()
            .write_all(&[0xff, 0x00])
            .unwrap();
        c.create_storage("/apc/Dialog/empty").unwrap();
        c.flush().unwrap();
    }
    let before = fs::read(&input).unwrap();
    let folder = temp.0.join("pair");
    vbeform::export(&input, "Dialog", &folder).unwrap();
    assert!(vbeform::export(&input, "Dialog", &folder).is_err());
    let frm = folder.join("Dialog.frm");
    let frx = folder.join("Dialog.frx");
    let code = vbeform::read(&frm, &frx, 1251).unwrap();
    assert_eq!(code, inspect(&input).unwrap().sources[2].text);
    let code_file = temp.0.join("form-code.txt");
    vbeform::extract_code(&frm, &frx, 1251, &code_file).unwrap();
    assert!(vbeform::extract_code(&frm, &frx, 1251, &code_file).is_err());
    assert_eq!(fs::read_to_string(code_file).unwrap(), code);
    let original_frm = fs::read_to_string(&frm).unwrap();
    assert!(!original_frm.contains("TypeInfoVer"));
    assert!(original_frm.contains("\"Dialog.frx\":0000"));
    let original_frx = fs::read(&frx).unwrap();
    assert_eq!(&original_frx[..4], b"LB\x08\x00");
    assert_eq!(
        i32::from_le_bytes(original_frx[16..20].try_into().unwrap()),
        2640
    );
    {
        use std::io::{Cursor, Read};
        let mut c = cfb::CompoundFile::open(Cursor::new(&original_frx[24..])).unwrap();
        assert_eq!(
            c.entry("/").unwrap().clsid().to_string(),
            "c62a69f0-16dc-11ce-9e98-00aa00574a4f"
        );
        assert_eq!(c.entry("/i01").unwrap().state_bits(), 123);
        assert!(c.is_storage("/empty"));
        assert!(!c.exists("/\u{3}VBFrame"));
        let mut b = vec![];
        c.open_stream("/i01/o")
            .unwrap()
            .read_to_end(&mut b)
            .unwrap();
        assert_eq!(b, [0xff, 0x00]);
    }
    for i in [0, 4, 8, 24] {
        let mut corrupted = original_frx.clone();
        corrupted[i] ^= 1;
        fs::write(&frx, corrupted).unwrap();
        assert!(vbeform::read(&frm, &frx, 1251).is_err());
    }
    fs::write(&frx, &original_frx[..original_frx.len() - 1]).unwrap();
    assert!(vbeform::read(&frm, &frx, 1251).is_err());
    fs::write(&frx, &original_frx).unwrap();
    for s in [
        original_frm.replace("Dialog.frx", "Other.frx"),
        original_frm.replace("Dialog.frx", "../Dialog.frx"),
        original_frm.replace("VB_Name = \"Dialog\"", "VB_Name = \"Other\""),
        original_frm.replace("ClientWidth", "Unrecognized"),
    ] {
        fs::write(&frm, s).unwrap();
        assert!(vbeform::read(&frm, &frx, 1251).is_err());
    }
    fs::write(&frm, &original_frm).unwrap();
    let unchanged = temp.0.join("unchanged.swp");
    assert_eq!(
        vbeform::replace(&input, "Dialog", &frm, &frx, &unchanged).unwrap(),
        0
    );
    assert_eq!(fs::read(&unchanged).unwrap(), before);
    let modified = original_frm.replace("Demo", "Changed") + "' changed\r\n";
    fs::write(&frm, &modified).unwrap();
    // Alter only a synthetic nested object stream, retaining its logical identity.
    let mut c = cfb::CompoundFile::open(std::io::Cursor::new(original_frx[24..].to_vec())).unwrap();
    {
        let mut stream = c.open_stream("/i01/o").unwrap();
        stream.set_len(0).unwrap();
        stream.write_all(&[0x11, 0x22, 0x33]).unwrap();
    }
    c.flush().unwrap();
    let raw = c.into_inner().into_inner();
    let mut updated_frx = original_frx[..24].to_vec();
    updated_frx[4..8].copy_from_slice(&(raw.len() as u32).to_le_bytes());
    updated_frx.extend(raw);
    fs::write(&frx, &updated_frx).unwrap();
    let updated = temp.0.join("updated.swp");
    assert_eq!(
        vbeform::replace(&input, "Dialog", &frm, &frx, &updated).unwrap(),
        2
    );
    assert!(
        inspect(&updated).unwrap().sources[2]
            .text
            .ends_with("' changed\r\n")
    );
    {
        use std::io::Read;
        let mut c = cfb::open(&updated).unwrap();
        let mut data = vec![];
        c.open_stream("/apc/Dialog/i01/o")
            .unwrap()
            .read_to_end(&mut data)
            .unwrap();
        assert_eq!(data, [0x11, 0x22, 0x33]);
        data.clear();
        c.open_stream("/apc/Dialog/\u{3}VBFrame")
            .unwrap()
            .read_to_end(&mut data)
            .unwrap();
        let frame = String::from_utf8(data).unwrap();
        assert!(frame.contains("Changed"));
        assert!(frame.contains("TypeInfoVer"));
    }
    assert!(vbeform::replace(&input, "Dialog", &frm, &frx, &updated).is_err());
    let mut c = cfb::CompoundFile::open(std::io::Cursor::new(updated_frx[24..].to_vec())).unwrap();
    c.create_storage("/extra").unwrap();
    c.flush().unwrap();
    let raw = c.into_inner().into_inner();
    let mut bad = original_frx[..24].to_vec();
    bad[4..8].copy_from_slice(&(raw.len() as u32).to_le_bytes());
    bad.extend(raw);
    fs::write(&frx, bad).unwrap();
    let rejected = temp.0.join("rejected.swp");
    assert!(vbeform::replace(&input, "Dialog", &frm, &frx, &rejected).is_err());
    assert!(!rejected.exists());
    assert_eq!(fs::read(input).unwrap(), before);
}

fn removable_form(input: &std::path::Path, state: u8, signed: bool) {
    fixture(input, state, signed);
    let mut c = cfb::open_rw(input).unwrap();
    c.create_stream("/apc/Dialog/\u{3}VBFrame")
        .unwrap()
        .write_all(b"VERSION 5.00\r\nBegin {C62A69F0-16DC-11CE-9E98-00AA00574A4F} Dialog\r\n   TypeInfoVer = 1\r\nEnd\r\n")
        .unwrap();
    c.create_storage("/apc/Dialog/i01").unwrap();
    c.create_stream("/apc/Dialog/i01/o")
        .unwrap()
        .write_all(b"nested payload")
        .unwrap();
    c.create_storage("/apc/unrelated").unwrap();
    c.set_state_bits("/apc/unrelated", 71).unwrap();
    c.create_stream("/apc/unrelated/data")
        .unwrap()
        .write_all(b"safe payload")
        .unwrap();
    {
        let mut project = c.open_stream("/apc/PROJECT").unwrap();
        use std::io::{Seek, SeekFrom};
        project.seek(SeekFrom::End(0)).unwrap();
        project.write_all(b"Dialog=1, 2, 3, 4, C\r\n").unwrap();
    }
    c.flush().unwrap();
}

#[test]
fn remove_form_deletes_only_target_and_synchronizes_metadata() {
    use std::io::Read;
    use vba_core::structure;
    let temp = Temp::new();
    let input = temp.0.join("original.swp");
    removable_form(&input, 0, false);
    let original = fs::read(&input).unwrap();
    let old_sources = inspect(&input).unwrap().sources;
    let out = temp.0.join("removed.swp");
    assert!(structure::remove(&input, "Dialog", &out).is_err());
    let report = structure::remove_form(&input, "dialog", &out).unwrap();
    assert_eq!(report.modules, 2);
    let result = inspect(&out).unwrap();
    assert_eq!(result.sources.len(), 2);
    for (a, b) in result.sources.iter().zip(&old_sources) {
        assert_eq!((&a.name, a.kind, &a.text), (&b.name, b.kind, &b.text));
    }
    let mut c = cfb::open(&out).unwrap();
    assert!(!c.exists("/apc/Dialog"));
    assert!(!c.exists("/apc/VBA/Dialog"));
    assert!(!c.exists("/apc/VBA/__SRP_0"));
    assert_eq!(c.entry("/apc/unrelated").unwrap().state_bits(), 71);
    let mut data = Vec::new();
    c.open_stream("/apc/unrelated/data")
        .unwrap()
        .read_to_end(&mut data)
        .unwrap();
    assert_eq!(data, b"safe payload");
    let mut project = String::new();
    c.open_stream("/apc/PROJECT")
        .unwrap()
        .read_to_string(&mut project)
        .unwrap();
    assert!(!project.contains("Dialog"));
    assert!(project.contains("Main=0, 0, 0, 0, C"));
    let mut wm = Vec::new();
    c.open_stream("/apc/PROJECTwm")
        .unwrap()
        .read_to_end(&mut wm)
        .unwrap();
    let mut expected = Vec::new();
    for name in ["Main", "Options"] {
        expected.extend(name.as_bytes());
        expected.push(0);
        expected.extend(unicode(name));
        expected.extend([0, 0]);
    }
    expected.extend([0, 0]);
    assert_eq!(wm, expected);
    assert_eq!(fs::read(&input).unwrap(), original);
    let saved = fs::read(&out).unwrap();
    assert!(structure::remove_form(&input, "Dialog", &out).is_err());
    assert_eq!(fs::read(&out).unwrap(), saved);
}

#[test]
fn remove_form_rejects_protected_missing_or_ambiguous_designer() {
    use vba_core::structure;
    let temp = Temp::new();
    let output = temp.0.join("not-created.swp");
    for scenario in 0..7 {
        let input = temp.0.join(format!("scenario-{scenario}.swp"));
        removable_form(&input, if scenario == 0 { 1 } else { 0 }, scenario == 1);
        {
            let mut c = cfb::open_rw(&input).unwrap();
            match scenario {
                2 => c.remove_stream("/apc/Dialog/f").unwrap(),
                3 => c.remove_stream("/apc/Dialog/\u{3}VBFrame").unwrap(),
                4 => {
                    let mut stream = c.open_stream("/apc/Dialog/\u{3}VBFrame").unwrap();
                    stream.set_len(0).unwrap();
                    stream.write_all(b"VERSION 5.00\r\nBegin {C62A69F0-16DC-11CE-9E98-00AA00574A4F} Other\r\nEnd\r\n").unwrap();
                }
                5 => c
                    .create_stream("/apc/opaque")
                    .unwrap()
                    .write_all(&unicode("DIALOG"))
                    .unwrap(),
                6 => c
                    .create_stream("/apc/VBA/opaque")
                    .unwrap()
                    .write_all(b"dialog")
                    .unwrap(),
                _ => {}
            }
            c.flush().unwrap();
        }
        let before = fs::read(&input).unwrap();
        assert!(
            structure::remove_form(&input, "Dialog", &output).is_err(),
            "scenario {scenario}"
        );
        assert!(!output.exists());
        assert_eq!(fs::read(&input).unwrap(), before);
    }
    let input = temp.0.join("ordinary.swp");
    removable_form(&input, 0, false);
    assert!(structure::remove_form(&input, "Main", &output).is_err());
    assert!(!output.exists());
}

fn edit_dir(input: &std::path::Path, edit: impl FnOnce(&mut Vec<u8>)) {
    use std::io::Read;
    let mut c = cfb::open_rw(input).unwrap();
    let mut stream = c.open_stream("/apc/VBA/dir").unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).unwrap();
    let mut raw = compression::decompress(&bytes, 1024 * 1024).unwrap();
    edit(&mut raw);
    use std::io::{Seek, SeekFrom};
    stream.seek(SeekFrom::Start(0)).unwrap();
    stream.set_len(0).unwrap();
    stream
        .write_all(&compression::compress(&raw).unwrap())
        .unwrap();
}

fn add_reference(input: &std::path::Path, count: u16, library: &[u8]) {
    edit_dir(input, |raw| {
        let marker = [0x0f, 0, 2, 0, 0, 0, count as u8, 0, 0x13, 0];
        let pos = raw.windows(marker.len()).position(|w| w == marker).unwrap();
        let mut reference = Vec::new();
        reference.extend((library.len() as u32).to_le_bytes());
        reference.extend(library);
        reference.extend([0; 6]);
        let mut data = Vec::new();
        record(&mut data, 0x0d, &reference);
        raw.splice(pos..pos, data);
    });
}

#[test]
fn import_form_preserves_donor_resources_and_target_components() {
    use std::io::Read;
    use vba_core::{forms, structure};
    let temp = Temp::new();
    let donor = temp.0.join("donor.swp");
    removable_form(&donor, 0, false);
    add_reference(&donor, 3, b"synthetic-library");
    {
        let mut c = cfb::open_rw(&donor).unwrap();
        c.set_storage_clsid(
            "/apc/Dialog",
            "c62a69f0-16dc-11ce-9e98-00aa00574a4f".parse().unwrap(),
        )
        .unwrap();
        c.set_state_bits("/apc/Dialog", 99).unwrap();
        c.set_state_bits("/apc/Dialog/i01", 123).unwrap();
        c.set_state_bits("/apc/Dialog/i01/o", 42).unwrap();
        c.set_state_bits("/apc/VBA/Dialog", 17).unwrap();
        c.create_storage("/apc/Dialog/empty").unwrap();
        c.create_stream("/apc/Dialog/i01/f").unwrap();
        c.flush().unwrap();
    }
    let donor_before = fs::read(&donor).unwrap();
    let target = temp.0.join("target.swp");
    structure::remove_form(&donor, "Dialog", &target).unwrap();
    let code = temp.0.join("main.bas");
    fs::write(
        &code,
        "Attribute VB_Name = \"Main\"\r\nOption Explicit\r\n' target only\r\n",
    )
    .unwrap();
    let target2 = temp.0.join("target-edited.swp");
    rebuild::replace(&target, "Main", &code, &target2).unwrap();
    let target_before = fs::read(&target2).unwrap();
    let target_sources = inspect(&target2).unwrap().sources;
    let bundle = temp.0.join("snapshot");
    let manifest = forms::export(&donor, "Dialog", &bundle).unwrap();
    let output = temp.0.join("imported.swp");
    let report = structure::add_form(&target2, &donor, "Dialog", &output).unwrap();
    assert_eq!(report.modules, 3);
    let imported = inspect(&output).unwrap();
    assert_eq!(imported.directory.references, 1);
    assert_eq!(imported.sources.len(), 3);
    assert_eq!(imported.sources[2].name, "Dialog");
    assert_eq!(imported.sources[2].kind, Kind::Form);
    assert_eq!(
        imported.sources[2].text,
        inspect(&donor).unwrap().sources[2].text
    );
    for (a, b) in imported.sources.iter().zip(&target_sources) {
        assert_eq!((&a.name, a.kind, &a.text), (&b.name, b.kind, &b.text));
    }
    assert_eq!(forms::verify(&output, "Dialog", &bundle).unwrap(), manifest);
    let mut c = cfb::open(&output).unwrap();
    assert_eq!(c.entry("/apc/VBA/Dialog").unwrap().state_bits(), 17);
    let mut project = String::new();
    c.open_stream("/apc/PROJECT")
        .unwrap()
        .read_to_string(&mut project)
        .unwrap();
    assert!(project.contains("BaseClass=Dialog\r\n"));
    assert!(!project.contains("Dialog=1, 2, 3, 4, C"));
    assert!(!c.exists("/apc/VBA/__SRP_0"));
    let mut wm = Vec::new();
    c.open_stream("/apc/PROJECTwm")
        .unwrap()
        .read_to_end(&mut wm)
        .unwrap();
    let mut expected = Vec::new();
    for name in ["Main", "Options", "Dialog"] {
        expected.extend(name.as_bytes());
        expected.push(0);
        expected.extend(unicode(name));
        expected.extend([0, 0]);
    }
    expected.extend([0, 0]);
    assert_eq!(wm, expected);
    assert_eq!(fs::read(&donor).unwrap(), donor_before);
    assert_eq!(fs::read(&target2).unwrap(), target_before);
    let saved = fs::read(&output).unwrap();
    assert!(structure::add_form(&target2, &donor, "Dialog", &output).is_err());
    assert_eq!(fs::read(&output).unwrap(), saved);
}

#[test]
fn import_form_refuses_incompatible_or_unsafe_inputs() {
    use vba_core::structure;
    let temp = Temp::new();
    let base = temp.0.join("base.swp");
    removable_form(&base, 0, false);
    let target = temp.0.join("target.swp");
    structure::remove_form(&base, "Dialog", &target).unwrap();
    let out = temp.0.join("not-created.swp");
    for scenario in 0..8 {
        let donor = temp.0.join(format!("donor-{scenario}.swp"));
        removable_form(&donor, if scenario == 0 { 4 } else { 0 }, scenario == 1);
        match scenario {
            2 => edit_dir(&donor, |raw| {
                raw[6..10].copy_from_slice(&1u32.to_le_bytes())
            }),
            3 => edit_dir(&donor, |raw| {
                let cp = [3, 0, 2, 0, 0, 0, 0xe3, 4];
                let pos = raw.windows(cp.len()).position(|w| w == cp).unwrap();
                raw[pos + 6..pos + 8].copy_from_slice(&1252u16.to_le_bytes());
            }),
            4 => add_reference(&donor, 3, b"different-library"),
            5 => {
                let mut c = cfb::open_rw(&donor).unwrap();
                c.remove_stream("/apc/Dialog/f").unwrap();
            }
            6 => {
                let mut c = cfb::open_rw(&donor).unwrap();
                c.set_storage_clsid(
                    "/apc/Dialog",
                    "11111111-1111-1111-1111-111111111111".parse().unwrap(),
                )
                .unwrap();
            }
            7 => {
                let mut c = cfb::open_rw(&donor).unwrap();
                let mut s = c.open_stream("/apc/Dialog/\u{3}VBFrame").unwrap();
                s.set_len(0).unwrap();
                s.write_all(b"VERSION 5.00\r\nBegin {C62A69F0-16DC-11CE-9E98-00AA00574A4F} Other\r\nEnd\r\n").unwrap();
            }
            _ => {}
        }
        let donor_before = fs::read(&donor).unwrap();
        let target_before = fs::read(&target).unwrap();
        assert!(
            structure::add_form(&target, &donor, "Dialog", &out).is_err(),
            "scenario {scenario}"
        );
        assert!(!out.exists());
        assert_eq!(fs::read(&donor).unwrap(), donor_before);
        assert_eq!(fs::read(&target).unwrap(), target_before);
    }
    assert!(structure::add_form(&base, &base, "Dialog", &out).is_err());
    assert!(structure::add_form(&target, &base, "dialog", &out).is_err());
    let mut c = cfb::open_rw(&target).unwrap();
    c.create_storage("/apc/Dialog").unwrap();
    c.flush().unwrap();
    drop(c);
    assert!(structure::add_form(&target, &base, "Dialog", &out).is_err());
    assert!(!out.exists());
}

fn add_forms_control_reference(input: &std::path::Path, count: u16, correct: bool) {
    edit_dir(input, |raw| {
        let marker = [0x0f, 0, 2, 0, 0, 0, count as u8, 0, 0x13, 0];
        let pos = raw.windows(marker.len()).position(|w| w == marker).unwrap();
        let mut data = Vec::new();
        // Synthetic paths, standard record structure, documented original typelib GUID.
        record(
            &mut data,
            0x33,
            b"*\\G{0D452EE1-E08F-101A-852E-02608C4D0BB4}#2.0#0#synthetic#Forms",
        );
        let twiddled = b"*\\G{00000000-0000-0000-0000-000000000000}#0.0#0##";
        let mut record_data = Vec::new();
        record_data.extend((twiddled.len() as u32).to_le_bytes());
        record_data.extend(twiddled);
        record_data.extend([0; 6]);
        record(&mut data, 0x2f, &record_data);
        let extended = b"*\\G{896C2D83-5466-46ED-8FAE-4C3E4F85E710}#2.0#0#synthetic#Forms";
        let mut record_data = Vec::new();
        record_data.extend((extended.len() as u32).to_le_bytes());
        record_data.extend(extended);
        record_data.extend([0; 6]);
        let mut guid = [
            0xe1, 0x2e, 0x45, 0x0d, 0x8f, 0xe0, 0x1a, 0x10, 0x85, 0x2e, 0x02, 0x60, 0x8c, 0x4d,
            0x0b, 0xb4,
        ];
        if !correct {
            guid[0] ^= 1;
        }
        record_data.extend(guid);
        record_data.extend(1u32.to_le_bytes());
        record(&mut data, 0x30, &record_data);
        raw.splice(pos..pos, data);
    });
}

fn direct_form_fixture(input: &std::path::Path) {
    removable_form(input, 0, false);
    let mut c = cfb::open_rw(input).unwrap();
    {
        let mut frame = c.open_stream("/apc/Dialog/\u{3}VBFrame").unwrap();
        frame.set_len(0).unwrap();
        frame.write_all(b"VERSION 5.00\r\nBegin {C62A69F0-16DC-11CE-9E98-00AA00574A4F} Dialog \r\n   Caption = \"Demo\"\r\n   ClientHeight = 1200\r\n   ClientLeft = 120\r\n   ClientTop = 465\r\n   ClientWidth = 2400\r\n   TypeInfoVer = 19\r\nEnd\r\n").unwrap();
    }
    c.create_stream("/apc/Dialog/\u{1}CompObj")
        .unwrap()
        .write_all(b"synthetic object header")
        .unwrap();
    c.create_stream("/apc/Dialog/o")
        .unwrap()
        .write_all(b"synthetic object stream")
        .unwrap();
    c.set_state_bits("/apc/Dialog", 31).unwrap();
    c.set_state_bits("/apc/Dialog/i01", 71).unwrap();
    c.create_storage("/apc/Dialog/empty").unwrap();
    c.flush().unwrap();
}

#[test]
fn full_project_multiple_forms_roundtrip_and_guards() {
    use std::io::{Cursor, Read};
    use vba_core::{manifest, vbeform};
    let temp = Temp::new();
    let source = temp.0.join("original.swp");
    direct_form_fixture(&source);
    add_forms_control_reference(&source, 3, true);
    let pair = temp.0.join("pair");
    vbeform::export(&source, "Dialog", &pair).unwrap();
    let second_frm = pair.join("SecondDialog.frm");
    let second_frx = pair.join("SecondDialog.frx");
    fs::write(
        &second_frm,
        fs::read_to_string(pair.join("Dialog.frm"))
            .unwrap()
            .replace("Dialog", "SecondDialog"),
    )
    .unwrap();
    fs::copy(pair.join("Dialog.frx"), &second_frx).unwrap();
    let template = temp.0.join("two-forms.swp");
    vbeform::add(&source, &second_frm, &second_frx, 1251, &template).unwrap();
    let before = fs::read(&template).unwrap();
    let folder = temp.0.join("full");
    let m = manifest::export_project_full(&template, &folder).unwrap();
    assert_eq!(m.schema_version, 2);
    assert_eq!(
        m.components
            .iter()
            .filter(|c| c.format == "vbe-form-pair-native")
            .count(),
        2
    );
    assert!(folder.join("forms/SecondDialog.frm").is_file());
    assert!(folder.join("forms/Dialog.frx").is_file());
    assert!(!folder.join("forms/Dialog.frm.txt").exists());
    assert!(manifest::export_project_full(&template, &folder).is_err());
    let copy = temp.0.join("copy.swp");
    let report = manifest::build_project(&template, &folder, &copy).unwrap();
    assert_eq!(report.changed, 0);
    assert_eq!(report.designer_streams_changed, 0);
    assert_eq!(fs::read(&copy).unwrap(), before);

    let frm = folder.join("forms/Dialog.frm");
    let original_frm = fs::read_to_string(&frm).unwrap();
    fs::write(
        &frm,
        original_frm.replace("Demo", "New caption") + "' Form edit\r\n",
    )
    .unwrap();
    let frx = folder.join("forms/SecondDialog.frx");
    let raw = fs::read(&frx).unwrap();
    let mut c = cfb::CompoundFile::open(Cursor::new(raw[24..].to_vec())).unwrap();
    c.open_stream("/i01/o").unwrap().set_len(0).unwrap();
    c.open_stream("/i01/o")
        .unwrap()
        .write_all(b"second edited resource")
        .unwrap();
    c.flush().unwrap();
    let data = c.into_inner().into_inner();
    let mut edited = raw[..24].to_vec();
    edited[4..8].copy_from_slice(&(data.len() as u32).to_le_bytes());
    edited.extend(data);
    fs::write(&frx, &edited).unwrap();
    let module = folder.join("modules/Main.bas");
    let code = fs::read_to_string(&module).unwrap() + "' Module edit\r\n";
    fs::write(&module, &code).unwrap();
    let output = temp.0.join("changed.swp");
    let report = manifest::build_project(&template, &folder, &output).unwrap();
    assert_eq!(report.changed, 2);
    assert_eq!(report.designer_streams_changed, 2);
    let new = inspect(&output).unwrap();
    assert!(
        new.sources
            .iter()
            .any(|s| s.name == "Dialog" && s.text.ends_with("' Form edit\r\n"))
    );
    assert_eq!(new.sources[0].text, code);
    let mut c = cfb::open(&output).unwrap();
    let mut buf = vec![];
    c.open_stream("/apc/SecondDialog/i01/o")
        .unwrap()
        .read_to_end(&mut buf)
        .unwrap();
    assert_eq!(buf, b"second edited resource");
    drop(c);
    assert_eq!(fs::read(&template).unwrap(), before);
    assert!(manifest::build_project(&template, &folder, &output).is_err());
    let rejected = temp.0.join("rejected.swp");
    fs::remove_file(&frx).unwrap();
    assert!(manifest::build_project(&template, &folder, &rejected).is_err());
    assert!(!rejected.exists());
    fs::write(&frx, &edited).unwrap();
    fs::write(folder.join("forms/extra.frx"), b"unexpected").unwrap();
    assert!(manifest::build_project(&template, &folder, &rejected).is_err());
    assert!(!rejected.exists());
    fs::remove_file(folder.join("forms/extra.frx")).unwrap();
    let mut corrupt = edited;
    corrupt[0] ^= 1;
    fs::write(&frx, corrupt).unwrap();
    assert!(manifest::build_project(&template, &folder, &rejected).is_err());
    assert!(!rejected.exists());
}

#[test]
fn add_vbe_form_roundtrip_without_donor_or_existing_form() {
    use std::io::Read;
    use vba_core::{structure, vbeform};
    let temp = Temp::new();
    let input = temp.0.join("original.swp");
    direct_form_fixture(&input);
    let folder = temp.0.join("pair");
    vbeform::export(&input, "Dialog", &folder).unwrap();
    let frm = folder.join("Dialog.frm");
    let frx = folder.join("Dialog.frx");
    let frm_before = fs::read(&frm).unwrap();
    let frx_before = fs::read(&frx).unwrap();
    let target = temp.0.join("target.swp");
    structure::remove_form(&input, "Dialog", &target).unwrap();
    assert!(!inspect(&target).unwrap().directory.has_forms_reference);
    add_forms_control_reference(&target, 2, true);
    let before = fs::read(&target).unwrap();
    let target_sources = inspect(&target).unwrap().sources;
    assert!(inspect(&target).unwrap().directory.has_forms_reference);
    assert_eq!(target_sources.len(), 2);
    // No original form or donor is needed now.
    fs::remove_file(&input).unwrap();
    let output = temp.0.join("imported.swp");
    let report = vbeform::add(&target, &frm, &frx, 1251, &output).unwrap();
    assert_eq!(report.modules, 3);
    let check = inspect(&output).unwrap();
    assert_eq!(check.sources[2].kind, Kind::Form);
    assert_eq!(check.sources[2].name, "Dialog");
    assert_eq!(
        check.sources[2].text,
        vbeform::read(&frm, &frx, 1251).unwrap()
    );
    assert!(check.directory.has_forms_reference);
    for (a, b) in check.sources.iter().zip(&target_sources) {
        assert_eq!((&a.name, a.kind, &a.text), (&b.name, b.kind, &b.text));
    }
    let reexport = temp.0.join("reexport");
    vbeform::export(&output, "Dialog", &reexport).unwrap();
    assert_eq!(fs::read(reexport.join("Dialog.frm")).unwrap(), frm_before);
    // CFB physical allocation and creation timestamps are not stable, but logical
    // entry metadata and all opaque binary payloads must be identical.
    let reexported = fs::read(reexport.join("Dialog.frx")).unwrap();
    assert_eq!(&reexported[8..24], &frx_before[8..24]);
    let mut a = cfb::CompoundFile::open(std::io::Cursor::new(&frx_before[24..])).unwrap();
    let mut b = cfb::CompoundFile::open(std::io::Cursor::new(&reexported[24..])).unwrap();
    let inventory = |c: &cfb::CompoundFile<std::io::Cursor<&[u8]>>| {
        c.walk()
            .map(|e| {
                (
                    e.path().to_path_buf(),
                    e.is_stream(),
                    *e.clsid(),
                    e.state_bits(),
                )
            })
            .collect::<std::collections::BTreeSet<_>>()
    };
    let entries = inventory(&a);
    assert_eq!(entries, inventory(&b));
    for (path, stream, _, _) in entries {
        if stream {
            let mut first = Vec::new();
            let mut second = Vec::new();
            a.open_stream(&path)
                .unwrap()
                .read_to_end(&mut first)
                .unwrap();
            b.open_stream(&path)
                .unwrap()
                .read_to_end(&mut second)
                .unwrap();
            assert!(first == second);
        }
    }
    let mut c = cfb::open(&output).unwrap();
    let mut frame = String::new();
    c.open_stream("/apc/Dialog/\u{3}VBFrame")
        .unwrap()
        .read_to_string(&mut frame)
        .unwrap();
    assert!(frame.contains("TypeInfoVer      =   0"));
    assert!(!frame.contains("OleObjectBlob"));
    assert_eq!(c.entry("/apc/Dialog").unwrap().state_bits(), 31);
    assert_eq!(c.entry("/apc/Dialog/i01").unwrap().state_bits(), 71);
    assert!(c.is_storage("/apc/Dialog/empty"));
    assert_eq!(fs::read(&target).unwrap(), before);
    assert_eq!(fs::read(&frm).unwrap(), frm_before);
    assert_eq!(fs::read(&frx).unwrap(), frx_before);
    let saved = fs::read(&output).unwrap();
    assert!(vbeform::add(&target, &frm, &frx, 1251, &output).is_err());
    assert_eq!(fs::read(&output).unwrap(), saved);
}

#[test]
fn add_vbe_form_refuses_missing_reference_and_corrupted_pairs() {
    use vba_core::{structure, vbeform};
    let temp = Temp::new();
    let input = temp.0.join("original.swp");
    direct_form_fixture(&input);
    let folder = temp.0.join("pair");
    vbeform::export(&input, "Dialog", &folder).unwrap();
    let frm = folder.join("Dialog.frm");
    let frx = folder.join("Dialog.frx");
    let txt = fs::read_to_string(&frm).unwrap();
    let binary = fs::read(&frx).unwrap();
    let target = temp.0.join("target.swp");
    structure::remove_form(&input, "Dialog", &target).unwrap();
    let output = temp.0.join("no-output.swp");
    assert!(vbeform::add(&target, &frm, &frx, 1251, &output).is_err());
    assert!(!output.exists());
    let wrong = temp.0.join("wrong.swp");
    fs::copy(&target, &wrong).unwrap();
    add_forms_control_reference(&wrong, 2, false);
    assert!(!inspect(&wrong).unwrap().directory.has_forms_reference);
    assert!(vbeform::add(&wrong, &frm, &frx, 1251, &output).is_err());
    // Text containing the correct GUID outside the actual OriginalTypeLib is insufficient.
    add_reference(&target, 2, b"0D452EE1-E08F-101A-852E-02608C4D0BB4");
    assert!(vbeform::add(&target, &frm, &frx, 1251, &output).is_err());
    add_forms_control_reference(&target, 2, true);
    let before = fs::read(&target).unwrap();
    assert!(vbeform::add(&target, &frm, &frx, 1252, &output).is_err());
    for bad in [
        txt.replace(" Dialog ", " Other ")
            .replace("VB_Name = \"Dialog\"", "VB_Name = \"Other\""),
        txt.replace("Dialog.frx", "../Dialog.frx"),
        txt.replace("End\r\n", "   TypeInfoVer = 19\r\nEnd\r\n"),
    ] {
        fs::write(&frm, bad).unwrap();
        assert!(vbeform::add(&target, &frm, &frx, 1251, &output).is_err());
        assert!(!output.exists());
    }
    fs::write(&frm, &txt).unwrap();
    fs::write(&frx, &binary[..binary.len() - 1]).unwrap();
    assert!(vbeform::add(&target, &frm, &frx, 1251, &output).is_err());
    fs::write(&frx, &binary).unwrap();
    add_forms_control_reference(&input, 3, true);
    assert!(vbeform::add(&input, &frm, &frx, 1251, &output).is_err());
    assert!(!output.exists());
    assert_eq!(fs::read(&target).unwrap(), before);
}

const CREATE_MANIFEST: &str = r#"
schema_version = 1
name = "NewProject"
project_id = "12345678-9abc-4def-8123-456789abcdef"
code_page = 1251

[[modules]]
name = "Main"
kind = "standard"

[[modules]]
name = "Options"
kind = "class"
"#;

const CREATE_REFERENCE: &str = r#"
[[references]]
name = "ExampleLibrary"
guid = "87654321-cba9-4fed-8321-fedcba987654"
major = 10
minor = 11
lcid = 1033
path = 'C:\Synthetic\Example.tlb'
description = "Example"
"#;

fn create_fixture(temp: &Temp, manifest: &str) -> PathBuf {
    let path = temp.0.join("create.toml");
    fs::create_dir_all(temp.0.join("modules")).unwrap();
    fs::write(&path, manifest).unwrap();
    fs::write(
        temp.0.join("modules/Main.bas"),
        "Attribute VB_Name = \"Main\"\nOption Explicit\n' Привет\n",
    )
    .unwrap();
    fs::write(temp.0.join("modules/Options.cls"), class_text("Options")).unwrap();
    path
}

#[test]
fn create_new_project_from_sources() {
    use std::io::Read;
    let temp = Temp::new();
    let manifest = create_fixture(&temp, &format!("{CREATE_MANIFEST}{CREATE_REFERENCE}"));
    let output = temp.0.join("new.bin");
    let result = vba_core::create::build(&manifest, &output).unwrap();
    assert_eq!((result.modules, result.references), (2, 1));
    let p = inspect(&output).unwrap();
    assert_eq!(p.directory.name, "NewProject");
    assert_eq!(p.directory.codepage, 1251);
    assert_eq!(p.directory.references, 1);
    assert_eq!(p.sources[0].kind, Kind::Standard);
    assert!(p.sources[0].text.contains("Привет\r\n"));
    assert_eq!(p.sources[1].kind, Kind::Class);
    assert!(p.directory.modules.iter().all(|m| m.offset == 0));
    let mut c = cfb::open(&output).unwrap();
    let mut raw = Vec::new();
    c.open_stream("/VBA/dir")
        .unwrap()
        .read_to_end(&mut raw)
        .unwrap();
    let dir = compression::decompress(&raw, 1024 * 1024).unwrap();
    let libid =
        b"*\\G{87654321-CBA9-4FED-8321-FEDCBA987654}#A.B#409#C:\\Synthetic\\Example.tlb#Example";
    assert!(dir.windows(libid.len()).any(|w| w == libid));
    let mut project = String::new();
    c.open_stream("/PROJECT")
        .unwrap()
        .read_to_string(&mut project)
        .unwrap();
    assert!(project.contains("ID=\"{12345678-9ABC-4DEF-8123-456789ABCDEF}\""));
    // Independent decoding of new-project protection metadata.
    let key = b"{12345678-9ABC-4DEF-8123-456789ABCDEF}"
        .iter()
        .fold(0u8, |acc, &b| acc.wrapping_add(b));
    for (field, expected) in [
        ("CMG", &[0, 0, 0, 0][..]),
        ("DPB", &[0][..]),
        ("GC", &[255][..]),
    ] {
        let line = project
            .lines()
            .find(|line| line.starts_with(field))
            .unwrap();
        let hex = line.split('"').nth(1).unwrap();
        let bytes: Vec<_> = (0..hex.len())
            .step_by(2)
            .map(|p| u8::from_str_radix(&hex[p..p + 2], 16).unwrap())
            .collect();
        assert_eq!(bytes[0] ^ bytes[1], 2);
        assert_eq!(bytes[0] ^ bytes[2], key);
        let mut last_plain = key;
        let mut plain = Vec::new();
        for i in 3..bytes.len() {
            last_plain = bytes[i] ^ bytes[i - 2].wrapping_add(last_plain);
            plain.push(last_plain);
        }
        let ignored = usize::from((bytes[0] & 6) / 2);
        assert_eq!(
            &plain[ignored..ignored + 4],
            &(expected.len() as u32).to_le_bytes()
        );
        assert_eq!(&plain[ignored + 4..], expected);
    }
    drop(c);
    // The existing template serializer must accept this new unlocked project.
    let rebuilt = temp.0.join("rebuilt.bin");
    rebuild::replace(&output, "Main", &temp.0.join("modules/Main.bas"), &rebuilt).unwrap();
    assert_eq!(
        inspect(&rebuilt).unwrap().sources[0].text,
        p.sources[0].text
    );
    let additional = temp.0.join("Another.bas");
    fs::write(
        &additional,
        "Attribute VB_Name = \"Another\"\nOption Explicit\n",
    )
    .unwrap();
    let added = temp.0.join("added.bin");
    vba_core::structure::add(&rebuilt, "Another", &additional, &added).unwrap();
    assert_eq!(inspect(&added).unwrap().sources.len(), 3);
    let removed = temp.0.join("removed.bin");
    vba_core::structure::remove(&added, "Another", &removed).unwrap();
    assert_eq!(inspect(&removed).unwrap().sources.len(), 2);
    let before = fs::read(&output).unwrap();
    assert!(vba_core::create::build(&manifest, &output).is_err());
    assert_eq!(fs::read(&output).unwrap(), before);
}

#[test]
fn create_rejects_bad_manifest_and_sources() {
    let temp = Temp::new();
    let output = temp.0.join("new.bin");
    for invalid in [
        CREATE_MANIFEST.replace("12345678-9abc-4def-8123-456789abcdef", "not-a-guid"),
        CREATE_MANIFEST.replace(
            "12345678-9abc-4def-8123-456789abcdef",
            "00000000-0000-0000-0000-000000000000",
        ),
        CREATE_MANIFEST.replace("Options", "MAIN"),
        CREATE_MANIFEST.replace("Options", "NUL"),
        CREATE_MANIFEST.replace("class", "form"),
        CREATE_MANIFEST.replace("1251", "1252"), // Cyrillic cannot round-trip
        CREATE_MANIFEST.replace("schema_version = 1", "schema_version = 2"),
        format!("{CREATE_MANIFEST}file = '../secret.bas'\n"),
        format!(
            "{CREATE_MANIFEST}{}",
            CREATE_REFERENCE.replace("Example.tlb", "Example#bad.tlb")
        ),
    ] {
        let manifest = create_fixture(&temp, &invalid);
        assert!(
            vba_core::create::build(&manifest, &output).is_err(),
            "{invalid}"
        );
        assert!(!output.exists());
    }
    let manifest = create_fixture(&temp, CREATE_MANIFEST);
    assert!(vba_core::create::build(&manifest, &temp.0.join("bad.swp")).is_err());
    fs::write(
        temp.0.join("modules/Main.bas"),
        "Attribute VB_Name = \"Other\"\n",
    )
    .unwrap();
    assert!(vba_core::create::build(&manifest, &output).is_err());
    fs::remove_file(temp.0.join("modules/Main.bas")).unwrap();
    assert!(vba_core::create::build(&manifest, &output).is_err());
    assert!(!output.exists());
}

#[test]
fn create_without_references() {
    let temp = Temp::new();
    let manifest = create_fixture(&temp, CREATE_MANIFEST);
    let output = temp.0.join("raw.bin");
    vba_core::create::build(&manifest, &output).unwrap();
    assert_eq!(inspect(&output).unwrap().directory.references, 0);
}

#[cfg(unix)]
#[test]
fn create_rejects_source_symlink() {
    let temp = Temp::new();
    let manifest = create_fixture(&temp, CREATE_MANIFEST);
    let main = temp.0.join("modules/Main.bas");
    let external = temp.0.join("external.bas");
    fs::rename(&main, &external).unwrap();
    std::os::unix::fs::symlink(&external, &main).unwrap();
    let output = temp.0.join("raw.bin");
    assert!(vba_core::create::build(&manifest, &output).is_err());
    assert!(!output.exists());
}

#[test]
fn create_swp_with_empirical_apc_wrapper() {
    let temp = Temp::new();
    let manifest = create_fixture(&temp, CREATE_MANIFEST);
    let output = temp.0.join("new.swp");
    vba_core::create::build_swp(&manifest, &output).unwrap();
    let p = inspect(&output).unwrap();
    assert_eq!(p.storage, PathBuf::from("/apc/The VBA Project/VBA"));
    assert_eq!(p.sources.len(), 2);
    let c = cfb::open(&output).unwrap();
    assert_eq!(c.walk().filter(|e| e.is_stream()).count(), 7);
    drop(c);
    let rebuilt = temp.0.join("rebuilt.swp");
    rebuild::replace(&output, "Main", &temp.0.join("modules/Main.bas"), &rebuilt).unwrap();
    assert_eq!(inspect(&rebuilt).unwrap().sources.len(), 2);
    assert!(vba_core::create::build_swp(&manifest, &temp.0.join("wrong.bin")).is_err());
    assert!(vba_core::create::build_swp(&manifest, &output).is_err());
}

fn office_fixture(
    path: &std::path::Path,
    raw: &[u8],
    variant: &str,
    extra: Option<&str>,
    target: &str,
) {
    use zip::write::SimpleFileOptions;
    let (main, rels, vba, mime) = match variant {
        "xlsm" => (
            "xl/workbook.xml",
            "xl/_rels/workbook.xml.rels",
            "xl/vbaProject.bin",
            "application/vnd.ms-excel.sheet.macroEnabled.main+xml",
        ),
        "docm" => (
            "word/document.xml",
            "word/_rels/document.xml.rels",
            "word/vbaProject.bin",
            "application/vnd.ms-word.document.macroEnabled.main+xml",
        ),
        "pptm" => (
            "ppt/presentation.xml",
            "ppt/_rels/presentation.xml.rels",
            "ppt/vbaProject.bin",
            "application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml",
        ),
        _ => panic!("unsupported test variant"),
    };
    let types = format!(
        "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"bin\" ContentType=\"application/vnd.ms-office.vbaProject\"/><Override PartName=\"/{main}\" ContentType=\"{mime}\"/></Types>"
    );
    let root = format!(
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"r1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"{main}\"/></Relationships>"
    );
    let project = format!(
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"r2\" Type=\"http://schemas.microsoft.com/office/2006/relationships/vbaProject\" Target=\"{target}\"/></Relationships>"
    );
    let mut w = zip::ZipWriter::new(fs::File::create(path).unwrap());
    w.set_comment("Synthetic test package");
    for (name, data) in [
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", root.as_bytes()),
        (main, b"<synthetic/>"),
        (rels, project.as_bytes()),
        (vba, raw),
        ("docProps/test.xml", b"<unchanged/>"),
    ] {
        w.start_file(
            name,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        w.write_all(data).unwrap();
    }
    if let Some(extra) = extra {
        w.start_file(extra, SimpleFileOptions::default()).unwrap();
        w.write_all(b"synthetic extra").unwrap();
    }
    w.finish().unwrap();
}

#[test]
fn office_all_canonical_hosts_roundtrip() {
    use std::io::Read;
    let temp = Temp::new();
    let m = create_fixture(&temp, CREATE_MANIFEST);
    let raw = temp.0.join("raw.bin");
    vba_core::create::build(&m, &raw).unwrap();
    let raw = fs::read(raw).unwrap();
    let source = temp.0.join("Main.bas");
    fs::write(
        &source,
        "Attribute VB_Name = \"Main\"\nOption Explicit\n' Изменение\n",
    )
    .unwrap();
    for variant in ["xlsm", "docm", "pptm"] {
        let input = temp.0.join(format!("test.{variant}"));
        let output = temp.0.join(format!("new.{variant}"));
        let extracted = temp.0.join(format!("{variant}.bin"));
        office_fixture(&input, &raw, variant, None, "vbaProject.bin");
        let before = fs::read(&input).unwrap();
        assert_eq!(vba_core::office::inspect(&input).unwrap().sources.len(), 2);
        vba_core::office::extract(&input, &extracted).unwrap();
        assert_eq!(fs::read(&extracted).unwrap(), raw);
        let r = vba_core::office::replace(&input, "Main", &source, &output).unwrap();
        assert_eq!(r.changed, 1);
        assert!(
            vba_core::office::inspect(&output).unwrap().sources[0]
                .text
                .contains("Изменение")
        );
        let mut z = zip::ZipArchive::new(fs::File::open(&output).unwrap()).unwrap();
        let mut text = String::new();
        z.by_name("docProps/test.xml")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, "<unchanged/>");
        assert!(vba_core::office::replace(&input, "Main", &source, &output).is_err());
        assert_eq!(fs::read(&input).unwrap(), before);
    }
}

#[test]
fn office_rejects_signed_ambiguous_malformed_packages() {
    let temp = Temp::new();
    let m = create_fixture(&temp, CREATE_MANIFEST);
    let raw = temp.0.join("raw.bin");
    vba_core::create::build(&m, &raw).unwrap();
    let raw = fs::read(raw).unwrap();
    let input = temp.0.join("bad.xlsm");
    let output = temp.0.join("new.xlsm");
    for (extra, target) in [
        (Some("_xmlsignatures/sig1.xml"), "vbaProject.bin"),
        (Some("XL/VBAPROJECT.BIN"), "vbaProject.bin"),
        (Some("../bad"), "vbaProject.bin"),
        (None, "https://example.invalid/vbaProject.bin"),
        (None, "../vbaProject.bin"),
    ] {
        office_fixture(&input, &raw, "xlsm", extra, target);
        assert!(vba_core::office::inspect(&input).is_err());
        assert!(
            vba_core::office::replace(&input, "Main", &temp.0.join("modules/Main.bas"), &output)
                .is_err()
        );
        assert!(!output.exists());
    }
}

#[test]
fn registered_reference_add_remove_preserves_source() {
    let temp = Temp::new();
    let m = create_fixture(&temp, CREATE_MANIFEST);
    let raw = temp.0.join("raw.bin");
    vba_core::create::build(&m, &raw).unwrap();
    let spec = temp.0.join("reference.toml");
    fs::write(&spec, CREATE_REFERENCE.replace("[[references]]", "")).unwrap();
    let added = temp.0.join("added.bin");
    let removed = temp.0.join("removed.bin");
    assert_eq!(vba_core::references::add(&raw, &spec, &added).unwrap(), 1);
    let p = inspect(&added).unwrap();
    assert_eq!(p.directory.reference_info[0].kind, "registered");
    assert_eq!(
        p.directory.reference_info[0].name.as_deref(),
        Some("ExampleLibrary")
    );
    assert!(
        p.directory.reference_info[0]
            .libid
            .as_ref()
            .unwrap()
            .contains("#A.B#409#")
    );
    assert!(vba_core::references::add(&added, &spec, &removed).is_err());
    assert!(!removed.exists());
    assert!(vba_core::references::remove(&added, "unknown", &removed).is_err());
    assert_eq!(
        vba_core::references::remove(&added, "ExampleLibrary", &removed).unwrap(),
        0
    );
    assert_eq!(
        inspect(&removed).unwrap().sources[0].text,
        inspect(&raw).unwrap().sources[0].text
    );
}

#[test]
fn batch_validation_reports_each_file_and_skips_unrelated() {
    let temp = Temp::new();
    let m = create_fixture(&temp, CREATE_MANIFEST);
    let good = temp.0.join("b.swp");
    vba_core::create::build_swp(&m, &good).unwrap();
    fs::write(temp.0.join("a.bin"), b"bad").unwrap();
    fs::write(temp.0.join("ignored.txt"), b"ignored").unwrap();
    let report = vba_core::batch::validate(&temp.0).unwrap();
    assert_eq!(report.len(), 2);
    assert!(report[0].result.is_err());
    assert_eq!(report[1].result.as_ref().unwrap(), &2);
}

#[test]
fn create_swp_copy_forms_reference_and_import_pair() {
    let temp = Temp::new();
    let donor = temp.0.join("donor.swp");
    direct_form_fixture(&donor);
    add_forms_control_reference(&donor, 3, true);
    let pair = temp.0.join("pair");
    vba_core::vbeform::export(&donor, "Dialog", &pair).unwrap();
    let m = create_fixture(&temp, CREATE_MANIFEST);
    let initial = temp.0.join("initial.swp");
    vba_core::create::build_swp(&m, &initial).unwrap();
    let with_refs = temp.0.join("references.swp");
    assert_eq!(
        vba_core::references::copy(&initial, &donor, &with_refs).unwrap(),
        1
    );
    let p = inspect(&with_refs).unwrap();
    assert!(p.directory.has_forms_reference);
    assert_eq!(p.sources.len(), 2);
    let final_path = temp.0.join("with-form.swp");
    vba_core::vbeform::add(
        &with_refs,
        &pair.join("Dialog.frm"),
        &pair.join("Dialog.frx"),
        1251,
        &final_path,
    )
    .unwrap();
    assert_eq!(inspect(&final_path).unwrap().sources.len(), 3);
    assert!(vba_core::references::copy(&with_refs, &donor, &temp.0.join("invalid.swp")).is_err());
}

#[test]
fn batch_create_reports_partial_failure_without_overwriting() {
    let temp = Temp::new();
    let folder = temp.0.join("projects");
    fs::create_dir(&folder).unwrap();
    let a = folder.join("Alpha");
    let b = folder.join("Beta");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    for p in [&a, &b] {
        fs::create_dir(p.join("modules")).unwrap();
        fs::write(p.join("project.toml"), CREATE_MANIFEST).unwrap();
        fs::write(p.join("modules/Main.bas"), "Attribute VB_Name = \"Main\"\n").unwrap();
    }
    fs::write(a.join("modules/Options.cls"), class_text("Options")).unwrap();
    let output = temp.0.join("dist");
    let result = vba_core::batch::create_swp(&folder, &output).unwrap();
    assert_eq!(result.len(), 2);
    assert!(result[0].result.is_ok());
    assert!(result[1].result.is_err());
    assert!(output.join("Alpha.swp").is_file());
    assert!(!output.join("Beta.swp").exists());
    assert!(vba_core::batch::create_swp(&folder, &output).is_err());
}

#[test]
fn host_kit_creates_reviewable_sources_and_all_reports() {
    let temp = Temp::new();
    let output = temp.0.join("kit");
    let sha = vba_core::hostkit::create_kit(&output).unwrap();
    let artifact = output.join("BuilderProbe.swp");
    let p = inspect(&artifact).unwrap();
    assert_eq!(p.sources.len(), 2);
    assert_eq!(p.sources[0].name, "MainModule");
    assert!(p.sources[0].text.contains("MsgBox"));
    assert!(p.sources[1].text.contains("Value = 42"));
    assert_eq!(fs::read_dir(output.join("reports")).unwrap().count(), 8);
    let summary =
        vba_core::hostkit::check_report(&output.join("reports/solidworks-basic.toml"), &artifact)
            .unwrap();
    assert!(summary.hash_matches);
    assert_eq!(summary.not_run, 8);
    assert!(!summary.all_reported_pass());
    assert!(!summary.metadata_complete);
    assert_eq!(sha.len(), 64);
    assert!(
        vba_core::hostkit::check_report(&output.join("reports/excel-basic.toml"), &artifact)
            .is_err()
    );
    let before = fs::read(&artifact).unwrap();
    assert!(vba_core::hostkit::create_kit(&output).is_err());
    assert_eq!(fs::read(&artifact).unwrap(), before);
}

#[test]
fn differential_probe_checks_controls_and_manual_hash_bound_evidence() {
    use vba_core::{diagnostics, rebuild_probe};
    let temp = Temp::new();
    let input = temp.0.join("original.swp");
    fixture(&input, 0, false);
    let original = fs::read(&input).unwrap();
    let output = temp.0.join("probe");
    rebuild_probe::make(&input, &output).unwrap();
    assert_eq!(
        fs::read(output.join("01-exact-copy.swp")).unwrap(),
        original
    );
    let a = diagnostics::inspect(&input).unwrap();
    let b = diagnostics::inspect(&output.join("02-identical-streams.swp")).unwrap();
    assert!(a.compare(&b).logical_equal);
    let reset = output.join("03-reset-caches.swp");
    assert!(
        a.compare(&diagnostics::inspect(&reset).unwrap())
            .modules_equal
    );
    assert!(
        inspect(&reset)
            .unwrap()
            .directory
            .modules
            .iter()
            .all(|m| m.offset == 0)
    );
    let changed = output.join("04-comment-edit.swp");
    let source = inspect(&changed).unwrap();
    assert!(
        source.sources[0]
            .text
            .contains("differential test (comment only)")
    );
    assert_eq!(fs::read(&input).unwrap(), original);
    assert!(rebuild_probe::make(&input, &output).is_err());
    let report = output.join("probe.toml");
    let initial = fs::read_to_string(&report).unwrap();
    let r = rebuild_probe::check(&output).unwrap();
    assert!(!r.all_open_and_compile_pass);
    assert_eq!(r.open_pass, 0);
    let mut value: toml::Value = toml::from_str(&initial).unwrap();
    value["host_version"] = "Synthetic host".into();
    let cases = value["cases"].as_array_mut().unwrap();
    for case in cases.iter_mut().take(2) {
        case["open"] = "pass".into();
        case["compile"] = "pass".into();
        case["evidence"] = "Synthetic test".into();
    }
    cases[2]["open"] = "fail".into();
    cases[2]["evidence"] = "Synthetic failure".into();
    fs::write(&report, toml::to_string_pretty(&value).unwrap()).unwrap();
    let r = rebuild_probe::check(&output).unwrap();
    assert_eq!(r.first_open_failure, Some("03-reset-caches.swp"));
    assert_eq!(r.open_pass, 2);
    assert!(!r.all_open_and_compile_pass);
    let cases = value["cases"].as_array_mut().unwrap();
    cases[2]["compile"] = "pass".into();
    fs::write(&report, toml::to_string_pretty(&value).unwrap()).unwrap();
    assert!(rebuild_probe::check(&output).is_err());
    let cases = value["cases"].as_array_mut().unwrap();
    for case in cases.iter_mut() {
        case["open"] = "pass".into();
        case["compile"] = "pass".into();
        case["evidence"] = "Synthetic test".into();
    }
    fs::write(&report, toml::to_string_pretty(&value).unwrap()).unwrap();
    assert!(
        rebuild_probe::check(&output)
            .unwrap()
            .all_open_and_compile_pass
    );
    fs::write(&changed, b"tampered").unwrap();
    assert!(rebuild_probe::check(&output).is_err());
    let locked = temp.0.join("locked.swp");
    fixture(&locked, 4, false);
    let rejected = temp.0.join("rejected");
    assert!(rebuild_probe::make(&locked, &rejected).is_err());
    assert!(!rejected.exists());
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn windows_reference_audit_reads_registry_without_writing() {
    let temp = Temp::new();
    let manifest = create_fixture(&temp, &format!("{CREATE_MANIFEST}{CREATE_REFERENCE}"));
    let file = temp.0.join("synthetic.bin");
    vba_core::create::build(&manifest, &file).unwrap();
    let before = fs::read(&file).unwrap();
    let audit = vba_core::reference_audit::audit(&file).unwrap();
    assert_eq!(audit.entries.len(), 1);
    // Deliberately synthetic GUID: the CI host is not expected to register it.
    assert_eq!(
        audit.entries[0].registration,
        vba_core::reference_audit::Registration::Missing
    );
    assert!(!audit.all_exact());
    assert_eq!(fs::read(&file).unwrap(), before);
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
#[test]
fn registry_audit_refuses_unsupported_platform() {
    assert!(vba_core::reference_audit::audit(std::path::Path::new("not-read.bin")).is_err());
}

#[test]
fn parallel_test_directories_are_unique() {
    let folders: Vec<_> = (0..32)
        .map(|_| std::thread::spawn(Temp::new))
        .collect::<Vec<_>>()
        .into_iter()
        .map(|t| t.join().unwrap())
        .collect();
    let paths: std::collections::BTreeSet<_> = folders.iter().map(|f| f.0.clone()).collect();
    assert_eq!(paths.len(), folders.len());
}

#[test]
fn diagnostics_and_logical_reproducibility() {
    use vba_core::diagnostics;
    let temp = Temp::new();
    let manifest = create_fixture(&temp, &format!("{CREATE_MANIFEST}{CREATE_REFERENCE}"));
    for swp in [false, true] {
        let r = diagnostics::verify_build(&manifest, swp).unwrap();
        assert!(r.logical_equal && r.modules_equal && r.references_equal && r.inventory_equal);
    }
    let input = temp.0.join("diagnostic.bin");
    vba_core::create::build(&manifest, &input).unwrap();
    let original = fs::read(&input).unwrap();
    let report = temp.0.join("report.toml");
    let a = diagnostics::write_report(&input, &report).unwrap();
    let txt = fs::read_to_string(&report).unwrap();
    assert!(txt.contains("artifact_sha256") && txt.contains("record_sha256"));
    assert!(!txt.contains("Привет") && !txt.contains("Synthetic"));
    assert!(diagnostics::write_report(&input, &report).is_err());
    assert_eq!(fs::read(&input).unwrap(), original);
    assert_eq!(diagnostics::inspect(&input).unwrap(), a);
    let source = temp.0.join("modules/Main.bas");
    fs::write(
        source,
        "Attribute VB_Name = \"Main\"\nOption Explicit\n' modified\n",
    )
    .unwrap();
    let changed = temp.0.join("changed.bin");
    vba_core::create::build(&manifest, &changed).unwrap();
    let r = a.compare(&diagnostics::inspect(&changed).unwrap());
    assert!(!r.logical_equal && !r.modules_equal && !r.inventory_equal && r.references_equal);
    assert!(!r.artifact_equal);
}

#[test]
fn diagnostics_distinguish_office_package_from_embedded_project() {
    let temp = Temp::new();
    let m = create_fixture(&temp, CREATE_MANIFEST);
    let raw = temp.0.join("raw.bin");
    vba_core::create::build(&m, &raw).unwrap();
    let raw_bytes = fs::read(&raw).unwrap();
    for ext in ["xlsm", "docm", "pptm"] {
        let a = temp.0.join(format!("a.{ext}"));
        let b = temp.0.join(format!("b.{ext}"));
        office_fixture(&a, &raw_bytes, ext, None, "vbaProject.bin");
        office_fixture(
            &b,
            &raw_bytes,
            ext,
            Some("docProps/extra.xml"),
            "vbaProject.bin",
        );
        let p = vba_core::diagnostics::inspect(&a).unwrap();
        let q = vba_core::diagnostics::inspect(&b).unwrap();
        let r = p.compare(&q);
        assert!(r.logical_equal && r.project_bytes_equal && !r.artifact_equal);
        assert_eq!(
            p.project_sha256,
            vba_core::diagnostics::inspect(&raw).unwrap().project_sha256
        );
    }
}

#[test]
fn preview_native_pair_matches_project_and_keeps_bytes() {
    use vba_core::vbeform;
    let temp = Temp::new();
    let input = temp.0.join("preview.swp");
    direct_form_fixture(&input);
    // Original synthetic MS-OFORMS records: one CommandButton at a known position.
    let mut object = vec![0, 2, 20, 0];
    object.extend(0x28u32.to_le_bytes()); // caption + size
    object.extend(0x80000003u32.to_le_bytes());
    object.extend(b"Run\0");
    object.extend(1200u32.to_le_bytes());
    object.extend(500u32.to_le_bytes());
    let mut site = vec![0, 0, 28, 0];
    site.extend(0x1a1u32.to_le_bytes()); // name, stream length, class, position
    site.extend(0x80000003u32.to_le_bytes());
    site.extend((object.len() as u32).to_le_bytes());
    site.extend(17u16.to_le_bytes());
    site.extend([0, 0]);
    site.extend(b"Run\0");
    site.extend(100u32.to_le_bytes());
    site.extend(200u32.to_le_bytes());
    let mut f = vec![0, 4, 12, 0];
    f.extend(0x08000040u32.to_le_bytes());
    f.extend(0x8004u32.to_le_bytes());
    f.extend(32000u32.to_le_bytes());
    f.extend(1u32.to_le_bytes());
    f.extend(((4 + site.len()) as u32).to_le_bytes());
    f.extend([0, 1, 0, 0]);
    f.extend(site);
    {
        let mut c = cfb::open_rw(&input).unwrap();
        for (name, data) in [("/apc/Dialog/f", f), ("/apc/Dialog/o", object)] {
            let mut s = c.open_stream(name).unwrap();
            s.set_len(0).unwrap();
            s.write_all(&data).unwrap();
        }
        c.flush().unwrap();
    }
    let before = fs::read(&input).unwrap();
    let p = vbeform::preview_project(&input, "Dialog").unwrap();
    assert_eq!(p.controls[0].caption.as_deref(), Some("Run"));
    assert_eq!(p.controls[0].size, Some([1200, 500]));
    let dir = temp.0.join("pair");
    vbeform::export(&input, "Dialog", &dir).unwrap();
    let frm = dir.join("Dialog.frm");
    let frx = dir.join("Dialog.frx");
    let pair_before = (fs::read(&frm).unwrap(), fs::read(&frx).unwrap());
    assert_eq!(vbeform::preview_pair(&frm, &frx, 1251).unwrap(), p);
    let edit = vba_core::form_preview::GeometryEdit {
        index: 0,
        position: [400, 500],
        size: [1700, 700],
    };
    let mut expected = p.clone();
    expected.controls[0].position = Some(edit.position);
    expected.controls[0].size = Some(edit.size);
    for (name, session) in [
        (
            "edited-pair",
            vbeform::LayoutSession::from_pair(&frm, &frx, 1251).unwrap(),
        ),
        (
            "edited-project",
            vbeform::LayoutSession::from_project(&input, "Dialog").unwrap(),
        ),
    ] {
        let out = temp.0.join(name);
        assert_eq!(session.preview(), &p);
        assert!(session.save(&[], &out).is_err());
        assert!(!out.exists());
        session.save(std::slice::from_ref(&edit), &out).unwrap();
        assert_eq!(fs::read(out.join("Dialog.frm")).unwrap(), pair_before.0);
        assert_eq!(
            vbeform::preview_pair(&out.join("Dialog.frm"), &out.join("Dialog.frx"), 1251).unwrap(),
            expected
        );
        let saved = fs::read(out.join("Dialog.frx")).unwrap();
        assert!(session.save(std::slice::from_ref(&edit), &out).is_err());
        assert_eq!(fs::read(out.join("Dialog.frx")).unwrap(), saved);
    }

    assert_eq!(fs::read(&input).unwrap(), before);
    assert_eq!(
        (fs::read(&frm).unwrap(), fs::read(&frx).unwrap()),
        pair_before
    );
}

#[test]
fn toolbox_writes_new_native_pair_and_preserves_input() {
    use vba_core::{
        form_preview::{StructureEdit, ToolboxControl},
        vbeform,
    };
    let temp = Temp::new();
    let input = temp.0.join("flat.swp");
    direct_form_fixture(&input);
    {
        let mut c = cfb::open_rw(&input).unwrap();
        // Remove synthetic nested resources for a strictly flat form.
        c.remove_storage_all("/apc/Dialog/i01").unwrap();
        c.remove_storage_all("/apc/Dialog/empty").unwrap();
        let mut f = vec![0, 4, 16, 0];
        f.extend(0x08000048u32.to_le_bytes());
        f.extend(9u32.to_le_bytes());
        f.extend(0x8004u32.to_le_bytes());
        f.extend(32000u32.to_le_bytes());
        f.extend([0; 8]); // empty site array
        for (path, data) in [("/apc/Dialog/f", f), ("/apc/Dialog/o", Vec::new())] {
            let mut s = c.open_stream(path).unwrap();
            s.set_len(0).unwrap();
            s.write_all(&data).unwrap();
        }
        c.flush().unwrap();
    }
    let original = fs::read(&input).unwrap();
    let session = vbeform::LayoutSession::from_project(&input, "Dialog").unwrap();
    assert!(session.structure_supported());
    let first = temp.0.join("first");
    let edit = StructureEdit::Add {
        kind: ToolboxControl::CommandButton,
        name: "CommandButton1".into(),
        position: [200, 200],
        size: [1600, 500],
    };
    session.save_structure(&edit, &first).unwrap();
    let frm = first.join("Dialog.frm");
    let frx = first.join("Dialog.frx");
    let before = (fs::read(&frm).unwrap(), fs::read(&frx).unwrap());
    assert!(session.save_structure(&edit, &first).is_err());
    let next = vbeform::LayoutSession::from_pair(&frm, &frx, 1251).unwrap();
    assert!(next.structure_supported());
    assert_eq!(next.preview().controls[0].name, "CommandButton1");
    use vba_core::form_preview::TextProperty;
    assert_eq!(next.text_property(0), Some(TextProperty::Caption));
    let caption_out = temp.0.join("caption");
    next.save_text(0, TextProperty::Caption, "Проверка", &caption_out)
        .unwrap();
    let caption_frm = caption_out.join("Dialog.frm");
    let caption_frx = caption_out.join("Dialog.frx");
    assert_eq!(fs::read(&caption_frm).unwrap(), before.0);
    let modified = fs::read(&caption_frx).unwrap();
    assert!(
        next.save_text(0, TextProperty::Caption, "Другой текст", &caption_out)
            .is_err()
    );
    assert_eq!(fs::read(&caption_frx).unwrap(), modified);
    let read = vbeform::LayoutSession::from_pair(&caption_frm, &caption_frx, 1251).unwrap();
    assert_eq!(
        read.preview().controls[0].caption.as_deref(),
        Some("Проверка")
    );
    assert_eq!(read.preview().controls[0].name, "CommandButton1");
    assert_eq!(
        read.preview().controls[0].size,
        next.preview().controls[0].size
    );
    let mut style = read.style(0).unwrap().clone();
    style.fore_color = Some(0x00775533);
    style.back_color = Some(0x00ffffff);
    let font = style.font.as_mut().unwrap();
    font.name = "Segoe UI".into();
    font.height_twips = 180;
    font.effects = 2;
    let appearance_out = temp.0.join("appearance");
    read.save_style(0, &style, &appearance_out).unwrap();
    assert_eq!(
        fs::read(appearance_out.join("Dialog.frm")).unwrap(),
        before.0
    );
    let new_frx = appearance_out.join("Dialog.frx");
    let bytes = fs::read(&new_frx).unwrap();
    let styled =
        vbeform::LayoutSession::from_pair(&appearance_out.join("Dialog.frm"), &new_frx, 1251)
            .unwrap();
    assert_eq!(styled.style(0), Some(&style));
    assert_eq!(styled.preview(), read.preview());
    assert!(read.save_style(0, &style, &appearance_out).is_err());
    assert_eq!(fs::read(&new_frx).unwrap(), bytes);
    assert_eq!(fs::read(&caption_frx).unwrap(), modified);
    let no_output = temp.0.join("bad-property");
    assert!(
        next.save_text(0, TextProperty::Value, "x", &no_output)
            .is_err()
    );
    assert!(!no_output.exists());
    let second = temp.0.join("second");
    next.save_structure(&StructureEdit::Remove { index: 0 }, &second)
        .unwrap();
    assert!(
        vbeform::preview_pair(&second.join("Dialog.frm"), &second.join("Dialog.frx"), 1251)
            .unwrap()
            .controls
            .is_empty()
    );
    assert_eq!(fs::read(second.join("Dialog.frm")).unwrap(), before.0);
    assert_eq!((fs::read(&frm).unwrap(), fs::read(&frx).unwrap()), before);
    assert_eq!(fs::read(&input).unwrap(), original);
    // A code reference prevents removal (including a handler name).
    let text = fs::read_to_string(&frm).unwrap();
    fs::write(
        &frm,
        format!("{text}\r\nPrivate Sub CommandButton1_Click()\r\nEnd Sub\r\n"),
    )
    .unwrap();
    let referenced = vbeform::LayoutSession::from_pair(&frm, &frx, 1251).unwrap();
    let blocked = temp.0.join("blocked");
    assert!(
        referenced
            .save_structure(&StructureEdit::Remove { index: 0 }, &blocked)
            .is_err()
    );
    assert!(!blocked.exists());
}

#[test]
fn blank_form_and_combined_staging_write_once() {
    use vba_core::{
        form_preview::{GeometryEdit, StructureEdit, TextProperty, ToolboxControl},
        vbeform::LayoutSession,
    };
    let temp = Temp::new();
    let out = temp.0.join("new");
    let empty = LayoutSession::blank("UserForm1", "Проверка", [6000, 4000], false, 1251).unwrap();
    assert!(empty.structure_supported());
    assert_eq!(empty.preview().client_twips, [6000, 4000]);
    assert_eq!(empty.preview().caption, "Проверка");
    assert!(empty.preview().controls.is_empty());
    assert!(LayoutSession::blank("bad/name", "Form", [6000, 4000], false, 1251).is_err());
    assert!(LayoutSession::blank("Form", "bad\"title", [6000, 4000], false, 1251).is_err());
    assert!(LayoutSession::blank("Form", "Form", [0, 4000], false, 1251).is_err());
    let a = empty
        .stage_structure(&StructureEdit::Add {
            kind: ToolboxControl::Label,
            name: "Label1".into(),
            position: [200, 200],
            size: [1200, 500],
        })
        .unwrap();
    let b = a
        .stage_structure(&StructureEdit::Add {
            kind: ToolboxControl::ComboBox,
            name: "ComboBox1".into(),
            position: [300, 900],
            size: [1600, 500],
        })
        .unwrap();
    let c = b
        .stage_text(0, TextProperty::Caption, "Выберите тип")
        .unwrap();
    let mut style = c.style(1).unwrap().clone();
    style.list_width = Some(6350);
    style.fore_color = Some(0x00010203);
    style.tab_index = 0;
    style.font.as_mut().unwrap().name = "Segoe UI".into();
    style.font.as_mut().unwrap().height_twips = 180;
    let d = c.stage_style(1, &style).unwrap();
    let e = d
        .stage_geometry(&[GeometryEdit {
            index: 1,
            position: [350, 950],
            size: [6350, 500],
        }])
        .unwrap();
    assert!(!out.exists());
    assert!(e.stage_text(1, TextProperty::Caption, "invalid").is_err());
    assert!(empty.preview().controls.is_empty());
    assert_eq!(a.preview().controls.len(), 1);
    assert_eq!(b.preview().controls[0].caption.as_deref(), Some("Label1"));
    assert_eq!(
        e.preview().controls[0].caption.as_deref(),
        Some("Выберите тип")
    );
    e.write_new(&out).unwrap();
    let frm = out.join("UserForm1.frm");
    let frx = out.join("UserForm1.frx");
    let saved = LayoutSession::from_pair(&frm, &frx, 1251).unwrap();
    assert_eq!(saved.preview(), e.preview());
    assert_eq!(saved.style(1), Some(&style));
    assert_eq!(saved.style(0).unwrap().tab_index, 1);
    let bytes = fs::read(&frx).unwrap();
    assert!(e.write_new(&out).is_err());
    assert_eq!(fs::read(&frx).unwrap(), bytes);
    let code = std::fs::read(&frm).unwrap();
    assert!(
        code.windows(b"ShowModal = 0".len())
            .any(|x| x == b"ShowModal = 0")
    );
    assert!(
        code.windows(b"Option Explicit".len())
            .any(|x| x == b"Option Explicit")
    );
}

#[test]
fn toolbox_new_morph_controls_survive_frm_frx_reopen() {
    use vba_core::{
        form_preview::{StructureEdit, TextProperty, ToolboxControl},
        vbeform::LayoutSession,
    };
    let temp = Temp::new();
    let mut form = LayoutSession::blank("UserForm1", "Toolbox", [6000, 4000], false, 1251).unwrap();
    let original_code = form.code_body().unwrap();
    for (index, kind) in [
        ToolboxControl::ListBox,
        ToolboxControl::OptionButton,
        ToolboxControl::ToggleButton,
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("{}1", kind.name());
        form = form
            .stage_structure(&StructureEdit::Add {
                kind,
                name,
                position: [200, 200 + index as i32 * 1000],
                size: [2200, 500],
            })
            .unwrap();
        assert_eq!(form.preview().controls[index].kind(), kind.name());
        if kind != ToolboxControl::ListBox {
            form = form
                .stage_text(index, TextProperty::Caption, "Проверка")
                .unwrap();
        }
    }
    let out = temp.0.join("toolbox");
    form.write_new(&out).unwrap();
    let reopened =
        LayoutSession::from_pair(&out.join("UserForm1.frm"), &out.join("UserForm1.frx"), 1251)
            .unwrap();
    assert_eq!(reopened.preview(), form.preview());
    assert_eq!(reopened.code_body().unwrap(), original_code);
    assert_eq!(reopened.preview().controls.len(), 3);
    assert_eq!(
        reopened.preview().controls[1].caption.as_deref(),
        Some("Проверка")
    );
    assert_eq!(
        reopened.preview().controls[2].caption.as_deref(),
        Some("Проверка")
    );
    let removed = reopened
        .stage_structure(&StructureEdit::Remove { index: 1 })
        .unwrap();
    assert_eq!(removed.preview().controls.len(), 2);
    assert_eq!(removed.preview().controls[1].kind(), "ToggleButton");
    assert_eq!(reopened.preview().controls.len(), 3);
}

#[test]
fn toolbox_size_only_controls_survive_frm_frx_reopen_and_geometry() {
    use vba_core::{
        form_preview::{GeometryEdit, StructureEdit, ToolboxControl},
        vbeform::LayoutSession,
    };
    let temp = Temp::new();
    let mut form = LayoutSession::blank("UserForm1", "Toolbox", [6000, 4000], false, 1251).unwrap();
    for (index, kind) in [
        ToolboxControl::Image,
        ToolboxControl::SpinButton,
        ToolboxControl::ScrollBar,
    ]
    .into_iter()
    .enumerate()
    {
        form = form
            .stage_structure(&StructureEdit::Add {
                kind,
                name: format!("{}1", kind.name()),
                position: [200 + index as i32 * 900, 200],
                size: [600, 1500],
            })
            .unwrap();
        assert_eq!(form.preview().controls[index].kind(), kind.name());
        assert!(form.style(index).is_none());
        assert!(form.text_property(index).is_none());
    }
    let changed = form
        .stage_geometry(&[GeometryEdit {
            index: 0,
            position: [300, 400],
            size: [1800, 1200],
        }])
        .unwrap();
    assert_eq!(changed.preview().controls[0].size, Some([1800, 1200]));
    assert_eq!(form.preview().controls[0].size, Some([600, 1500]));
    let out = temp.0.join("toolbox");
    changed.write_new(&out).unwrap();
    let reopened =
        LayoutSession::from_pair(&out.join("UserForm1.frm"), &out.join("UserForm1.frx"), 1251)
            .unwrap();
    assert_eq!(reopened.preview(), changed.preview());
    assert_eq!(reopened.code_body().unwrap(), form.code_body().unwrap());
    assert_eq!(reopened.preview().controls.len(), 3);
    let removed = reopened
        .stage_structure(&StructureEdit::Remove { index: 1 })
        .unwrap();
    assert_eq!(removed.preview().controls[1].kind(), "ScrollBar");
}

#[test]
fn toolbox_tabstrip_reopens_with_real_tab_labels() {
    use vba_core::{
        form_preview::{GeometryEdit, StructureEdit, ToolboxControl},
        vbeform::LayoutSession,
    };
    let temp = Temp::new();
    let form = LayoutSession::blank("UserForm1", "Tabs", [6000, 4000], false, 1251).unwrap();
    let added = form
        .stage_structure(&StructureEdit::Add {
            kind: ToolboxControl::TabStrip,
            name: "TabStrip1".into(),
            position: [200, 300],
            size: [3200, 1800],
        })
        .unwrap();
    assert_eq!(added.tab_labels(0).unwrap(), ["Tab1", "Tab2"]);
    let changed = added
        .stage_geometry(&[GeometryEdit {
            index: 0,
            position: [400, 500],
            size: [3600, 2000],
        }])
        .unwrap();
    let out = temp.0.join("tabs");
    changed.write_new(&out).unwrap();
    let reopened =
        LayoutSession::from_pair(&out.join("UserForm1.frm"), &out.join("UserForm1.frx"), 1251)
            .unwrap();
    assert_eq!(reopened.preview(), changed.preview());
    assert_eq!(reopened.tab_labels(0).unwrap(), ["Tab1", "Tab2"]);
    assert_eq!(reopened.code_body().unwrap(), form.code_body().unwrap());
}

#[test]
fn toolbox_frame_and_multipage_persist_empty_container_resources() {
    use vba_core::{
        form_preview::{StructureEdit, ToolboxControl},
        vbeform::LayoutSession,
    };
    let temp = Temp::new();
    let form = LayoutSession::blank("UserForm1", "Containers", [6000, 4000], false, 1251).unwrap();
    let mut session = form;
    for (kind, name) in [
        (ToolboxControl::Frame, "Frame1"),
        (ToolboxControl::MultiPage, "MultiPage1"),
        (ToolboxControl::Label, "Label1"),
    ] {
        session = session
            .stage_structure(&StructureEdit::Add {
                kind,
                name: name.into(),
                position: [200, 200],
                size: [3200, 2400],
            })
            .unwrap();
        assert!(session.structure_supported());
    }
    let frame = session.container(0).unwrap();
    assert_eq!(frame.caption.as_deref(), Some("Frame1"));
    assert_eq!(frame.size, [3200, 2400]);
    assert!(frame.children.is_empty());
    let pages = session.container(1).unwrap();
    assert_eq!(pages.page_labels, ["Page1", "Page2"]);
    assert_eq!(pages.children.len(), 2);
    assert!(
        pages
            .children
            .iter()
            .all(|p| p.container.as_ref().unwrap().children.is_empty())
    );
    assert!(
        session
            .stage_structure(&StructureEdit::Remove { index: 0 })
            .is_err()
    );
    let out = temp.0.join("containers");
    session.write_new(&out).unwrap();
    let reopened =
        LayoutSession::from_pair(&out.join("UserForm1.frm"), &out.join("UserForm1.frx"), 1251)
            .unwrap();
    assert_eq!(reopened.preview(), session.preview());
    assert_eq!(
        reopened.container(1).unwrap().page_labels,
        pages.page_labels
    );
    assert!(reopened.structure_supported());
}

#[test]
fn duplicate_leaf_preserves_style_caption_and_global_names_after_reopen() {
    use vba_core::{
        form_preview::{StructureEdit, TextProperty, ToolboxControl},
        vbeform::{ContainerTarget, LayoutSession, NestedEdit},
    };
    let temp = Temp::new();
    let add = |kind, name: &str| StructureEdit::Add {
        kind,
        name: name.into(),
        position: [100, 100],
        size: [3200, 2400],
    };
    let session = LayoutSession::blank("Demo", "Demo", [6000, 4000], false, 1251)
        .unwrap()
        .stage_structure(&add(ToolboxControl::Frame, "Frame1"))
        .unwrap()
        .stage_structure(&add(ToolboxControl::Label, "Label1"))
        .unwrap()
        .stage_text(1, TextProperty::Caption, "Профиль")
        .unwrap();
    let mut style = session.style(1).unwrap().clone();
    style.fore_color = Some(0x224466);
    let session = session.stage_style(1, &style).unwrap();
    let duplicate = |index, name: &str| StructureEdit::Duplicate {
        index,
        name: name.into(),
        position: [300, 300],
    };
    let root = session.stage_structure(&duplicate(1, "Label2")).unwrap();
    assert_eq!(
        root.preview().controls[2].caption.as_deref(),
        Some("Профиль")
    );
    let mut expected = style.clone();
    expected.tab_index = 2;
    assert_eq!(root.style(2), Some(&expected));
    assert_eq!(session.preview().controls.len(), 2);
    assert!(root.stage_structure(&duplicate(0, "Frame2")).is_err());
    let target = ContainerTarget {
        root: 0,
        page: None,
    };
    let root = root
        .stage_nested(
            target,
            &NestedEdit::Structure(add(ToolboxControl::Label, "Label3")),
        )
        .unwrap();
    assert!(
        root.stage_nested(target, &NestedEdit::Structure(duplicate(0, "Label2")))
            .is_err()
    );
    let root = root
        .stage_nested(target, &NestedEdit::Structure(duplicate(0, "Label4")))
        .unwrap();
    assert_eq!(root.nested_surface(target).unwrap().children.len(), 2);
    assert_eq!(
        root.nested_surface(target).unwrap().children[1]
            .control
            .name,
        "Label4"
    );
    let root = root
        .stage_tab_order(&[2, 0, 1])
        .unwrap()
        .stage_nested(target, &NestedEdit::TabOrder(vec![1, 0]))
        .unwrap();
    assert_eq!(root.tab_order(), &[2, 0, 1]);
    assert_eq!(root.nested_surface(target).unwrap().tab_order, [1, 0]);
    let out = temp.0.join("duplicate");
    root.write_new(&out).unwrap();
    let reopened =
        LayoutSession::from_pair(&out.join("Demo.frm"), &out.join("Demo.frx"), 1251).unwrap();
    assert_eq!(root.preview(), reopened.preview());
    assert_eq!(root.tab_order(), reopened.tab_order());
    assert_eq!(root.nested_surface(target), reopened.nested_surface(target));
    assert_eq!(root.code_body().unwrap(), reopened.code_body().unwrap());
}

#[test]
fn clipboard_transfers_leaf_between_forms_and_generated_surfaces() {
    use vba_core::{
        form_preview::{StructureEdit, TextProperty, ToolboxControl},
        vbeform::{ContainerTarget, LayoutSession, NestedEdit},
    };
    let temp = Temp::new();
    let add = |kind, name: &str| StructureEdit::Add {
        kind,
        name: name.into(),
        position: [100, 100],
        size: [2200, 1300],
    };
    let source = LayoutSession::blank("SourceForm", "Source", [6000, 4000], false, 1251)
        .unwrap()
        .stage_structure(&add(ToolboxControl::Label, "Label1"))
        .unwrap()
        .stage_text(0, TextProperty::Caption, "Профиль")
        .unwrap();
    let mut style = source.style(0).unwrap().clone();
    style.fore_color = Some(0x224466);
    let source = source.stage_style(0, &style).unwrap();
    let clipboard = source.copy_control(None, 0).unwrap();
    assert_eq!(clipboard.kind(), ToolboxControl::Label);
    assert_eq!(clipboard.position(), [100, 100]);
    assert_eq!(clipboard.size(), [2200, 1300]);
    assert!(source.copy_control(None, 99).is_err());
    let dest = LayoutSession::blank("DestForm", "Destination", [6000, 4000], false, 1251)
        .unwrap()
        .stage_structure(&add(ToolboxControl::MultiPage, "MultiPage1"))
        .unwrap();
    assert!(dest.copy_control(None, 0).is_err());
    let target = ContainerTarget {
        root: 0,
        page: Some(1),
    };
    let paste = |name: &str| StructureEdit::Paste {
        clipboard: clipboard.clone(),
        name: name.into(),
        position: [300, 400],
    };
    let dest = dest
        .stage_nested(target, &NestedEdit::Structure(paste("Label1")))
        .unwrap();
    assert!(dest.stage_structure(&paste("Label1")).is_err());
    let child = &dest.nested_surface(target).unwrap().children[0];
    assert_eq!(child.control.caption.as_deref(), Some("Профиль"));
    assert_eq!(child.control.position, Some([300, 400]));
    assert_eq!(child.style.as_ref(), Some(&style));
    let copied_child = dest.copy_control(Some(target), 0).unwrap();
    let dest = dest
        .stage_structure(&StructureEdit::Paste {
            clipboard: copied_child,
            name: "Label2".into(),
            position: [500, 600],
        })
        .unwrap();
    assert_eq!(
        dest.preview().controls[1].caption.as_deref(),
        Some("Профиль")
    );
    style.tab_index = 1;
    assert_eq!(dest.style(1), Some(&style));
    assert_eq!(source.preview().controls.len(), 1);
    assert_eq!(source.preview().controls[0].position, Some([100, 100]));
    let out = temp.0.join("clipboard");
    dest.write_new(&out).unwrap();
    let reopened =
        LayoutSession::from_pair(&out.join("DestForm.frm"), &out.join("DestForm.frx"), 1251)
            .unwrap();
    assert_eq!(dest.preview(), reopened.preview());
    assert_eq!(dest.nested_surface(target), reopened.nested_surface(target));
    assert_eq!(dest.code_body().unwrap(), reopened.code_body().unwrap());
}

#[test]
fn toolbox_nested_leaf_edits_are_isolated_and_survive_reopening() {
    use vba_core::{
        form_preview::{GeometryEdit, StructureEdit, TextProperty, ToolboxControl},
        vbeform::{ContainerTarget, LayoutSession, NestedEdit},
    };
    let temp = Temp::new();
    let mut session =
        LayoutSession::blank("UserForm1", "Containers", [6000, 4000], false, 1251).unwrap();
    let add = |kind, name: &str| StructureEdit::Add {
        kind,
        name: name.into(),
        position: [200, 200],
        size: [3200, 2400],
    };
    session = session
        .stage_structure(&add(ToolboxControl::Frame, "Frame1"))
        .unwrap()
        .stage_structure(&add(ToolboxControl::MultiPage, "MultiPage1"))
        .unwrap();
    let frame = ContainerTarget {
        root: 0,
        page: None,
    };
    let page1 = ContainerTarget {
        root: 1,
        page: Some(0),
    };
    let page2 = ContainerTarget {
        root: 1,
        page: Some(1),
    };
    let label = NestedEdit::Structure(add(ToolboxControl::Label, "Label1"));
    let button = NestedEdit::Structure(add(ToolboxControl::CommandButton, "CommandButton1"));
    session = session
        .stage_nested(frame, &label)
        .unwrap()
        .stage_nested(page2, &button)
        .unwrap();
    assert!(session.structure_supported());
    assert!(session.stage_nested(page1, &label).is_err());
    assert!(
        session
            .stage_structure(&add(ToolboxControl::Label, "Label1"))
            .is_err()
    );
    assert!(
        session
            .stage_nested(
                page1,
                &NestedEdit::Structure(add(ToolboxControl::Frame, "Frame2"))
            )
            .is_err()
    );
    assert!(
        session
            .stage_nested(
                ContainerTarget {
                    root: 1,
                    page: Some(8)
                },
                &button
            )
            .is_err()
    );
    let session = session
        .stage_nested(
            frame,
            &NestedEdit::Geometry(GeometryEdit {
                index: 0,
                position: [100, 300],
                size: [800, 400],
            }),
        )
        .unwrap()
        .stage_nested(
            frame,
            &NestedEdit::Text {
                index: 0,
                property: TextProperty::Caption,
                value: "Профиль".into(),
            },
        )
        .unwrap()
        .stage_structure(&add(ToolboxControl::Label, "Label2"))
        .unwrap();
    assert_eq!(
        session.nested_surface(frame).unwrap().children[0]
            .control
            .caption
            .as_deref(),
        Some("Профиль")
    );
    assert_eq!(
        session.nested_surface(frame).unwrap().children[0]
            .control
            .position,
        Some([100, 300])
    );
    assert!(session.nested_surface(page1).unwrap().children.is_empty());
    assert_eq!(
        session.nested_surface(page2).unwrap().children[0]
            .control
            .name,
        "CommandButton1"
    );
    let session = session
        .stage_nested(
            frame,
            &NestedEdit::Structure(add(ToolboxControl::TabStrip, "TabStrip1")),
        )
        .unwrap();
    let mut style = session.nested_surface(frame).unwrap().children[0]
        .style
        .clone()
        .unwrap();
    style.fore_color = Some(0x0000ff);
    style.back_color = Some(0xffffff);
    style.tab_index = 1;
    let font = style.font.as_mut().unwrap();
    font.name = "Segoe UI".into();
    font.height_twips = 180;
    font.effects = 1;
    let session = session
        .stage_nested(
            frame,
            &NestedEdit::Style {
                index: 0,
                style: style.clone(),
            },
        )
        .unwrap();
    assert_eq!(
        session.nested_surface(frame).unwrap().children[0]
            .style
            .as_ref(),
        Some(&style)
    );
    assert_eq!(
        session.nested_surface(frame).unwrap().children[1]
            .tab_labels
            .as_deref()
            .unwrap(),
        ["Tab1", "Tab2"]
    );
    let out = temp.0.join("nested");
    session.write_new(&out).unwrap();
    let reopened =
        LayoutSession::from_pair(&out.join("UserForm1.frm"), &out.join("UserForm1.frx"), 1251)
            .unwrap();
    assert_eq!(
        reopened.nested_surface(frame),
        session.nested_surface(frame)
    );
    assert_eq!(
        reopened.nested_surface(page2),
        session.nested_surface(page2)
    );
    assert!(reopened.structure_supported());
    let deleted = reopened
        .stage_nested(
            page2,
            &NestedEdit::Structure(StructureEdit::Remove { index: 0 }),
        )
        .unwrap();
    assert!(deleted.nested_surface(page2).unwrap().children.is_empty());
    assert_eq!(
        deleted.nested_surface(frame),
        reopened.nested_surface(frame)
    );
    assert_eq!(deleted.code_body().unwrap(), reopened.code_body().unwrap());
}

#[test]
fn staged_form_code_preserves_attributes_resources_and_original() {
    use vba_core::vbeform::LayoutSession;
    let temp = Temp::new();
    let form = LayoutSession::blank("UserForm1", "Test", [6000, 4000], false, 1251).unwrap();
    let original = temp.0.join("original");
    form.write_new(&original).unwrap();
    let body =
        "Option Explicit\n\nPrivate Sub UserForm_Initialize()\n    MsgBox \"Привет\"\nEnd Sub\n";
    let next = form.stage_code(body).unwrap();
    assert_eq!(next.code_body().unwrap(), body);
    assert_eq!(form.code_body().unwrap(), "Option Explicit\n");
    assert_eq!(form.preview(), next.preview());
    let saved = temp.0.join("edited");
    next.write_new(&saved).unwrap();
    assert_eq!(
        fs::read(original.join("UserForm1.frx")).unwrap(),
        fs::read(saved.join("UserForm1.frx")).unwrap()
    );
    assert_eq!(
        LayoutSession::from_pair(
            &saved.join("UserForm1.frm"),
            &saved.join("UserForm1.frx"),
            1251
        )
        .unwrap()
        .code_body()
        .unwrap(),
        body
    );
    for invalid in [
        "Attribute VB_Name = \"Other\"\n",
        "Option Explicit\nAttribute VB_Exposed = True\n",
        "a\0b",
        "MsgBox \"😀\"",
    ] {
        assert!(form.stage_code(invalid).is_err());
    }
    assert!(form.stage_code(&"a".repeat(512 * 1024 + 1)).is_err());
    let full = vba_core::vbeform::read(
        &saved.join("UserForm1.frm"),
        &saved.join("UserForm1.frx"),
        1251,
    )
    .unwrap();
    assert!(full.starts_with("Attribute VB_Name = \"UserForm1\"\r\n"));
    assert!(full.contains("Attribute VB_PredeclaredId = True\r\n"));
}

#[test]
fn workspace_multi_component_export_and_rebuild_preserve_template() {
    use std::{collections::BTreeMap, io::Read};
    use vba_core::manifest::{Workspace, build_project, export_project_full};
    let temp = Temp::new();
    let input = temp.0.join("original.swp");
    direct_form_fixture(&input);
    let bytes = fs::read(&input).unwrap();
    let workspace = Workspace::open(&input).unwrap();
    assert_eq!(workspace.components().len(), 3);
    assert_eq!(workspace.code_page(), 1251);
    let mut drafts = BTreeMap::new();
    for (i, c) in workspace.components().iter().enumerate() {
        assert!(c.editable);
        drafts.insert(i, format!("{}' Проверка {}\n", c.body, c.name));
    }
    assert_eq!(workspace.validate_drafts(&drafts).unwrap(), 3);
    let original_tree = temp.0.join("original-tree");
    export_project_full(&input, &original_tree).unwrap();
    let tree = temp.0.join("edited-tree");
    let manifest = workspace.write_sources(&drafts, &tree, true).unwrap();
    assert_eq!(manifest.schema_version, 2);
    // Export regenerates the CFB wrapper; timestamps may differ. Compare its
    // logical resources, not physical allocation or generated timestamps.
    let fingerprint = |path: PathBuf| {
        let bytes = fs::read(path).unwrap();
        let mut c = cfb::CompoundFile::open(std::io::Cursor::new(&bytes[24..])).unwrap();
        let entries = c
            .walk()
            .map(|e| {
                (
                    e.path().to_path_buf(),
                    e.is_stream(),
                    e.clsid().to_string(),
                    e.state_bits(),
                )
            })
            .collect::<Vec<_>>();
        let mut streams = BTreeMap::new();
        for (path, stream, _, _) in &entries {
            if *stream {
                let mut data = Vec::new();
                c.open_stream(path).unwrap().read_to_end(&mut data).unwrap();
                streams.insert(path.clone(), data);
            }
        }
        (entries, streams)
    };
    assert_eq!(
        fingerprint(tree.join("forms/Dialog.frx")),
        fingerprint(original_tree.join("forms/Dialog.frx"))
    );
    assert!(workspace.write_sources(&drafts, &tree, true).is_err());
    let rebuilt_tree = temp.0.join("tree.swp");
    assert_eq!(
        build_project(&input, &tree, &rebuilt_tree).unwrap().changed,
        3
    );
    let rebuilt = temp.0.join("edited.swp");
    let report = workspace.build(&drafts, &rebuilt).unwrap();
    assert_eq!(report.changed, 3);
    assert_eq!(report.designer_streams_changed, 0);
    for s in inspect(&rebuilt).unwrap().sources {
        assert!(s.text.contains(&format!("' Проверка {}", s.name)));
    }
    let mut c = cfb::open(&rebuilt).unwrap();
    let mut original = cfb::open(&input).unwrap();
    for path in ["/apc/Dialog/f", "/apc/Dialog/i01/o"] {
        let mut a = Vec::new();
        let mut b = Vec::new();
        c.open_stream(path).unwrap().read_to_end(&mut a).unwrap();
        original
            .open_stream(path)
            .unwrap()
            .read_to_end(&mut b)
            .unwrap();
        assert_eq!(a, b);
    }
    assert!(workspace.build(&drafts, &rebuilt).is_err());
    assert_eq!(fs::read(&input).unwrap(), bytes);
    drop(original);
    fs::remove_file(&input).unwrap();
    let same = temp.0.join("same.swp");
    workspace.build(&BTreeMap::new(), &same).unwrap();
    assert_eq!(fs::read(same).unwrap(), bytes);
}

#[test]
fn workspace_rejects_bad_drafts_and_invalid_full_export_before_output() {
    use std::collections::BTreeMap;
    use vba_core::manifest::Workspace;
    let temp = Temp::new();
    let input = temp.0.join("original.swp");
    fixture(&input, 0, false);
    let workspace = Workspace::open(&input).unwrap();
    let out = temp.0.join("no-output");
    for drafts in [
        BTreeMap::from([(999, "Option Explicit".to_owned())]),
        BTreeMap::from([(0, "Attribute VB_Name = \"Other\"\n".to_owned())]),
        BTreeMap::from([(0, "MsgBox \"😀\"\n".to_owned())]),
        BTreeMap::from([(0, "a\0b".to_owned())]),
        BTreeMap::from([(0, "a".repeat(512 * 1024 + 1))]),
    ] {
        assert!(workspace.validate_drafts(&drafts).is_err());
        assert!(workspace.write_sources(&drafts, &out, false).is_err());
        assert!(workspace.build(&drafts, &out).is_err());
        assert!(!out.exists());
    }
    assert!(
        workspace
            .write_sources(&BTreeMap::new(), &out, true)
            .is_err()
    );
    assert!(!out.exists());
    assert_eq!(
        workspace
            .write_sources(&BTreeMap::new(), &out, false)
            .unwrap()
            .schema_version,
        1
    );
}

#[test]
fn workspace_create_and_stage_structure_without_files() {
    use std::collections::BTreeMap;
    use vba_core::manifest::{Workspace, WorkspaceEdit, build_project};
    let temp = Temp::new();
    let empty = BTreeMap::new();
    let w = Workspace::blank(
        "NewProject",
        "12345678-9abc-4def-8123-456789abcdef",
        1251,
        true,
    )
    .unwrap();
    assert!(w.staged());
    assert_eq!(w.components().len(), 1);
    assert!(!w.has_forms_reference());
    let drafts = BTreeMap::from([(0, "Option Explicit\n' Пользовательский код\n".into())]);
    let a = w
        .stage(
            &drafts,
            &WorkspaceEdit::AddModule {
                name: "Settings".into(),
                class: true,
            },
        )
        .unwrap();
    assert_eq!(w.components().len(), 1);
    assert_eq!(a.components().len(), 2);
    assert!(a.components()[0].body.contains("Пользовательский код"));
    assert_eq!(a.components()[1].kind, Kind::Class);
    assert!(
        a.stage(
            &empty,
            &WorkspaceEdit::AddModule {
                name: "settings".into(),
                class: false
            }
        )
        .is_err()
    );
    assert!(
        a.stage(
            &empty,
            &WorkspaceEdit::AddModule {
                name: "NUL".into(),
                class: false
            }
        )
        .is_err()
    );
    assert!(
        a.stage(
            &empty,
            &WorkspaceEdit::AddBlankForm {
                name: "Dialog".into(),
                caption: "Demo".into()
            }
        )
        .is_err()
    );
    let reference = BTreeMap::from([(0, "Option Explicit\nDim obj As Settings\n".into())]);
    assert!(
        a.stage(
            &reference,
            &WorkspaceEdit::Rename {
                old: "Settings".into(),
                new: "Config".into()
            }
        )
        .is_err()
    );
    assert!(
        a.stage(
            &reference,
            &WorkspaceEdit::Remove {
                name: "Settings".into()
            }
        )
        .is_err()
    );
    let b = a
        .stage(
            &empty,
            &WorkspaceEdit::Rename {
                old: "Settings".into(),
                new: "Config".into(),
            },
        )
        .unwrap();
    assert_eq!(b.components()[1].name, "Config");
    let c = b
        .stage(
            &empty,
            &WorkspaceEdit::AddModule {
                name: "Helpers".into(),
                class: false,
            },
        )
        .unwrap();
    let d = c
        .stage(
            &empty,
            &WorkspaceEdit::Remove {
                name: "Helpers".into(),
            },
        )
        .unwrap();
    assert_eq!(d.components().len(), 2);
    assert_eq!(c.components().len(), 3);
    let output = temp.0.join("created.swp");
    d.build(&empty, &output).unwrap();
    let project = inspect(&output).unwrap();
    assert_eq!(project.sources[1].name, "Config");
    let tree = temp.0.join("tree");
    d.write_sources(&empty, &tree, true).unwrap();
    let from_tree = temp.0.join("from-tree.swp");
    assert_eq!(
        build_project(&tree.join("workspace-template.swp"), &tree, &from_tree)
            .unwrap()
            .changed,
        0
    );
    assert_eq!(fs::read(from_tree).unwrap(), fs::read(&output).unwrap());
    assert!(d.build(&empty, &output).is_err());
    assert!(Workspace::blank("Bad Project", "bad", 1251, false).is_err());
    let raw = Workspace::blank(
        "RawProject",
        "12345678-9abc-4def-8123-456789abcdef",
        1251,
        false,
    )
    .unwrap();
    let raw_tree = temp.0.join("raw-tree");
    raw.write_sources(&empty, &raw_tree, true).unwrap();
    assert!(raw_tree.join("workspace-template.bin").is_file());
}

#[test]
fn workspace_stage_forms_preserve_original_and_reference_guard() {
    use std::collections::BTreeMap;
    use vba_core::manifest::{Workspace, WorkspaceEdit};
    let temp = Temp::new();
    let input = temp.0.join("original.swp");
    direct_form_fixture(&input);
    add_forms_control_reference(&input, 3, true);
    let before = fs::read(&input).unwrap();
    let w = Workspace::open(&input).unwrap();
    let empty = BTreeMap::new();
    assert!(w.has_forms_reference());
    let a = w
        .stage(
            &empty,
            &WorkspaceEdit::AddBlankForm {
                name: "DemoForm".into(),
                caption: "Новая форма".into(),
            },
        )
        .unwrap();
    assert_eq!(a.components().len(), 4);
    assert_eq!(a.components()[3].kind, Kind::Form);
    let tree = temp.0.join("forms-tree");
    a.write_sources(&empty, &tree, true).unwrap();
    assert!(tree.join("forms/DemoForm.frm").is_file());
    assert!(tree.join("forms/DemoForm.frx").is_file());
    let b = a
        .stage(
            &empty,
            &WorkspaceEdit::Remove {
                name: "DemoForm".into(),
            },
        )
        .unwrap();
    assert_eq!(b.components().len(), 3);
    let output = temp.0.join("edited.swp");
    b.build(&empty, &output).unwrap();
    assert_eq!(inspect(&output).unwrap().sources.len(), 3);
    assert_eq!(fs::read(&input).unwrap(), before);
}

#[test]
fn workspace_form_sessions_stage_multiple_forms_and_code_atomically() {
    use std::collections::BTreeMap;
    use vba_core::{
        form_preview::{StructureEdit, TextProperty, ToolboxControl},
        manifest::{Workspace, WorkspaceEdit},
        vbeform::{ContainerTarget, LayoutSession, NestedEdit},
    };
    let temp = Temp::new();
    let input = temp.0.join("original.swp");
    direct_form_fixture(&input);
    add_forms_control_reference(&input, 3, true);
    let original = fs::read(&input).unwrap();
    let empty = BTreeMap::new();
    let w = Workspace::open(&input).unwrap();
    let w = w
        .stage(
            &empty,
            &WorkspaceEdit::AddBlankForm {
                name: "FirstForm".into(),
                caption: "Первая".into(),
            },
        )
        .unwrap()
        .stage(
            &empty,
            &WorkspaceEdit::AddBlankForm {
                name: "SecondForm".into(),
                caption: "Вторая".into(),
            },
        )
        .unwrap();
    assert!(w.edit_form(999, None).is_err());
    let first = w
        .components()
        .iter()
        .position(|c| c.name == "FirstForm")
        .unwrap();
    let second = w
        .components()
        .iter()
        .position(|c| c.name == "SecondForm")
        .unwrap();
    let module = w
        .components()
        .iter()
        .position(|c| c.kind == Kind::Standard && c.editable)
        .unwrap();
    let draft =
        "Option Explicit\nPrivate Sub CommandButton1_Click()\n    MsgBox \"Привет\"\nEnd Sub\n";
    let initial = "Option Explicit\n' initial draft\n";
    let session = w.edit_form(first, Some(initial)).unwrap();
    assert_eq!(session.code_body().unwrap(), initial);
    let form = session
        .stage_structure(&StructureEdit::Add {
            kind: ToolboxControl::CommandButton,
            name: "CommandButton1".into(),
            position: [100, 200],
            size: [1600, 500],
        })
        .unwrap()
        .stage_text(0, TextProperty::Caption, "Пуск")
        .unwrap()
        .stage_structure(&StructureEdit::Add {
            kind: ToolboxControl::Frame,
            name: "Frame1".into(),
            position: [200, 200],
            size: [3200, 2400],
        })
        .unwrap()
        .stage_structure(&StructureEdit::Add {
            kind: ToolboxControl::MultiPage,
            name: "MultiPage1".into(),
            position: [200, 200],
            size: [3200, 2400],
        })
        .unwrap()
        .stage_nested(
            ContainerTarget {
                root: 1,
                page: None,
            },
            &NestedEdit::Structure(StructureEdit::Add {
                kind: ToolboxControl::Label,
                name: "Label1".into(),
                position: [100, 100],
                size: [800, 350],
            }),
        )
        .unwrap()
        .stage_nested(
            ContainerTarget {
                root: 2,
                page: Some(1),
            },
            &NestedEdit::Structure(StructureEdit::Add {
                kind: ToolboxControl::TextBox,
                name: "TextBox1".into(),
                position: [200, 200],
                size: [1200, 400],
            }),
        )
        .unwrap()
        .stage_nested(
            ContainerTarget {
                root: 2,
                page: Some(1),
            },
            &NestedEdit::Text {
                index: 0,
                property: TextProperty::Value,
                value: "10.00".into(),
            },
        )
        .unwrap()
        .stage_code(draft)
        .unwrap();
    let other = BTreeMap::from([(
        module,
        format!("{}\n' updated", w.components()[module].body),
    )]);
    assert!(w.stage_form(second, &form, &empty).is_err());
    assert!(
        w.stage_form(first, &form, &BTreeMap::from([(first, "conflict".into())]))
            .is_err()
    );
    assert!(
        w.stage_form(first, &form, &BTreeMap::from([(module, "' 😀".into())]))
            .is_err()
    );
    let wrong_cp = LayoutSession::blank("FirstForm", "Wrong", [6000, 4000], false, 1252).unwrap();
    assert!(w.stage_form(first, &wrong_cp, &empty).is_err());
    assert!(
        w.edit_form(first, None)
            .unwrap()
            .preview()
            .controls
            .is_empty()
    );
    let staged = w.stage_form(first, &form, &other).unwrap();
    assert!(staged.staged());
    assert_eq!(
        staged.edit_form(first, None).unwrap().preview(),
        form.preview()
    );
    assert_eq!(
        staged
            .edit_form(first, None)
            .unwrap()
            .container(2)
            .unwrap()
            .page_labels,
        ["Page1", "Page2"]
    );
    let target = ContainerTarget {
        root: 2,
        page: Some(1),
    };
    assert_eq!(
        staged
            .edit_form(first, None)
            .unwrap()
            .nested_surface(target),
        form.nested_surface(target)
    );
    let edited = staged
        .edit_form(first, None)
        .unwrap()
        .stage_nested(
            target,
            &NestedEdit::Text {
                index: 0,
                property: TextProperty::Value,
                value: "12.50".into(),
            },
        )
        .unwrap();
    let mut style = edited.nested_surface(target).unwrap().children[0]
        .style
        .clone()
        .unwrap();
    style.fore_color = Some(0x00ff00);
    let edited = edited
        .stage_nested(target, &NestedEdit::Style { index: 0, style })
        .unwrap();
    let staged = staged.stage_form(first, &edited, &empty).unwrap();
    assert_eq!(
        staged
            .edit_form(first, None)
            .unwrap()
            .nested_surface(target),
        edited.nested_surface(target)
    );
    assert_eq!(staged.components()[first].body, draft);
    assert!(staged.components()[module].body.contains("' updated"));
    let second_form = staged
        .edit_form(second, None)
        .unwrap()
        .stage_structure(&StructureEdit::Add {
            kind: ToolboxControl::Label,
            name: "Label1".into(),
            position: [200, 200],
            size: [1000, 350],
        })
        .unwrap();
    let everything = staged.stage_form(second, &second_form, &empty).unwrap();
    assert_eq!(
        everything.edit_form(first, None).unwrap().preview(),
        form.preview()
    );
    assert_eq!(
        everything.edit_form(second, None).unwrap().preview(),
        second_form.preview()
    );
    let checkpoint = temp.0.join("forms.vbasession");
    let state = vba_core::manifest::session::SessionState {
        drafts: BTreeMap::from([(module, "' незавершённый код 😀".into())]),
        tabs: vec![first, second, module],
        selected: Some(second),
        full: true,
        bundle_template: true,
    };
    vba_core::manifest::session::save(&checkpoint, &everything, &w, &state).unwrap();
    let recovered = vba_core::manifest::session::open(&checkpoint).unwrap();
    assert_eq!(recovered.state.drafts, state.drafts);
    assert_eq!(recovered.state.tabs, state.tabs);
    assert_eq!(recovered.state.selected, state.selected);
    assert!(recovered.state.full && recovered.state.bundle_template);
    assert!(recovered.work.staged());
    assert_eq!(
        recovered.work.edit_form(first, None).unwrap().preview(),
        form.preview()
    );
    assert_eq!(
        recovered.work.edit_form(second, None).unwrap().preview(),
        second_form.preview()
    );
    assert!(
        recovered
            .work
            .compare_with(&empty, &everything)
            .unwrap()
            .artifact_equal
    );
    assert!(
        recovered
            .baseline
            .compare_with(&empty, &w)
            .unwrap()
            .artifact_equal
    );
    assert!(
        recovered
            .work
            .validate_drafts(&recovered.state.drafts)
            .is_err()
    );
    let invalid_output = temp.0.join("invalid.swp");
    assert!(
        recovered
            .work
            .build(&recovered.state.drafts, &invalid_output)
            .is_err()
    );
    assert!(!invalid_output.exists());
    assert_eq!(fs::read(&input).unwrap(), original);
    let output = temp.0.join("new.swp");
    everything.build(&empty, &output).unwrap();
    let reopened = Workspace::open(&output).unwrap();
    assert_eq!(reopened.components()[first].body, draft);
    assert_eq!(
        reopened.edit_form(first, None).unwrap().preview(),
        form.preview()
    );
    let tree = temp.0.join("sources");
    everything.write_sources(&empty, &tree, true).unwrap();
    let from_tree = Workspace::open_sources(&tree, None).unwrap();
    assert_eq!(
        from_tree.edit_form(first, None).unwrap().preview(),
        form.preview()
    );
    assert_eq!(
        from_tree.edit_form(second, None).unwrap().preview(),
        second_form.preview()
    );
    assert!(
        from_tree
            .compare_with(&empty, &everything)
            .unwrap()
            .artifact_equal
    );
    let rebuilt = temp.0.join("rebuilt.swp");
    vba_core::manifest::build_project(&tree.join("workspace-template.swp"), &tree, &rebuilt)
        .unwrap();
    assert_eq!(fs::read(&rebuilt).unwrap(), fs::read(&output).unwrap());
    assert_eq!(fs::read(&input).unwrap(), original);
    assert!(everything.build(&empty, &output).is_err());
}

#[test]
fn workspace_reopens_sources_and_checks_template_and_comparison() {
    use std::collections::BTreeMap;
    use vba_core::manifest::Workspace;
    let temp = Temp::new();
    let input = temp.0.join("original.swp");
    direct_form_fixture(&input);
    add_forms_control_reference(&input, 3, true);
    let original = fs::read(&input).unwrap();
    let w = Workspace::open(&input).unwrap();
    let empty = BTreeMap::new();
    assert!(w.compare_with(&empty, &w).unwrap().logical_equal);
    let module = w
        .components()
        .iter()
        .position(|c| c.kind == Kind::Standard && c.editable)
        .unwrap();
    let body = format!("{}\n' Тест", w.components()[module].body);
    let drafts = BTreeMap::from([(module, body)]);
    let diff = w.compare_with(&drafts, &w).unwrap();
    assert!(
        !diff.artifact_equal && !diff.modules_equal && !diff.logical_equal && !diff.inventory_equal
    );
    assert!(diff.references_equal);
    let tree = temp.0.join("sources");
    w.write_sources_with_template(&drafts, &tree, true, true)
        .unwrap();
    let bundle = tree.join("workspace-template.swp");
    assert_eq!(fs::read(&bundle).unwrap(), original);
    let reopened = Workspace::open_sources(&tree, None).unwrap();
    assert!(reopened.components()[module].body.contains("Тест"));
    assert!(reopened.compare_with(&empty, &w).unwrap().references_equal);
    assert!(!reopened.compare_with(&empty, &w).unwrap().modules_equal);
    assert!(
        Workspace::open_sources(&tree, Some(&input))
            .unwrap()
            .compare_with(&empty, &reopened)
            .unwrap()
            .artifact_equal
    );
    fs::write(tree.join("workspace-template.bin"), &original).unwrap();
    assert!(Workspace::open_sources(&tree, None).is_err());
    fs::remove_file(tree.join("workspace-template.bin")).unwrap();
    fs::write(&bundle, b"wrong template").unwrap();
    assert!(Workspace::open_sources(&tree, None).is_err());
    fs::remove_file(&bundle).unwrap();
    assert!(Workspace::open_sources(&tree, None).is_err());
    assert!(Workspace::open_sources(&tree, Some(&input)).is_ok());
    assert_eq!(fs::read(&input).unwrap(), original);
}

#[test]
fn workspace_session_integrity_and_no_overwrite() {
    use vba_core::manifest::{
        Workspace,
        session::{self, SessionState},
    };
    let temp = Temp::new();
    let w = Workspace::blank(
        "Checkpoint",
        "12345678-9abc-4def-8123-456789abcdef",
        1251,
        false,
    )
    .unwrap();
    let out = temp.0.join("session.vbasession");
    let mut state = SessionState {
        tabs: vec![0],
        selected: Some(0),
        ..Default::default()
    };
    state.drafts.insert(0, "Option Explicit\n' Черновик".into());
    session::save(&out, &w, &w, &state).unwrap();
    let saved = fs::read(&out).unwrap();
    assert!(session::save(&out, &w, &w, &state).is_err());
    assert_eq!(fs::read(&out).unwrap(), saved);
    let restored = session::open(&out).unwrap();
    assert_eq!(restored.state.drafts, state.drafts);
    assert!(restored.work.compare_with(&state.drafts, &w).is_ok());
    let bad = temp.0.join("bad.vbasession");
    for idx in [0, 8, 24, 32, 64, saved.len() - 1] {
        let mut bytes = saved.clone();
        bytes[idx] ^= 0x40;
        fs::write(&bad, bytes).unwrap();
        assert!(session::open(&bad).is_err(), "tampered offset {idx}");
    }
    fs::write(&bad, &saved[..saved.len() - 1]).unwrap();
    assert!(session::open(&bad).is_err());
    fs::write(&bad, [&saved[..], &[0]].concat()).unwrap();
    assert!(session::open(&bad).is_err());
    let no = temp.0.join("no.vbasession");
    state.tabs.push(0);
    assert!(session::save(&no, &w, &w, &state).is_err());
    state.tabs = vec![0];
    state.selected = Some(2);
    assert!(session::save(&no, &w, &w, &state).is_err());
    state.selected = Some(0);
    state.drafts.insert(2, "wrong index".into());
    assert!(session::save(&no, &w, &w, &state).is_err());
    assert!(!no.exists());
}

#[test]
fn workspace_stages_reference_edits_and_reports_named_changes() {
    use std::collections::BTreeMap;
    use vba_core::{manifest::Workspace, references::WorkspaceReferenceEdit};
    let temp = Temp::new();
    let w = Workspace::blank("Refs", "12345678-9abc-4def-8123-456789abcdef", 1251, true).unwrap();
    let spec = temp.0.join("reference.toml");
    fs::write(&spec, CREATE_REFERENCE.replace("[[references]]", "")).unwrap();
    let drafts = BTreeMap::from([(0, "Option Explicit\n' Новый код".to_owned())]);
    let edit = WorkspaceReferenceEdit::Add(spec);
    let added = w.stage_reference(&drafts, &edit).unwrap();
    assert!(added.staged());
    assert_eq!(added.references().len(), 1);
    assert!(added.components()[0].body.contains("Новый код"));
    assert!(w.references().is_empty());
    assert!(added.stage_reference(&BTreeMap::new(), &edit).is_err());
    let diff = added.compare_details(&BTreeMap::new(), &w).unwrap();
    assert!(!diff.summary.references_equal);
    assert_eq!(diff.references.added, ["ExampleLibrary · registered"]);
    assert_eq!(diff.modules.modified, [w.components()[0].name.clone()]);
    assert!(!diff.entries.modified.is_empty());
    let removed = added
        .stage_reference(
            &BTreeMap::new(),
            &WorkspaceReferenceEdit::Remove("ExampleLibrary".into()),
        )
        .unwrap();
    assert!(removed.references().is_empty());
    assert_eq!(removed.components()[0].body, added.components()[0].body);
    assert_eq!(
        removed
            .compare_details(&BTreeMap::new(), &added)
            .unwrap()
            .references
            .removed,
        ["ExampleLibrary · registered"]
    );
    assert!(
        w.stage_reference(&BTreeMap::from([(0, "😀".into())]), &edit)
            .is_err()
    );
    assert!(
        w.stage_reference(
            &BTreeMap::new(),
            &WorkspaceReferenceEdit::Remove("Unknown".into())
        )
        .is_err()
    );
    let donor = temp.0.join("donor.swp");
    added.build(&BTreeMap::new(), &donor).unwrap();
    let copied = w
        .stage_reference(
            &BTreeMap::new(),
            &WorkspaceReferenceEdit::Copy(donor.clone()),
        )
        .unwrap();
    assert_eq!(copied.references().len(), 1);
    assert!(
        copied
            .stage_reference(&BTreeMap::new(), &WorkspaceReferenceEdit::Copy(donor))
            .is_err()
    );
}
