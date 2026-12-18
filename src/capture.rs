//! Viewport screenshot, MP4 video recording (via ffmpeg), and headless CLI capture.

use crate::app::{AppConfig, BgMode};
use crate::backend::{build_request, find_project_paths, BackendMsg, BackendWorker};
use crate::card::{load_card, load_coordinate};
use crate::pose::{load_studio_pose, LoadedAnimation};
use crate::procedural::build_floor_disc;
use crate::renderer::{CameraState, SceneRenderer};
use crate::rig::{DynamicBoneSolver, PoseParams, RigAssets};
use eframe::wgpu;
use glam::Vec3;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Returns `<app_root>/captures` and ensures it exists.
pub fn captures_dir(cache_dir: &Path) -> PathBuf {
    let root = cache_dir.parent().unwrap_or_else(|| Path::new("."));
    let dir = root.join("captures");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Formats UTC `YYYYMMDD_HHMMSS` from UNIX timestamp without external date crates.
fn timestamp_string() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    let hh = tod / 3600;
    let mm = (tod % 3600) / 60;
    let ss = tod % 60;
    // Howard Hinnant's civil-from-days algorithm
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    format!("{year:04}{m:02}{d:02}_{hh:02}{mm:02}{ss:02}")
}

/// Builds a non-colliding capture file path like `captures/shot_20261214_194501.png`.
pub fn make_capture_path(dir: &Path, prefix: &str, ext: &str) -> PathBuf {
    let _ = std::fs::create_dir_all(dir);
    let ts = timestamp_string();
    let base = dir.join(format!("{prefix}_{ts}.{ext}"));
    if !base.exists() {
        return base;
    }
    for i in 1..1000 {
        let cand = dir.join(format!("{prefix}_{ts}_{i:02}.{ext}"));
        if !cand.exists() {
            return cand;
        }
    }
    base
}

fn srgb_to_lin_lut() -> &'static [f32; 256] {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut arr = [0.0f32; 256];
        for (i, slot) in arr.iter_mut().enumerate() {
            let c = i as f32 / 255.0;
            *slot = if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            };
        }
        arr
    })
}

fn lin_to_srgb_lut() -> &'static [u8; 4096] {
    static LUT: OnceLock<[u8; 4096]> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut arr = [0u8; 4096];
        for (i, slot) in arr.iter_mut().enumerate() {
            let c = i as f32 / 4095.0;
            let s = if c <= 0.0031308 {
                c * 12.92
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            };
            *slot = (s.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
        arr
    })
}

/// Loads a background image and cover-crops + resizes it to `(dst_w, dst_h)` RGBA8,
/// matching the viewport's `cover_uv` aspect-preserving crop.
pub fn prepare_cover_bg_rgba(bg_path: &Path, dst_w: u32, dst_h: u32) -> Result<Vec<u8>, String> {
    let img = image::open(bg_path)
        .map_err(|e| format!("failed to open background {}: {e}", bg_path.display()))?
        .into_rgba8();
    let (sw, sh) = img.dimensions();
    if sw == 0 || sh == 0 || dst_w == 0 || dst_h == 0 {
        return Err("zero image dimension".into());
    }
    let va = dst_w as f32 / dst_h as f32;
    let ta = sw as f32 / sh as f32;
    let (cx, cy, cw, ch) = if va > ta {
        let h = ((sh as f32) * (ta / va)).round().clamp(1.0, sh as f32) as u32;
        let y = (sh.saturating_sub(h)) / 2;
        (0, y, sw, h)
    } else {
        let w = ((sw as f32) * (va / ta)).round().clamp(1.0, sw as f32) as u32;
        let x = (sw.saturating_sub(w)) / 2;
        (x, 0, w, sh)
    };
    let cropped = image::imageops::crop_imm(&img, cx, cy, cw, ch).to_image();
    let resized = image::imageops::resize(
        &cropped,
        dst_w,
        dst_h,
        image::imageops::FilterType::Triangle,
    );
    Ok(resized.into_raw())
}

/// Composites a premultiplied-in-linear, sRGB-encoded foreground RGBA8 buffer (from `Rgba8UnormSrgb`
/// render target cleared to transparent) over either a cover-cropped `bg_rgba` image or `static_rgb`.
pub fn composite_premul_srgb_over_bg(
    fg_rgba: &mut [u8],
    bg_rgba: Option<&[u8]>,
    static_rgb: [f32; 3],
) {
    let s2l = srgb_to_lin_lut();
    let l2s = lin_to_srgb_lut();
    let sr = (static_rgb[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let sg = (static_rgb[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let sb = (static_rgb[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let bg_slice = bg_rgba.filter(|b| b.len() == fg_rgba.len());

    if let Some(bg) = bg_slice {
        for (fg_px, bg_px) in fg_rgba.chunks_exact_mut(4).zip(bg.chunks_exact(4)) {
            let a = fg_px[3];
            if a == 255 {
                continue;
            }
            if a == 0 {
                fg_px[0] = bg_px[0];
                fg_px[1] = bg_px[1];
                fg_px[2] = bg_px[2];
                fg_px[3] = 255;
                continue;
            }
            let inv_a = 1.0 - (a as f32 / 255.0);
            for ch in 0..3 {
                let out_lin = (s2l[fg_px[ch] as usize] + s2l[bg_px[ch] as usize] * inv_a)
                    .clamp(0.0, 1.0);
                fg_px[ch] = l2s[(out_lin * 4095.0 + 0.5) as usize];
            }
            fg_px[3] = 255;
        }
    } else {
        let br_lin = s2l[sr as usize];
        let bg_lin = s2l[sg as usize];
        let bb_lin = s2l[sb as usize];
        for fg_px in fg_rgba.chunks_exact_mut(4) {
            let a = fg_px[3];
            if a == 255 {
                continue;
            }
            if a == 0 {
                fg_px[0] = sr;
                fg_px[1] = sg;
                fg_px[2] = sb;
                fg_px[3] = 255;
                continue;
            }
            let inv_a = 1.0 - (a as f32 / 255.0);
            let r_lin = (s2l[fg_px[0] as usize] + br_lin * inv_a).clamp(0.0, 1.0);
            let g_lin = (s2l[fg_px[1] as usize] + bg_lin * inv_a).clamp(0.0, 1.0);
            let b_lin = (s2l[fg_px[2] as usize] + bb_lin * inv_a).clamp(0.0, 1.0);
            fg_px[0] = l2s[(r_lin * 4095.0 + 0.5) as usize];
            fg_px[1] = l2s[(g_lin * 4095.0 + 0.5) as usize];
            fg_px[2] = l2s[(b_lin * 4095.0 + 0.5) as usize];
            fg_px[3] = 255;
        }
    }
}

/// Saves an RGBA8 buffer to a PNG file.
pub fn save_rgba_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create dir {}: {e}", parent.display()))?;
        }
    }
    let img = image::RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| format!("invalid RGBA buffer length for {width}x{height}"))?;
    img.save(path)
        .map_err(|e| format!("save PNG {}: {e}", path.display()))
}

/// Builds a 32-bpp bottom-up Windows `CF_DIB` (`BITMAPINFOHEADER` + BGRA pixels) payload.
fn build_dib_bytes(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "image dimensions overflow".to_string())?;
    if rgba.len() < expected || width == 0 || height == 0 {
        return Err(format!("invalid RGBA buffer for {width}x{height}"));
    }
    let header_len = 40usize;
    let mut out = Vec::with_capacity(header_len + expected);
    // BITMAPINFOHEADER (40 bytes)
    out.extend_from_slice(&(header_len as u32).to_le_bytes()); // biSize
    out.extend_from_slice(&(width as i32).to_le_bytes());      // biWidth
    out.extend_from_slice(&(height as i32).to_le_bytes());     // biHeight (>0 => bottom-up)
    out.extend_from_slice(&1u16.to_le_bytes());                // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes());               // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes());                // biCompression = BI_RGB
    out.extend_from_slice(&(expected as u32).to_le_bytes());   // biSizeImage
    out.extend_from_slice(&0i32.to_le_bytes());                // biXPelsPerMeter
    out.extend_from_slice(&0i32.to_le_bytes());                // biYPelsPerMeter
    out.extend_from_slice(&0u32.to_le_bytes());                // biClrUsed
    out.extend_from_slice(&0u32.to_le_bytes());                // biClrImportant

    let row_bytes = (width as usize) * 4;
    for y in (0..height as usize).rev() {
        let row = &rgba[y * row_bytes..(y + 1) * row_bytes];
        for px in row.chunks_exact(4) {
            out.push(px[2]); // B
            out.push(px[1]); // G
            out.push(px[0]); // R
            out.push(px[3]); // A
        }
    }
    Ok(out)
}

/// Copies an RGBA8 image directly to the system clipboard (as `CF_DIB` on Windows).
#[cfg(windows)]
pub fn copy_rgba_to_clipboard(width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    use std::ffi::c_void;
    const CF_DIB: u32 = 8;
    const GMEM_MOVEABLE: u32 = 0x0002;

    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(hwnd_new_owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(u_format: u32, h_mem: *mut c_void) -> *mut c_void;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> *mut c_void;
        fn GlobalLock(h_mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(h_mem: *mut c_void) -> i32;
        fn GlobalFree(h_mem: *mut c_void) -> *mut c_void;
    }

    let dib = build_dib_bytes(width, height, rgba)?;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err("OpenClipboard failed (clipboard busy)".into());
        }
        if EmptyClipboard() == 0 {
            CloseClipboard();
            return Err("EmptyClipboard failed".into());
        }
        let hmem = GlobalAlloc(GMEM_MOVEABLE, dib.len());
        if hmem.is_null() {
            CloseClipboard();
            return Err("GlobalAlloc failed".into());
        }
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            GlobalFree(hmem);
            CloseClipboard();
            return Err("GlobalLock failed".into());
        }
        std::ptr::copy_nonoverlapping(dib.as_ptr(), ptr, dib.len());
        GlobalUnlock(hmem);

        if SetClipboardData(CF_DIB, hmem).is_null() {
            GlobalFree(hmem);
            CloseClipboard();
            return Err("SetClipboardData(CF_DIB) failed".into());
        }
        CloseClipboard();
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn copy_rgba_to_clipboard(_width: u32, _height: u32, _rgba: &[u8]) -> Result<(), String> {
    Err("clipboard image copy is only supported on Windows".into())
}

pub struct RecordingSummary {
    pub path: PathBuf,
    pub frames: u64,
    pub dropped: u64,
    pub elapsed_secs: f32,
    pub backend_label: &'static str,
}

enum RecorderBackend {
    Ffmpeg {
        tx: Option<SyncSender<Vec<u8>>>,
        worker: Option<JoinHandle<Result<(), String>>>,
    },
    PngSequence {
        dir: PathBuf,
        next_idx: u64,
    },
}

pub struct VideoRecorder {
    output_path: PathBuf,
    width: u32,
    height: u32,
    fps: u32,
    blocking: bool,
    started_at: Instant,
    frames_sent: u64,
    frames_dropped: u64,
    backend: RecorderBackend,
}

impl VideoRecorder {
    pub fn start(
        output_path: PathBuf,
        width: u32,
        height: u32,
        fps: u32,
        blocking: bool,
    ) -> Result<Self, String> {
        let fps = fps.clamp(1, 120);
        if let Some(parent) = output_path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let size_arg = format!("{width}x{height}");
        let fps_arg = fps.to_string();
        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            &size_arg,
            "-r",
            &fps_arg,
            "-i",
            "-",
            "-vf",
            "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "18",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(&output_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        match cmd.spawn() {
            Ok(mut child) => {
                let mut stdin = child
                    .stdin
                    .take()
                    .ok_or_else(|| "ffmpeg stdin unavailable".to_string())?;
                let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(if blocking { 8 } else { 24 });
                let worker = std::thread::spawn(move || -> Result<(), String> {
                    let mut write_err: Option<String> = None;
                    while let Ok(frame) = rx.recv() {
                        if write_err.is_none() {
                            if let Err(e) = stdin.write_all(&frame) {
                                write_err = Some(format!("ffmpeg pipe write: {e}"));
                            }
                        }
                    }
                    let _ = stdin.flush();
                    drop(stdin);
                    let output = child
                        .wait_with_output()
                        .map_err(|e| format!("ffmpeg wait failed: {e}"))?;
                    if !output.status.success() {
                        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                        return Err(if stderr.is_empty() {
                            format!("ffmpeg exited with {}", output.status)
                        } else {
                            format!("ffmpeg failed: {stderr}")
                        });
                    }
                    if let Some(e) = write_err {
                        return Err(e);
                    }
                    Ok(())
                });
                Ok(Self {
                    output_path,
                    width,
                    height,
                    fps,
                    blocking,
                    started_at: Instant::now(),
                    frames_sent: 0,
                    frames_dropped: 0,
                    backend: RecorderBackend::Ffmpeg {
                        tx: Some(tx),
                        worker: Some(worker),
                    },
                })
            }
            Err(_) => {
                // Fallback if ffmpeg is unavailable: save a PNG frame sequence folder.
                let stem = output_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("rec");
                let seq_dir = output_path
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(format!("{stem}_frames"));
                std::fs::create_dir_all(&seq_dir)
                    .map_err(|e| format!("create frame dir {}: {e}", seq_dir.display()))?;
                Ok(Self {
                    output_path: seq_dir.clone(),
                    width,
                    height,
                    fps,
                    blocking,
                    started_at: Instant::now(),
                    frames_sent: 0,
                    frames_dropped: 0,
                    backend: RecorderBackend::PngSequence {
                        dir: seq_dir,
                        next_idx: 0,
                    },
                })
            }
        }
    }

    pub fn push_frame(&mut self, width: u32, height: u32, rgba: Vec<u8>) -> Result<(), String> {
        let frame = if width == self.width && height == self.height {
            rgba
        } else {
            let Some(im) = image::RgbaImage::from_raw(width, height, rgba) else {
                return Err("frame dimension mismatch".into());
            };
            image::imageops::resize(
                &im,
                self.width,
                self.height,
                image::imageops::FilterType::Triangle,
            )
            .into_raw()
        };

        match &mut self.backend {
            RecorderBackend::Ffmpeg { tx, .. } => {
                let Some(sender) = tx else {
                    return Err("recorder already closed".into());
                };
                if self.blocking {
                    sender
                        .send(frame)
                        .map_err(|e| format!("ffmpeg encoder stopped: {e}"))?;
                    self.frames_sent += 1;
                } else {
                    match sender.try_send(frame) {
                        Ok(()) => self.frames_sent += 1,
                        Err(mpsc::TrySendError::Full(_)) => self.frames_dropped += 1,
                        Err(mpsc::TrySendError::Disconnected(_)) => {
                            return Err("ffmpeg encoder disconnected".into());
                        }
                    }
                }
            }
            RecorderBackend::PngSequence { dir, next_idx } => {
                let p = dir.join(format!("frame_{:05}.png", *next_idx));
                save_rgba_png(&p, self.width, self.height, &frame)?;
                *next_idx += 1;
                self.frames_sent += 1;
            }
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<RecordingSummary, String> {
        let elapsed_secs = self.started_at.elapsed().as_secs_f32();
        let backend_label = match &mut self.backend {
            RecorderBackend::Ffmpeg { tx, worker } => {
                drop(tx.take());
                if let Some(h) = worker.take() {
                    h.join()
                        .map_err(|_| "ffmpeg worker panicked".to_string())??;
                }
                "MP4 (ffmpeg)"
            }
            RecorderBackend::PngSequence { .. } => "PNG sequence (ffmpeg missing)",
        };
        Ok(RecordingSummary {
            path: self.output_path,
            frames: self.frames_sent,
            dropped: self.frames_dropped,
            elapsed_secs,
            backend_label,
        })
    }

    pub fn frame_count(&self) -> u64 {
        self.frames_sent
    }

    pub fn elapsed_secs(&self) -> f32 {
        self.started_at.elapsed().as_secs_f32()
    }

    pub fn fps(&self) -> u32 {
        self.fps
    }
}

struct CliCaptureOpts {
    output: PathBuf,
    card: Option<PathBuf>,
    coord_idx: Option<usize>,
    coordinate_card: Option<PathBuf>,
    clip: Option<String>,
    pose: Option<PathBuf>,
    time: f32,
    duration: Option<f32>,
    fps: u32,
    width: u32,
    height: u32,
    cam_preset: Option<usize>,
    cam_custom: Option<[f32; 6]>, // yaw_deg, pitch_deg, dist, tx, ty, tz
    clothes_state: [u8; 9],
    shoes_type: Option<u8>,
    mouth_ptn: Option<i32>,
    mouth_open: Option<f32>,
    eyes_ptn: Option<i32>,
    eye_open: Option<f32>,
    bg: Option<String>,
    settle_frames: usize,
}

fn print_cli_help() {
    eprintln!(
        "koiRUSTsu headless capture usage:\n  \
         koirustsu --capture-out <out.png|out.mp4> [options]\n\n\
         Options:\n  \
         --card <card.png>              Character card PNG (default: Lazy.png)\n  \
         --coord <0..6>                 Outfit coordinate slot (default: card active)\n  \
         --coordinate-card <coord.png>  Optional coordinate card to apply onto outfit\n  \
         --clip <clip_or_bundle::clip>  Koikatsu animation clip name\n  \
         --pose <pose.dat>              Koikatsu Studio .dat pose file\n  \
         --time <sec>                   Start clip time in seconds (default: 0.0)\n  \
         --duration <sec>               Video duration in seconds (default: 2.0 for .mp4)\n  \
         --fps <n>                      Video FPS (default: 30)\n  \
         --width <px>                   Output width (default: 1280)\n  \
         --height <px>                  Output height (default: 720)\n  \
         --cam-preset <1..5>            GUI camera preset (1=Bust, 2=Full, 3=Face, 4=3/4, 5=Back)\n  \
         --cam <yaw,pitch,dist,x,y,z>   Custom camera (yaw/pitch in degrees)\n  \
         --clothes <s0,..,s8>           Clothes states 0=On 1=Shift 2=Hang 3=Off\n  \
         --shoes <0|1>                  0=Indoors, 1=Outdoors\n  \
         --mouth <ptn>                  Mouth pattern index (0..42)\n  \
         --mouth-open <0..1>            Mouth openness\n  \
         --eyes <ptn>                   Eye pattern index\n  \
         --eye-open <0..1>              Eye openness\n  \
         --bg <r,g,b|path.png>          Static RGB (0..1) or background PNG path\n  \
         --settle <n>                   Physics warmup frames before capture (default: 20)"
    );
}

fn parse_cli_args(args: &[String]) -> Option<Result<CliCaptureOpts, String>> {
    if args.iter().any(|a| a == "--help-capture") {
        print_cli_help();
        return Some(Err(String::new()));
    }
    if !args.iter().any(|a| a == "--capture-out") {
        return None;
    }

    let mut opts = CliCaptureOpts {
        output: PathBuf::new(),
        card: None,
        coord_idx: None,
        coordinate_card: None,
        clip: None,
        pose: None,
        time: 0.0,
        duration: None,
        fps: 30,
        width: 1280,
        height: 720,
        cam_preset: None,
        cam_custom: None,
        clothes_state: [0; 9],
        shoes_type: None,
        mouth_ptn: None,
        mouth_open: None,
        eyes_ptn: None,
        eye_open: None,
        bg: None,
        settle_frames: 20,
    };

    let mut i = 1usize;
    while i < args.len() {
        let flag = args[i].as_str();
        let next_val = |idx: &mut usize, name: &str| -> Result<String, String> {
            *idx += 1;
            args.get(*idx)
                .cloned()
                .ok_or_else(|| format!("missing value for {name}"))
        };
        let res: Result<(), String> = match flag {
            "--capture-out" => next_val(&mut i, flag).map(|v| opts.output = PathBuf::from(v)),
            "--card" => next_val(&mut i, flag).map(|v| opts.card = Some(PathBuf::from(v))),
            "--coord" => next_val(&mut i, flag).and_then(|v| {
                v.parse::<usize>()
                    .map(|n| opts.coord_idx = Some(n.min(6)))
                    .map_err(|_| format!("invalid --coord: {v}"))
            }),
            "--coordinate-card" => {
                next_val(&mut i, flag).map(|v| opts.coordinate_card = Some(PathBuf::from(v)))
            }
            "--clip" => next_val(&mut i, flag).map(|v| opts.clip = Some(v)),
            "--pose" => next_val(&mut i, flag).map(|v| opts.pose = Some(PathBuf::from(v))),
            "--time" => next_val(&mut i, flag).and_then(|v| {
                v.parse::<f32>()
                    .map(|n| opts.time = n.max(0.0))
                    .map_err(|_| format!("invalid --time: {v}"))
            }),
            "--duration" => next_val(&mut i, flag).and_then(|v| {
                v.parse::<f32>()
                    .map(|n| opts.duration = Some(n.max(0.05)))
                    .map_err(|_| format!("invalid --duration: {v}"))
            }),
            "--fps" => next_val(&mut i, flag).and_then(|v| {
                v.parse::<u32>()
                    .map(|n| opts.fps = n.clamp(1, 120))
                    .map_err(|_| format!("invalid --fps: {v}"))
            }),
            "--width" => next_val(&mut i, flag).and_then(|v| {
                v.parse::<u32>()
                    .map(|n| opts.width = n.clamp(64, 4096))
                    .map_err(|_| format!("invalid --width: {v}"))
            }),
            "--height" => next_val(&mut i, flag).and_then(|v| {
                v.parse::<u32>()
                    .map(|n| opts.height = n.clamp(64, 4096))
                    .map_err(|_| format!("invalid --height: {v}"))
            }),
            "--cam-preset" => next_val(&mut i, flag).and_then(|v| {
                v.parse::<usize>()
                    .map(|n| opts.cam_preset = Some(n.saturating_sub(1).min(4)))
                    .map_err(|_| format!("invalid --cam-preset: {v}"))
            }),
            "--cam" => next_val(&mut i, flag).and_then(|v| {
                let parts: Vec<f32> = v
                    .split(',')
                    .filter_map(|s| s.trim().parse::<f32>().ok())
                    .collect();
                if parts.len() != 6 {
                    Err(format!("--cam expects 6 floats (yaw_deg,pitch_deg,dist,tx,ty,tz), got: {v}"))
                } else {
                    opts.cam_custom = Some([parts[0], parts[1], parts[2], parts[3], parts[4], parts[5]]);
                    Ok(())
                }
            }),
            "--clothes" => next_val(&mut i, flag).and_then(|v| {
                let parts: Vec<u8> = v
                    .split(',')
                    .filter_map(|s| s.trim().parse::<u8>().ok())
                    .collect();
                if parts.is_empty() {
                    return Err(format!("invalid --clothes: {v}"));
                }
                for (slot, val) in parts.into_iter().take(9).enumerate() {
                    opts.clothes_state[slot] = val.min(3);
                }
                Ok(())
            }),
            "--shoes" => next_val(&mut i, flag).and_then(|v| {
                v.parse::<u8>()
                    .map(|n| opts.shoes_type = Some(n.min(1)))
                    .map_err(|_| format!("invalid --shoes: {v}"))
            }),
            "--mouth" => next_val(&mut i, flag).and_then(|v| {
                v.parse::<i32>()
                    .map(|n| opts.mouth_ptn = Some(n))
                    .map_err(|_| format!("invalid --mouth: {v}"))
            }),
            "--mouth-open" => next_val(&mut i, flag).and_then(|v| {
                v.parse::<f32>()
                    .map(|n| opts.mouth_open = Some(n.clamp(0.0, 1.0)))
                    .map_err(|_| format!("invalid --mouth-open: {v}"))
            }),
            "--eyes" => next_val(&mut i, flag).and_then(|v| {
                v.parse::<i32>()
                    .map(|n| opts.eyes_ptn = Some(n))
                    .map_err(|_| format!("invalid --eyes: {v}"))
            }),
            "--eye-open" => next_val(&mut i, flag).and_then(|v| {
                v.parse::<f32>()
                    .map(|n| opts.eye_open = Some(n.clamp(0.0, 1.0)))
                    .map_err(|_| format!("invalid --eye-open: {v}"))
            }),
            "--bg" => next_val(&mut i, flag).map(|v| opts.bg = Some(v)),
            "--settle" => next_val(&mut i, flag).and_then(|v| {
                v.parse::<usize>()
                    .map(|n| opts.settle_frames = n.min(240))
                    .map_err(|_| format!("invalid --settle: {v}"))
            }),
            other => Err(format!("unknown option: {other}")),
        };
        if let Err(e) = res {
            return Some(Err(e));
        }
        i += 1;
    }

    if opts.output.as_os_str().is_empty() {
        return Some(Err("--capture-out path is empty".into()));
    }
    Some(Ok(opts))
}

/// Checks `std::env::args()` for headless capture mode (`--capture-out`).
/// Returns `Some(exit_code)` if handled, or `None` to launch the normal GUI.
pub fn maybe_run_cli_capture() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    let parsed = parse_cli_args(&args)?;
    match parsed {
        Err(msg) if msg.is_empty() => Some(0),
        Err(msg) => {
            eprintln!("capture arg error: {msg}");
            Some(2)
        }
        Ok(opts) => match run_cli_capture(opts) {
            Ok(out_path) => {
                println!("CAPTURED: {}", out_path.display());
                Some(0)
            }
            Err(e) => {
                eprintln!("capture failed: {e}");
                Some(1)
            }
        },
    }
}

fn run_cli_capture(opts: CliCaptureOpts) -> Result<PathBuf, String> {
    let (script_path, cache_dir) = find_project_paths();
    let app_root = cache_dir
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let cfg = AppConfig::load(&app_root.join("config.json")).unwrap_or_default();
    let abdata_dir = PathBuf::from(&cfg.abdata_dir);
    let python_exe = if cfg.python_exe.trim().is_empty() {
        "python".to_string()
    } else {
        cfg.python_exe.clone()
    };

    // Resolve card path
    let card_path = opts
        .card
        .unwrap_or_else(|| app_root.join("Lazy.png"));
    let mut card = load_card(&card_path)
        .map_err(|e| format!("load_card {}: {e}", card_path.display()))?;
    let coord_idx = opts.coord_idx.unwrap_or(card.status.coordinate_type.min(6));
    if let Some(coord_path) = &opts.coordinate_card {
        let coord = load_coordinate(coord_path)
            .map_err(|e| format!("load_coordinate {}: {e}", coord_path.display()))?;
        card.apply_coordinate(coord_idx, &coord, None);
    }
    let me_paths = card.ensure_me_textures_cached(&cache_dir);

    // Boot backend worker & extract card assets
    let worker = BackendWorker::spawn(python_exe, script_path, abdata_dir.clone(), cache_dir.clone());
    let mut seq = 1u64;
    let req = build_request(&card, coord_idx, seq);
    worker.send(req);

    let card_resp = loop {
        match worker.res_rx.recv() {
            Ok(BackendMsg::Ready(r)) if r.seq == seq || r.seq == 0 => break r,
            Ok(BackendMsg::Error(e)) => return Err(format!("backend extract error: {e}")),
            Ok(_) => {}
            Err(e) => return Err(format!("backend channel closed: {e}")),
        }
    };
    let mut base_cache = None;
    let mut part_cache = HashMap::new();
    let rig = RigAssets::load_from_response_cached(&card_resp, &mut base_cache, &mut part_cache)
        .map_err(|e| format!("RigAssets load failed: {e}"))?;

    // Optional studio pose / animation clip
    let mut studio_pose = None;
    let mut studio_bones = HashMap::new();
    let mut active_anim = None;
    let mut anim_time = opts.time;

    if opts.clip.is_some() || opts.pose.is_some() {
        seq += 1;
        worker.send_list_animations(seq);
        let (anim_catalog, sbones) = loop {
            match worker.res_rx.recv() {
                Ok(BackendMsg::AnimationsListed {
                    seq: rseq,
                    animations,
                    studio_bones: sb,
                    ..
                }) if rseq == seq => break (animations, sb),
                Ok(BackendMsg::Error(e)) => return Err(format!("list animations failed: {e}")),
                Ok(_) => {}
                Err(e) => return Err(format!("backend closed during list_animations: {e}")),
            }
        };
        studio_bones = sbones;

        let mut clip_to_load: Option<(String, String)> = None;

        if let Some(pose_path) = &opts.pose {
            let p = load_studio_pose(pose_path)
                .map_err(|e| format!("load_studio_pose {}: {e}", pose_path.display()))?;
            let norm = p.normalized_time.fract().abs();
            if let Some(entry) = anim_catalog.iter().find(|e| {
                p.group >= 0 && e.group == p.group && e.cat_id == p.category && e.no == p.no
            }) {
                clip_to_load = Some((entry.bundle.clone(), entry.clip.clone()));
                anim_time = -norm; // negative marker => scale by clip duration once loaded
            }
            studio_pose = Some(Arc::new(p));
        }

        if let Some(clip_query) = &opts.clip {
            let found = if let Some((b, c)) = clip_query.split_once("::") {
                anim_catalog
                    .iter()
                    .find(|e| e.bundle == b && e.clip == c)
                    .map(|e| (e.bundle.clone(), e.clip.clone()))
            } else {
                let q = clip_query.to_ascii_lowercase();
                anim_catalog
                    .iter()
                    .find(|e| e.clip.eq_ignore_ascii_case(clip_query))
                    .or_else(|| anim_catalog.iter().find(|e| e.name.eq_ignore_ascii_case(clip_query)))
                    .or_else(|| anim_catalog.iter().find(|e| e.clip.to_ascii_lowercase().contains(&q)))
                    .map(|e| (e.bundle.clone(), e.clip.clone()))
            };
            let Some((b, c)) = found else {
                return Err(format!("animation clip not found: {clip_query}"));
            };
            clip_to_load = Some((b, c));
            anim_time = opts.time;
        }

        if let Some((bundle, clip)) = clip_to_load {
            seq += 1;
            worker.send_extract_animation(seq, &bundle, &clip);
            let anim_path = loop {
                match worker.res_rx.recv() {
                    Ok(BackendMsg::AnimationExtracted {
                        seq: rseq,
                        path,
                        error,
                        ..
                    }) if rseq == seq => {
                        if let Some(err) = error {
                            return Err(format!("extract animation failed: {err}"));
                        }
                        break path.ok_or_else(|| "extract animation returned no path".to_string())?;
                    }
                    Ok(BackendMsg::Error(e)) => return Err(format!("extract animation error: {e}")),
                    Ok(_) => {}
                    Err(e) => return Err(format!("backend closed during extract_animation: {e}")),
                }
            };
            let loaded = LoadedAnimation::load_json(Path::new(&anim_path))
                .map_err(|e| format!("LoadedAnimation::load_json {anim_path}: {e}"))?;
            if anim_time < 0.0 {
                anim_time = (-anim_time) * loaded.duration.max(0.0);
            }
            active_anim = Some(Arc::new(loaded));
        }
    }

    // Boot headless wgpu device & SceneRenderer
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .ok_or_else(|| "no wgpu GPU adapter available".to_string())?;
    let base_limits = if adapter.get_info().backend == wgpu::Backend::Gl {
        wgpu::Limits::downlevel_webgl2_defaults()
    } else {
        wgpu::Limits::default()
    };
    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("koirustsu_headless_device"),
            required_features: adapter.features() & wgpu::Features::TEXTURE_COMPRESSION_BC,
            required_limits: wgpu::Limits {
                max_texture_dimension_2d: 8192,
                ..base_limits
            },
            memory_hints: Default::default(),
        },
        None,
    ))
    .map_err(|e| format!("request_device failed: {e}"))?;

    let mut renderer = SceneRenderer::new_with_device(device, queue, &cache_dir);
    renderer.ensure_offscreen_target(opts.width, opts.height);

    // Camera setup (matching GUI presets)
    let presets = [
        CameraState { target: Vec3::new(0.0, 1.32, 0.0), yaw: 0.0, pitch: 0.04, distance: 1.05, fov_deg: 30.0 },
        CameraState { target: Vec3::new(0.0, 0.88, 0.0), yaw: 0.0, pitch: 0.06, distance: 2.35, fov_deg: 34.0 },
        CameraState { target: Vec3::new(0.0, 1.48, 0.02), yaw: 0.08, pitch: 0.02, distance: 0.55, fov_deg: 28.0 },
        CameraState { target: Vec3::new(0.0, 0.95, 0.0), yaw: 0.65, pitch: 0.10, distance: 2.15, fov_deg: 32.0 },
        CameraState { target: Vec3::new(0.0, 0.95, 0.0), yaw: std::f32::consts::PI, pitch: 0.08, distance: 2.15, fov_deg: 32.0 },
    ];
    let cam = if let Some([yaw_deg, pitch_deg, dist, tx, ty, tz]) = opts.cam_custom {
        CameraState {
            target: Vec3::new(tx, ty, tz),
            yaw: yaw_deg.to_radians(),
            pitch: pitch_deg.to_radians().clamp(-1.35, 1.35),
            distance: dist.clamp(0.06, 8.0),
            fov_deg: 32.0,
        }
    } else {
        let p = &presets[opts.cam_preset.unwrap_or(1)];
        CameraState {
            target: p.target,
            yaw: p.yaw,
            pitch: p.pitch,
            distance: p.distance,
            fov_deg: p.fov_deg,
        }
    };

    // Background setup
    let mut static_bg = cfg.static_bg_color;
    let mut bg_rgba: Option<Vec<u8>> = None;
    if let Some(bg_arg) = &opts.bg {
        let rgb: Vec<f32> = bg_arg
            .split(',')
            .filter_map(|s| s.trim().parse::<f32>().ok())
            .collect();
        if rgb.len() == 3 {
            static_bg = [rgb[0].clamp(0.0, 1.0), rgb[1].clamp(0.0, 1.0), rgb[2].clamp(0.0, 1.0)];
        } else {
            bg_rgba = Some(prepare_cover_bg_rgba(Path::new(bg_arg), opts.width, opts.height)?);
        }
    } else if cfg.bg_mode == BgMode::Image {
        let bg_dir = PathBuf::from(r"E:\koikatsu\UserData\bg");
        if bg_dir.exists() {
            let mut bgs: Vec<PathBuf> = std::fs::read_dir(&bg_dir)
                .ok()
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.eq_ignore_ascii_case("png"))
                })
                .collect();
            bgs.sort();
            if let Some(p) = bgs.get(cfg.bg_index.min(bgs.len().saturating_sub(1))) {
                bg_rgba = prepare_cover_bg_rgba(p, opts.width, opts.height).ok();
            }
        }
    }

    let shoes_type = opts.shoes_type.unwrap_or(card.status.shoes_type);
    let outline_world_w = cfg.outline_thickness * 0.000045;
    let studio_bones_arc = if studio_bones.is_empty() {
        None
    } else {
        Some(Arc::new(studio_bones))
    };

    let make_pose = |t: f32, cur_anim_time: f32| PoseParams {
        pose_idx: cfg.pose_idx,
        animate: cfg.animate_pose && active_anim.is_none() && studio_pose.is_none(),
        enable_breast_physics: cfg.enable_breast_physics,
        enable_hair_physics: cfg.enable_hair_physics,
        enable_part_anim: cfg.enable_part_anim,
        config_brow_through_hair: cfg.config_brow_through_hair,
        config_eyes_through_hair: cfg.config_eyes_through_hair,
        time: t,
        head_yaw: 0.0,
        head_pitch: 0.0,
        eye_look_yaw: 0.0,
        eye_look_pitch: 0.0,
        eye_open: opts.eye_open.unwrap_or(card.status.eyes_open_max.clamp(0.0, 1.0)),
        mouth_open: opts.mouth_open.unwrap_or(card.status.mouth_open_max),
        eyebrow_ptn: card.status.eyebrow_ptn,
        eyes_ptn: opts.eyes_ptn.unwrap_or(card.status.eyes_ptn),
        mouth_ptn: opts.mouth_ptn.unwrap_or(card.status.mouth_ptn),
        custom_anim: active_anim.clone(),
        custom_anim_time: cur_anim_time,
        custom_anim_loop: true,
        studio_pose: studio_pose.clone(),
        studio_bones: studio_bones_arc.clone(),
    };

    let mut solver = DynamicBoneSolver::default();
    let dt = 1.0 / opts.fps as f32;
    // Settle DynamicBone physics cleanly before first captured frame
    for s in 0..opts.settle_frames {
        let p = make_pose(s as f32 * dt, anim_time);
        let _ = rig.build_render_meshes_with_solver(
            &card,
            coord_idx,
            &opts.clothes_state,
            true,
            shoes_type,
            true,
            true,
            &p,
            &me_paths,
            dt,
            &mut solver,
        );
    }

    let is_video = opts.duration.is_some()
        || opts
            .output
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "mp4" | "mkv" | "webm" | "mov"));

    if !is_video {
        let p = make_pose(opts.settle_frames as f32 * dt, anim_time);
        let mut submeshes = rig.build_render_meshes_with_solver(
            &card,
            coord_idx,
            &opts.clothes_state,
            true,
            shoes_type,
            true,
            true,
            &p,
            &me_paths,
            dt,
            &mut solver,
        );
        submeshes.push(build_floor_disc());
        renderer.set_meshes(&submeshes);
        renderer.render(
            &cam,
            cfg.light_xy,
            outline_world_w,
            cfg.outline_density * 0.01,
            cfg.shadow_density * 0.01,
            cfg.shadow_type,
            cfg.rim_strength,
            0.0,
        );
        let (w, h, mut rgba) = renderer.read_target_rgba8()?;
        composite_premul_srgb_over_bg(&mut rgba, bg_rgba.as_deref(), static_bg);
        save_rgba_png(&opts.output, w, h, &rgba)?;
        Ok(opts.output)
    } else {
        let dur = opts.duration.unwrap_or(2.0);
        let total_frames = ((dur * opts.fps as f32).round() as usize).max(1);
        let mut rec = VideoRecorder::start(opts.output.clone(), opts.width, opts.height, opts.fps, true)?;
        for fi in 0..total_frames {
            let t = (opts.settle_frames + fi) as f32 * dt;
            let cur_anim = anim_time + fi as f32 * dt;
            let p = make_pose(t, cur_anim);
            let mut submeshes = rig.build_render_meshes_with_solver(
                &card,
                coord_idx,
                &opts.clothes_state,
                true,
                shoes_type,
                true,
                true,
                &p,
                &me_paths,
                dt,
                &mut solver,
            );
            submeshes.push(build_floor_disc());
            renderer.set_meshes(&submeshes);
            renderer.render(
                &cam,
                cfg.light_xy,
                outline_world_w,
                cfg.outline_density * 0.01,
                cfg.shadow_density * 0.01,
                cfg.shadow_type,
                cfg.rim_strength,
                t,
            );
            let (w, h, mut rgba) = renderer.read_target_rgba8()?;
            composite_premul_srgb_over_bg(&mut rgba, bg_rgba.as_deref(), static_bg);
            rec.push_frame(w, h, rgba)?;
        }
        let summary = rec.finish()?;
        Ok(summary.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_and_png_roundtrip() {
        let w = 4u32;
        let h = 2u32;
        let mut fg = vec![0u8; (w * h * 4) as usize];
        // Pixel 0: fully opaque red -> stays red
        fg[0..4].copy_from_slice(&[220, 40, 30, 255]);
        // Pixel 1: fully transparent -> becomes static bg (51, 102, 153)
        fg[4..8].copy_from_slice(&[0, 0, 0, 0]);
        // Pixel 2: ~50% premultiplied white over static bg -> brighter than static bg, alpha 255
        fg[8..12].copy_from_slice(&[188, 188, 188, 128]);

        composite_premul_srgb_over_bg(&mut fg, None, [0.2, 0.4, 0.6]);
        assert_eq!(&fg[0..4], &[220, 40, 30, 255]);
        assert_eq!(&fg[4..8], &[51, 102, 153, 255]);
        assert_eq!(fg[11], 255);
        assert!(fg[8] > 188 && fg[9] > 188 && fg[10] > 188);

        let tmp = std::env::temp_dir().join("koirustsu_test_capture.png");
        let _ = std::fs::remove_file(&tmp);
        save_rgba_png(&tmp, w, h, &fg).expect("save png");
        let loaded = image::open(&tmp).expect("read back png").into_rgba8();
        assert_eq!(loaded.dimensions(), (w, h));
        assert_eq!(loaded.as_raw(), &fg);
        let _ = std::fs::remove_file(&tmp);

        // Verify CF_DIB header & bottom-up BGRA conversion
        let dib = build_dib_bytes(w, h, &fg).expect("build_dib_bytes");
        assert_eq!(dib.len(), 40 + (w * h * 4) as usize);
        assert_eq!(u32::from_le_bytes(dib[0..4].try_into().unwrap()), 40);
        assert_eq!(i32::from_le_bytes(dib[4..8].try_into().unwrap()), w as i32);
        assert_eq!(i32::from_le_bytes(dib[8..12].try_into().unwrap()), h as i32);
        assert_eq!(u16::from_le_bytes(dib[14..16].try_into().unwrap()), 32);
        // Top-left pixel (row 0, col 0) in RGBA=(220,40,30,255) lands in the LAST row of bottom-up DIB as BGRA=(30,40,220,255)
        let last_row_off = 40 + (w as usize) * 4;
        assert_eq!(&dib[last_row_off..last_row_off + 4], &[30, 40, 220, 255]);
    }
}
