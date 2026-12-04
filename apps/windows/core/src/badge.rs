//! The tray icon with a "needs your attention" dot, drawn onto the plain icon's pixels. Pure, so it is tested
//! anywhere.

/// Brand amber, fully opaque.
const AMBER: [u8; 4] = [0xf6, 0xa9, 0x35, 0xff];
const RING: [u8; 4] = [0xff, 0xff, 0xff, 0xff];

/// Draw a dot (with a thin white ring so it reads on any taskbar) in the bottom-right corner of an RGBA image.
pub fn with_dot(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut out = rgba.to_vec();
    if width < 8 || height < 8 || rgba.len() != (width * height * 4) as usize {
        return out;
    }
    let r = (width.min(height) as f32 * 0.24).max(3.0);
    let (cx, cy) = (width as f32 - r - 1.0, height as f32 - r - 1.0);
    for y in 0..height {
        for x in 0..width {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let colour = if d <= r - 1.5 {
                Some(AMBER)
            } else if d <= r {
                Some(RING)
            } else {
                None
            };
            if let Some(c) = colour {
                let i = ((y * width + x) * 4) as usize;
                out[i..i + 4].copy_from_slice(&c);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dot_lands_in_the_bottom_right_corner_only() {
        let (w, h) = (32u32, 32u32);
        let plain = vec![0u8; (w * h * 4) as usize];
        let marked = with_dot(&plain, w, h);
        let px = |img: &[u8], x: u32, y: u32| img[((y * w + x) * 4) as usize..][..4].to_vec();
        assert_eq!(px(&marked, 25, 25), AMBER.to_vec(), "the centre of the dot is amber");
        assert_eq!(px(&marked, 2, 2), vec![0, 0, 0, 0], "the top-left corner is untouched");
        assert_eq!(px(&marked, 2, 29), vec![0, 0, 0, 0]);
        assert_ne!(marked, plain);
    }

    #[test]
    fn odd_input_is_returned_unchanged() {
        assert_eq!(with_dot(&[1, 2, 3], 1, 1), vec![1, 2, 3]);
        let tiny = vec![9u8; 4 * 4 * 4];
        assert_eq!(with_dot(&tiny, 4, 4), tiny, "too small to mark");
        assert_eq!(with_dot(&[0u8; 10], 32, 32), vec![0u8; 10], "wrong buffer size");
    }
}
