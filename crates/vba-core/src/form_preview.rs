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

struct SiteMeta {
    id: Option<u32>,
    flags: u32,
    tab: Option<i16>,
    tab_offset: Option<usize>,
    group: u32,
}
fn site(data: &mut Read<'_>, depth: u8) -> Result<(Control, usize, Option<usize>, SiteMeta)> {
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
    // Fields before TabIndex are all aligned 4-byte values.
    let tab_offset = has(mask, 6).then_some(start + 4 + 4 * (mask & 0x3f).count_ones() as usize);
    let meta = SiteMeta {
        id: has(mask, 2).then_some(v[2]),
        flags: if has(mask, 4) { v[4] } else { 0x33 },
        tab: has(mask, 6).then_some(v[6] as i16),
        tab_offset,
        group: v[9],
    };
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
        meta,
    ))
}

fn object_layout(class: u16) -> &'static [(usize, usize)] {
    if class == 17 {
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
    } else if class == 21 {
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
    } else {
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
        ]
    }
}

// MS-OFORMS 2.2.3.2, 2.2.7.2, 2.2.8.2: fSize is mandatory.
fn size_only_mask(class: u16) -> Option<u32> {
    match class {
        12 => Some(1 << 9),      // Image
        16 | 47 => Some(1 << 3), // SpinButton / ScrollBar
        _ => None,
    }
}

// MS-OFORMS 2.2.9 and 2.4.14.1. Tab arrays store byte lengths in
// the DataBlock and character lengths inside each ArrayString.
const TABSTRIP_LAYOUT: &[(usize, usize)] = &[
    (0, 4),
    (1, 4),
    (2, 4),
    (5, 4),
    (6, 1),
    (8, 4),
    (9, 4),
    (11, 4),
    (12, 4),
    (15, 4),
    (17, 4),
    (18, 4),
    (20, 4),
    (21, 4),
    (22, 4),
    (23, 4),
    (24, 2),
];

fn tab_strings(data: &mut Read<'_>, len: u32) -> Result<Vec<String>> {
    let len = len as usize;
    if len > 65536 || len & 3 != 0 {
        return Err(Error::format("invalid TabStrip string array length"));
    }
    let mut array = Read::new(data.take(len)?);
    let mut result = Vec::new();
    while array.pos < array.bytes.len() {
        let count = array.u32()?;
        let compressed = count & 0x80000000 != 0;
        let chars = count & 0x7fffffff;
        if chars > 1024 || result.len() >= 256 {
            return Err(Error::format("TabStrip string array limit"));
        }
        let bytes = if compressed { count } else { chars * 2 };
        result.push(array.string(bytes)?);
    }
    Ok(result)
}

fn tabstrip(bytes: &[u8]) -> Result<(usize, [i32; 2], Vec<String>)> {
    let mut source = Read::new(bytes);
    let mut r = source.record(0x0200)?;
    let mask = u64::from(r.u32()?);
    if mask >> 25 != 0
        || mask & ((1 << 3) | (1 << 7) | (1 << 14) | (1 << 16)) != 0
        || !has(mask, 4)
        || !has(mask, 19)
    {
        return Err(Error::format("unsupported TabStrip property mask"));
    }
    let v = fields(&mut r, mask, TABSTRIP_LAYOUT)?;
    let size_offset = 4 + r.pos;
    let size = r.point()?;
    let labels = tab_strings(&mut r, v[5])?;
    for bit in [15, 17, 21, 23] {
        if has(mask, bit) && tab_strings(&mut r, v[bit])?.len() != labels.len() {
            return Err(Error::format("TabStrip array count mismatch"));
        }
    }
    r.done()?;
    if labels.is_empty()
        || v[22] as usize > labels.len()
        || (has(mask, 20) && (v[20] as usize) < labels.len())
        || (has(mask, 0) && v[0] != u32::MAX && v[0] as usize >= labels.len())
    {
        return Err(Error::format("invalid TabStrip tab count or selection"));
    }
    if has(mask, 24) {
        if v[24] != 0xffff {
            return Err(Error::format("invalid TabStrip MouseIcon marker"));
        }
        picture(&mut source)?;
    }
    let _ = source.record(0x0200)?; // TextProps is mandatory.
    for _ in 0..v[22] {
        if source.u32()? & !3 != 0 {
            return Err(Error::format("invalid TabStrip tab flags"));
        }
    }
    source.done()?;
    Ok((size_offset, size, labels))
}

fn details(c: &mut Control, bytes: &[u8]) -> Result<usize> {
    let mut offset = None;
    let mut source = Read::new(bytes);
    let mut r = source.record(0x0200)?;
    if c.class_index == 17 || c.class_index == 21 {
        let mask = u64::from(r.u32()?);
        let layout = object_layout(c.class_index);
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
        let v = fields(&mut r, mask, object_layout(c.class_index))?;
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
    } else if c.class_index == 18 {
        let (offset, size, _) = tabstrip(bytes)?;
        if size.iter().any(|&v| v <= 0) {
            return Err(Error::format("invalid TabStrip size"));
        }
        c.size = Some(size);
        return Ok(offset);
    } else if let Some(size_mask) = size_only_mask(c.class_index) {
        if r.u32()? != size_mask {
            return Err(Error::format("non-default non-text control is read-only"));
        }
        offset = Some(4 + r.pos);
        c.size = Some(r.point()?);
        source.done()?;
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

struct SiteRecord {
    site: std::ops::Range<usize>,
    object: std::ops::Range<usize>,
    meta: SiteMeta,
}
struct ParsedLayout {
    controls: Vec<(Control, GeometryOffsets)>,
    records: Vec<SiteRecord>,
    count_offset: usize,
    site_end: usize,
    max_id_offset: Option<usize>,
}
fn parse_layout(f: &[u8], o: &[u8]) -> Result<ParsedLayout> {
    let mut root = Read::new(f);
    let mut form = root.record(0x0400)?;
    let mask = u64::from(form.u32()?);
    if mask & !0x0fff_bfce != 0 {
        return Err(Error::format("unsupported form property mask"));
    }
    let max_id_offset = has(mask, 3).then_some(8 + 4 * (mask & 6).count_ones() as usize);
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
    let count_offset = root.pos;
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
    let mut records = Vec::with_capacity(count);
    for depth in depths {
        let site_start = sites.pos;
        let (mut c, n, position, meta) = site(&mut sites, depth)?;
        let object_base = objects.pos;
        let bytes = objects.take(n)?;
        let mut size = None;
        if depth != 0 {
            c.detail_warning = Some("Nested control layout not supported".into());
        } else if matches!(c.class_index, 7 | 14 | 57) && meta.flags & 0x10 == 0 && n == 0 {
            c.detail_warning = Some("Embedded parent control storage".into());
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
        records.push(SiteRecord {
            site: site_base + site_start..site_base + sites.pos,
            object: object_base..objects.pos,
            meta,
        });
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
    Ok(ParsedLayout {
        controls,
        records,
        count_offset,
        site_end: root.pos,
        max_id_offset,
    })
}

fn layout(f: &[u8], o: &[u8]) -> Result<Vec<(Control, GeometryOffsets)>> {
    Ok(parse_layout(f, o)?.controls)
}

pub(crate) fn controls(f: &[u8], o: &[u8]) -> Result<Vec<Control>> {
    Ok(layout(f, o)?.into_iter().map(|(c, _)| c).collect())
}

pub(crate) fn tab_labels(f: &[u8], o: &[u8]) -> Result<Vec<Option<Vec<String>>>> {
    let parsed = parse_layout(f, o)?;
    Ok(parsed
        .controls
        .iter()
        .zip(&parsed.records)
        .map(|((c, _), r)| {
            (c.class_index == 18)
                .then(|| {
                    tabstrip(&o[r.object.clone()])
                        .ok()
                        .map(|(_, _, labels)| labels)
                })
                .flatten()
        })
        .collect())
}

// Parent control metadata is kept separate from editable streamed controls.
pub(crate) fn parent_sites(f: &[u8], o: &[u8]) -> Result<Vec<(usize, u32)>> {
    let parsed = parse_layout(f, o)?;
    Ok(parsed
        .controls
        .iter()
        .zip(&parsed.records)
        .enumerate()
        .filter_map(|(i, ((c, _), r))| {
            (c.depth == 0
                && matches!(c.class_index, 7 | 14 | 57)
                && r.meta.flags & 0x10 == 0
                && r.object.is_empty())
            .then(|| r.meta.id.filter(|id| *id != 0).map(|id| (i, id)))
            .flatten()
        })
        .collect())
}

/// Read the actual FormControl surface geometry and caption (MS-OFORMS 2.2.10).
pub(crate) fn form_surface(f: &[u8]) -> Result<([i32; 2], Option<String>)> {
    let mut source = Read::new(f);
    let mut r = source.record(0x0400)?;
    let mask = u64::from(r.u32()?);
    if mask & !0x0fff_bfce != 0 || !has(mask, 27) {
        return Err(Error::format("unsupported FormControl mask"));
    }
    let v = fields(
        &mut r,
        mask,
        &[
            (1, 4),
            (2, 4),
            (3, 4),
            (6, 4),
            (7, 1),
            (8, 1),
            (9, 1),
            (13, 4),
            (15, 2),
            (16, 1),
            (17, 1),
            (18, 4),
            (19, 4),
            (20, 2),
            (21, 2),
            (22, 4),
            (23, 1),
            (25, 1),
            (26, 4),
            (27, 4),
        ],
    )?;
    let size = if has(mask, 10) {
        r.point()?
    } else {
        [4000, 3000]
    };
    for bit in [11, 12] {
        if has(mask, bit) {
            r.point()?;
        }
    }
    let caption = if has(mask, 19) {
        Some(r.string(v[19])?)
    } else {
        None
    };
    r.done()?;
    if !valid_geometry([0, 0], size) {
        return Err(Error::format("invalid parent surface size"));
    }
    Ok((size, caption))
}

/// MultiPage page IDs are in the x stream, after PageCount+1 PageProperties.
pub(crate) fn multipage_ids(x: &[u8], count: usize) -> Result<Vec<u32>> {
    if count == 0 || count > 256 {
        return Err(Error::format("MultiPage count outside preview limit"));
    }
    let mut source = Read::new(x);
    for _ in 0..=count {
        let _ = source.record(0x0200)?;
    }
    let mut prop = source.record(0x0200)?;
    let mask = u64::from(prop.u32()?);
    if mask != 6 {
        return Err(Error::format("unsupported MultiPage property mask"));
    }
    let v = fields(&mut prop, mask, &[(1, 4), (2, 4)])?;
    prop.done()?;
    if v[1] as usize != count {
        return Err(Error::format("MultiPage page count differs from TabStrip"));
    }
    let mut result = Vec::new();
    for _ in 0..count {
        let id = source.u32()?;
        if id == 0 || result.contains(&id) {
            return Err(Error::format("duplicate or invalid MultiPage page ID"));
        }
        result.push(id);
    }
    source.done()?;
    Ok(result)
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

/// Built-in root controls. Parent types require separate CFB storage staging.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolboxControl {
    Label,
    CommandButton,
    TextBox,
    ComboBox,
    CheckBox,
    ListBox,
    OptionButton,
    ToggleButton,
    Image,
    ScrollBar,
    SpinButton,
    TabStrip,
    Frame,
    MultiPage,
}
impl ToolboxControl {
    pub const ALL: [Self; 14] = [
        Self::Label,
        Self::CommandButton,
        Self::TextBox,
        Self::ComboBox,
        Self::CheckBox,
        Self::ListBox,
        Self::OptionButton,
        Self::ToggleButton,
        Self::Image,
        Self::ScrollBar,
        Self::SpinButton,
        Self::TabStrip,
        Self::Frame,
        Self::MultiPage,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Label => "Label",
            Self::CommandButton => "CommandButton",
            Self::TextBox => "TextBox",
            Self::ComboBox => "ComboBox",
            Self::CheckBox => "CheckBox",
            Self::ListBox => "ListBox",
            Self::OptionButton => "OptionButton",
            Self::ToggleButton => "ToggleButton",
            Self::Image => "Image",
            Self::ScrollBar => "ScrollBar",
            Self::SpinButton => "SpinButton",
            Self::TabStrip => "TabStrip",
            Self::Frame => "Frame",
            Self::MultiPage => "MultiPage",
        }
    }
    pub(crate) fn is_parent(self) -> bool {
        matches!(self, Self::Frame | Self::MultiPage)
    }

    fn has_caption(self) -> bool {
        matches!(
            self,
            Self::Label
                | Self::CommandButton
                | Self::CheckBox
                | Self::OptionButton
                | Self::ToggleButton
        )
    }

    fn class(self) -> u16 {
        match self {
            Self::Label => 21,
            Self::CommandButton => 17,
            Self::TextBox => 23,
            Self::ComboBox => 25,
            Self::CheckBox => 26,
            Self::ListBox => 24,
            Self::OptionButton => 27,
            Self::ToggleButton => 28,
            Self::Image => 12,
            Self::ScrollBar => 47,
            Self::SpinButton => 16,
            Self::TabStrip => 18,
            Self::Frame => 14,
            Self::MultiPage => 57,
        }
    }
}
/// In-memory snapshot of a canonical streamed leaf. No VBA code or parent storage.
#[derive(Clone, Debug)]
pub struct ControlClipboard {
    kind: ToolboxControl,
    control: Control,
    object: Vec<u8>,
}
impl ControlClipboard {
    pub fn kind(&self) -> ToolboxControl {
        self.kind
    }
    pub fn position(&self) -> [i32; 2] {
        self.control.position.unwrap()
    }
    pub fn size(&self) -> [i32; 2] {
        self.control.size.unwrap()
    }
}

#[derive(Clone, Debug)]
pub enum StructureEdit {
    Add {
        kind: ToolboxControl,
        name: String,
        position: [i32; 2],
        size: [i32; 2],
    },
    /// Copy a streamed leaf with a verified canonical site and byte-exact object.
    Duplicate {
        index: usize,
        name: String,
        position: [i32; 2],
    },
    Paste {
        clipboard: ControlClipboard,
        name: String,
        position: [i32; 2],
    },
    Remove {
        index: usize,
    },
}

fn pad4(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(4), 0);
}
fn record_bytes(version: u16, body: &[u8]) -> Result<Vec<u8>> {
    let len = u16::try_from(body.len()).map_err(|_| Error::format("control record too large"))?;
    let mut out = version.to_le_bytes().to_vec();
    out.extend(len.to_le_bytes());
    out.extend(body);
    Ok(out)
}
fn add_point(out: &mut Vec<u8>, p: [i32; 2]) {
    for v in p {
        out.extend(v.to_le_bytes());
    }
}
fn tab_array(values: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for value in values {
        let count = if value.is_empty() {
            0
        } else {
            0x80000000u32 | value.len() as u32
        };
        out.extend(count.to_le_bytes());
        out.extend(value.as_bytes());
        pad4(&mut out);
    }
    out
}

fn new_tabstrip(size: [i32; 2], page_id: Option<u32>) -> Result<Vec<u8>> {
    let labels = if page_id.is_some() {
        tab_array(&["Page1", "Page2"])
    } else {
        tab_array(&["Tab1", "Tab2"])
    };
    let names = if let Some(id) = page_id {
        tab_array(&[&format!("Page{}", id + 2), &format!("Page{}", id + 3)])
    } else {
        labels.clone()
    };
    let empty = tab_array(&["", ""]);
    let mask = (1u32 << 0)
        | (1 << 4)
        | (1 << 5)
        | (1 << 15)
        | (1 << 17)
        | (1 << 19)
        | (1 << 20)
        | (1 << 21)
        | (1 << 22)
        | (1 << 23);
    let mut b = Vec::new();
    b.extend(mask.to_le_bytes());
    for v in [
        0,
        labels.len() as u32,
        empty.len() as u32,
        names.len() as u32,
        2,
        empty.len() as u32,
        2,
        empty.len() as u32,
    ] {
        b.extend(v.to_le_bytes());
    }
    add_point(&mut b, size);
    for array in [&labels, &empty, &names, &empty, &empty] {
        b.extend(array);
    }
    let mut out = record_bytes(0x0200, &b)?;
    out.extend(record_bytes(0x0200, &0u32.to_le_bytes())?);
    out.extend(3u32.to_le_bytes());
    out.extend(3u32.to_le_bytes());
    Ok(out)
}

fn object_record(kind: ToolboxControl, name: &str, size: [i32; 2]) -> Result<Vec<u8>> {
    // MS-OFORMS 2.2.1/2.2.4/2.2.5/2.3.1: explicit Size, default TextProps.
    if kind == ToolboxControl::TabStrip {
        return new_tabstrip(size, None);
    }
    if kind.is_parent() {
        return Err(Error::format("parent control needs a separate storage"));
    }
    let mut b = Vec::new();
    if let Some(size_mask) = size_only_mask(kind.class()) {
        // Image, ScrollBar and SpinButton have no TextProps.
        b.extend(size_mask.to_le_bytes());
        add_point(&mut b, size);
        return record_bytes(0x0200, &b);
    }
    if matches!(kind, ToolboxControl::Label | ToolboxControl::CommandButton) {
        b.extend(((1u32 << 3) | (1 << 5)).to_le_bytes());
        b.extend((0x80000000u32 | name.len() as u32).to_le_bytes());
        b.extend(name.as_bytes());
        pad4(&mut b);
        add_point(&mut b, size);
    } else {
        let caption = kind.has_caption();
        let mask = (1u64 << 31) | (1 << 8) | (1 << 6) | 1 | if caption { 1 << 23 } else { 0 };
        b.extend(mask.to_le_bytes());
        // VariousPropertyBits: documented defaults, with Editable set for text/combo,
        // and IntegralHeight cleared for ComboBox where it does not apply.
        let bits = match kind {
            ToolboxControl::TextBox => 0x2c80481bu32,
            ToolboxControl::ComboBox => 0x2c80401b,
            ToolboxControl::CheckBox
            | ToolboxControl::ListBox
            | ToolboxControl::OptionButton
            | ToolboxControl::ToggleButton => 0x2c80081b,
            _ => unreachable!(),
        };
        b.extend(bits.to_le_bytes());
        b.push(match kind {
            ToolboxControl::TextBox => 1,
            ToolboxControl::ListBox => 2,
            ToolboxControl::ComboBox => 3,
            ToolboxControl::CheckBox => 4,
            ToolboxControl::OptionButton => 5,
            ToolboxControl::ToggleButton => 6,
            _ => unreachable!(),
        });
        pad4(&mut b);
        if caption {
            b.extend((0x80000000u32 | name.len() as u32).to_le_bytes());
        }
        add_point(&mut b, size);
        if caption {
            b.extend(name.as_bytes());
            pad4(&mut b);
        }
    }
    let mut out = record_bytes(0x0200, &b)?;
    out.extend(record_bytes(0x0200, &0u32.to_le_bytes())?);
    Ok(out)
}

fn site_bytes(
    kind: ToolboxControl,
    name: &str,
    id: u32,
    tab: i16,
    size: usize,
    position: [i32; 2],
) -> Result<Vec<u8>> {
    let mut b = Vec::new();
    b.extend(0x1f5u32.to_le_bytes()); // name, ID, flags, object size, tab, class, position
    b.extend((0x80000000u32 | name.len() as u32).to_le_bytes());
    b.extend(id.to_le_bytes());
    b.extend(
        (if matches!(kind, ToolboxControl::Label | ToolboxControl::Image) {
            0x12u32
        } else {
            0x13
        })
        .to_le_bytes(),
    );
    b.extend(
        u32::try_from(size)
            .map_err(|_| Error::format("object size overflow"))?
            .to_le_bytes(),
    );
    b.extend(tab.to_le_bytes());
    b.extend(kind.class().to_le_bytes());
    b.extend(name.as_bytes());
    pad4(&mut b);
    add_point(&mut b, position);
    record_bytes(0, &b)
}
fn parent_site(
    class: u16,
    name: &str,
    id: u32,
    tab: i16,
    flags: u32,
    pos: [i32; 2],
) -> Result<Vec<u8>> {
    let mut b = Vec::new();
    b.extend(0x1d5u32.to_le_bytes());
    b.extend((0x80000000u32 | name.len() as u32).to_le_bytes());
    b.extend(id.to_le_bytes());
    b.extend(flags.to_le_bytes());
    b.extend(tab.to_le_bytes());
    b.extend(class.to_le_bytes());
    b.extend(name.as_bytes());
    pad4(&mut b);
    add_point(&mut b, pos);
    record_bytes(0, &b)
}

/// The next ID is also the identifier of the new child CFB storage.
pub(crate) fn next_parent_id(f: &[u8], o: &[u8]) -> Result<u32> {
    let parsed = validated_structure(f, o)?;
    let offset = parsed.max_id_offset.unwrap();
    u32::from_le_bytes(f[offset..offset + 4].try_into().unwrap())
        .checked_add(1)
        .filter(|&id| id <= i32::MAX as u32 - 3)
        .ok_or_else(|| Error::format("parent control ID exhausted"))
}

pub(crate) fn parent_form_stream(
    size: [i32; 2],
    caption: Option<&str>,
    max_id: u32,
    sites: &[Vec<u8>],
) -> Result<Vec<u8>> {
    if !valid_geometry([0, 0], size) || caption.is_some_and(|s| !s.is_ascii() || s.len() > 31) {
        return Err(Error::format("invalid parent form size or caption"));
    }
    let mut b = Vec::new();
    let mask = 0x08000c48u32 | if caption.is_some() { 1 << 19 } else { 0 };
    b.extend(mask.to_le_bytes());
    b.extend(max_id.to_le_bytes());
    b.extend(0x8004u32.to_le_bytes());
    if let Some(caption) = caption {
        b.extend((0x80000000u32 | caption.len() as u32).to_le_bytes());
    }
    b.extend(32000u32.to_le_bytes());
    add_point(&mut b, size);
    add_point(&mut b, size);
    if let Some(caption) = caption {
        b.extend(caption.as_bytes());
        pad4(&mut b);
    }
    let mut f = record_bytes(0x0400, &b)?;
    let mut records = depth_array(sites.len());
    for site in sites {
        records.extend(site);
    }
    f.extend((sites.len() as u32).to_le_bytes());
    f.extend((records.len() as u32).to_le_bytes());
    f.extend(records);
    Ok(f)
}

pub(crate) fn multipage_streams(id: u32, size: [i32; 2]) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>)> {
    let o = new_tabstrip(size, Some(id))?;
    let mut tab = Vec::new();
    tab.extend(0x1e4u32.to_le_bytes()); // unnamed internal TabStrip, default site flags
    tab.extend((id + 1).to_le_bytes());
    tab.extend((o.len() as u32).to_le_bytes());
    tab.extend(0u16.to_le_bytes());
    tab.extend(18u16.to_le_bytes());
    add_point(&mut tab, [0, 0]);
    let sites = [
        record_bytes(0, &tab)?,
        parent_site(7, &format!("Page{}", id + 2), id + 2, 1, 0x40023, [0, 0])?,
        parent_site(7, &format!("Page{}", id + 3), id + 3, 2, 0x40021, [0, 0])?,
    ];
    let f = parent_form_stream(size, None, id + 3, &sites)?;
    let mut x = Vec::new();
    for _ in 0..3 {
        x.extend(record_bytes(0x0200, &0u32.to_le_bytes())?);
    }
    let mut props = Vec::new();
    for value in [6u32, 2, id + 1] {
        props.extend(value.to_le_bytes());
    }
    x.extend(record_bytes(0x0200, &props)?);
    x.extend((id + 2).to_le_bytes());
    x.extend((id + 3).to_le_bytes());
    Ok((f, o, x))
}

fn depth_array(count: usize) -> Vec<u8> {
    let mut b = Vec::new();
    let mut left = count;
    while left > 0 {
        let n = left.min(127);
        if n == 1 {
            b.extend([0, 1]);
        } else {
            b.extend([0, 0x80 | n as u8, 1]);
        }
        left -= n;
    }
    pad4(&mut b);
    b
}

/// Generate a minimal empty FormControl with explicit highest-used ID,
/// displayed/logical size and no class table (MS-OFORMS 2.2.10).
pub(crate) fn blank_form_stream(client_twips: [i32; 2]) -> Result<Vec<u8>> {
    if client_twips.iter().any(|&v| !(300..=30000).contains(&v)) {
        return Err(Error::format("form client dimensions outside 15–1500 pt"));
    }
    let size = client_twips.map(|v| ((i64::from(v) * 2540 + 720) / 1440) as i32);
    let mut b = Vec::new();
    b.extend(0x08000c48u32.to_le_bytes()); // ID, BooleanProperties, DisplayedSize, LogicalSize, DrawBuffer
    b.extend(0u32.to_le_bytes()); // no used IDs
    b.extend(0x8004u32.to_le_bytes());
    b.extend(32000u32.to_le_bytes());
    add_point(&mut b, size);
    add_point(&mut b, size);
    let mut f = record_bytes(0x0400, &b)?;
    f.extend([0; 8]); // CountOfSites and CountOfBytes
    validated_structure(&f, &[])?;
    Ok(f)
}

fn validated_structure(f: &[u8], o: &[u8]) -> Result<ParsedLayout> {
    let parsed = parse_layout(f, o)?;
    if parsed.site_end != f.len() {
        return Err(Error::format(
            "structural edits do not support trailing form extension data",
        ));
    }
    let offset = parsed
        .max_id_offset
        .ok_or_else(|| Error::format("structural edits require explicit NextAvailableID"))?;
    let max_id = u32::from_le_bytes(f[offset..offset + 4].try_into().unwrap());
    let mut ids = std::collections::BTreeSet::new();
    let mut names = std::collections::BTreeSet::new();
    let mut tabs = std::collections::BTreeSet::new();
    for ((c, _), r) in parsed.controls.iter().zip(&parsed.records) {
        let parent = matches!(c.class_index, 14 | 57)
            && c.depth == 0
            && c.position.is_some()
            && r.meta.flags == 0x40023
            && r.object.is_empty();
        let streamed = editable(c)
            && matches!(c.class_index, 12 | 16..=18 | 21 | 23..=28 | 47)
            && r.meta.flags & 0x10 != 0;
        if !(parent || streamed)
            || r.meta.group != 0
            || !c.name.is_ascii()
            || !crate::vbeform::identifier(&c.name)
            || !names.insert(c.name.to_ascii_lowercase())
        {
            return Err(Error::format(
                "structural edits require known, ungrouped root controls",
            ));
        }
        let id = r
            .meta
            .id
            .ok_or_else(|| Error::format("missing control ID"))?;
        let tab = r
            .meta
            .tab
            .ok_or_else(|| Error::format("missing TabIndex"))?;
        if id == 0
            || id > max_id
            || id > i32::MAX as u32
            || !ids.insert(id)
            || tab < 0
            || !tabs.insert(tab)
        {
            return Err(Error::format("invalid or duplicate control ID/TabIndex"));
        }
    }
    if tabs.iter().copied().ne(0..parsed.records.len() as i16) {
        return Err(Error::format(
            "structural edits require contiguous TabIndex",
        ));
    }
    Ok(parsed)
}

pub(crate) fn structure_supported(f: &[u8], o: &[u8]) -> bool {
    validated_structure(f, o).is_ok()
}

/// Verify the generated leaf header and supported, flat streamed controls.
pub(crate) fn generated_leaf_ids(
    f: &[u8],
    o: &[u8],
    empty: &[u8],
    minimum: u32,
) -> Result<Vec<u32>> {
    let parsed = validated_structure(f, o)?;
    let template = validated_structure(empty, &[])?;
    let offset = parsed.max_id_offset.unwrap();
    let high = max_control_id(f, o)?;
    if high < minimum
        || parsed.count_offset != template.count_offset
        || parsed.max_id_offset != template.max_id_offset
        || f[..offset] != empty[..offset]
        || f[offset + 4..parsed.count_offset] != empty[offset + 4..template.count_offset]
        || parsed.controls.iter().any(|(c, _)| !editable(c))
    {
        return Err(Error::format("unrecognized generated container leaf"));
    }
    let ids = parsed
        .records
        .iter()
        .map(|r| r.meta.id.unwrap())
        .collect::<Vec<_>>();
    if ids.iter().any(|id| *id <= minimum) {
        return Err(Error::format("container child ID overlaps its parent"));
    }
    Ok(ids)
}

pub(crate) fn structure_ids(f: &[u8], o: &[u8]) -> Result<Vec<u32>> {
    Ok(validated_structure(f, o)?
        .records
        .iter()
        .map(|r| r.meta.id.unwrap())
        .collect())
}

/// Return indices in stored TabIndex order, independent of object stream order.
pub(crate) fn tab_order(f: &[u8], o: &[u8]) -> Result<Vec<usize>> {
    let parsed = validated_structure(f, o)?;
    let mut order = vec![0; parsed.records.len()];
    for (i, record) in parsed.records.iter().enumerate() {
        order[record.meta.tab.unwrap() as usize] = i;
    }
    Ok(order)
}

/// Change only verified Site TabIndex fields. A permutation is required;
/// object bytes, order, name, geometry, runtime flags and IDs are untouched.
pub(crate) fn edit_tab_order(f: &[u8], o: &[u8], order: &[usize]) -> Result<Vec<u8>> {
    let parsed = validated_structure(f, o)?;
    if order.len() != parsed.records.len() {
        return Err(Error::format("invalid tab order length"));
    }
    let mut used = vec![false; order.len()];
    let mut nf = f.to_vec();
    for (tab, &index) in order.iter().enumerate() {
        let seen = used
            .get_mut(index)
            .ok_or_else(|| Error::format("unknown tab order index"))?;
        if *seen {
            return Err(Error::format("duplicate tab order index"));
        }
        *seen = true;
        let record = &parsed.records[index];
        let at = parsed.count_offset + 8 + record.meta.tab_offset.unwrap();
        nf[at..at + 2].copy_from_slice(&(tab as i16).to_le_bytes());
    }
    if nf == f {
        return Err(Error::format("no changed tab order"));
    }
    if tab_order(&nf, o)? != order || controls(&nf, o)? != controls(f, o)? {
        return Err(Error::format("tab order verification failed"));
    }
    Ok(nf)
}

pub(crate) fn max_control_id(f: &[u8], o: &[u8]) -> Result<u32> {
    let parsed = validated_structure(f, o)?;
    let offset = parsed.max_id_offset.unwrap();
    let id = u32::from_le_bytes(f[offset..offset + 4].try_into().unwrap());
    if id > i32::MAX as u32 {
        return Err(Error::format("invalid highest control ID"));
    }
    Ok(id)
}

pub(crate) fn set_max_control_id(f: &mut [u8], o: &[u8], id: u32) -> Result<()> {
    let old = max_control_id(f, o)?;
    if id < old || id > i32::MAX as u32 {
        return Err(Error::format("invalid new highest control ID"));
    }
    let offset = validated_structure(f, o)?.max_id_offset.unwrap();
    f[offset..offset + 4].copy_from_slice(&id.to_le_bytes());
    Ok(())
}

/// Rebuild only the site array and object stream, preserving each unaffected site/object
/// record exactly except required TabIndex renumbering. Reparse and compare independently.
/// Capture only an exact canonical site and its bounded object bytes.
pub(crate) fn copy_leaf(f: &[u8], o: &[u8], index: usize) -> Result<ControlClipboard> {
    let parsed = validated_structure(f, o)?;
    let r = parsed
        .records
        .get(index)
        .ok_or_else(|| Error::format("unknown copy source"))?;
    let old = &parsed.controls[index].0;
    let kind = ToolboxControl::ALL
        .into_iter()
        .find(|kind| !kind.is_parent() && kind.class() == old.class_index)
        .ok_or_else(|| Error::format("only supported streamed leaf controls can be copied"))?;
    let object = &o[r.object.clone()];
    if !editable(old) || object.len() > 2 * 1024 * 1024 {
        return Err(Error::format("unsupported or oversized clipboard control"));
    }
    let original_site = site_bytes(
        kind,
        &old.name,
        r.meta.id.unwrap(),
        r.meta.tab.unwrap(),
        object.len(),
        old.position.unwrap(),
    )?;
    if f[r.site.clone()] != original_site {
        return Err(Error::format("copy requires a canonical streamed site"));
    }
    Ok(ControlClipboard {
        kind,
        control: old.clone(),
        object: object.to_vec(),
    })
}

pub(crate) fn edit_structure(
    f: &[u8],
    o: &[u8],
    edit: &StructureEdit,
) -> Result<(Vec<u8>, Vec<u8>, Vec<Control>)> {
    let parsed = validated_structure(f, o)?;
    let mut expected = parsed
        .controls
        .iter()
        .map(|(c, _)| c.clone())
        .collect::<Vec<_>>();
    let mut count = expected.len();
    let mut prefix = f[..parsed.count_offset].to_vec();
    let max_offset = parsed.max_id_offset.unwrap();
    let max_id = u32::from_le_bytes(prefix[max_offset..max_offset + 4].try_into().unwrap());
    let mut appended = None;
    let mut removed = None;
    match edit {
        StructureEdit::Add {
            kind,
            name,
            position,
            size,
        } => {
            if count >= MAX_SITES
                || !name.is_ascii()
                || !crate::vbeform::identifier(name)
                || !name.strip_prefix(kind.name()).is_some_and(|suffix| {
                    !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit())
                })
                || expected.iter().any(|c| c.name.eq_ignore_ascii_case(name))
                || !valid_geometry(*position, *size)
            {
                return Err(Error::format(
                    "invalid, duplicate or out-of-range new control",
                ));
            }
            let id = max_id
                .checked_add(1)
                .filter(|n| *n <= i32::MAX as u32)
                .ok_or_else(|| Error::format("control ID exhausted"))?;
            let high_id = id
                .checked_add(if *kind == ToolboxControl::MultiPage {
                    3
                } else {
                    0
                })
                .filter(|&n| n <= i32::MAX as u32)
                .ok_or_else(|| Error::format("control ID exhausted"))?;
            prefix[max_offset..max_offset + 4].copy_from_slice(&high_id.to_le_bytes());
            let (site, object) = if kind.is_parent() {
                (
                    parent_site(kind.class(), name, id, count as i16, 0x40023, *position)?,
                    Vec::new(),
                )
            } else {
                let object = object_record(*kind, name, *size)?;
                let site = site_bytes(*kind, name, id, count as i16, object.len(), *position)?;
                (site, object)
            };
            appended = Some((site, object));
            expected.push(Control {
                name: name.clone(),
                class_index: kind.class(),
                depth: 0,
                position: Some(*position),
                size: (!kind.is_parent()).then_some(*size),
                caption: kind.has_caption().then(|| name.clone()),
                value: None,
                detail_warning: kind
                    .is_parent()
                    .then(|| "Embedded parent control storage".into()),
            });
            count += 1;
        }
        StructureEdit::Duplicate {
            index,
            name,
            position,
        } => {
            let r = parsed
                .records
                .get(*index)
                .ok_or_else(|| Error::format("unknown duplicate source"))?;
            let old = &expected[*index];
            let kind = ToolboxControl::ALL
                .into_iter()
                .find(|kind| !kind.is_parent() && kind.class() == old.class_index)
                .ok_or_else(|| {
                    Error::format("only supported streamed leaf controls can be duplicated")
                })?;
            if !editable(old)
                || count >= MAX_SITES
                || !name.is_ascii()
                || !crate::vbeform::identifier(name)
                || !name.strip_prefix(kind.name()).is_some_and(|suffix| {
                    !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit())
                })
                || expected.iter().any(|c| c.name.eq_ignore_ascii_case(name))
                || !valid_geometry(*position, old.size.unwrap())
            {
                return Err(Error::format("invalid duplicate name or geometry"));
            }
            let object = &o[r.object.clone()];
            // Never drop opaque Site properties such as bindings, tags or grouping.
            // Only a byte-identical canonical generated site is eligible.
            let original_site = site_bytes(
                kind,
                &old.name,
                r.meta.id.unwrap(),
                r.meta.tab.unwrap(),
                object.len(),
                old.position.unwrap(),
            )?;
            if f[r.site.clone()] != original_site {
                return Err(Error::format(
                    "duplicate requires a canonical streamed site",
                ));
            }
            let id = max_id
                .checked_add(1)
                .filter(|&n| n <= i32::MAX as u32)
                .ok_or_else(|| Error::format("control ID exhausted"))?;
            prefix[max_offset..max_offset + 4].copy_from_slice(&id.to_le_bytes());
            let site = site_bytes(kind, name, id, count as i16, object.len(), *position)?;
            appended = Some((site, object.to_vec()));
            let mut clone = old.clone();
            clone.name = name.clone();
            clone.position = Some(*position);
            expected.push(clone);
            count += 1;
        }
        StructureEdit::Paste {
            clipboard,
            name,
            position,
        } => {
            let kind = clipboard.kind();
            if count >= MAX_SITES
                || !name.is_ascii()
                || !crate::vbeform::identifier(name)
                || !name.strip_prefix(kind.name()).is_some_and(|suffix| {
                    !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit())
                })
                || expected.iter().any(|c| c.name.eq_ignore_ascii_case(name))
                || !valid_geometry(*position, clipboard.size())
            {
                return Err(Error::format("invalid paste name or geometry"));
            }
            let id = max_id
                .checked_add(1)
                .filter(|&n| n <= i32::MAX as u32)
                .ok_or_else(|| Error::format("control ID exhausted"))?;
            prefix[max_offset..max_offset + 4].copy_from_slice(&id.to_le_bytes());
            let site = site_bytes(
                kind,
                name,
                id,
                count as i16,
                clipboard.object.len(),
                *position,
            )?;
            appended = Some((site, clipboard.object.clone()));
            let mut clone = clipboard.control.clone();
            clone.name = name.clone();
            clone.position = Some(*position);
            expected.push(clone);
            count += 1;
        }
        StructureEdit::Remove { index } => {
            let r = parsed
                .records
                .get(*index)
                .ok_or_else(|| Error::format("unknown control index"))?;
            if matches!(expected[*index].class_index, 14 | 57) {
                return Err(Error::format(
                    "container deletion requires a verified subtree removal",
                ));
            }
            removed = Some((*index, r.meta.tab.unwrap()));
            expected.remove(*index);
            count -= 1;
        }
    }
    let mut sites = depth_array(count);
    let mut objects = Vec::new();
    for (i, r) in parsed.records.iter().enumerate() {
        if removed.is_some_and(|(index, _)| index == i) {
            continue;
        }
        let mut bytes = f[r.site.clone()].to_vec();
        if let Some((_, tab)) = removed {
            let old = r.meta.tab.unwrap();
            if old > tab {
                // Stored TabIndex offset is relative to the Sites array.
                let at = parsed.count_offset + 8 + r.meta.tab_offset.unwrap() - r.site.start;
                bytes[at..at + 2].copy_from_slice(&(old - 1).to_le_bytes());
            }
        }
        sites.extend(bytes);
        objects.extend_from_slice(&o[r.object.clone()]);
    }
    if let Some((site, object)) = appended {
        sites.extend(site);
        objects.extend(object);
    }
    prefix.extend((count as u32).to_le_bytes());
    prefix.extend(
        u32::try_from(sites.len())
            .map_err(|_| Error::format("site length overflow"))?
            .to_le_bytes(),
    );
    prefix.extend(sites);
    prefix.extend_from_slice(&f[parsed.site_end..]);
    let after = validated_structure(&prefix, &objects)?;
    if after.controls.iter().map(|(c, _)| c).ne(expected.iter()) {
        return Err(Error::format("structural edit verification failed"));
    }
    Ok((prefix, objects, expected))
}

/// Bounded text properties; ComboBox values may be list-bound and are read-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextProperty {
    Caption,
    Value,
}

pub(crate) fn text_property(c: &Control, object: &[u8]) -> Result<TextProperty> {
    let mut checked = c.clone();
    details(&mut checked, object)?;
    match c.class_index {
        17 | 21 => Ok(TextProperty::Caption),
        23 | 26..=28 => {
            let mut source = Read::new(object);
            let mut r = source.record(0x0200)?;
            let mask = u64::from(r.u32()?) | (u64::from(r.u32()?) << 32);
            let v = fields(&mut r, mask, object_layout(c.class_index))?;
            let style = if has(mask, 6) { v[6] } else { 1 };
            let expected = match c.class_index {
                23 => 1,
                26 => 4,
                27 => 5,
                28 => 6,
                _ => unreachable!(),
            };
            if style != expected {
                return Err(Error::format("control class and DisplayStyle differ"));
            }
            if c.class_index != 23 {
                return Ok(TextProperty::Caption);
            }
            if v[9] != 0 || v[3] != 0 || has(mask, 11) || has(mask, 12) {
                return Err(Error::format("password or restricted TextBox"));
            }
            Ok(TextProperty::Value)
        }
        _ => Err(Error::format("unsupported text property")),
    }
}

fn site_text_property(c: &Control, site: &[u8], object: &[u8]) -> Result<TextProperty> {
    let property = text_property(c, object)?;
    let mask = u32::from_le_bytes(site[4..8].try_into().unwrap());
    if property == TextProperty::Value && mask & ((1 << 13) | (1 << 14)) != 0 {
        return Err(Error::format("bound TextBox value is read-only"));
    }
    Ok(property)
}

pub(crate) fn text_properties(f: &[u8], o: &[u8]) -> Result<Vec<Option<TextProperty>>> {
    let p = validated_structure(f, o)?;
    Ok(p.controls
        .iter()
        .zip(p.records)
        .map(|((c, _), r)| site_text_property(c, &f[r.site], &o[r.object]).ok())
        .collect())
}

/// Rebuild the selected record's documented DataBlock, replacing exactly one
/// ExtraDataBlock string. Keep the opaque, size-independent stream tail verbatim.
fn rewrite_text(
    c: &Control,
    object: &[u8],
    property: TextProperty,
    value: &str,
) -> Result<Vec<u8>> {
    if text_property(c, object)? != property
        || value.encode_utf16().count() > 1024
        || value.chars().any(char::is_control)
    {
        return Err(Error::format("unsupported or out-of-range text property"));
    }
    let morph = !matches!(c.class_index, 17 | 21);
    let mut source = Read::new(object);
    let mut r = source.record(0x0200)?;
    let mut mask = u64::from(r.u32()?);
    if morph {
        mask |= u64::from(r.u32()?) << 32;
    }
    let bit = if !morph {
        3
    } else if property == TextProperty::Caption {
        23
    } else {
        22
    };
    let layout = object_layout(c.class_index);
    let mut v = fields(&mut r, mask, layout)?;
    let extra_start = r.pos;
    if morph {
        r.point()?;
        if bit == 23 && has(mask, 22) {
            r.string(v[22])?;
        }
    }
    let start = r.pos;
    if has(mask, bit) {
        r.string(v[bit])?;
    }
    let end = r.pos;

    let mut encoded = Vec::new();
    if value.is_empty() {
        mask &= !(1 << bit);
    } else {
        mask |= 1 << bit;
        // Compressed fmString omits zero high bytes; otherwise use UTF-16LE.
        if value.chars().all(|c| u32::from(c) <= 255) {
            encoded.extend(value.chars().map(|c| c as u8));
            v[bit] = 0x8000_0000 | encoded.len() as u32;
        } else {
            encoded.extend(value.encode_utf16().flat_map(u16::to_le_bytes));
            v[bit] = encoded.len() as u32;
        }
        pad4(&mut encoded);
    }
    let mut body = Vec::new();
    if morph {
        body.extend(mask.to_le_bytes());
    } else {
        body.extend((mask as u32).to_le_bytes());
    }
    for &(b, n) in layout {
        if has(mask, b) {
            body.resize(body.len().next_multiple_of(n), 0);
            body.extend(&v[b].to_le_bytes()[..n]);
        }
    }
    pad4(&mut body);
    body.extend_from_slice(&r.bytes[extra_start..start]);
    body.extend(encoded);
    body.extend_from_slice(&r.bytes[end..]);
    let mut result = record_bytes(0x0200, &body)?;
    result.extend_from_slice(&object[source.pos..]);
    Ok(result)
}

pub(crate) fn edit_text(
    f: &[u8],
    o: &[u8],
    index: usize,
    property: TextProperty,
    value: &str,
) -> Result<(Vec<u8>, Vec<u8>, Vec<Control>)> {
    let p = validated_structure(f, o)?;
    let (control, _) = p
        .controls
        .get(index)
        .ok_or_else(|| Error::format("unknown control"))?;
    let old = match property {
        TextProperty::Caption => &control.caption,
        TextProperty::Value => &control.value,
    };
    if old.as_deref().unwrap_or("") == value {
        return Err(Error::format("no changed text property"));
    }
    let r = &p.records[index];
    if site_text_property(control, &f[r.site.clone()], &o[r.object.clone()])? != property {
        return Err(Error::format("unsupported text property"));
    }
    let object = rewrite_text(control, &o[r.object.clone()], property, value)?;
    let mut new_o = o.to_vec();
    new_o.splice(r.object.clone(), object.iter().copied());
    let mut new_f = f.to_vec();
    // Site mask is followed by 4-byte fields 0..5, with ObjectStreamSize bit 5.
    let mask = u32::from_le_bytes(f[r.site.start + 4..r.site.start + 8].try_into().unwrap());
    if mask & (1 << 5) == 0 {
        return Err(Error::format("missing ObjectStreamSize"));
    }
    let offset = r.site.start + 8 + 4 * (mask & 0x1f).count_ones() as usize;
    new_f[offset..offset + 4].copy_from_slice(&(object.len() as u32).to_le_bytes());
    let mut expected = p.controls.into_iter().map(|(c, _)| c).collect::<Vec<_>>();
    let replacement = (!value.is_empty()).then(|| value.to_owned());
    match property {
        TextProperty::Caption => expected[index].caption = replacement,
        TextProperty::Value => expected[index].value = replacement,
    }
    let after = validated_structure(&new_f, &new_o)?;
    if after.controls.iter().map(|(c, _)| c).ne(expected.iter()) {
        return Err(Error::format("text property verification failed"));
    }
    Ok((new_f, new_o, expected))
}

/// Persisted style values. Absent colors use the host's default palette; raw
/// non-RGB OLE_COLOR values are kept intact until explicitly replaced or reset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyleProperties {
    pub fore_color: Option<u32>,
    pub back_color: Option<u32>,
    pub list_width: Option<u32>,
    pub tab_index: i16,
    pub font: Option<FontProperties>,
}

/// A verified TextProps record. Effects are the low four documented bits;
/// other effects, charset, pitch, alignment and weight are preserved internally.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontProperties {
    pub name: String,
    pub height_twips: u32,
    pub effects: u8,
}

const FONT_LAYOUT: &[(usize, usize)] = &[(0, 4), (1, 4), (2, 4), (4, 1), (5, 1), (6, 1), (7, 2)];

fn object_fields<'a>(
    c: &Control,
    object: &'a [u8],
) -> Result<(Read<'a>, Read<'a>, u64, [u32; 64])> {
    if size_only_mask(c.class_index).is_some() || c.class_index == 18 {
        return Err(Error::format(
            "non-text control appearance editing is unavailable",
        ));
    }
    let mut checked = c.clone();
    details(&mut checked, object)?;
    let mut source = Read::new(object);
    let mut body = source.record(0x0200)?;
    let mut mask = u64::from(body.u32()?);
    if !matches!(c.class_index, 17 | 21) {
        mask |= u64::from(body.u32()?) << 32;
    }
    let v = fields(&mut body, mask, object_layout(c.class_index))?;
    if !matches!(c.class_index, 17 | 21) {
        let style = if has(mask, 6) { v[6] } else { 1 };
        let matching = match c.class_index {
            23 => style == 1,
            24 => style == 2,
            25 => matches!(style, 3 | 7),
            26 => style == 4,
            27 => style == 5,
            28 => style == 6,
            _ => false,
        };
        if !matching {
            return Err(Error::format("control class and DisplayStyle differ"));
        }
    }
    Ok((source, body, mask, v))
}

fn font_record<'a>(
    source: &mut Read<'a>,
    class: u16,
    mask: u64,
    v: &[u32; 64],
) -> Result<(u64, [u32; 64], FontProperties)> {
    // Limit to exactly one TextProps after the main record, without extra
    // picture/MouseIcon or MorphData column records (MS-OFORMS 2.2.5.6).
    let extra = match class {
        17 => has(mask, 7) || has(mask, 10),
        21 => has(mask, 10) || has(mask, 12),
        _ => has(mask, 27) || has(mask, 28) || v[15] != 0,
    };
    if extra {
        return Err(Error::format(
            "TextProps with additional stream records are read-only",
        ));
    }
    let mut r = source.record(0x0200)?;
    source.done()?;
    let mask = u64::from(r.u32()?);
    if mask & !0xf7 != 0 {
        return Err(Error::format("unknown TextProps flags"));
    }
    let v = fields(&mut r, mask, FONT_LAYOUT)?;
    let name = if has(mask, 0) {
        r.string(v[0])?
    } else {
        "MS Sans Serif".into()
    };
    r.done()?;
    let height = if has(mask, 2) { v[2] } else { 160 };
    if name.is_empty() || name.chars().any(char::is_control) || height == 0 || height > 4_294_967 {
        return Err(Error::format("invalid persisted font"));
    }
    Ok((
        mask,
        v,
        FontProperties {
            name,
            height_twips: height,
            effects: (v[1] & 15) as u8,
        },
    ))
}

fn style_for(c: &Control, record: &SiteRecord, object: &[u8]) -> Result<StyleProperties> {
    let (mut source, _, mask, v) = object_fields(c, object)?;
    let fore = if matches!(c.class_index, 17 | 21) {
        0
    } else {
        2
    };
    let font = font_record(&mut source, c.class_index, mask, &v)
        .ok()
        .map(|(_, _, f)| f);
    Ok(StyleProperties {
        fore_color: has(mask, fore).then_some(v[fore]),
        back_color: has(mask, 1).then_some(v[1]),
        list_width: (c.class_index == 25).then_some(v[10]),
        tab_index: record
            .meta
            .tab
            .ok_or_else(|| Error::format("missing tab index"))?,
        font,
    })
}

pub(crate) fn style_properties(f: &[u8], o: &[u8]) -> Result<Vec<Option<StyleProperties>>> {
    let p = validated_structure(f, o)?;
    Ok(p.controls
        .iter()
        .zip(&p.records)
        .map(|((c, _), r)| style_for(c, r, &o[r.object.clone()]).ok())
        .collect())
}

fn set_field(mask: &mut u64, v: &mut [u32; 64], bit: usize, value: Option<u32>) {
    if let Some(value) = value {
        *mask |= 1 << bit;
        v[bit] = value;
    } else {
        *mask &= !(1 << bit);
    }
}
fn pack_fields(mask: u64, v: &[u32; 64], layout: &[(usize, usize)], wide: bool) -> Vec<u8> {
    let mut b = if wide {
        mask.to_le_bytes().to_vec()
    } else {
        (mask as u32).to_le_bytes().to_vec()
    };
    for &(bit, n) in layout {
        if has(mask, bit) {
            b.resize(b.len().next_multiple_of(n), 0);
            b.extend(&v[bit].to_le_bytes()[..n]);
        }
    }
    pad4(&mut b);
    b
}
fn rewrite_font(
    source: &mut Read<'_>,
    class: u16,
    mask: u64,
    v: &[u32; 64],
    next: &FontProperties,
) -> Result<Vec<u8>> {
    let (mut fm, mut fv, old) = font_record(source, class, mask, v)?;
    if next.name.is_empty()
        || next.name.encode_utf16().count() > 128
        || next.name.chars().any(char::is_control)
        || !(20..=1440).contains(&next.height_twips)
        || next.effects > 15
    {
        return Err(Error::format(
            "font name, size or effects outside editable range",
        ));
    }
    let mut name = Vec::new();
    if next.name == "MS Sans Serif" {
        set_field(&mut fm, &mut fv, 0, None);
    } else {
        let flag = if next.name.chars().all(|c| u32::from(c) <= 255) {
            name.extend(next.name.chars().map(|c| c as u8));
            0x80000000 | name.len() as u32
        } else {
            name.extend(next.name.encode_utf16().flat_map(u16::to_le_bytes));
            name.len() as u32
        };
        set_field(&mut fm, &mut fv, 0, Some(flag));
        pad4(&mut name);
    }
    set_field(
        &mut fm,
        &mut fv,
        2,
        (next.height_twips != 160).then_some(next.height_twips),
    );
    let effects = (fv[1] & !15) | u32::from(next.effects);
    set_field(&mut fm, &mut fv, 1, (effects != 0).then_some(effects));
    if (old.effects ^ next.effects) & 1 != 0 {
        // Keep the legacy weight consistent with the new Bold bit.
        set_field(&mut fm, &mut fv, 7, (next.effects & 1 != 0).then_some(700));
    }
    let mut b = pack_fields(fm, &fv, FONT_LAYOUT, false);
    b.extend(name);
    record_bytes(0x0200, &b)
}

/// Atomic edit of one control's appearance and tab order. Reparse and compare
/// every control and style; all non-target object records remain verbatim.
pub(crate) fn edit_style(
    f: &[u8],
    o: &[u8],
    index: usize,
    next: &StyleProperties,
) -> Result<(Vec<u8>, Vec<u8>)> {
    let p = validated_structure(f, o)?;
    let mut expected = style_properties(f, o)?;
    let old = expected
        .get(index)
        .and_then(Option::as_ref)
        .ok_or_else(|| Error::format("unavailable style"))?
        .clone();
    if &old == next {
        return Err(Error::format("no changed style"));
    }
    if next.tab_index < 0
        || usize::from(next.tab_index as u16) >= p.records.len()
        || (next.fore_color != old.fore_color && next.fore_color.is_some_and(|v| v > 0xffffff))
        || (next.back_color != old.back_color && next.back_color.is_some_and(|v| v > 0xffffff))
        || (next.list_width != old.list_width
            && (old.list_width.is_none() || next.list_width.is_none_or(|v| v > 1_000_000)))
        || (next.font.is_some() != old.font.is_some())
    {
        return Err(Error::format("invalid appearance edit"));
    }
    let r = &p.records[index];
    let (c, _) = &p.controls[index];
    let object = &o[r.object.clone()];
    let (mut source, body, mut mask, mut v) = object_fields(c, object)?;
    let mut nf = f.to_vec();
    let mut no = o.to_vec();
    let fore = if matches!(c.class_index, 17 | 21) {
        0
    } else {
        2
    };
    let mut new_object = Vec::new();
    if next.fore_color != old.fore_color
        || next.back_color != old.back_color
        || next.list_width != old.list_width
    {
        if next.fore_color != old.fore_color {
            set_field(&mut mask, &mut v, fore, next.fore_color);
        }
        if next.back_color != old.back_color {
            set_field(&mut mask, &mut v, 1, next.back_color);
        }
        if next.list_width != old.list_width {
            set_field(&mut mask, &mut v, 10, next.list_width.filter(|&x| x != 0));
        }
        let mut b = pack_fields(
            mask,
            &v,
            object_layout(c.class_index),
            !matches!(c.class_index, 17 | 21),
        );
        b.extend_from_slice(&body.bytes[body.pos..]);
        new_object = record_bytes(0x0200, &b)?;
    } else {
        new_object.extend_from_slice(&object[..source.pos]);
    }
    let tail = source.pos;
    if next.font != old.font {
        new_object.extend(rewrite_font(
            &mut source,
            c.class_index,
            mask,
            &v,
            next.font.as_ref().unwrap(),
        )?);
    } else {
        new_object.extend_from_slice(&object[tail..]);
    }

    if new_object != object {
        no.splice(r.object.clone(), new_object.iter().copied());
        let site_mask =
            u32::from_le_bytes(f[r.site.start + 4..r.site.start + 8].try_into().unwrap());
        if site_mask & (1 << 5) == 0 {
            return Err(Error::format("missing ObjectStreamSize"));
        }
        let offset = r.site.start + 8 + 4 * (site_mask & 0x1f).count_ones() as usize;
        nf[offset..offset + 4].copy_from_slice(&(new_object.len() as u32).to_le_bytes());
    }
    for (i, rec) in p.records.iter().enumerate() {
        let tab = rec.meta.tab.unwrap();
        let new_tab = if i == index {
            next.tab_index
        } else if old.tab_index < next.tab_index && tab > old.tab_index && tab <= next.tab_index {
            tab - 1
        } else if old.tab_index > next.tab_index && tab >= next.tab_index && tab < old.tab_index {
            tab + 1
        } else {
            tab
        };
        if new_tab != tab {
            let at = p.count_offset + 8 + rec.meta.tab_offset.unwrap();
            nf[at..at + 2].copy_from_slice(&new_tab.to_le_bytes());
            if let Some(s) = &mut expected[i] {
                s.tab_index = new_tab;
            }
        }
    }
    expected[index] = Some(next.clone());
    let after = validated_structure(&nf, &no)?;
    if after
        .controls
        .iter()
        .map(|(c, _)| c)
        .ne(p.controls.iter().map(|(c, _)| c))
        || style_properties(&nf, &no)? != expected
    {
        return Err(Error::format("appearance verification failed"));
    }
    Ok((nf, no))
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
    // Independently constructed flat original with explicit IDs and tab order.
    fn structural_fixture() -> (Vec<u8>, Vec<u8>) {
        let o = button();
        let mut b = Vec::new();
        u32(&mut b, 0x1f5);
        u32(&mut b, 0x80000003);
        u32(&mut b, 7);
        u32(&mut b, 0x13);
        u32(&mut b, o.len() as u32);
        u16(&mut b, 0);
        u16(&mut b, 17);
        b.extend(b"Run\0");
        u32(&mut b, 100);
        u32(&mut b, 200);
        let mut sites = vec![0, 1, 0, 0];
        sites.extend(record(0, &b));
        let mut form = Vec::new();
        u32(&mut form, 0x08000048);
        u32(&mut form, 9); // highest used ID, not necessarily a current control
        u32(&mut form, 0x8004);
        u32(&mut form, 32000);
        let mut f = record(0x0400, &form);
        u32(&mut f, 1);
        u32(&mut f, sites.len() as u32);
        f.extend(sites);
        (f, o)
    }
    #[test]
    fn appearance_roundtrip_and_tab_reorder_preserve_other_objects() {
        let (mut f, mut o) = structural_fixture();
        for (kind, name) in [
            (ToolboxControl::ComboBox, "ComboBox1"),
            (ToolboxControl::Label, "Label1"),
        ] {
            (f, o, _) = edit_structure(
                &f,
                &o,
                &StructureEdit::Add {
                    kind,
                    name: name.into(),
                    position: [100, 200],
                    size: [1200, 600],
                },
            )
            .unwrap();
        }
        let original = style_properties(&f, &o).unwrap();
        assert_eq!(original[0].as_ref().unwrap().font, None);
        let mut next = original[1].clone().unwrap();
        assert_eq!(next.list_width, Some(0));
        next.fore_color = Some(0x00332211);
        next.back_color = Some(0x00665544);
        next.list_width = Some(6350); // 180 points
        next.tab_index = 0;
        next.font = Some(FontProperties {
            name: "Тест".into(),
            height_twips: 180,
            effects: 3,
        });
        let (nf, no) = edit_style(&f, &o, 1, &next).unwrap();
        let old = parse_layout(&f, &o).unwrap();
        let new = parse_layout(&nf, &no).unwrap();
        for index in [0, 2] {
            assert_eq!(
                o[old.records[index].object.clone()],
                no[new.records[index].object.clone()]
            );
        }
        assert_eq!(
            f[old.records[2].site.clone()],
            nf[new.records[2].site.clone()]
        );
        let styles = style_properties(&nf, &no).unwrap();
        assert_eq!(styles[1], Some(next.clone()));
        assert_eq!(styles[0].as_ref().unwrap().tab_index, 1);
        assert_eq!(styles[2].as_ref().unwrap().tab_index, 2);
        // Verify the binary field values, not just the rendered model.
        let (c, _) = &new.controls[1];
        let (mut source, _, mask, v) =
            object_fields(c, &no[new.records[1].object.clone()]).unwrap();
        assert!(has(mask, 1) && has(mask, 2) && has(mask, 10));
        assert_eq!((v[1], v[2], v[10]), (0x665544, 0x332211, 6350));
        let (_, fv, font) = font_record(&mut source, c.class_index, mask, &v).unwrap();
        assert_eq!(fv[7], 700);
        assert_eq!(font, next.font.clone().unwrap());
        // Move it to the end and reset style properties.
        next = original[1].clone().unwrap();
        next.tab_index = 2;
        let (back_f, back_o) = edit_style(&nf, &no, 1, &next).unwrap();
        assert_eq!(back_o, o);
        assert_eq!(
            style_properties(&back_f, &back_o)
                .unwrap()
                .iter()
                .map(|s| s.as_ref().unwrap().tab_index)
                .collect::<Vec<_>>(),
            vec![0, 2, 1]
        );
        let mut invalid = next.clone();
        invalid.fore_color = Some(0x80000005);
        assert!(edit_style(&back_f, &back_o, 1, &invalid).is_err());
        invalid = next.clone();
        invalid.tab_index = 3;
        assert!(edit_style(&back_f, &back_o, 1, &invalid).is_err());
        invalid = next.clone();
        invalid.font.as_mut().unwrap().height_twips = 0;
        assert!(edit_style(&back_f, &back_o, 1, &invalid).is_err());
        assert!(edit_style(&back_f, &back_o, 1, &next).is_err());
    }

    #[test]
    fn style_preserves_opaque_tail_and_rejects_unavailable_font_and_list_width() {
        let (f, mut o) = structural_fixture();
        let mut f = f;
        let p = parse_layout(&f, &o).unwrap();
        let offset = p.records[0].site.start + 20;
        o.extend([0x99, 0x87, 0x12, 0x34]);
        f[offset..offset + 4].copy_from_slice(&(o.len() as u32).to_le_bytes());
        let next = style_properties(&f, &o).unwrap()[0].clone().unwrap();
        assert_eq!(next.font, None);
        let mut invalid = next.clone();
        invalid.font = Some(FontProperties {
            name: "Segoe UI".into(),
            height_twips: 180,
            effects: 0,
        });
        assert!(edit_style(&f, &o, 0, &invalid).is_err());
        invalid = next.clone();
        invalid.list_width = Some(1234);
        assert!(edit_style(&f, &o, 0, &invalid).is_err());
        let mut change = next;
        change.fore_color = Some(0x123456);
        let (nf, no) = edit_style(&f, &o, 0, &change).unwrap();
        assert!(no.ends_with(&[0x99, 0x87, 0x12, 0x34]));
        assert_eq!(style_properties(&nf, &no).unwrap()[0], Some(change));
    }

    #[test]
    fn text_properties_roundtrip_unicode_and_missing_defaults() {
        let (f, mut o) = structural_fixture();
        // Opaque TextProps tail remains unchanged.
        let mut f = f;
        let p = parse_layout(&f, &o).unwrap();
        let at = p.records[0].site.start + 20;
        o.extend([0, 2, 4, 0, 0, 0, 0, 0]);
        f[at..at + 4].copy_from_slice(&(o.len() as u32).to_le_bytes());
        let (f, o, c) = edit_text(&f, &o, 0, TextProperty::Caption, "Русский ✨").unwrap();
        assert_eq!(c[0].caption.as_deref(), Some("Русский ✨"));
        assert!(o.ends_with(&[0, 2, 4, 0, 0, 0, 0, 0]));
        let (f, o, c) = edit_text(&f, &o, 0, TextProperty::Caption, "").unwrap();
        assert_eq!(c[0].caption, None);
        let (f, o, _) = edit_structure(
            &f,
            &o,
            &StructureEdit::Add {
                kind: ToolboxControl::TextBox,
                name: "TextBox1".into(),
                position: [10, 20],
                size: [300, 200],
            },
        )
        .unwrap();
        let before = parse_layout(&f, &o).unwrap();
        let (nf, no, c) = edit_text(&f, &o, 1, TextProperty::Value, "Привет").unwrap();
        assert_eq!(c[1].value.as_deref(), Some("Привет"));
        let after = parse_layout(&nf, &no).unwrap();
        assert_eq!(
            f[before.records[0].site.clone()],
            nf[after.records[0].site.clone()]
        );
        assert_eq!(
            o[before.records[0].object.clone()],
            no[after.records[0].object.clone()]
        );
        assert_eq!(c[1].size, Some([300, 200]));
        assert!(edit_text(&nf, &no, 1, TextProperty::Value, "Привет").is_err());
        assert!(edit_text(&nf, &no, 1, TextProperty::Value, "a\0b").is_err());
        assert!(edit_text(&nf, &no, 0, TextProperty::Value, "a").is_err());
        assert!(edit_text(&nf, &no, 1, TextProperty::Value, &"x".repeat(1025)).is_err());
    }

    #[test]
    fn text_rewrite_checks_type_and_password_and_preserves_other_data() {
        let c = Control {
            name: "CheckBox1".into(),
            class_index: 26,
            depth: 0,
            position: Some([10, 20]),
            size: Some([300, 200]),
            caption: None,
            value: None,
            detail_warning: None,
        };
        let o = object_record(ToolboxControl::CheckBox, "CheckBox1", [300, 200]).unwrap();
        let changed = rewrite_text(&c, &o, TextProperty::Caption, "Check").unwrap();
        let mut after = c.clone();
        details(&mut after, &changed).unwrap();
        assert_eq!(after.caption.as_deref(), Some("Check"));
        assert_eq!(after.size, c.size);
        assert!(changed.ends_with(&o[o.len() - 8..]));
        let mut wrong = c.clone();
        wrong.class_index = 23;
        assert!(rewrite_text(&wrong, &o, TextProperty::Value, "x").is_err());
        let mut body = Vec::new();
        body.extend(((1u64 << 8) | (1 << 9) | (1 << 31)).to_le_bytes());
        body.extend(42u16.to_le_bytes()); // PasswordChar
        pad4(&mut body);
        add_point(&mut body, [300, 200]);
        let password = record_bytes(0x0200, &body).unwrap();
        assert!(rewrite_text(&wrong, &password, TextProperty::Value, "x").is_err());
    }

    #[test]
    fn new_morph_controls_have_documented_style_and_editable_captions() {
        for (kind, class, display, caption) in [
            (ToolboxControl::ListBox, 24, 2, false),
            (ToolboxControl::OptionButton, 27, 5, true),
            (ToolboxControl::ToggleButton, 28, 6, true),
        ] {
            let name = format!("{}1", kind.name());
            let mut c = Control {
                name: name.clone(),
                class_index: class,
                depth: 0,
                position: Some([10, 20]),
                size: Some([1200, 500]),
                caption: None,
                value: None,
                detail_warning: None,
            };
            let o = object_record(kind, &name, [1200, 500]).unwrap();
            // The mask (8 bytes) follows the 4-byte record header.
            assert_eq!(
                u32::from_le_bytes(o[12..16].try_into().unwrap()),
                0x2c80081b
            );
            assert_eq!(o[16], display);
            details(&mut c, &o).unwrap();
            assert_eq!(c.kind(), kind.name());
            assert_eq!(c.caption.as_deref(), caption.then_some(name.as_str()));
            assert_eq!(c.size, Some([1200, 500]));
            if caption {
                assert_eq!(text_property(&c, &o).unwrap(), TextProperty::Caption);
                let changed = rewrite_text(&c, &o, TextProperty::Caption, "Проверка").unwrap();
                details(&mut c, &changed).unwrap();
                assert_eq!(c.caption.as_deref(), Some("Проверка"));
                assert_eq!(c.size, Some([1200, 500]));
            } else {
                assert!(text_property(&c, &o).is_err());
            }
        }
    }

    #[test]
    fn size_only_controls_are_exact_and_reject_other_payloads() {
        for (kind, class, mask) in [
            (ToolboxControl::Image, 12, 0x200u32),
            (ToolboxControl::SpinButton, 16, 8),
            (ToolboxControl::ScrollBar, 47, 8),
        ] {
            let name = format!("{}1", kind.name());
            let mut c = Control {
                name: name.clone(),
                class_index: class,
                depth: 0,
                position: Some([10, 20]),
                size: None,
                caption: None,
                value: None,
                detail_warning: None,
            };
            let mut o = object_record(kind, &name, [600, 1500]).unwrap();
            let mut expected = vec![0, 2, 12, 0];
            expected.extend(mask.to_le_bytes());
            expected.extend(600i32.to_le_bytes());
            expected.extend(1500i32.to_le_bytes());
            assert_eq!(o, expected);
            assert_eq!(details(&mut c, &o).unwrap(), 8);
            assert_eq!(c.size, Some([600, 1500]));
            assert!(text_property(&c, &o).is_err());
            assert!(object_fields(&c, &o).is_err());
            o.push(0);
            assert!(details(&mut c, &o).is_err());
            o.pop();
            o[4] ^= 1;
            assert!(details(&mut c, &o).is_err());
        }
    }

    #[test]
    fn blank_form_surface_has_documented_size_bits() {
        let f = blank_form_stream([6000, 4000]).unwrap();
        assert_eq!(u32::from_le_bytes(f[4..8].try_into().unwrap()), 0x08000c48);
        assert_eq!(form_surface(&f).unwrap(), ([10583, 7056], None));
    }

    #[test]
    fn multipage_page_ids_follow_the_x_stream_order() {
        let mut x = Vec::new();
        for _ in 0..3 {
            x.extend(record_bytes(0x0200, &0u32.to_le_bytes()).unwrap());
        }
        let mut props = Vec::new();
        for n in [6u32, 2, 10] {
            props.extend(n.to_le_bytes());
        }
        x.extend(record_bytes(0x0200, &props).unwrap());
        x.extend(15u32.to_le_bytes());
        x.extend(12u32.to_le_bytes());
        assert_eq!(multipage_ids(&x, 2).unwrap(), [15, 12]);
        assert!(multipage_ids(&x, 1).is_err());
    }

    #[test]
    fn tabstrip_has_two_real_tabs_and_rejects_bad_flags() {
        let mut object = new_tabstrip([2400, 1600], None).unwrap();
        let (offset, size, tabs) = tabstrip(&object).unwrap();
        assert_eq!(size, [2400, 1600]);
        assert_eq!(tabs, ["Tab1", "Tab2"]);
        assert_eq!(
            u32::from_le_bytes(object[offset..offset + 4].try_into().unwrap()),
            2400
        );
        let last = object.len() - 1;
        object[last] = 0xff;
        assert!(tabstrip(&object).is_err());
    }

    #[test]
    fn toolbox_roundtrip_all_types_and_keep_records() {
        let (mut f, mut o) = structural_fixture();
        let initial = controls(&f, &o).unwrap();
        let before = parse_layout(&f, &o).unwrap();
        let original_site = f[before.records[0].site.clone()].to_vec();
        let original_object = o.clone();
        for kind in ToolboxControl::ALL
            .into_iter()
            .filter(|kind| !kind.is_parent())
        {
            let name = format!("{}1", kind.name());
            let (nf, no, expected) = edit_structure(
                &f,
                &o,
                &StructureEdit::Add {
                    kind,
                    name,
                    position: [300, 400],
                    size: [1200, 500],
                },
            )
            .unwrap();
            assert_eq!(controls(&nf, &no).unwrap(), expected);
            assert_eq!(expected[0], initial[0]);
            let p = parse_layout(&nf, &no).unwrap();
            assert_eq!(&nf[p.records[0].site.clone()], &original_site);
            assert_eq!(&no[p.records[0].object.clone()], &original_object);
            let last = p.records.last().unwrap();
            if size_only_mask(kind.class()).is_some() {
                assert_eq!(last.object.len(), 16);
            } else if kind == ToolboxControl::TabStrip {
                assert_eq!(
                    tabstrip(&no[last.object.clone()]).unwrap().2,
                    ["Tab1", "Tab2"]
                );
            } else {
                assert_eq!(
                    &no[last.object.end - 8..last.object.end],
                    &[0, 2, 4, 0, 0, 0, 0, 0]
                ); // mandatory default TextProps
            }
            f = nf;
            o = no;
        }
        let p = parse_layout(&f, &o).unwrap();
        let added = ToolboxControl::ALL
            .into_iter()
            .filter(|kind| !kind.is_parent())
            .count();
        let last_id = 9 + added as u32;
        assert_eq!(p.records.len(), 1 + added);
        assert_eq!(p.records.last().unwrap().meta.id, Some(last_id));
        assert_eq!(p.records.last().unwrap().meta.tab, Some(added as i16));
        let before = controls(&f, &o).unwrap();
        let (nf, no, expected) =
            edit_structure(&f, &o, &StructureEdit::Remove { index: 1 }).unwrap();
        assert_eq!(
            expected,
            before
                .into_iter()
                .enumerate()
                .filter(|(i, _)| *i != 1)
                .map(|(_, c)| c)
                .collect::<Vec<_>>()
        );
        let p = parse_layout(&nf, &no).unwrap();
        assert_eq!(p.records[1].meta.id, Some(11));
        assert_eq!(p.records[1].meta.tab, Some(1));
        assert_eq!(p.records.last().unwrap().meta.tab, Some(added as i16 - 1));
        assert_eq!(u32::from_le_bytes(nf[8..12].try_into().unwrap()), last_id);
        assert_eq!(&no[p.records[0].object.clone()], &original_object);
    }
    #[test]
    fn reorder_tabs_changes_only_tab_fields_and_validates_permutation() {
        let mut f = blank_form_stream([6000, 4000]).unwrap();
        let mut o = Vec::new();
        for (kind, name) in [
            (ToolboxControl::Label, "Label1"),
            (ToolboxControl::Image, "Image1"),
            (ToolboxControl::TextBox, "TextBox1"),
        ] {
            (f, o, _) = edit_structure(
                &f,
                &o,
                &StructureEdit::Add {
                    kind,
                    name: name.into(),
                    position: [100, 200],
                    size: [800, 500],
                },
            )
            .unwrap();
        }
        assert_eq!(tab_order(&f, &o).unwrap(), [0, 1, 2]);
        let reordered = edit_tab_order(&f, &o, &[2, 0, 1]).unwrap();
        let parsed = validated_structure(&f, &o).unwrap();
        let mut restored = reordered.clone();
        for r in &parsed.records {
            let at = parsed.count_offset + 8 + r.meta.tab_offset.unwrap();
            restored[at..at + 2].copy_from_slice(&f[at..at + 2]);
        }
        assert_eq!(restored, f);
        assert_eq!(tab_order(&reordered, &o).unwrap(), [2, 0, 1]);
        for invalid in [&[0, 0, 1][..], &[0, 1, 9], &[0, 1], &[0, 1, 2]] {
            assert!(edit_tab_order(&f, &o, invalid).is_err());
        }
    }

    #[test]
    fn duplicate_copies_object_bytes_and_rejects_noncanonical_sites() {
        for kind in ToolboxControl::ALL
            .into_iter()
            .filter(|kind| !kind.is_parent())
        {
            let f = blank_form_stream([6000, 4000]).unwrap();
            let (f, o, _) = edit_structure(
                &f,
                &[],
                &StructureEdit::Add {
                    kind,
                    name: format!("{}1", kind.name()),
                    position: [100, 200],
                    size: [800, 500],
                },
            )
            .unwrap();
            let edit = StructureEdit::Duplicate {
                index: 0,
                name: format!("{}2", kind.name()),
                position: [300, 400],
            };
            let (nf, no, expected) = edit_structure(&f, &o, &edit).unwrap();
            let after = validated_structure(&nf, &no).unwrap();
            assert_eq!(after.records.len(), 2);
            assert_eq!(after.records[1].meta.id, Some(2));
            assert_eq!(after.records[1].meta.tab, Some(1));
            assert_eq!(&no[after.records[0].object.clone()], &o);
            assert_eq!(&no[after.records[1].object.clone()], &o);
            assert_eq!(expected[1].position, Some([300, 400]));
            assert_eq!(expected[1].size, expected[0].size);
            assert_eq!(expected[1].caption, expected[0].caption);
            assert!(edit_structure(&nf, &no, &edit).is_err());
            let clipboard = copy_leaf(&f, &o, 0).unwrap();
            let empty = blank_form_stream([6000, 4000]).unwrap();
            let (pf, po, pasted) = edit_structure(
                &empty,
                &[],
                &StructureEdit::Paste {
                    clipboard,
                    name: format!("{}2", kind.name()),
                    position: [300, 400],
                },
            )
            .unwrap();
            assert_eq!(po, o);
            assert_eq!(pasted[0], expected[1]);
            assert_eq!(
                validated_structure(&pf, &po).unwrap().records[0].meta.id,
                Some(1)
            );
        }
        let f = blank_form_stream([6000, 4000]).unwrap();
        let (mut f, o, _) = edit_structure(
            &f,
            &[],
            &StructureEdit::Add {
                kind: ToolboxControl::Label,
                name: "Label1".into(),
                position: [100, 200],
                size: [800, 500],
            },
        )
        .unwrap();
        let site = validated_structure(&f, &o).unwrap().records[0].site.start;
        // The canonical Label site flags are 0x12; preserve a noncanonical site
        // rather than silently dropping a runtime flag while cloning.
        f[site + 16..site + 20].copy_from_slice(&0x13u32.to_le_bytes());
        assert!(structure_supported(&f, &o));
        assert!(copy_leaf(&f, &o, 0).is_err());
        assert!(
            edit_structure(
                &f,
                &o,
                &StructureEdit::Duplicate {
                    index: 0,
                    name: "Label2".into(),
                    position: [0, 0],
                }
            )
            .is_err()
        );
    }

    #[test]
    fn toolbox_rejects_bad_names_and_unverified_records() {
        let (f, o) = structural_fixture();
        let add = |name: &str| StructureEdit::Add {
            kind: ToolboxControl::Label,
            name: name.into(),
            position: [1, 2],
            size: [100, 100],
        };
        for name in ["Label", "Label1x", "Sub", "label1", "Label_1"] {
            assert!(edit_structure(&f, &o, &add(name)).is_err());
        }
        let (nf, no, _) = edit_structure(&f, &o, &add("Label1")).unwrap();
        assert!(edit_structure(&nf, &no, &add("Label1")).is_err());
        assert!(edit_structure(&f, &o, &StructureEdit::Remove { index: 99 }).is_err());
        let (legacy, objects) = fixture();
        assert!(!structure_supported(&legacy, &objects));
        let mut trailing = f.clone();
        trailing.push(0);
        assert!(!structure_supported(&trailing, &o));
        let (nf, no, _) = edit_structure(&f, &o, &StructureEdit::Remove { index: 0 }).unwrap();
        assert!(controls(&nf, &no).unwrap().is_empty());
        assert!(edit_structure(&nf, &no, &add("Label1")).is_ok());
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
