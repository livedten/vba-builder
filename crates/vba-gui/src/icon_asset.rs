//! Shared Focus icon assets for the window and Windows executable resources.
fn png_bytes(size: usize) -> &'static [u8] {
    match size {
        16 => include_bytes!("../../../assets/icons/focus-16.png"),
        32 => include_bytes!("../../../assets/icons/focus-32.png"),
        48 => include_bytes!("../../../assets/icons/focus-48.png"),
        64 => include_bytes!("../../../assets/icons/focus-64.png"),
        128 => include_bytes!("../../../assets/icons/focus-128.png"),
        256 => include_bytes!("../../../assets/icons/focus-256.png"),
        512 => include_bytes!("../../../assets/icons/focus-512.png"),
        1024 => include_bytes!("../../../assets/icons/focus-1024.png"),
        _ => panic!("Unsupported icon size"),
    }
}

pub fn rgba(size: usize) -> Vec<u8> {
    let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes(size)));
    let mut reader = decoder.read_info().expect("Valid embedded PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("Icon size")];
    let frame = reader
        .next_frame(&mut pixels)
        .expect("Decode embedded icon");
    assert_eq!((frame.width, frame.height), (size as u32, size as u32));
    assert_eq!(frame.color_type, png::ColorType::Rgba);
    assert_eq!(frame.bit_depth, png::BitDepth::Eight);
    pixels.truncate(frame.buffer_size());
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn focus_icon_has_transparent_corners_and_visible_center() {
        for size in [16, 32, 48, 64, 128, 256, 512, 1024] {
            let pixels = rgba(size);
            assert_eq!(pixels.len(), size * size * 4);
            assert!(pixels[3] < 16, "Transparent corner at {size}");
            assert!(pixels[(size / 2 * size + size / 2) * 4 + 3] > 240);
            assert!(pixels.chunks_exact(4).any(|p| p[2] > 150 && p[3] > 240));
        }
    }
}
