//! Voice messages: while recording, before sending and once received.

use std::path::Path;

use super::{prelude::*, widgets::danger_icon};
use crate::media::{Recorder, Waveform};

const BAR_MAX: f32 = 28.;
/// Bars of the live waveform, and how many seconds of audio they cover.
const LIVE_BARS: usize = 40;
const LIVE_SECONDS: f32 = 4.;
/// Player ids of the audios still in the composer, apart from attachment ids.
const DRAFT_AUDIO: i64 = -1;

fn clock(seconds: f32) -> String {
    let seconds = seconds.max(0.).round() as u32;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The waveform, with the first `played` bars painted.
fn bars(peaks: &[f32], played: f32, done: Hsla, rest: Hsla) -> Div {
    h_flex()
        .h(px(BAR_MAX))
        .gap(px(2.))
        .items_center()
        .children(peaks.iter().enumerate().map(|(index, peak)| {
            div()
                .w(px(3.))
                // Silence still shows a dot, so the length of the audio reads.
                .h(px((peak * BAR_MAX).max(3.)))
                .rounded_full()
                .bg(if (index as f32) < played { done } else { rest })
        }))
}

/// The rounded surface every voice message sits on.
fn capsule(cx: &App) -> Div {
    h_flex()
        .gap_3()
        .px_2()
        .py_1()
        .items_center()
        .rounded_full()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().muted)
}

fn play_button(id: impl Into<ElementId>, playing: bool) -> Button {
    btn(id)
        .primary()
        .size(px(32.))
        .rounded_full()
        .icon(icon(if playing { "square" } else { "play" }))
        .accessibility_label(if playing { "Parar" } else { "Ouvir" })
}

/// Seconds played of the audio `id`, if it is the one playing.
fn position(chat: &Chat, id: i64) -> Option<f32> {
    chat.player
        .as_ref()
        .filter(|p| p.attachment == id && p.playing())
        .map(|p| p.position().as_secs_f32())
}

/// Button, waveform and time, as received or as waiting to be sent.
fn track(wave: &Waveform, position: Option<f32>, button: Button, cx: &App) -> Div {
    let played = position.map_or(0., |p| p / wave.seconds.max(0.1)) * wave.peaks.len() as f32;
    let theme = cx.theme();
    capsule(cx)
        .child(button)
        .child(bars(
            &wave.peaks,
            played,
            theme.primary,
            theme.muted_foreground.opacity(0.45),
        ))
        .child(
            div()
                .pr_2()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(clock(position.unwrap_or(wave.seconds))),
        )
}

impl Hypinu {
    pub fn voice_message(
        &self,
        chat: &Chat,
        attachment: &Attachment,
        wave: &Waveform,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = attachment.id;
        let position = position(chat, id);
        let target = attachment.clone();
        let button = play_button(("voice", id as u64), position.is_some())
            .on_click(cx.listener(move |this, _, _, cx| this.open_attachment(target.clone(), cx)));
        track(wave, position, button, cx)
    }

    /// An audio in the composer: listen to it before sending, or throw it away.
    pub fn voice_draft(
        &self,
        chat: &Chat,
        index: usize,
        path: &Path,
        wave: &Waveform,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = DRAFT_AUDIO - index as i64;
        let position = position(chat, id);
        let target = path.to_path_buf();
        let button = play_button(("draft-voice", index), position.is_some())
            .on_click(cx.listener(move |this, _, _, cx| this.play_draft(target.clone(), id, cx)));
        let discard = danger_icon(("discard-voice", index), "trash", "Descartar áudio", cx)
            .on_click(cx.listener(move |this, _, _, cx| this.remove_draft(index, cx)));
        track(wave, position, button, cx).child(discard)
    }

    /// An audio on its way: its shape, with a spinner or the sign of failure.
    pub fn voice_outgoing(&self, wave: &Waveform, status: Div, cx: &App) -> Div {
        let theme = cx.theme();
        let rest = theme.muted_foreground.opacity(0.45);
        capsule(cx)
            .child(status)
            .child(bars(&wave.peaks, 0., rest, rest))
            .child(
                div()
                    .pr_2()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(clock(wave.seconds)),
            )
    }

    /// Takes the place of the field while the microphone is on.
    pub fn recording_bar(&self, recorder: &Recorder, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (red, muted) = (theme.danger, theme.muted_foreground);
        let discard = danger_icon("cancel-recording", "trash", "Descartar gravação", cx)
            .on_click(cx.listener(|this, _, _, cx| this.cancel_recording(cx)));
        let levels = recorder.levels(LIVE_BARS, LIVE_SECONDS);
        h_flex()
            .gap_3()
            .px_2()
            .items_center()
            .child(discard)
            .child(div().size(px(10.)).rounded_full().bg(red).with_animation(
                "recording-dot",
                Animation::new(std::time::Duration::from_millis(1200)).repeat(),
                // Fades out and back in: a live light.
                |dot, delta| dot.opacity((delta - 0.5).abs() * 1.4 + 0.3),
            ))
            .child(div().w(px(40.)).text_sm().child(clock(recorder.elapsed())))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(bars(&levels, 0., red, muted)),
            )
            .child(
                btn("keep-recording")
                    .ghost()
                    .icon(icon("square"))
                    .label("Ouvir antes")
                    .on_click(
                        cx.listener(|this, _, window, cx| this.finish_recording(false, window, cx)),
                    ),
            )
            .child(
                btn("send-recording")
                    .primary()
                    .rounded_full()
                    .icon(icon("send"))
                    .label("Enviar")
                    .on_click(
                        cx.listener(|this, _, window, cx| this.finish_recording(true, window, cx)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::clock;

    #[test]
    fn minutes_and_seconds() {
        assert_eq!(clock(0.), "0:00");
        assert_eq!(clock(65.4), "1:05");
    }
}
