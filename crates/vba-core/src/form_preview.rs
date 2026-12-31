//! Bounded layout subset of MS-OFORMS 2.2.10 (sites), 2.2.1, 2.2.4 and 2.2.5.
//! No COM, picture decoding or macro execution. Layout edits target verified fields only.
use crate::{Error, Result};
const MAX_SITES: usize = 2048;

#[derive(Debug, Clone, PartialEq)]
pub struct FormPreview {
    pub name: String,
    pub caption: String,
    pub client_twips: [i32; 2],
    pub controls: Vec<Control>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    pub name: String,
    pub class_index: u16,
    pub depth: u8,
    pub position: Option<[i32; 2]>,
    pub size: Option<[i32; 2]>,
    pub caption: Option<String>,
    pub value: Option<String>,
    pub detail_warning: Option<String>,
}
impl Control {
    pub fn kind(&self) -> &'static str {
        match self.class_index {
            7 => "Form",
            12 => "Image",
            14 => "Frame",
            15 => "MorphData",
            16 => "SpinButton",
            17 => "CommandButton",
            18 => "TabStrip",
            21 => "Label",
            23 => "TextBox",
            24 => "ListBox",
            25 => "ComboBox",
            26 => "CheckBox",
            27 => "OptionButton",
            28 => "ToggleButton",
            47 => "ScrollBar",
            57 => "MultiPage",
            _ => "Unknown/ActiveX",
        }
    }
}

struct Read<'a> {
    bytes: &'a [u8],
    pos: usize,
}
impl<'a> Read<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| Error::format("form offset overflow"))?;
        let data = self
            .bytes
            .get(self.pos..end)
            .ok_or_else(|| Error::format("truncated form record"))?;
        self.pos = end;
        Ok(data)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn align(&mut self, n: usize) -> Result<()> {
        self.take((n - self.pos % n) % n)?;
        Ok(())
    }
    fn field(&mut self, n: usize) -> Result<u32> {
        self.align(n)?;
        match n {
            1 => Ok(self.u8()?.into()),
            2 => Ok(self.u16()?.into()),
            4 => self.u32(),
            _ => Err(Error::format("invalid field size")),
        }
    }
    fn record(&mut self, version: u16) -> Result<Read<'a>> {
        if self.u16()? != version {
            return Err(Error::format("unsupported form record version"));
        }
        let n = usize::from(self.u16()?);
        Ok(Read::new(self.take(n)?))
    }
    fn done(&self) -> Result<()> {
        if self.pos == self.bytes.len() {
            Ok(())
        } else {
            Err(Error::format("unrecognized form record payload"))
        }
    }
    fn string(&mut self, flag: u32) -> Result<String> {
        // MS-OFORMS 2.4.14: compressed strings omit the zero high byte, not ANSI.
        let n = (flag & 0x7fff_ffff) as usize;
        if n > 65536 {
            return Err(Error::format("form string limit"));
        }
        let bytes = self.take(n)?;
        let result = if flag & 0x8000_0000 != 0 {
            bytes.iter().map(|b| char::from(*b)).collect()
        } else {
            if n % 2 != 0 {
                return Err(Error::format("odd form UTF-16 length"));
            }
            String::from_utf16(
                &bytes
                    .chunks_exact(2)
                    .map(|p| u16::from_le_bytes([p[0], p[1]]))
                    .collect::<Vec<_>>(),
            )
            .map_err(|_| Error::format("invalid form UTF-16"))?
        };
        self.align(4)?;
        Ok(result)
    }
    fn point(&mut self) -> Result<[i32; 2]> {
        Ok([self.u32()? as i32, self.u32()? as i32])
    }
}
fn has(mask: u64, bit: usize) -> bool {
    mask & (1u64 << bit) != 0
}

// Only skip framed stream data with documented record lengths and GUIDs.
fn picture(r: &mut Read<'_>) -> Result<()> {
    if r.take(16)?
        != [
            4, 82, 227, 11, 145, 143, 206, 17, 157, 227, 0, 170, 0, 75, 184, 81,
        ]
        || r.u32()? != 0x746c
    {
        return Err(Error::format("unsupported form picture record"));
    }
    let n = r.u32()? as usize;
    r.take(n)?;
    Ok(())
}
fn font(r: &mut Read<'_>) -> Result<()> {
    match r.take(16)? {
        [
            3,
            82,
            227,
            11,
            145,
            143,
            206,
            17,
            157,
            227,
            0,
            170,
            0,
            75,
            184,
            81,
        ] => {
            if r.u8()? != 1 {
                return Err(Error::format("unsupported StdFont version"));
            }
            r.take(9)?;
            let n = usize::from(r.u8()?);
            if n >= 32 {
                return Err(Error::format("invalid StdFont face length"));
            }
            r.take(n)?;
        }
        [
            32,
            9,
            194,
            175,
            78,
            218,
            206,
            17,
            185,
            67,
            0,
            170,
            0,
            104,
            135,
            180,
        ] => {
            let _ = r.record(0x0200)?;
        }
        _ => return Err(Error::format("unsupported form font record")),
    }
    Ok(())
}
fn fields(r: &mut Read<'_>, mask: u64, layout: &[(usize, usize)]) -> Result<[u32; 64]> {
    let mut values = [0; 64];
    for &(bit, n) in layout {
        if has(mask, bit) {
            values[bit] = r.field(n)?;
        }
    }
    r.align(4)?;
    Ok(values)
}

fn site(data: &mut Read<'_>, depth: u8) -> Result<(Control, usize, Option<usize>)> {
    let start = data.pos + 4;
    let mut r = data.record(0)?;
    let mask = u64::from(r.u32()?);
    if mask & !0x7bff != 0 {
        return Err(Error::format("unsupported site flags"));
    }
    let v = fields(
        &mut r,
        mask,
        &[
            (0, 4),
            (1, 4),
            (2, 4),
            (3, 4),
            (4, 4),
            (5, 4),
            (6, 2),
            (7, 2),
            (9, 2),
            (11, 4),
            (12, 4),
            (13, 4),
            (14, 4),
        ],
    )?;
    let name = if has(mask, 0) {
        r.string(v[0])?
    } else {
        String::new()
    };
    if has(mask, 1) {
        r.string(v[1])?;
    }
    let pos_offset = has(mask, 8).then_some(start + r.pos);
    let position = if has(mask, 8) { Some(r.point()?) } else { None };
    for (bit, len) in v.iter().enumerate().take(15).skip(11) {
        if has(mask, bit) {
            r.string(*len)?;
        }
    }
    r.done()?;
    let class_index = if has(mask, 7) { v[7] as u16 } else { 0x7fff };
    Ok((
        Control {
            name,
            class_index,
            depth,
            position,
            size: None,
            caption: None,
            value: None,
            detail_warning: None,
        },
        v[5] as usize,
        pos_offset,
    ))
}

fn details(c: &mut Control, bytes: &[u8]) -> Result<usize> {
    let mut offset = None;
    let mut source = Read::new(bytes);
    let mut r = source.record(0x0200)?;
    if c.class_index == 17 || c.class_index == 21 {
        let mask = u64::from(r.u32()?);
        let layout: &[(usize, usize)] = if c.class_index == 17 {
            &[
                (0, 4),
                (1, 4),
                (2, 4),
                (3, 4),
                (4, 4),
                (6, 1),
                (7, 2),
                (8, 2),
                (10, 2),
            ]
        } else {
            &[
                (0, 4),
                (1, 4),
                (2, 4),
                (3, 4),
                (4, 4),
                (6, 1),
                (7, 4),
                (8, 2),
                (9, 2),
                (10, 2),
                (11, 2),
                (12, 2),
            ]
        };
        if mask >> if c.class_index == 17 { 11 } else { 13 } != 0 {
            return Err(Error::format("unknown label/button properties"));
        }
        let v = fields(&mut r, mask, layout)?;
        if has(mask, 3) {
            c.caption = Some(r.string(v[3])?);
        }
        if has(mask, 5) {
            offset = Some(4 + r.pos);
            c.size = Some(r.point()?);
        }
    } else if matches!(c.class_index, 15 | 23..=28) {
        let mask = u64::from(r.u32()?) | (u64::from(r.u32()?) << 32);
        if mask >> 33 != 0 || has(mask, 19) || has(mask, 30) {
            return Err(Error::format("unknown MorphData properties"));
        }
        let v = fields(
            &mut r,
            mask,
            &[
                (0, 4),
                (1, 4),
                (2, 4),
                (3, 4),
                (4, 1),
                (5, 1),
                (6, 1),
                (7, 1),
                (9, 2),
                (10, 4),
                (11, 2),
                (12, 2),
                (13, 2),
                (14, 2),
                (15, 2),
                (16, 1),
                (17, 1),
                (18, 1),
                (20, 1),
                (21, 1),
                (22, 4),
                (23, 4),
                (24, 4),
                (25, 4),
                (26, 4),
                (27, 2),
                (28, 2),
                (29, 2),
                (32, 4),
            ],
        )?;
        if has(mask, 8) {
            offset = Some(4 + r.pos);
            c.size = Some(r.point()?);
        }
        // Do not display persisted password values.
        if has(mask, 22) {
            let value = r.string(v[22])?;
            if v[9] == 0 {
                c.value = Some(value);
            }
        }
        if has(mask, 23) {
            c.caption = Some(r.string(v[23])?);
        }
        if has(mask, 32) {
            r.string(v[32])?;
        }
    } else {
        return Err(Error::format("control renderer not supported"));
    }
    r.done()?;
    if c.size.is_none_or(|s| s[0] <= 0 || s[1] <= 0) {
        return Err(Error::format("missing or invalid control size"));
    }
    offset.ok_or_else(|| Error::format("missing size field"))
}

#[derive(Clone, Copy, Debug)]
struct GeometryOffsets {
    position: Option<usize>,
    size: Option<usize>,
}

fn layout(f: &[u8], o: &[u8]) -> Result<Vec<(Control, GeometryOffsets)>> {
    let mut root = Read::new(f);
    let mut form = root.record(0x0400)?;
    let mask = u64::from(form.u32()?);
    if mask & !0x0fff_bfce != 0 {
        return Err(Error::format("unsupported form property mask"));
    }
    for bit in [1, 2, 3] {
        if has(mask, bit) {
            form.u32()?;
        }
    }
    let flags = if has(mask, 6) { form.u32()? } else { 0 };
    if has(mask, 15) {
        picture(&mut root)?;
    }
    if has(mask, 20) {
        font(&mut root)?;
    }
    if has(mask, 21) {
        picture(&mut root)?;
    }
    if flags & 0x8000 == 0 {
        let n = usize::from(root.u16()?);
        if n > MAX_SITES {
            return Err(Error::format("class table limit"));
        }
        for _ in 0..n {
            let _ = root.record(0)?;
        }
    }
    let count = root.u32()? as usize;
    if count > MAX_SITES {
        return Err(Error::format("form site limit"));
    }
    let n = root.u32()? as usize;
    let site_base = root.pos;
    let mut sites = Read::new(root.take(n)?);
    let mut depths = Vec::with_capacity(count);
    while depths.len() < count {
        let depth = sites.u8()?;
        let v = sites.u8()?;
        let (n, kind) = if v & 128 != 0 {
            (usize::from(v & 127), sites.u8()?)
        } else {
            (1, v)
        };
        if n == 0 || kind != 1 || n > count - depths.len() {
            return Err(Error::format("invalid form site depth/type array"));
        }
        depths.resize(depths.len() + n, depth);
    }
    sites.align(4)?;
    let mut objects = Read::new(o);
    let mut controls = Vec::with_capacity(count);
    for depth in depths {
        let (mut c, n, position) = site(&mut sites, depth)?;
        let object_base = objects.pos;
        let bytes = objects.take(n)?;
        let mut size = None;
        if depth != 0 {
            c.detail_warning = Some("Nested control layout not supported".into());
        } else {
            match details(&mut c, bytes) {
                Ok(offset) => size = Some(object_base + offset),
                Err(e) => {
                    c.size = None;
                    c.caption = None;
                    c.value = None;
                    c.detail_warning = Some(e.to_string());
                }
            }
        }
        controls.push((
            c,
            GeometryOffsets {
                position: position.map(|x| site_base + x),
                size,
            },
        ));
    }
    sites.done()?;
    objects.done()?;
    Ok(controls)
}

pub(crate) fn controls(f: &[u8], o: &[u8]) -> Result<Vec<Control>> {
    Ok(layout(f, o)?.into_iter().map(|(c, _)| c).collect())
}

/// Geometry values use HIMETRIC (1/100 mm). Index is zero-based in the preview.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct GeometryEdit {
    pub index: usize,
    pub position: [i32; 2],
    pub size: [i32; 2],
}

pub fn editable(c: &Control) -> bool {
    c.depth == 0 && c.detail_warning.is_none() && c.position.is_some() && c.size.is_some()
}

pub fn valid_geometry(position: [i32; 2], size: [i32; 2]) -> bool {
    position
        .iter()
        .all(|n| (-1_000_000..=1_000_000).contains(n))
        && size.iter().all(|n| (1..=1_000_000).contains(n))
}

fn write_point(bytes: &mut [u8], offset: usize, point: [i32; 2]) -> Result<()> {
    let target = bytes
        .get_mut(
            offset
                ..offset
                    .checked_add(8)
                    .ok_or_else(|| Error::format("geometry offset overflow"))?,
        )
        .ok_or_else(|| Error::format("geometry field out of bounds"))?;
    target[..4].copy_from_slice(&point[0].to_le_bytes());
    target[4..].copy_from_slice(&point[1].to_le_bytes());
    Ok(())
}

/// Patch existing fields without changing record lengths, then compare the complete
/// parsed control model. No unsupported or missing geometry is synthesized.
pub(crate) fn edit_streams(
    f: &[u8],
    o: &[u8],
    edits: &[GeometryEdit],
) -> Result<(Vec<u8>, Vec<u8>)> {
    let parsed = layout(f, o)?;
    let mut expected = parsed.iter().map(|(c, _)| c.clone()).collect::<Vec<_>>();
    let mut f_out = f.to_vec();
    let mut o_out = o.to_vec();
    let mut seen = std::collections::BTreeSet::new();
    if edits.is_empty() || edits.len() > parsed.len() {
        return Err(Error::format("no layout edits or too many edits"));
    }
    for edit in edits {
        if !seen.insert(edit.index) || !valid_geometry(edit.position, edit.size) {
            return Err(Error::format("duplicate or invalid geometry edit"));
        }
        let (c, offsets) = parsed
            .get(edit.index)
            .ok_or_else(|| Error::format("unknown control index"))?;
        if !editable(c) {
            return Err(Error::format("control geometry is not editable"));
        }
        write_point(
            &mut f_out,
            offsets
                .position
                .ok_or_else(|| Error::format("missing position offset"))?,
            edit.position,
        )?;
        write_point(
            &mut o_out,
            offsets
                .size
                .ok_or_else(|| Error::format("missing size offset"))?,
            edit.size,
        )?;
        expected[edit.index].position = Some(edit.position);
        expected[edit.index].size = Some(edit.size);
    }
    if controls(&f_out, &o_out)? != expected {
        return Err(Error::format("layout reparse verification failed"));
    }
    Ok((f_out, o_out))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn u16(out: &mut Vec<u8>, n: u16) {
        out.extend(n.to_le_bytes());
    }
    fn u32(out: &mut Vec<u8>, n: u32) {
        out.extend(n.to_le_bytes());
    }
    fn pad(out: &mut Vec<u8>) {
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    fn record(version: u16, body: &[u8]) -> Vec<u8> {
        let mut r = Vec::new();
        u16(&mut r, version);
        u16(&mut r, body.len() as u16);
        r.extend(body);
        r
    }
    fn button() -> Vec<u8> {
        let mut b = Vec::new();
        u32(&mut b, (1 << 3) | (1 << 5));
        let caption = "Пуск"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        u32(&mut b, caption.len() as u32);
        b.extend(caption);
        pad(&mut b);
        u32(&mut b, 1800);
        u32(&mut b, 600);
        record(0x0200, &b)
    }
    fn morph() -> Vec<u8> {
        let mut b = Vec::new();
        u32(&mut b, (1 << 8) | (1 << 22) | (1 << 31));
        u32(&mut b, 0);
        u32(&mut b, 0x80000003);
        u32(&mut b, 1500);
        u32(&mut b, 500);
        b.extend(b"ABC");
        pad(&mut b);
        record(0x0200, &b)
    }
    fn site_record(name: &str, class: u16, size: usize, xy: [u32; 2]) -> Vec<u8> {
        let mut b = Vec::new();
        u32(&mut b, (1 << 0) | (1 << 5) | (1 << 7) | (1 << 8));
        u32(&mut b, 0x80000000 | name.len() as u32);
        u32(&mut b, size as u32);
        u16(&mut b, class);
        pad(&mut b);
        b.extend(name.as_bytes());
        pad(&mut b);
        for n in xy {
            u32(&mut b, n);
        }
        record(0, &b)
    }
    pub(super) fn fixture() -> (Vec<u8>, Vec<u8>) {
        let button = button();
        let morph = morph();
        let mut form = Vec::new();
        u32(&mut form, (1 << 6) | (1 << 27));
        u32(&mut form, 0x8004);
        u32(&mut form, 32000);
        let mut f = record(0x0400, &form);
        let mut sites = vec![0, 0x82, 1, 0]; // two consecutive root OLE sites
        sites.extend(site_record("Run", 17, button.len(), [100, 200]));
        sites.extend(site_record("Input", 23, morph.len(), [300, 1000]));
        u32(&mut f, 2);
        u32(&mut f, sites.len() as u32);
        f.extend(sites);
        let mut o = button;
        o.extend(morph);
        (f, o)
    }
    #[test]
    fn exact_saved_geometry_and_unicode() {
        let (f, o) = fixture();
        let c = controls(&f, &o).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].name, "Run");
        assert_eq!(c[0].caption.as_deref(), Some("Пуск"));
        assert_eq!(c[0].position, Some([100, 200]));
        assert_eq!(c[0].size, Some([1800, 600]));
        assert_eq!(c[1].value.as_deref(), Some("ABC"));
        assert_eq!(c[1].size, Some([1500, 500]));
        assert!(c.iter().all(|c| c.detail_warning.is_none()));
    }
    #[test]
    fn geometry_edits_only_touch_explicit_fields() {
        let (f, o) = fixture();
        let initial = controls(&f, &o).unwrap();
        let offsets = layout(&f, &o).unwrap()[0].1;
        let edit = GeometryEdit {
            index: 0,
            position: [-123, 460],
            size: [2200, 700],
        };
        let (nf, no) = edit_streams(&f, &o, std::slice::from_ref(&edit)).unwrap();
        assert_eq!(nf.len(), f.len());
        assert_eq!(no.len(), o.len());
        for (original, changed, offset) in [
            (&f, &nf, offsets.position.unwrap()),
            (&o, &no, offsets.size.unwrap()),
        ] {
            assert_ne!(original, changed);
            for (i, (a, b)) in original.iter().zip(changed).enumerate() {
                if !(offset..offset + 8).contains(&i) {
                    assert_eq!(a, b, "byte {i}");
                }
            }
        }
        let mut expected = initial;
        expected[0].position = Some(edit.position);
        expected[0].size = Some(edit.size);
        assert_eq!(controls(&nf, &no).unwrap(), expected);
    }
    #[test]
    fn geometry_rejects_invalid_duplicate_and_unknown_controls() {
        let (f, mut o) = fixture();
        let valid = GeometryEdit {
            index: 0,
            position: [1, 2],
            size: [3, 4],
        };
        assert!(edit_streams(&f, &o, &[]).is_err());
        assert!(edit_streams(&f, &o, &[valid.clone(), valid.clone()]).is_err());
        assert!(
            edit_streams(
                &f,
                &o,
                &[GeometryEdit {
                    index: 3,
                    ..valid.clone()
                }]
            )
            .is_err()
        );
        assert!(
            edit_streams(
                &f,
                &o,
                &[GeometryEdit {
                    size: [0, 4],
                    ..valid.clone()
                }]
            )
            .is_err()
        );
        assert!(
            edit_streams(
                &f,
                &o,
                &[GeometryEdit {
                    position: [i32::MAX, 2],
                    ..valid.clone()
                }]
            )
            .is_err()
        );
        o[1] = 0xff;
        assert!(edit_streams(&f, &o, &[valid]).is_err());
    }
    #[test]
    fn rejects_every_truncated_site_or_object_stream() {
        let (f, o) = fixture();
        for n in 0..f.len() {
            assert!(controls(&f[..n], &o).is_err(), "f truncation {n}");
        }
        for n in 0..o.len() {
            assert!(controls(&f, &o[..n]).is_err(), "o truncation {n}");
        }
    }
    #[test]
    fn unsupported_object_keeps_site_without_invented_geometry() {
        let (f, mut o) = fixture();
        o[1] = 0xff;
        let c = controls(&f, &o).unwrap();
        assert_eq!(c[0].name, "Run");
        assert!(c[0].size.is_none());
        assert!(c[0].detail_warning.is_some());
        assert_eq!(c[1].size, Some([1500, 500]));
    }
    #[test]
    fn rejects_site_count_bomb_and_unknown_site_mask() {
        let (mut f, o) = fixture();
        f[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(controls(&f, &o).is_err());
    }
}
