//! Recording, listening before sending and discarding voice messages.

use std::{path::PathBuf, time::Duration};

use gpui_kit::*;

use crate::{Hypinu, media};

const RECORDING_FRAME: Duration = Duration::from_millis(80);

impl Hypinu {
    pub fn start_recording(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        // Playing would be recorded by the microphone.
        chat.player = None;
        match media::Recorder::start() {
            Ok(recorder) => {
                chat.recorder = Some(recorder);
                self.notice = SharedString::default();
                self.follow_recording(cx);
            }
            Err(error) => self.notice = error.into(),
        }
        cx.notify();
    }

    /// Redraws the time and the live waveform while the microphone is on.
    fn follow_recording(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(RECORDING_FRAME).await;
                let recording = this.update(cx, |this, cx| {
                    cx.notify();
                    this.chat.as_ref().is_some_and(|c| c.recorder.is_some())
                });
                if !matches!(recording, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn cancel_recording(&mut self, cx: &mut Context<Self>) {
        self.update_chat(cx, |chat| chat.recorder = None);
    }

    /// Stops and keeps the audio to be listened to, or sends it right away.
    pub fn finish_recording(&mut self, send: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(recorder) = self.chat.as_mut().and_then(|c| c.recorder.take()) else {
            return;
        };
        match recorder.finish() {
            Ok(path) => {
                self.attach(vec![path], cx);
                if send {
                    self.send(window, cx);
                }
            }
            Err(error) => self.notice = error.into(),
        }
        cx.notify();
    }

    /// Plays or stops an audio that is still in the composer.
    pub fn play_draft(&mut self, path: PathBuf, id: i64, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        if chat
            .player
            .as_ref()
            .is_some_and(|p| p.attachment == id && p.playing())
        {
            chat.player = None;
            return cx.notify();
        }
        match media::Player::play(&path, id) {
            Ok(player) => {
                chat.player = Some(player);
                self.follow_playback(cx);
            }
            Err(error) => self.notice = error.into(),
        }
        cx.notify();
    }

    pub fn remove_draft(&mut self, index: usize, cx: &mut Context<Self>) {
        self.update_chat(cx, |chat| {
            if index < chat.pending.len() {
                chat.player = None;
                chat.pending.remove(index);
            }
        });
    }
}
