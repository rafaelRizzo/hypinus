//! Short sounds made on the spot, so that no audio files ship with the app.
//! They are played by this process: a screen share never carries them to others.

use std::{thread, time::Duration};

use rodio::source::{SineWave, Source};

use crate::{media, settings};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sound {
    /// A message in a conversation that is not being looked at.
    Message,
    /// Someone, this member included, entered the room.
    Join,
    Leave,
}

impl Sound {
    /// Frequencies in hertz with their length in milliseconds.
    fn notes(self) -> [(f32, u64); 2] {
        match self {
            Self::Message => [(880., 70), (1174.7, 110)],
            // Rising to come in, falling to go out.
            Self::Join => [(523.3, 90), (784., 140)],
            Self::Leave => [(784., 90), (523.3, 140)],
        }
    }

    fn tones(self) -> [impl Source + Send + 'static; 2] {
        self.notes().map(|(hertz, milliseconds)| {
            SineWave::new(hertz)
                .take_duration(Duration::from_millis(milliseconds))
                .amplify(0.12)
                // No click at the start of each note.
                .fade_in(Duration::from_millis(12))
        })
    }
}

pub fn play(sound: Sound) {
    if !settings::load().sounds {
        return;
    }
    // Opening the device takes a moment: never on the interface thread.
    thread::spawn(move || {
        let device = match media::output_device() {
            Ok(device) => device,
            Err(error) => return eprintln!("som: {error}"),
        };
        let player = rodio::Player::connect_new(device.mixer());
        for note in sound.tones() {
            player.append(note);
        }
        player.sleep_until_end();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_is_short_audible_and_quiet() {
        for sound in [Sound::Message, Sound::Join, Sound::Leave] {
            let (mut seconds, mut peak) = (0f32, 0f32);
            for tone in sound.tones() {
                let rate = tone.sample_rate().get() as f32;
                let samples: Vec<f32> = tone.collect();
                seconds += samples.len() as f32 / rate;
                peak = samples.iter().fold(peak, |top, s| top.max(s.abs()));
            }
            assert!((0.1..0.4).contains(&seconds), "{sound:?}: {seconds}s");
            assert!((0.05..=0.12).contains(&peak), "{sound:?}: pico {peak}");
        }
    }
}
