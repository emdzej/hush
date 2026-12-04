//! Byte layouts of Windows clipboard formats we write. Pure data, so they are unit-tested here instead of
//! being trusted until a paste fails on a real machine.

/// A `DROPFILES` block (CF_HDROP) holding one wide-character path.
pub fn hdrop(path: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&20u32.to_le_bytes()); // pFiles: offset of the file list
    out.extend_from_slice(&[0u8; 8]); // pt
    out.extend_from_slice(&0u32.to_le_bytes()); // fNC
    out.extend_from_slice(&1u32.to_le_bytes()); // fWide
    for u in path.encode_utf16().chain([0, 0]) {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

pub fn extension(mime: &str) -> &'static str {
    match mime {
        "application/pdf" => "pdf",
        "application/zip" => "zip",
        "application/json" => "json",
        "text/plain" => "txt",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/tiff" => "tif",
        _ => "bin",
    }
}

pub const DIBV5_HEADER_LEN: usize = 124;

/// Decode a PNG into a CF_DIBV5 block: a 124-byte `BITMAPV5HEADER` followed by bottom-up, non-premultiplied
/// BGRA pixels with explicit channel masks. Returns `None` for anything that is not a plain PNG.
pub fn png_to_dibv5(data: &[u8]) -> Option<Vec<u8>> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(data));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let rgba: Vec<[u8; 4]> = match info.color_type {
        png::ColorType::Rgba => buf.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect(),
        png::ColorType::Rgb => buf.chunks_exact(3).map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf.chunks_exact(2).map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => buf.iter().map(|g| [*g, *g, *g, 255]).collect(),
        png::ColorType::Indexed => return None, // EXPAND removes this; defensive
    };
    if w == 0 || h == 0 || rgba.len() < w * h {
        return None;
    }

    let mut out: Vec<u8> = Vec::with_capacity(DIBV5_HEADER_LEN + w * h * 4);
    let put32 = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
    put32(&mut out, DIBV5_HEADER_LEN as u32); // bV5Size
    put32(&mut out, w as u32); // bV5Width
    put32(&mut out, h as u32); // bV5Height: positive means bottom-up
    out.extend_from_slice(&1u16.to_le_bytes()); // bV5Planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bV5BitCount
    put32(&mut out, 3); // bV5Compression = BI_BITFIELDS
    put32(&mut out, (w * h * 4) as u32); // bV5SizeImage
    put32(&mut out, 2835); // bV5XPelsPerMeter (72 dpi)
    put32(&mut out, 2835); // bV5YPelsPerMeter
    put32(&mut out, 0); // bV5ClrUsed
    put32(&mut out, 0); // bV5ClrImportant
    put32(&mut out, 0x00FF_0000); // bV5RedMask
    put32(&mut out, 0x0000_FF00); // bV5GreenMask
    put32(&mut out, 0x0000_00FF); // bV5BlueMask
    put32(&mut out, 0xFF00_0000); // bV5AlphaMask
    put32(&mut out, 0x7352_4742); // bV5CSType = LCS_sRGB ('sRGB')
    for _ in 0..9 {
        put32(&mut out, 0); // bV5Endpoints: CIEXYZTRIPLE (9 x 32-bit)
    }
    for _ in 0..3 {
        put32(&mut out, 0); // bV5GammaRed/Green/Blue
    }
    put32(&mut out, 4); // bV5Intent = LCS_GM_IMAGES
    put32(&mut out, 0); // bV5ProfileData
    put32(&mut out, 0); // bV5ProfileSize
    put32(&mut out, 0); // bV5Reserved
    debug_assert_eq!(out.len(), DIBV5_HEADER_LEN);

    for y in (0..h).rev() {
        for x in 0..w {
            let [r, g, b, a] = rgba[y * w + x];
            out.extend_from_slice(&[b, g, r, a]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_2x2() -> Vec<u8> {
        // Row 0: red, green. Row 1: blue, half-transparent white.
        let px: [u8; 16] = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 128];
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&px).unwrap();
        }
        out
    }

    fn u32_at(b: &[u8], i: usize) -> u32 {
        u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
    }

    #[test]
    fn dibv5_header_has_the_documented_layout() {
        let d = png_to_dibv5(&png_2x2()).unwrap();
        assert_eq!(d.len(), DIBV5_HEADER_LEN + 2 * 2 * 4);
        assert_eq!(u32_at(&d, 0), 124, "bV5Size");
        assert_eq!(u32_at(&d, 4), 2, "width");
        assert_eq!(u32_at(&d, 8), 2, "height (positive = bottom-up)");
        assert_eq!(u16::from_le_bytes([d[12], d[13]]), 1, "planes");
        assert_eq!(u16::from_le_bytes([d[14], d[15]]), 32, "bit count");
        assert_eq!(u32_at(&d, 16), 3, "BI_BITFIELDS");
        assert_eq!(u32_at(&d, 20), 16, "image size");
        // Offsets from the BITMAPV5HEADER definition: masks at 40, CSType at 56, intent at 108.
        assert_eq!(u32_at(&d, 40), 0x00FF_0000);
        assert_eq!(u32_at(&d, 44), 0x0000_FF00);
        assert_eq!(u32_at(&d, 48), 0x0000_00FF);
        assert_eq!(u32_at(&d, 52), 0xFF00_0000);
        assert_eq!(u32_at(&d, 56), 0x7352_4742, "sRGB");
        assert_eq!(u32_at(&d, 108), 4, "LCS_GM_IMAGES");
    }

    #[test]
    fn pixels_are_bottom_up_bgra() {
        let d = png_to_dibv5(&png_2x2()).unwrap();
        let px = &d[DIBV5_HEADER_LEN..];
        // The first stored row is the image's LAST row: blue, then half-transparent white; as B,G,R,A.
        assert_eq!(&px[0..4], &[255, 0, 0, 255], "blue");
        assert_eq!(&px[4..8], &[255, 255, 255, 128], "white, alpha kept");
        // Then the top row: red, green.
        assert_eq!(&px[8..12], &[0, 0, 255, 255], "red");
        assert_eq!(&px[12..16], &[0, 255, 0, 255], "green");
    }

    #[test]
    fn not_a_png_is_rejected_not_panicked_on() {
        assert!(png_to_dibv5(b"definitely not a png").is_none());
        assert!(png_to_dibv5(&[]).is_none());
        let mut truncated = png_2x2();
        truncated.truncate(30);
        assert!(png_to_dibv5(&truncated).is_none());
    }

    #[test]
    fn hdrop_points_at_a_double_nul_terminated_wide_path() {
        let d = hdrop(r"C:\tmp\a b.pdf");
        assert_eq!(u32_at(&d, 0), 20, "offset of the list");
        assert_eq!(u32_at(&d, 16), 1, "wide characters");
        let list: Vec<u16> = d[20..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(String::from_utf16(&list[..list.len() - 2]).unwrap(), r"C:\tmp\a b.pdf");
        assert_eq!(&list[list.len() - 2..], &[0, 0], "double NUL ends the list");
    }

    #[test]
    fn extensions_for_common_types() {
        assert_eq!(extension("application/pdf"), "pdf");
        assert_eq!(extension("image/jpeg"), "jpg");
        assert_eq!(extension("application/x-unknown"), "bin");
    }
}
