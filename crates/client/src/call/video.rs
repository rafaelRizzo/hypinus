//! Shared screens being received: only the latest picture of each is kept.

use std::{
    collections::HashMap,
    sync::{
        Arc, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

use futures::{StreamExt, channel::mpsc::UnboundedSender};
use libwebrtc::{
    native::yuv_helper,
    video_frame::{BoxVideoFrame, VideoBuffer},
    video_stream::native::NativeVideoStream,
    video_track::RtcVideoTrack,
};

use super::{Pictures, Update};

/// Widest picture handed to the screen: beyond this the window cannot show more.
const MAX_WIDTH: u32 = 2560;

#[derive(Clone)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub bgra: Arc<Vec<u8>>,
    /// Grows with every frame, to tell a new one from the one already shown.
    pub sequence: u64,
}

#[derive(Clone, Default)]
pub struct Screens {
    pictures: Pictures,
    /// A frame was announced and nobody took one yet: no need to announce again.
    announced: Arc<AtomicBool>,
}

impl Screens {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Picture>> {
        self.pictures.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Must be called on every `Update::Frame`, wanted or not, so that the next
    /// frame is announced too.
    pub fn acknowledge(&self) {
        self.announced.store(false, Ordering::Release);
    }

    /// The latest picture of a screen.
    pub fn get(&self, owner: &str) -> Option<Picture> {
        self.lock().get(owner).cloned()
    }

    pub fn remove(&self, owner: &str) {
        self.lock().remove(owner);
        self.acknowledge();
    }

    /// Stores a picture and returns whether it should be announced: a slow screen
    /// gets one announcement at a time instead of a queue.
    fn put(&self, owner: &str, picture: Picture) -> bool {
        self.lock().insert(owner.to_string(), picture);
        !self.announced.swap(true, Ordering::AcqRel)
    }
}

fn to_picture(frame: &BoxVideoFrame, sequence: u64) -> Picture {
    let mut planar = frame.buffer.to_i420();
    let (mut width, mut height) = (planar.width(), planar.height());
    if width > MAX_WIDTH {
        height = (u64::from(height) * u64::from(MAX_WIDTH) / u64::from(width)) as u32 & !1;
        width = MAX_WIDTH;
        planar = planar.scale(width as i32, height as i32);
    }
    let (stride_y, stride_u, stride_v) = planar.strides();
    let (y, u, v) = planar.data();
    let mut bgra = vec![0; (width * height * 4) as usize];
    // ARGB in libyuv is B, G, R, A in memory, which is what the interface draws.
    yuv_helper::i420_to_argb(
        y,
        stride_y,
        u,
        stride_u,
        v,
        stride_v,
        &mut bgra,
        width * 4,
        width as i32,
        height as i32,
    );
    Picture {
        width,
        height,
        bgra: Arc::new(bgra),
        sequence,
    }
}

/// Converts frames as they arrive.
pub async fn watch(
    track: RtcVideoTrack,
    owner: String,
    screens: Screens,
    updates: UnboundedSender<Update>,
) {
    let mut stream = NativeVideoStream::new(track);
    let mut sequence = 0;
    while let Some(frame) = stream.next().await {
        sequence += 1;
        if screens.put(&owner, to_picture(&frame, sequence))
            && updates.unbounded_send(Update::Frame).is_err()
        {
            break;
        }
    }
}
