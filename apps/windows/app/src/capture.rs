//! Screenshots of our own windows, for the self-test. `PrintWindow` asks the window to paint itself into a
//! bitmap, so the result does not depend on what is in front of it or on the display being visible.

use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::Xps::PrintWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;

const PW_RENDERFULLCONTENT: u32 = 2;

/// The window's pixels as RGBA, with its size.
pub fn window_rgba(hwnd: HWND) -> Result<(u32, u32, Vec<u8>), String> {
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut r) == 0 {
            return Err("GetWindowRect failed".into());
        }
        let (w, h) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, bmp as _);

        let ok = PrintWindow(hwnd, dc, PW_RENDERFULLCONTENT);
        finish(screen, dc, bmp, old, w, h, if ok == 0 { Some("PrintWindow failed") } else { None })
    }
}

/// What is actually on the screen inside the window's rectangle (the window must be in front and unobscured).
/// Used next to `window_rgba` to tell a rendering problem from a `PrintWindow` artefact.
pub fn screen_rgba(hwnd: HWND) -> Result<(u32, u32, Vec<u8>), String> {
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut r) == 0 {
            return Err("GetWindowRect failed".into());
        }
        let (w, h) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, bmp as _);
        let ok = BitBlt(dc, 0, 0, w, h, screen, r.left, r.top, SRCCOPY);
        finish(screen, dc, bmp, old, w, h, if ok == 0 { Some("BitBlt failed") } else { None })
    }
}

unsafe fn finish(screen: HDC, dc: HDC, bmp: HBITMAP, old: HGDIOBJ, w: i32, h: i32, err: Option<&str>) -> Result<(u32, u32, Vec<u8>), String> {
    {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h; // top-down
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut px = vec![0u8; (w * h * 4) as usize];
        let lines = GetDIBits(dc, bmp, 0, h as u32, px.as_mut_ptr() as _, &mut bi, DIB_RGB_COLORS);

        SelectObject(dc, old);
        DeleteObject(bmp as _);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);

        if let Some(e) = err {
            return Err(e.into());
        }
        if lines == 0 {
            return Err("GetDIBits failed".into());
        }
        // BGRA -> RGBA, opaque.
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        Ok((w as u32, h as u32, px))
    }
}

pub fn save_png(hwnd: HWND, path: &std::path::Path) -> Result<(u32, u32), String> {
    let (w, h, rgba) = window_rgba(hwnd)?;
    let (w, h, rgba) = crop_to_visible_frame(hwnd, w, h, rgba);
    write_png(path, w, h, &rgba)
}

/// A framed window's rectangle includes Windows 10/11's invisible resize border, which PrintWindow paints
/// black; cut the picture down to the frame DWM actually draws. Borderless windows are returned unchanged.
fn crop_to_visible_frame(hwnd: HWND, w: u32, h: u32, rgba: Vec<u8>) -> (u32, u32, Vec<u8>) {
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    unsafe {
        let (mut wr, mut vis): (RECT, RECT) = (std::mem::zeroed(), std::mem::zeroed());
        if GetWindowRect(hwnd, &mut wr) == 0
            || DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut vis as *mut RECT as _, std::mem::size_of::<RECT>() as u32) != 0
        {
            return (w, h, rgba);
        }
        let (l, t) = ((vis.left - wr.left).max(0) as u32, (vis.top - wr.top).max(0) as u32);
        let (r, b) = ((vis.right - wr.left).max(0) as u32, (vis.bottom - wr.top).max(0) as u32);
        let (r, b) = (r.min(w), b.min(h));
        if r <= l || b <= t || (l, t, r, b) == (0, 0, w, h) {
            return (w, h, rgba);
        }
        let mut out = Vec::with_capacity(((r - l) * (b - t) * 4) as usize);
        for y in t..b {
            let row = (y * w * 4) as usize;
            out.extend_from_slice(&rgba[row + (l * 4) as usize..row + (r * 4) as usize]);
        }
        (r - l, b - t, out)
    }
}

pub fn write_png(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) -> Result<(u32, u32), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().map_err(|e| e.to_string())?.write_image_data(rgba).map_err(|e| e.to_string())?;
    Ok((w, h))
}

/// True when the picture is not blank: more than one distinct colour (a failed capture is all one colour).
pub fn has_content(rgba: &[u8]) -> bool {
    let first = rgba.get(0..4);
    rgba.chunks_exact(4).any(|p| Some(p) != first)
}
