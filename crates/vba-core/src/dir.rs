//! Version-independent dir stream metadata (MS-OVBA).
use crate::{Error, Result, decode};

#[derive(Debug, Clone)]
pub struct Module {
    pub name: String,
    pub stream: String,
    pub offset: usize,
    pub(crate) offset_position: usize,
    pub(crate) cookie_position: usize,
    pub(crate) record_start: usize,
    pub(crate) record_end: usize,
    pub(crate) names_end: usize,
    pub(crate) readonly: bool,
    pub procedural: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceInfo {
    pub name: Option<String>,
    pub kind: &'static str,
    pub libid: Option<String>,
    pub is_forms_control: bool,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

#[derive(Debug)]
pub struct Directory {
    pub name: String,
    pub codepage: u16,
    pub references: usize,
    pub reference_info: Vec<ReferenceInfo>,
    pub modules: Vec<Module>,
    pub(crate) count_position: usize,
    pub(crate) project_cookie_position: usize,
    pub(crate) references_start: usize,
    pub(crate) references_end: usize,
    pub(crate) system_kind: u32,
    pub has_forms_reference: bool,
    pub(crate) modules_start: usize,
    pub(crate) modules_end: usize,
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| Error::format("dir offset overflow"))?;
        let b = self
            .data
            .get(self.pos..end)
            .ok_or_else(|| Error::format("truncated dir record"))?;
        self.pos = end;
        Ok(b)
    }
    fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn peek(&self) -> Result<u16> {
        let mut r = Self {
            data: self.data,
            pos: self.pos,
        };
        r.u16()
    }
    fn id(&mut self, expected: u16) -> Result<()> {
        let actual = self.u16()?;
        if actual != expected {
            return Err(Error::format(format!(
                "dir: expected record {expected:#06x}, found {actual:#06x} at {}",
                self.pos - 2
            )));
        }
        Ok(())
    }
    fn sized(&mut self) -> Result<&'a [u8]> {
        let n = self.u32()? as usize;
        self.take(n)
    }
    fn record(&mut self, id: u16) -> Result<&'a [u8]> {
        self.id(id)?;
        self.sized()
    }
    fn fixed(&mut self, id: u16, len: usize) -> Result<&'a [u8]> {
        let data = self.record(id)?;
        if data.len() != len {
            return Err(Error::format(format!(
                "invalid size for dir record {id:#06x}"
            )));
        }
        Ok(data)
    }
    fn name_ref(&mut self, cp: u16) -> Result<Option<String>> {
        let ansi = self.record(0x0016)?;
        let wide = self.record(0x003e)?;
        // Do not change historical read support for noncanonical reference names.
        let name = utf16(wide).ok().filter(|n| !n.is_empty());
        Ok(name.or_else(|| decode(ansi, cp).ok().filter(|n| !n.is_empty())))
    }
}

fn utf16(data: &[u8]) -> Result<String> {
    if data.len() % 2 != 0 {
        return Err(Error::format("odd UTF-16 data length"));
    }
    let units: Vec<_> = data
        .chunks_exact(2)
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
        .collect();
    String::from_utf16(&units).map_err(|_| Error::format("invalid UTF-16 name"))
}

pub fn parse(data: &[u8]) -> Result<Directory> {
    let mut r = Reader { data, pos: 0 };
    let system_kind = u32::from_le_bytes(r.fixed(1, 4)?.try_into().unwrap());
    if r.peek()? == 0x004a {
        r.fixed(0x004a, 4)?;
    }
    r.fixed(2, 4)?;
    r.fixed(0x14, 4)?;
    let cp = r.fixed(3, 2)?;
    let codepage = u16::from_le_bytes([cp[0], cp[1]]);
    let name = decode(r.record(4)?, codepage)?;
    r.record(5)?;
    r.record(0x40)?;
    r.record(6)?;
    r.record(0x3d)?;
    r.fixed(7, 4)?;
    r.fixed(8, 4)?;
    r.id(9)?;
    r.take(10)?; // reserved, major (u32), minor (u16)
    if r.peek()? == 0x0c {
        r.record(0x0c)?;
        r.record(0x3c)?;
    }
    let references_start = r.pos;
    let mut references = 0usize;
    let mut reference_info = Vec::new();
    let mut has_forms_reference = false;
    // MS-OVBA 2.3.4.2.2.3, OriginalTypeLib GUID for Microsoft Forms 2.0.
    const FORMS_TYPELIB: [u8; 16] = [
        0xe1, 0x2e, 0x45, 0x0d, 0x8f, 0xe0, 0x1a, 0x10, 0x85, 0x2e, 0x02, 0x60, 0x8c, 0x4d, 0x0b,
        0xb4,
    ];
    while r.peek()? != 0x0f {
        if references >= 4096 {
            return Err(Error::format("too many references"));
        }
        let start = r.pos;
        let name = if r.peek()? == 0x16 {
            r.name_ref(codepage)?
        } else {
            None
        };
        let original = if r.peek()? == 0x33 {
            Some(r.record(0x33)?)
        } else {
            None
        };
        let mut is_forms_control = false;
        let (kind, libid) = match r.u16()? {
            0x0d => {
                r.u32()?;
                let id = r.sized()?;
                r.take(6)?;
                (
                    if original.is_none() {
                        "registered"
                    } else {
                        "other"
                    },
                    id,
                )
            }
            0x0e => {
                r.u32()?;
                let id = r.sized()?;
                r.sized()?;
                r.take(6)?;
                ("project", id)
            }
            0x2f => {
                r.u32()?;
                let id = r.sized()?;
                r.take(6)?;
                if r.peek()? == 0x16 {
                    r.name_ref(codepage)?;
                }
                r.id(0x30)?;
                r.u32()?;
                r.sized()?;
                r.take(6)?;
                is_forms_control = r.take(16)? == FORMS_TYPELIB;
                has_forms_reference |= is_forms_control;
                r.take(4)?;
                ("control", original.unwrap_or(id))
            }
            other => {
                return Err(Error::format(format!(
                    "unsupported reference record {other:#06x}"
                )));
            }
        };
        reference_info.push(ReferenceInfo {
            name,
            kind,
            libid: decode(libid, codepage).ok(),
            is_forms_control,
            start,
            end: r.pos,
        });
        references += 1;
    }
    let references_end = r.pos;
    let count = r.fixed(0x0f, 2)?;
    let count_position = r.pos - 2;
    let count = usize::from(u16::from_le_bytes([count[0], count[1]]));
    if count > 4096 {
        return Err(Error::format("too many modules"));
    }
    r.fixed(0x13, 2)?;
    let project_cookie_position = r.pos - 2;
    let modules_start = r.pos;
    let mut modules = Vec::with_capacity(count);
    for _ in 0..count {
        let record_start = r.pos;
        let mut name = decode(r.record(0x19)?, codepage)?;
        if r.peek()? == 0x47 {
            name = utf16(r.record(0x47)?)?;
        }
        let _ansi_stream = r.record(0x1a)?;
        let stream = utf16(r.record(0x32)?)?;
        let names_end = r.pos;
        r.record(0x1c)?;
        r.record(0x48)?;
        let b = r.fixed(0x31, 4)?;
        let offset_position = r.pos - 4;
        let offset = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
        r.fixed(0x1e, 4)?;
        r.fixed(0x2c, 2)?;
        let cookie_position = r.pos - 2;
        let procedural = match r.peek()? {
            0x21 => {
                r.fixed(0x21, 0)?;
                true
            }
            0x22 => {
                r.fixed(0x22, 0)?;
                false
            }
            _ => return Err(Error::format("unknown module type")),
        };
        let readonly = r.peek()? == 0x25;
        if readonly {
            r.fixed(0x25, 0)?;
        }
        if r.peek()? == 0x28 {
            r.fixed(0x28, 0)?;
        }
        r.fixed(0x2b, 0)?;
        if name.is_empty()
            || stream.is_empty()
            || stream == "."
            || stream == ".."
            || stream.contains(['/', '\\', '\0'])
        {
            return Err(Error::format("invalid module or stream name"));
        }
        if modules.iter().any(|m: &Module| {
            m.stream.to_lowercase() == stream.to_lowercase()
                || m.name.to_lowercase() == name.to_lowercase()
        }) {
            return Err(Error::format("duplicate module or stream name"));
        }
        modules.push(Module {
            name,
            stream,
            offset,
            offset_position,
            cookie_position,
            record_start,
            record_end: r.pos,
            names_end,
            readonly,
            procedural,
        });
    }
    let modules_end = r.pos;
    r.fixed(0x10, 0)?;
    if r.pos != data.len() {
        return Err(Error::format("unexpected trailing data in dir stream"));
    }
    Ok(Directory {
        name,
        codepage,
        references,
        reference_info,
        modules,
        count_position,
        project_cookie_position,
        references_start,
        references_end,
        system_kind,
        has_forms_reference,
        modules_start,
        modules_end,
    })
}
