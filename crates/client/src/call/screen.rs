//! Capturing a screen or a window and handing frames to the room.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use libwebrtc::{
    desktop_capturer::{
        DesktopCaptureSourceType, DesktopCapturer, DesktopCapturerOptions, DesktopFrame,
    },
    native::yuv_helper,
    video_frame::{I420Buffer, VideoFrame, VideoRotation},
    video_source::{RtcVideoSource, VideoResolution, native::NativeVideoSource},
};
use livekit::{
    options::{TrackPublishOptions, VideoEncoding},
    prelude::TrackSource,
};
use tokio::sync::oneshot;

/// What can be chosen when sharing: lines, frames per second and bandwidth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    pub label: &'static str,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u64,
}

const fn quality(label: &'static str, height: u32, fps: u32, mbps: u64) -> Quality {
    Quality {
        label,
        height,
        fps,
        bitrate: mbps * 1_000_000,
    }
}

pub const QUALITIES: [Quality; 5] = [
    quality("720p 30 fps", 720, 30, 3),
    quality("1080p 30 fps", 1080, 30, 5),
    quality("1080p 60 fps", 1080, 60, 8),
    quality("1440p 30 fps", 1440, 30, 9),
    quality("1440p 60 fps", 1440, 60, 14),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SourceKind {
    Screen,
    Window,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub id: u64,
    pub kind: SourceKind,
    pub title: String,
}

fn capturer(kind: SourceKind) -> Option<DesktopCapturer> {
    let mut options = DesktopCapturerOptions::new(match kind {
        SourceKind::Screen => DesktopCaptureSourceType::Screen,
        SourceKind::Window => DesktopCaptureSourceType::Window,
    });
    options.set_include_cursor(true);
    DesktopCapturer::new(options)
}

/// Screens and windows that can be shared.
pub fn sources() -> Vec<Source> {
    let mut found = Vec::new();
    for kind in [SourceKind::Screen, SourceKind::Window] {
        let Some(capturer) = capturer(kind) else {
            continue;
        };
        for (index, source) in capturer.get_source_list().into_iter().enumerate() {
            let title = match (kind, source.title()) {
                (SourceKind::Screen, _) => format!("Tela {}", index + 1),
                // Windows without a title are helpers nobody means to share.
                (SourceKind::Window, title) if title.trim().is_empty() => continue,
                (SourceKind::Window, title) => title,
            };
            found.push(Source {
                id: source.id(),
                kind,
                title,
            });
        }
    }
    found
}

/// Widest miniature of the screen picker.
const PREVIEW_WIDTH: u32 = 360;

/// One frame of a source, small, so that the right one can be told apart.
pub struct Preview {
    /// Size of the source itself.
    pub width: u32,
    pub height: u32,
    pub thumb_width: u32,
    pub thumb_height: u32,
    pub bgra: Vec<u8>,
}

fn shrink(frame: &DesktopFrame) -> Option<Preview> {
    let (width, height) = (frame.width() as u32 & !1, frame.height() as u32 & !1);
    if width < 2 || height < 2 {
        return None;
    }
    let thumb_width = width.min(PREVIEW_WIDTH);
    let thumb_height =
        ((u64::from(height) * u64::from(thumb_width) / u64::from(width)) as u32).max(2) & !1;
    let mut small = to_i420(frame.data(), frame.stride(), width, height)
        .scale(thumb_width as i32, thumb_height as i32);
    let (stride_y, stride_u, stride_v) = small.strides();
    let (y, u, v) = small.data_mut();
    let mut bgra = vec![0; (thumb_width * thumb_height * 4) as usize];
    yuv_helper::i420_to_argb(
        y,
        stride_y,
        u,
        stride_u,
        v,
        stride_v,
        &mut bgra,
        thumb_width * 4,
        thumb_width as i32,
        thumb_height as i32,
    );
    Some(Preview {
        width,
        height,
        thumb_width,
        thumb_height,
        bgra,
    })
}

/// A picture of what a source shows now. Blocks for a moment.
pub fn preview(source: &Source) -> Option<Preview> {
    let mut capturer = capturer(source.kind)?;
    let chosen = capturer
        .get_source_list()
        .into_iter()
        .find(|s| s.id() == source.id)?;
    let taken: Arc<Mutex<Option<Preview>>> = Arc::default();
    let slot = taken.clone();
    capturer.start_capture(Some(chosen), move |frame| {
        if let Ok(frame) = frame
            && let Some(preview) = shrink(&frame)
        {
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(preview);
        }
    });
    // The first capture of a screen can come back empty while it starts.
    for _ in 0..20 {
        capturer.capture_frame();
        if let Some(preview) = taken.lock().unwrap_or_else(|e| e.into_inner()).take() {
            return Some(preview);
        }
        thread::sleep(Duration::from_millis(25));
    }
    None
}

/// Size that keeps the proportion of the source, never enlarged, with even sides.
fn target_size(width: u32, height: u32, lines: u32) -> (u32, u32) {
    let target = lines.min(height).max(2);
    let scaled = (u64::from(width) * u64::from(target) / u64::from(height.max(1))) as u32;
    (scaled.max(2) & !1, target & !1)
}

/// BGRA, as Windows captures, to the planar format the encoder takes.
fn to_i420(data: &[u8], stride: u32, width: u32, height: u32) -> I420Buffer {
    let mut buffer = I420Buffer::new(width, height);
    let (stride_y, stride_u, stride_v) = buffer.strides();
    let (y, u, v) = buffer.data_mut();
    // libyuv names the layout by the little endian word: ARGB is B, G, R, A in memory.
    yuv_helper::argb_to_i420(
        data,
        stride,
        y,
        stride_y,
        u,
        stride_u,
        v,
        stride_v,
        width as i32,
        height as i32,
    );
    buffer
}

pub fn publish_options(quality: Quality) -> TrackPublishOptions {
    TrackPublishOptions {
        source: TrackSource::Screenshare,
        video_encoding: Some(VideoEncoding {
            max_bitrate: quality.bitrate,
            max_framerate: f64::from(quality.fps),
        }),
        // One layer: everyone watching a screen wants it sharp.
        simulcast: false,
        ..Default::default()
    }
}

/// The running capture. Dropping it ends the thread.
pub struct Capture(Arc<AtomicBool>);

impl Drop for Capture {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn run(
    source: Source,
    quality: Quality,
    stop: Arc<AtomicBool>,
    ready: oneshot::Sender<Result<NativeVideoSource, String>>,
    runtime: tokio::runtime::Handle,
) {
    // The video source of the library expects to be created inside the runtime.
    let _runtime = runtime.enter();
    let Some(mut capturer) = capturer(source.kind) else {
        let _ = ready.send(Err("captura de tela indisponível".into()));
        return;
    };
    let Some(chosen) = capturer
        .get_source_list()
        .into_iter()
        .find(|s| s.id() == source.id)
    else {
        let _ = ready.send(Err("a tela ou janela escolhida não existe mais".into()));
        return;
    };

    // The callback leaves each frame here: only it can read the frame.
    let latest: Arc<Mutex<Option<(I420Buffer, u32, u32)>>> = Arc::default();
    let slot = latest.clone();
    let lines = quality.height;
    capturer.start_capture(Some(chosen), move |frame| {
        let Ok(frame): Result<DesktopFrame, _> = frame else {
            return;
        };
        let (width, height) = (frame.width() as u32 & !1, frame.height() as u32 & !1);
        if width < 2 || height < 2 {
            return;
        }
        let mut full = to_i420(frame.data(), frame.stride(), width, height);
        let (target_width, target_height) = target_size(width, height, lines);
        let buffer = if (target_width, target_height) == (width, height) {
            full
        } else {
            full.scale(target_width as i32, target_height as i32)
        };
        *slot.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((buffer, target_width, target_height));
    });

    let interval = Duration::from_secs_f64(1. / f64::from(quality.fps));
    let started = Instant::now();
    let mut ready = Some(ready);
    let mut video: Option<NativeVideoSource> = None;
    let mut next = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        capturer.capture_frame();
        let frame = latest.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((buffer, width, height)) = frame {
            // The size of the first frame tells how big the source of the room is.
            let source = video.get_or_insert_with(|| {
                NativeVideoSource::new(VideoResolution { width, height }, true)
            });
            if let Some(ready) = ready.take() {
                let _ = ready.send(Ok(source.clone()));
            }
            let mut frame = VideoFrame::new(VideoRotation::VideoRotation0, buffer);
            frame.timestamp_us = started.elapsed().as_micros() as i64;
            source.capture_frame(&frame);
        } else if ready.is_some() && started.elapsed() > Duration::from_secs(5) {
            if let Some(ready) = ready.take() {
                let _ = ready.send(Err("nenhuma imagem veio da tela escolhida".into()));
            }
            return;
        }
        next += interval;
        match next.checked_duration_since(Instant::now()) {
            Some(wait) => thread::sleep(wait),
            // Behind: skip ahead instead of capturing in a burst.
            None => next = Instant::now(),
        }
    }
}

/// Starts capturing and returns the video source to publish.
pub async fn start(source: Source, quality: Quality) -> Result<(Capture, RtcVideoSource), String> {
    let stop = Arc::new(AtomicBool::new(false));
    let capture = Capture(stop.clone());
    let (ready, started) = oneshot::channel();
    let runtime = tokio::runtime::Handle::current();
    thread::spawn(move || run(source, quality, stop, ready, runtime));
    let video = started
        .await
        .map_err(|_| "a captura de tela parou".to_string())??;
    Ok((capture, RtcVideoSource::Native(video)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_the_five_qualities() {
        let labels: Vec<&str> = QUALITIES.iter().map(|q| q.label).collect();
        assert_eq!(
            labels,
            [
                "720p 30 fps",
                "1080p 30 fps",
                "1080p 60 fps",
                "1440p 30 fps",
                "1440p 60 fps"
            ]
        );
    }

    #[test]
    fn keeps_proportion_and_never_enlarges() {
        assert_eq!(target_size(2560, 1440, 720), (1280, 720));
        assert_eq!(target_size(1920, 1080, 1440), (1920, 1080));
        assert_eq!(target_size(3440, 1440, 1080), (2580, 1080));
        assert_eq!(target_size(1001, 501, 720), (1000, 500));
    }
}
