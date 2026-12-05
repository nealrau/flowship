//! `screen.look` on Windows (idea 9; not verified on hardware): one window
//! captured, read with on-device text recognition, and returned as a JPEG,
//! with the result shape of the Swift helper (docs/engine-protocol.md).
//!
//! - The window: the visible top-level window of `pid` whose frame is closest
//!   to `frame`, else its largest. Store apps count by the app behind their
//!   ApplicationFrameHost frame, and the frame is captured.
//! - The look runs only after the user said yes once (`crate::consent`, Windows
//!   has no system prompt for capturing windows).
//! - The capture: `PrintWindow(PW_RENDERFULLCONTENT)` into a 32-bit DIB, so
//!   only that window is drawn (Flow's overlay is never in it), including
//!   GPU-drawn content on Windows 8.1 and later. No permission is needed: a
//!   desktop app may capture windows on the same desktop.
//! - Text recognition: `Windows.Media.Ocr` with the user's profile languages,
//!   on the device. It gives no confidence, so each line reports 1.0.
//! - The image: scaled so its longer side is at most `maxEdge`, encoded with
//!   the system JPEG encoder (`BitmapEncoder`).
//!
//! Frames are physical pixels of the virtual screen, like the rest of the
//! see-and-act layer on Windows.

use std::time::Instant;

use ::windows::Graphics::Imaging::{BitmapAlphaMode, BitmapEncoder, BitmapPixelFormat, SoftwareBitmap};
use ::windows::Media::Ocr::OcrEngine;
use ::windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};
use ::windows::Win32::Foundation::{HWND, LPARAM, RECT};
use ::windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HGDIOBJ, ReleaseDC, SelectObject};
use ::windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use ::windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use ::windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible};
use ::windows::core::BOOL;
use serde_json::{Value, json};

use super::base64::base64_encode;
use super::engine::EngineFailure;

/// `PW_RENDERFULLCONTENT`: draw DirectComposition and GPU content too.
const PW_RENDERFULLCONTENT: u32 = 2;

fn fail(code: &str, message: impl Into<String>) -> EngineFailure {
    (code.to_string(), message.into())
}

/// A captured window: BGRA pixels, top-down, in physical pixels.
struct Capture {
    pixels: Vec<u8>,
    width: usize,
    height: usize,
    /// Physical left and top of the capture on the virtual screen.
    left: i32,
    top: i32,
    scale: f64,
}

pub(crate) fn look(params: &Value) -> Result<Value, EngineFailure> {
    let started = Instant::now();
    // SAFETY: joins (or creates) this thread's multithreaded apartment for WinRT.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let pid = params.get("pid").and_then(Value::as_i64).ok_or_else(|| fail("invalid_params", "pid is required."))? as u32;
    let frame = rect_param(params.get("frame"));
    let region = rect_param(params.get("region"));
    let want_ocr = params.get("ocr").and_then(Value::as_bool).unwrap_or(true);
    let max_edge = params.get("maxEdge").and_then(Value::as_u64).unwrap_or(1568).clamp(64, 8192) as usize;

    let hwnd = window_of(pid, frame).ok_or_else(|| fail("window_not_found", "That window is not on screen."))?;
    let mut capture = capture(hwnd).ok_or_else(|| fail("look_failed", "The window could not be captured."))?;
    if let Some(region) = region {
        crop(&mut capture, region);
    }
    let area = [f64::from(capture.left) / capture.scale, f64::from(capture.top) / capture.scale, capture.width as f64 / capture.scale, capture.height as f64 / capture.scale];

    let ocr = if want_ocr { Some(recognize(&capture).unwrap_or_default()) } else { None };
    let (pixels, width, height) = scale_to(&capture.pixels, capture.width, capture.height, max_edge);
    let jpeg = encode_jpeg(&pixels, width, height).map_err(|e| fail("look_failed", format!("The capture could not be encoded: {e}")))?;
    let mut result = json!({
        "frame": area,
        "image": { "mime_type": "image/jpeg", "width": width, "height": height, "data": base64_encode(&jpeg) },
        "latencyMs": started.elapsed().as_millis() as u64,
    });
    if let Some(lines) = ocr {
        result["ocr"] = Value::Array(lines);
    }
    Ok(result)
}

fn rect_param(value: Option<&Value>) -> Option<[f64; 4]> {
    let list = value?.as_array()?;
    let v: Vec<f64> = list.iter().filter_map(Value::as_f64).collect();
    (v.len() == 4 && v[2] > 0.0 && v[3] > 0.0).then(|| [v[0], v[1], v[2], v[3]])
}

/// The visible top-level window of `pid` closest to `frame`, else its largest.
fn window_of(pid: u32, frame: Option<[f64; 4]>) -> Option<HWND> {
    struct Search {
        pid: u32,
        frame: Option<[f64; 4]>,
        best: Option<(f64, HWND)>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Search` below, alive for the EnumWindows call.
        let search = unsafe { &mut *(data.0 as *mut Search) };
        let mut owner = 0u32;
        // SAFETY: plain queries on a window handle from the system.
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut owner));
            if super::context::real_app_pid(hwnd, owner) != search.pid || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return true.into();
            }
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_err() {
                return true.into();
            }
            let here = [f64::from(rect.left), f64::from(rect.top), f64::from(rect.right - rect.left), f64::from(rect.bottom - rect.top)];
            if here[2] < 2.0 || here[3] < 2.0 {
                return true.into();
            }
            let score = match search.frame {
                Some(f) => (here[0] - f[0]).abs() + (here[1] - f[1]).abs() + (here[2] - f[2]).abs() + (here[3] - f[3]).abs(),
                None => -(here[2] * here[3]),
            };
            if search.best.is_none_or(|(s, _)| score < s) {
                search.best = Some((score, hwnd));
            }
        }
        true.into()
    }
    let mut search = Search { pid, frame, best: None };
    // SAFETY: the callback runs only during this call, while `search` lives.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut search as *mut Search as isize)) };
    search.best.map(|(_, h)| h)
}

fn capture(hwnd: HWND) -> Option<Capture> {
    let mut rect = RECT::default();
    // SAFETY: plain query on a live window.
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    let (width, height) = ((rect.right - rect.left).max(0) as usize, (rect.bottom - rect.top).max(0) as usize);
    if width == 0 || height == 0 || width * height > 8192 * 8192 {
        return None;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            // Negative: rows top-down.
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: GDI objects created here are released on every path below; the
    // DIB's bits are read only while it is alive.
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let out = match bitmap {
            Ok(bitmap) if !bits.is_null() => {
                let previous = SelectObject(memory, HGDIOBJ(bitmap.0));
                let printed = PrintWindow(hwnd, memory, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool();
                let pixels = printed.then(|| std::slice::from_raw_parts(bits as *const u8, width * height * 4).to_vec());
                SelectObject(memory, previous);
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                pixels
            }
            _ => None,
        };
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        let pixels = out?;
        // The see-and-act layer's space is physical pixels on Windows.
        Some(Capture { pixels, width, height, left: rect.left, top: rect.top, scale: 1.0 })
    }
}

/// Keeps only `region` (logical points) of the capture.
fn crop(capture: &mut Capture, region: [f64; 4]) {
    let to_px = |v: f64| (v * capture.scale).round() as i64;
    let x0 = (to_px(region[0]) - i64::from(capture.left)).clamp(0, capture.width as i64) as usize;
    let y0 = (to_px(region[1]) - i64::from(capture.top)).clamp(0, capture.height as i64) as usize;
    let x1 = (to_px(region[0] + region[2]) - i64::from(capture.left)).clamp(0, capture.width as i64) as usize;
    let y1 = (to_px(region[1] + region[3]) - i64::from(capture.top)).clamp(0, capture.height as i64) as usize;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let mut out = Vec::with_capacity(w * h * 4);
    for row in y0..y1 {
        let start = (row * capture.width + x0) * 4;
        out.extend_from_slice(&capture.pixels[start..start + w * 4]);
    }
    capture.pixels = out;
    capture.left += x0 as i32;
    capture.top += y0 as i32;
    capture.width = w;
    capture.height = h;
}

/// Box-filter downscale so the longer side is at most `max_edge`; opaque alpha.
pub(crate) fn scale_to(pixels: &[u8], width: usize, height: usize, max_edge: usize) -> (Vec<u8>, usize, usize) {
    let longest = width.max(height);
    if longest <= max_edge {
        let mut out = pixels.to_vec();
        out.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
        return (out, width, height);
    }
    let ratio = longest as f64 / max_edge as f64;
    let (w, h) = (((width as f64 / ratio).round() as usize).max(1), ((height as f64 / ratio).round() as usize).max(1));
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let (sy0, sy1) = ((y as f64 * ratio) as usize, (((y + 1) as f64 * ratio) as usize).min(height).max((y as f64 * ratio) as usize + 1));
        for x in 0..w {
            let (sx0, sx1) = ((x as f64 * ratio) as usize, (((x + 1) as f64 * ratio) as usize).min(width).max((x as f64 * ratio) as usize + 1));
            let mut sum = [0u32; 3];
            let mut count = 0u32;
            for sy in sy0..sy1.min(height) {
                for sx in sx0..sx1.min(width) {
                    let i = (sy * width + sx) * 4;
                    sum[0] += u32::from(pixels[i]);
                    sum[1] += u32::from(pixels[i + 1]);
                    sum[2] += u32::from(pixels[i + 2]);
                    count += 1;
                }
            }
            let o = (y * w + x) * 4;
            let count = count.max(1);
            out[o] = (sum[0] / count) as u8;
            out[o + 1] = (sum[1] / count) as u8;
            out[o + 2] = (sum[2] / count) as u8;
            out[o + 3] = 255;
        }
    }
    (out, w, h)
}

/// Lines of text with their frames in logical points.
fn recognize(capture: &Capture) -> ::windows::core::Result<Vec<Value>> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let limit = OcrEngine::MaxImageDimension().unwrap_or(2600).max(64) as usize;
    let (pixels, width, height) = scale_to(&capture.pixels, capture.width, capture.height, limit);
    let factor = capture.width as f64 / width as f64;
    let writer = DataWriter::new()?;
    writer.WriteBytes(&pixels)?;
    let buffer = writer.DetachBuffer()?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Bgra8, width as i32, height as i32)?;
    let result = engine.RecognizeAsync(&bitmap)?.get()?;
    let lines = result.Lines()?;
    let mut out = Vec::new();
    for i in 0..lines.Size()? {
        let line = lines.GetAt(i)?;
        let words = line.Words()?;
        let mut bounds: Option<(f64, f64, f64, f64)> = None;
        for j in 0..words.Size()? {
            let r = words.GetAt(j)?.BoundingRect()?;
            let (x0, y0, x1, y1) = (f64::from(r.X), f64::from(r.Y), f64::from(r.X + r.Width), f64::from(r.Y + r.Height));
            bounds = Some(match bounds {
                Some((a, b, c, d)) => (a.min(x0), b.min(y0), c.max(x1), d.max(y1)),
                None => (x0, y0, x1, y1),
            });
        }
        let Some((x0, y0, x1, y1)) = bounds else { continue };
        let to_point = |v: f64, origin: i32| (v * factor + f64::from(origin)) / capture.scale;
        let frame = [to_point(x0, capture.left), to_point(y0, capture.top), (x1 - x0) * factor / capture.scale, (y1 - y0) * factor / capture.scale];
        out.push(json!({ "text": line.Text()?.to_string(), "frame": frame, "confidence": 1.0 }));
    }
    Ok(out)
}

fn encode_jpeg(pixels: &[u8], width: usize, height: usize) -> ::windows::core::Result<Vec<u8>> {
    let stream = InMemoryRandomAccessStream::new()?;
    let encoder = BitmapEncoder::CreateAsync(BitmapEncoder::JpegEncoderId()?, &stream)?.get()?;
    encoder.SetPixelData(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, width as u32, height as u32, 96.0, 96.0, pixels)?;
    encoder.FlushAsync()?.get()?;
    let size = stream.Size()?;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size as u32)?.get()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downscale_keeps_aspect_and_averages() {
        let pixels: Vec<u8> = (0..4 * 4).flat_map(|i| if i % 2 == 0 { [0u8, 0, 0, 0] } else { [200, 100, 50, 0] }).collect();
        let (out, w, h) = scale_to(&pixels, 4, 4, 2);
        assert_eq!((w, h), (2, 2));
        assert_eq!(&out[0..4], &[100, 50, 25, 255]);
        let (same, w, h) = scale_to(&pixels, 4, 4, 8);
        assert_eq!((w, h, same.len()), (4, 4, 64));
        assert!(same.chunks(4).all(|p| p[3] == 255));
        let (_, w, h) = scale_to(&vec![0; 3000 * 1000 * 4], 3000, 1000, 1568);
        assert_eq!((w, h), (1568, 523));
    }

    #[test]
    fn rect_params() {
        assert_eq!(rect_param(Some(&json!([1, 2, 3, 4]))), Some([1.0, 2.0, 3.0, 4.0]));
        assert_eq!(rect_param(Some(&json!([1, 2, 0, 4]))), None);
        assert_eq!(rect_param(Some(&json!("x"))), None);
        assert_eq!(rect_param(None), None);
    }
}
