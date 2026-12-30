//! Single original icon source used by the window, PE resources and packager.
const SOURCE: &str = include_str!("../../../assets/icon.txt");
pub const SIZE: usize = 64;
pub fn rgba(size: usize) -> Vec<u8> {
    assert!(matches!(size, 16 | 32 | 48 | 64 | 128 | 256 | 512 | 1024));
    let rows: Vec<_> = SOURCE.lines().map(str::as_bytes).collect();
    assert_eq!(rows.len(), SIZE);
    assert!(rows.iter().all(|row| row.len() == SIZE));
    let mut result = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            result.extend(match rows[y * SIZE / size][x * SIZE / size] {
                b'.' => [0, 0, 0, 0],
                b'B' => [25, 92, 198, 255],
                b'W' => [255, 255, 255, 255],
                _ => panic!("Invalid icon pixel"),
            });
        }
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_icon_has_transparent_corners_and_brand_colors() {
        for size in [16, 32, 48, 64, 128, 256, 512, 1024] {
            let pixels = rgba(size);
            assert_eq!(pixels.len(), size * size * 4);
            assert_eq!(&pixels[..4], &[0, 0, 0, 0]);
            assert!(pixels.chunks_exact(4).any(|p| p == [25, 92, 198, 255]));
            assert!(pixels.chunks_exact(4).any(|p| p == [255, 255, 255, 255]));
        }
    }
}
