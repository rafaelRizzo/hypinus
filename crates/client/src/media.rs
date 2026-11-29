//! Voice recording and playback, and where downloaded files live.

use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use cpal::{
    FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};

const MAX_SECONDS: usize = 300;

/// File extension for the types the client opens by itself. The extension always
/// comes from this list, never from the name the sender chose.
pub fn extension_for(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        "video/x-matroska" => "mkv",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/mpeg" => "mp3",
        "audio/ogg" => "ogg",
        "audio/mp4" | "audio/m4a" => "m4a",
        "application/pdf" => "pdf",
        _ => return None,
    })
}

/// The folder where files of one installation are kept.
fn cache_dir(server: &str) -> PathBuf {
    let host: String = server
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let root = dirs::cache_dir().unwrap_or_else(std::env::temp_dir);
    root.join("hypinu").join(host)
}

/// Where a server picture is kept. The name comes from the server: only a plain one.
pub fn icon_path(server: &str, key: &str) -> Option<PathBuf> {
    let plain = (key.starts_with("icon-") || key.starts_with("avatar-"))
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        && !key.contains("..");
    plain.then(|| cache_dir(server).join(key))
}

/// Where an attachment is kept for display, if its type is in the list above.
pub fn cache_path(server: &str, id: i64, mime: &str) -> Option<PathBuf> {
    let extension = extension_for(mime)?;
    Some(cache_dir(server).join(format!("{id}.{extension}")))
}

/// Cuts a long name before its extension, which must survive: cutting the end
/// could turn "a...a.exe.pdf" into a program.
fn shorten(name: &str) -> String {
    const LIMIT: usize = 120;
    if name.chars().count() <= LIMIT {
        return name.into();
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if extension.chars().count() < 16 => {
            (stem, format!(".{extension}"))
        }
        _ => (name, String::new()),
    };
    let stem: String = stem
        .chars()
        .take(LIMIT - extension.chars().count())
        .collect();
    format!("{stem}{extension}")
}

/// Strips anything that could escape the folder or confuse the file system.
pub fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = shorten(cleaned.trim_matches([' ', '.']));
    let cleaned = cleaned.as_str();
    let stem = cleaned
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")));
    match cleaned {
        "" => "arquivo".into(),
        _ if reserved => format!("_{cleaned}"),
        _ => cleaned.into(),
    }
}

/// Writes a pasted picture to a temporary file. Bitmaps, as Windows hands out
/// screenshots, become PNG: far smaller, and shown inline by everyone.
pub fn save_pasted(bytes: &[u8], extension: &str, stamp: u128) -> Result<PathBuf, String> {
    let failed = |error: &dyn std::fmt::Display| format!("falha ao colar a imagem: {error}");
    let bitmap = extension == "bmp";
    let extension = if bitmap { "png" } else { extension };
    let path = std::env::temp_dir().join(format!("imagem-colada-{stamp}.{extension}"));
    if bitmap {
        image::load_from_memory_with_format(bytes, image::ImageFormat::Bmp)
            .and_then(|picture| picture.save(&path))
            .map_err(|e| failed(&e))?;
    } else {
        std::fs::write(&path, bytes).map_err(|e| failed(&e))?;
    }
    Ok(path)
}

/// A path in the download folder that does not overwrite anything.
pub fn download_path(name: &str) -> PathBuf {
    let folder = crate::settings::load().download_folder();
    let name = safe_file_name(name);
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) => (stem.to_string(), format!(".{extension}")),
        None => (name.clone(), String::new()),
    };
    let mut path = folder.join(&name);
    let mut number = 1;
    while path.exists() {
        path = folder.join(format!("{stem} ({number}){extension}"));
        number += 1;
    }
    path
}

pub struct Recorder {
    _stream: Stream,
    /// Mono samples at the device rate.
    samples: Arc<Mutex<Vec<i16>>>,
    rate: u32,
}

fn capture<T>(
    device: &cpal::Device,
    config: StreamConfig,
    samples: Arc<Mutex<Vec<i16>>>,
    limit: usize,
) -> Result<Stream, cpal::Error>
where
    T: SizedSample,
    i16: FromSample<T>,
{
    let channels = usize::from(config.channels).max(1);
    device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let mut samples = samples.lock().unwrap_or_else(|e| e.into_inner());
            for frame in data.chunks(channels) {
                if samples.len() >= limit {
                    break;
                }
                let sum: i32 = frame.iter().map(|s| i32::from(i16::from_sample(*s))).sum();
                samples.push((sum / frame.len() as i32) as i16);
            }
        },
        |error| eprintln!("microfone: {error}"),
        None,
    )
}

impl Recorder {
    pub fn start() -> Result<Self, String> {
        let failed = |error: &dyn std::fmt::Display| format!("microfone indisponível: {error}");
        let host = cpal::default_host();
        let preferred = crate::settings::load().devices.input.map(|d| d.name);
        let device = host
            .input_devices()
            .ok()
            .and_then(|devices| chosen(devices, preferred.as_deref()))
            .or_else(|| host.default_input_device())
            .ok_or("nenhum microfone encontrado")?;
        let supported = device.default_input_config().map_err(|e| failed(&e))?;
        let rate = supported.sample_rate();
        let limit = rate as usize * MAX_SECONDS;
        let config = supported.config();
        let samples = Arc::new(Mutex::new(Vec::new()));
        let shared = samples.clone();
        let stream = match supported.sample_format() {
            SampleFormat::F32 => capture::<f32>(&device, config, shared, limit),
            SampleFormat::I16 => capture::<i16>(&device, config, shared, limit),
            SampleFormat::U16 => capture::<u16>(&device, config, shared, limit),
            SampleFormat::I32 => capture::<i32>(&device, config, shared, limit),
            format => return Err(failed(&format)),
        }
        .map_err(|e| failed(&e))?;
        stream.play().map_err(|e| failed(&e))?;
        Ok(Self {
            _stream: stream,
            samples,
            rate,
        })
    }

    pub fn elapsed(&self) -> f32 {
        let samples = self.samples.lock().unwrap_or_else(|e| e.into_inner());
        samples.len() as f32 / self.rate.max(1) as f32
    }

    /// Loudness of the last `seconds`, newest on the right, for a live waveform.
    pub fn levels(&self, bars: usize, seconds: f32) -> Vec<f32> {
        let samples = self.samples.lock().unwrap_or_else(|e| e.into_inner());
        let slice = ((self.rate as f32 * seconds) as usize / bars.max(1)).max(1);
        let mut levels: Vec<f32> = samples
            .rchunks(slice)
            .take(bars)
            .map(|chunk| {
                let peak = chunk.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
                // Speech rarely nears the top: scaled so that it shows.
                (f32::from(peak) / 12_000.).min(1.)
            })
            .collect();
        levels.resize(bars, 0.);
        levels.reverse();
        levels
    }

    /// Writes the recording as a mono WAV and returns its path.
    // shortcut: uncompressed (about 2 MB per minute), encode Opus when size matters.
    pub fn finish(self) -> Result<PathBuf, String> {
        let samples = self.samples.lock().unwrap_or_else(|e| e.into_inner());
        if samples.is_empty() {
            return Err("nada foi gravado".into());
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let path = std::env::temp_dir().join(format!("mensagem-de-voz-{stamp}.wav"));
        write_wav(&path, &samples, self.rate).map_err(|e| format!("falha ao salvar: {e}"))?;
        Ok(path)
    }
}

/// Averages groups of samples to bring speech down to about 16 kHz.
fn write_wav(path: &Path, samples: &[i16], rate: u32) -> Result<(), hound::Error> {
    let factor = (rate / 16_000).max(1);
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate / factor,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)?;
    for group in samples.chunks(factor as usize) {
        let sum: i32 = group.iter().map(|s| i32::from(*s)).sum();
        writer.write_sample((sum / group.len() as i32) as i16)?;
    }
    writer.finalize()
}

/// Largest size with the proportion of `(width, height)` that fits the box, without
/// ever enlarging.
pub fn fit((width, height): (u32, u32), max_width: f32, max_height: f32) -> (f32, f32) {
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (max_width / width).min(max_height / height).min(1.);
    (width * scale, height * scale)
}

/// Largest size with that proportion that fills the box, enlarging when needed.
pub fn fill((width, height): (u32, u32), max_width: f32, max_height: f32) -> (f32, f32) {
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (max_width / width).min(max_height / height);
    (width * scale, height * scale)
}

/// The device with the chosen name, or `None` to use the default of the system.
fn chosen(devices: impl Iterator<Item = cpal::Device>, name: Option<&str>) -> Option<cpal::Device> {
    let name = name?;
    devices.into_iter().find(|device| {
        device.description().is_ok_and(|d| {
            // The rooms and the system word the same device slightly differently.
            name.contains(d.name()) || d.name().contains(name)
        })
    })
}

/// Number of bars of a voice message.
const BARS: usize = 48;

/// The shape of a recording: loudness of each slice, from 0 to 1.
pub struct Waveform {
    pub peaks: Vec<f32>,
    pub seconds: f32,
}

/// `None` for anything that is not a WAV this app can read.
pub fn waveform(path: &Path) -> Option<Waveform> {
    let mut reader = hound::WavReader::open(path).ok()?;
    let spec = reader.spec();
    let samples: Vec<i16> = reader.samples::<i16>().collect::<Result<_, _>>().ok()?;
    if samples.is_empty() || spec.sample_rate == 0 {
        return None;
    }
    let slice = samples.len().div_ceil(BARS);
    let peaks: Vec<u16> = samples
        .chunks(slice)
        .map(|chunk| chunk.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0))
        .collect();
    // Relative to the loudest slice: a quiet recording still has a shape.
    let loudest = f32::from(peaks.iter().copied().max().unwrap_or(0).max(1));
    Some(Waveform {
        peaks: peaks.iter().map(|p| f32::from(*p) / loudest).collect(),
        seconds: samples.len() as f32 / (spec.sample_rate * u32::from(spec.channels.max(1))) as f32,
    })
}

/// The chosen speaker, or the default one of the system.
pub fn output_device() -> Result<rodio::MixerDeviceSink, rodio::DeviceSinkError> {
    let preferred = crate::settings::load().devices.output.map(|d| d.name);
    let chosen = cpal::default_host()
        .output_devices()
        .ok()
        .and_then(|devices| chosen(devices, preferred.as_deref()))
        .and_then(|device| rodio::DeviceSinkBuilder::from_device(device).ok())
        .and_then(|builder| builder.open_stream().ok());
    match chosen {
        Some(device) => Ok(device),
        None => rodio::DeviceSinkBuilder::open_default_sink(),
    }
}

pub struct Player {
    _device: rodio::MixerDeviceSink,
    player: rodio::Player,
    pub attachment: i64,
}

impl Player {
    pub fn play(path: &Path, attachment: i64) -> Result<Self, String> {
        let failed = |error: &dyn std::fmt::Display| format!("não foi possível tocar: {error}");
        let device = output_device().map_err(|e| failed(&e))?;
        let file = File::open(path).map_err(|e| failed(&e))?;
        let source = rodio::Decoder::try_from(file).map_err(|e| failed(&e))?;
        let player = rodio::Player::connect_new(device.mixer());
        player.append(source);
        Ok(Self {
            _device: device,
            player,
            attachment,
        })
    }

    pub fn playing(&self) -> bool {
        !self.player.empty()
    }

    pub fn position(&self) -> std::time::Duration {
        self.player.get_pos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_cannot_escape() {
        assert_eq!(safe_file_name("../../x.exe"), "_.._x.exe");
        assert_eq!(safe_file_name(r"C:\a?.txt"), "C__a_.txt");
        assert_eq!(safe_file_name("..."), "arquivo");
        assert_eq!(safe_file_name("con.txt"), "_con.txt");
        let long = format!("{}.exe.pdf", "a".repeat(116));
        let saved = safe_file_name(&long);
        assert!(saved.ends_with(".pdf") && saved.chars().count() == 120);
        assert_eq!(extension_for("application/x-msdownload"), None);
    }

    #[test]
    fn waveform_has_shape_and_length() {
        let path = std::env::temp_dir().join("hypinu-wave-test.wav");
        let mut samples = vec![100; 16_000];
        samples.extend([1000; 16_000]);
        write_wav(&path, &samples, 16_000).unwrap();
        let wave = waveform(&path).unwrap();
        assert_eq!(wave.peaks.len(), BARS);
        assert!((wave.seconds - 2.).abs() < 0.01);
        assert_eq!((wave.peaks[0], wave.peaks[BARS - 1]), (0.1, 1.));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn fits_keeping_the_proportion() {
        assert_eq!(fit((2000, 1000), 500., 500.), (500., 250.));
        assert_eq!(fit((1000, 2000), 500., 500.), (250., 500.));
        assert_eq!(fit((40, 20), 500., 500.), (40., 20.));
    }

    #[test]
    fn wav_is_downsampled() {
        let path = std::env::temp_dir().join("hypinu-test.wav");
        write_wav(&path, &[100; 4800], 48_000).unwrap();
        let reader = hound::WavReader::open(&path).unwrap();
        assert_eq!((reader.spec().sample_rate, reader.len()), (16_000, 1600));
        std::fs::remove_file(path).unwrap();
    }
}
