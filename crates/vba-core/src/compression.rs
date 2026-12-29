//! MS-OVBA compressed containers; no VBA execution.
use crate::{Error, Result};

const CHUNK: usize = 4096;

pub fn decompress(input: &[u8], limit: usize) -> Result<Vec<u8>> {
    if input.first() != Some(&1) {
        return Err(Error::format("invalid compressed-container signature"));
    }
    let mut pos = 1;
    let mut output = Vec::new();
    while pos < input.len() {
        let header = input
            .get(pos..pos + 2)
            .ok_or_else(|| Error::format("truncated chunk header"))?;
        let header = u16::from_le_bytes([header[0], header[1]]);
        if header & 0x7000 != 0x3000 {
            return Err(Error::format("invalid chunk signature"));
        }
        let end = pos + usize::from(header & 0x0fff) + 3;
        pos += 2;
        if end > input.len() {
            return Err(Error::format("truncated chunk"));
        }
        let mut chunk = Vec::with_capacity(CHUNK);
        if header & 0x8000 == 0 {
            if end - pos != CHUNK {
                return Err(Error::format("raw chunk must contain 4096 bytes"));
            }
            chunk.extend_from_slice(&input[pos..end]);
            pos = end;
        } else {
            while pos < end {
                let flags = input[pos];
                pos += 1;
                for bit in 0..8 {
                    if pos == end {
                        break;
                    }
                    if flags & (1 << bit) == 0 {
                        if chunk.len() == CHUNK {
                            return Err(Error::format("literal exceeds chunk capacity"));
                        }
                        chunk.push(input[pos]);
                        pos += 1;
                    } else {
                        if end - pos < 2 || chunk.is_empty() {
                            return Err(Error::format("invalid copy token"));
                        }
                        let token = u16::from_le_bytes([input[pos], input[pos + 1]]);
                        pos += 2;
                        let bits =
                            ((usize::BITS - (chunk.len() - 1).leading_zeros()) as usize).max(4);
                        let mask = 0xffffu16 >> bits;
                        let length = usize::from(token & mask) + 3;
                        let offset = usize::from(token >> (16 - bits)) + 1;
                        if offset > chunk.len() || length > CHUNK - chunk.len() {
                            return Err(Error::format("copy token outside chunk"));
                        }
                        for _ in 0..length {
                            chunk.push(chunk[chunk.len() - offset]);
                        }
                    }
                }
            }
        }
        if pos < input.len() && chunk.len() != CHUNK {
            return Err(Error::format("non-final chunk is not full"));
        }
        if chunk.len() > limit.saturating_sub(output.len()) {
            return Err(Error::format("decompressed size limit exceeded"));
        }
        output.extend(chunk);
    }
    Ok(output)
}

/// Serialize a source buffer using the MS-OVBA chunk and copy-token encoding.
/// Incompressible partial chunks are rejected rather than padded with NULs.
pub fn compress(data: &[u8]) -> Result<Vec<u8>> {
    use std::collections::HashMap;
    let mut out = vec![1];
    for chunk in data.chunks(CHUNK) {
        let mut positions: HashMap<[u8; 3], Vec<usize>> = HashMap::new();
        let mut body = Vec::new();
        let mut pos = 0usize;
        while pos < chunk.len() {
            let flag = body.len();
            body.push(0);
            for bit in 0..8 {
                if pos == chunk.len() {
                    break;
                }
                let bits = if pos == 0 {
                    4
                } else {
                    ((usize::BITS - (pos - 1).leading_zeros()) as usize).max(4)
                };
                let max_len = ((0xffffu16 >> bits) as usize + 3).min(chunk.len() - pos);
                let mut best = (0, 0);
                if max_len >= 3 {
                    let key = [chunk[pos], chunk[pos + 1], chunk[pos + 2]];
                    if let Some(previous) = positions.get(&key) {
                        for &candidate in previous.iter().rev().take(128) {
                            let distance = pos - candidate;
                            if distance > (1usize << bits) {
                                break;
                            }
                            let mut n = 3;
                            while n < max_len && chunk[pos + n] == chunk[pos + n - distance] {
                                n += 1;
                            }
                            if n > best.0 {
                                best = (n, distance);
                            }
                            if n == max_len {
                                break;
                            }
                        }
                    }
                }
                let consumed = if best.0 >= 3 {
                    body[flag] |= 1 << bit;
                    let token = (((best.1 - 1) << (16 - bits)) | (best.0 - 3)) as u16;
                    body.extend(token.to_le_bytes());
                    best.0
                } else {
                    body.push(chunk[pos]);
                    1
                };
                for p in pos..pos + consumed {
                    if p + 2 < chunk.len() {
                        positions
                            .entry([chunk[p], chunk[p + 1], chunk[p + 2]])
                            .or_default()
                            .push(p);
                    }
                }
                pos += consumed;
            }
        }
        if body.len() <= CHUNK {
            let header = 0xb000u16 | (body.len() - 1) as u16;
            out.extend(header.to_le_bytes());
            out.extend(body);
        } else if chunk.len() == CHUNK {
            out.extend(0x3fffu16.to_le_bytes());
            out.extend(chunk);
        } else {
            return Err(Error::format(
                "incompressible final partial chunk; lossless serialization unavailable",
            ));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn literals() {
        assert_eq!(
            decompress(&[1, 3, 0xb0, 0, b'A', b'B', b'C'], 3).unwrap(),
            b"ABC"
        );
    }
    #[test]
    fn overlapping_copy() {
        assert_eq!(
            decompress(&[1, 3, 0xb0, 2, b'A', 2, 0], 6).unwrap(),
            b"AAAAAA"
        );
    }
    #[test]
    fn trailing_empty_token_sequence() {
        // Some real producers emit an empty final token sequence.
        assert_eq!(
            decompress(&[1, 9, 0xb0, 0, 65, 66, 67, 68, 69, 70, 71, 72, 0], 8).unwrap(),
            b"ABCDEFGH"
        );
    }
    #[test]
    fn raw_chunk() {
        let mut data = vec![1, 0xff, 0x3f];
        data.extend([42; CHUNK]);
        assert_eq!(decompress(&data, CHUNK).unwrap(), vec![42; CHUNK]);
    }
    #[test]
    fn rejects_invalid_data() {
        for invalid in [
            &[][..],
            &[0],
            &[1, 3],
            &[1, 3, 0xb0, 0, 65],
            &[1, 2, 0xb0, 1, 0, 0],
        ] {
            assert!(decompress(invalid, 100).is_err());
        }
        assert!(decompress(&[1, 3, 0xb0, 0, 65, 66, 67], 2).is_err());
    }
}
