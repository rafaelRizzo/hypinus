//! What the computer is playing, leaving out this app: the voices of the room are
//! played by this process, so they never go back into the room as an echo.

#[cfg(not(windows))]
use libwebrtc::audio_source::native::NativeAudioSource;

pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: u32 = 2;

#[cfg(windows)]
pub use windows::{Loopback, start};

#[cfg(windows)]
mod windows {
    use std::{
        borrow::Cow,
        collections::VecDeque,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        thread,
    };

    use libwebrtc::{audio_frame::AudioFrame, audio_source::native::NativeAudioSource};
    use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat, initialize_mta};

    use super::{CHANNELS, SAMPLE_RATE};

    /// Ten milliseconds, the size of the frames WebRTC takes.
    const FRAME_SAMPLES: usize = (SAMPLE_RATE / 100) as usize;
    /// 32 bit float, two channels.
    const BYTES_PER_SAMPLE: usize = 4 * CHANNELS as usize;

    /// The running capture. Dropping it ends the thread.
    pub struct Loopback(Arc<AtomicBool>);

    impl Drop for Loopback {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    pub fn start(source: NativeAudioSource) -> Result<Loopback, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let runtime = tokio::runtime::Handle::current();
        let (ready, opened) = mpsc::channel();
        thread::spawn(move || {
            if let Err(error) = capture(&source, &stopping, &runtime, &ready) {
                // Reaches the caller only if it happened while opening.
                let _ = ready.send(Err(error.to_string()));
                eprintln!("som do computador: {error}");
            }
        });
        opened
            .recv()
            .map_err(|_| "a captura de som parou".to_string())??;
        Ok(Loopback(stop))
    }

    fn capture(
        source: &NativeAudioSource,
        stop: &AtomicBool,
        runtime: &tokio::runtime::Handle,
        ready: &mpsc::Sender<Result<(), String>>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        initialize_mta().ok()?;
        // `false`: everything except the tree of this process.
        let mut client = AudioClient::new_application_loopback_client(std::process::id(), false)?;
        let format = WaveFormat::new(
            32,
            32,
            SampleType::Float,
            SAMPLE_RATE as usize,
            CHANNELS as usize,
            None,
        );
        let mode = StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: 200_000,
        };
        client.initialize_client(&format, Direction::Capture, mode, None)?;
        let event = client.set_get_eventhandle()?;
        let capture = client.get_audiocaptureclient()?;
        client.start_stream()?;
        let _ = ready.send(Ok(()));

        let mut bytes = VecDeque::new();
        while !stop.load(Ordering::Relaxed) {
            capture.read_from_device_to_deque(&mut bytes)?;
            while bytes.len() >= FRAME_SAMPLES * BYTES_PER_SAMPLE {
                let samples: Vec<i16> = (0..FRAME_SAMPLES * CHANNELS as usize)
                    .map(|_| {
                        let mut word = [0; 4];
                        for byte in &mut word {
                            *byte = bytes.pop_front().unwrap_or_default();
                        }
                        (f32::from_le_bytes(word).clamp(-1., 1.) * f32::from(i16::MAX)) as i16
                    })
                    .collect();
                let frame = AudioFrame {
                    data: Cow::Owned(samples),
                    sample_rate: SAMPLE_RATE,
                    num_channels: CHANNELS,
                    samples_per_channel: FRAME_SAMPLES as u32,
                };
                runtime.block_on(source.capture_frame(&frame))?;
            }
            // Nothing playing means no events: wake up anyway to see `stop`.
            let _ = event.wait_for_event(200);
        }
        client.stop_stream()?;
        Ok(())
    }
}

#[cfg(not(windows))]
pub struct Loopback;

#[cfg(not(windows))]
pub fn start(_: NativeAudioSource) -> Result<Loopback, String> {
    Err("por enquanto só no Windows".into())
}
