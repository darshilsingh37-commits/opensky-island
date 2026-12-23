use crate::task_session::plain_note;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use image::{codecs::jpeg::JpegEncoder, DynamicImage, Rgba, RgbaImage};
use std::io::Cursor;
use tauri::AppHandle;
use xcap::Monitor;

#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
};

#[derive(Debug, Clone)]
pub struct ScreenFrame {
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: u32,
    pub height: u32,
    /// Full-quality cloud frame (<= 1024px, JPEG 68)
    pub jpeg_base64: String,
    pub data_url: String,
    /// Compact local CPU frame (<= 640px, JPEG 60) — cuts Ollama prompt_eval ~3x!
    pub ollama_jpeg_base64: String,
    /// Exact Freefall 96x60 grayscale thumbnail for frame-change gating.
    pub thumb: Vec<u8>,
    pub active_window_title: String,
}

/// Returns sanitized active foreground window title (Freefall `plain_note`).
pub fn get_foreground_window_title() -> String {
    #[cfg(target_os = "windows")]
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return String::new();
        }
        let len = GetWindowTextLengthW(hwnd);
        if len == 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), len + 1);
        if copied > 0 {
            let raw = String::from_utf16_lossy(&buf[..copied as usize]);
            return plain_note(&raw);
        }
    }
    String::new()
}

/// Port of Freefall's `Mapping.to_global`:
/// Maps normalized 0..=1000 coordinates to pixel-center physical monitor coordinates.
pub fn grid_point(origin_x: i32, origin_y: i32, width: u32, height: u32, nx: i32, ny: i32) -> (i32, i32) {
    let cx = nx.clamp(0, 1000) as f64;
    let cy = ny.clamp(0, 1000) as f64;
    let w = width.max(1) as f64;
    let h = height.max(1) as f64;
    let gx = origin_x as f64 + ((cx / 1000.0) * w).clamp(0.0, w - 1.0) + 0.5;
    let gy = origin_y as f64 + ((cy / 1000.0) * h).clamp(0.0, h - 1.0) + 0.5;
    (gx.round() as i32, gy.round() as i32)
}

/// Mean absolute difference between two 96x60 grayscale thumbnails (0.0..=255.0).
pub fn frame_diff(a: &[u8], b: &[u8]) -> f32 {
    if a.is_empty() || a.len() != b.len() {
        return 255.0;
    }
    let sum: u64 = a
        .iter()
        .zip(b.iter())
        .map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as u64)
        .sum();
    sum as f32 / a.len() as f32
}

/// Draws a faint 10x10 coordinate grid onto the IN-MEMORY copy sent to the VLM
/// (cyan center crosshairs mark 500,500; never shown on the user's real screen).
fn draw_coordinate_grid(img: &mut RgbaImage) {
    let w = img.width();
    let h = img.height();
    if w < 100 || h < 100 {
        return;
    }
    let alpha = 0.24_f32;
    let blend = |px: &mut Rgba<u8>, r: u8, g: u8, b: u8| {
        px[0] = (px[0] as f32 * (1.0 - alpha) + r as f32 * alpha) as u8;
        px[1] = (px[1] as f32 * (1.0 - alpha) + g as f32 * alpha) as u8;
        px[2] = (px[2] as f32 * (1.0 - alpha) + b as f32 * alpha) as u8;
    };

    for step in 1..10 {
        let is_major = step == 5;
        let (r, g, b) = if is_major { (56, 189, 248) } else { (255, 255, 255) };
        let x = ((w as f32 * step as f32) / 10.0) as u32;
        let y = ((h as f32 * step as f32) / 10.0) as u32;
        if x < w {
            for py in 0..h {
                if py % 4 < 3 || is_major {
                    blend(img.get_pixel_mut(x, py), r, g, b);
                }
            }
        }
        if y < h {
            for px in 0..w {
                if px % 4 < 3 || is_major {
                    blend(img.get_pixel_mut(px, y), r, g, b);
                }
            }
        }
    }
}

fn encode_jpeg_b64(img: &DynamicImage, quality: u8) -> anyhow::Result<String> {
    let rgb = img.to_rgb8();
    let mut buf = Cursor::new(Vec::with_capacity(48 * 1024));
    let mut encoder = JpegEncoder::new_with_quality(&mut buf, quality);
    encoder.encode_image(&DynamicImage::ImageRgb8(rgb))?;
    Ok(BASE64.encode(buf.into_inner()))
}

fn downscale_to(img: &DynamicImage, max_edge: f32) -> DynamicImage {
    let max_dim = img.width().max(img.height()) as f32;
    if max_dim > max_edge {
        let scale = max_edge / max_dim;
        let nw = ((img.width() as f32 * scale).round() as u32).max(1);
        let nh = ((img.height() as f32 * scale).round() as u32).max(1);
        img.resize(nw, nh, image::imageops::FilterType::Triangle)
    } else {
        img.clone()
    }
}

/// Zero-copy in-memory screen capture via `xcap`.
/// Overlays already use `WDA_EXCLUDEFROMCAPTURE`, so ZERO hide/show flicker or sleep!
/// Uses crisp `800px` JPEG quality `55` (~25-35 KB) for lightning-fast cloud vision.
pub async fn capture_primary_screen(
    _app: &AppHandle,
    with_grid: bool,
    need_ollama_frame: bool,
) -> anyhow::Result<ScreenFrame> {
    let active_window_title = get_foreground_window_title();

    tokio::task::spawn_blocking(move || -> anyhow::Result<ScreenFrame> {
        let monitors = Monitor::all()?;
        let monitor = monitors
            .iter()
            .find(|m| m.is_primary().unwrap_or(false))
            .or_else(|| monitors.first())
            .ok_or_else(|| anyhow::anyhow!("No monitor detected"))?;

        let origin_x = monitor.x().unwrap_or(0);
        let origin_y = monitor.y().unwrap_or(0);
        let raw = monitor.capture_image()?;
        let width = raw.width();
        let height = raw.height();

        let dyn_img = DynamicImage::ImageRgba8(
            RgbaImage::from_raw(width, height, raw.into_raw())
                .ok_or_else(|| anyhow::anyhow!("Failed to wrap RGBA buffer"))?,
        );

        let scaled = downscale_to(&dyn_img, 800.0);

        // Clean 96x60 thumbnail BEFORE drawing grid lines
        let thumb = scaled
            .resize_exact(96, 60, image::imageops::FilterType::Nearest)
            .to_luma8()
            .into_raw();

        let mut rgba = scaled.to_rgba8();
        if with_grid {
            draw_coordinate_grid(&mut rgba);
        }
        let gridded = DynamicImage::ImageRgba8(rgba);

        let jpeg_base64 = encode_jpeg_b64(&gridded, 55)?;
        let data_url = format!("data:image/jpeg;base64,{}", jpeg_base64);

        let ollama_jpeg_base64 = if need_ollama_frame {
            let small = downscale_to(&gridded, 640.0);
            encode_jpeg_b64(&small, 55)?
        } else {
            jpeg_base64.clone()
        };

        Ok(ScreenFrame {
            origin_x,
            origin_y,
            width,
            height,
            jpeg_base64,
            data_url,
            ollama_jpeg_base64,
            thumb,
            active_window_title,
        })
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_point_maps_corners_and_center() {
        assert_eq!(grid_point(0, 0, 1920, 1080, 0, 0), (1, 1));
        assert_eq!(grid_point(0, 0, 1920, 1080, 500, 500), (961, 541));
        assert_eq!(grid_point(0, 0, 1920, 1080, 1000, 1000), (1920, 1080));
        assert_eq!(grid_point(-1920, 0, 1920, 1080, 500, 500), (-960, 541));
    }

    #[test]
    fn frame_diff_computes_exact_delta() {
        let a = vec![100u8; 64];
        let b = vec![100u8; 64];
        let c = vec![110u8; 64];
        assert_eq!(frame_diff(&a, &b), 0.0);
        assert!((frame_diff(&a, &c) - 10.0).abs() < 0.001);
        assert_eq!(frame_diff(&[], &a), 255.0);
    }
}
