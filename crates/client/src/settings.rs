//! Preferences of this computer, kept in the user's configuration folder.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
};

use livekit::PlatformAudio;
use protocol::Status;
use serde::{Deserialize, Serialize};

/// What was silenced on this computer.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Muted {
    pub channels: HashSet<i64>,
    pub servers: HashSet<i64>,
}

/// A chosen audio device. The name also finds it for voice messages, which do not
/// use the same identifiers as the rooms.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Devices {
    /// `None` follows the system default.
    pub input: Option<Device>,
    pub output: Option<Device>,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub devices: Devices,
    /// How loud each person is played, from 0 to 1, by server address and then by
    /// `volume_key`.
    pub volumes_per_server: HashMap<String, HashMap<String, f32>>,
    /// Sounds of new messages and of the rooms.
    pub sounds: bool,
    /// `None` is the Downloads folder of the system.
    pub download_dir: Option<PathBuf>,
    /// Asks where to save each file.
    pub ask_where: bool,
    /// By server address: the identifiers repeat from one installation to another.
    pub muted_per_server: HashMap<String, Muted>,
    pub status: Status,
    /// Widths of the side panels, in pixels.
    pub sidebar_width: f32,
    pub members_width: f32,
    /// Whether the member list on the right is shown.
    pub members_open: bool,
    /// Address of the last server signed in to.
    pub server: Option<String>,
    /// Every server with a saved session.
    pub servers: Vec<String>,
    /// Light theme instead of the dark one.
    pub light: bool,
    /// Closing the window keeps the app in the tray, while signed in.
    pub close_to_tray: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            devices: Devices::default(),
            volumes_per_server: HashMap::new(),
            sounds: true,
            download_dir: None,
            ask_where: false,
            muted_per_server: HashMap::new(),
            status: Status::default(),
            sidebar_width: 300.,
            members_width: 240.,
            members_open: true,
            server: None,
            servers: Vec::new(),
            light: false,
            close_to_tray: true,
        }
    }
}

impl Settings {
    /// The chosen folder while it exists, otherwise the one of the system.
    pub fn download_folder(&self) -> PathBuf {
        self.download_dir
            .clone()
            .filter(|folder| folder.is_dir())
            .or_else(dirs::download_dir)
            .unwrap_or_else(std::env::temp_dir)
    }
}

/// The voice of someone and the sound of their screen have separate volumes.
pub fn volume_key(person: &str, stream: bool) -> String {
    if stream {
        format!("{person}/tela")
    } else {
        person.to_string()
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("hypinu").join("settings.json"))
}

pub fn load() -> Settings {
    path()
        .and_then(|path| fs::read(path).ok())
        .and_then(|json| serde_json::from_slice(&json).ok())
        .unwrap_or_default()
}

pub fn save(settings: &Settings) -> Result<(), String> {
    let path = path().ok_or("pasta de configuração não encontrada")?;
    let failed = |e: std::io::Error| format!("falha ao salvar a configuração: {e}");
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(failed)?;
    }
    let json = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(failed)
}

/// Microphones and speakers of this computer, as the rooms see them.
pub fn audio_devices() -> Result<(Vec<Device>, Vec<Device>), String> {
    let audio = PlatformAudio::new().map_err(|e| format!("áudio indisponível: {e}"))?;
    let inputs = audio
        .recording_devices()
        .map(|d| Device {
            id: d.id.as_str().to_string(),
            name: d.name,
        })
        .collect();
    let outputs = audio
        .playout_devices()
        .map(|d| Device {
            id: d.id.as_str().to_string(),
            name: d.name,
        })
        .collect();
    Ok((inputs, outputs))
}

/// Position of the chosen device in the current list, by identifier or by name.
/// The first of each list is the default of the system.
///
/// Selection goes by position: the library refuses identifiers it just listed.
fn position<'a>(
    mut listed: impl Iterator<Item = (usize, &'a str, &'a str)>,
    wanted: Option<&Device>,
) -> Option<usize> {
    let Some(wanted) = wanted else {
        return Some(0);
    };
    let all: Vec<_> = listed.by_ref().collect();
    all.iter()
        .find(|(_, id, _)| *id == wanted.id)
        .or_else(|| all.iter().find(|(_, _, name)| *name == wanted.name))
        .map(|(index, _, _)| *index)
}

fn input_position(audio: &PlatformAudio, devices: &Devices) -> Result<usize, String> {
    let listed: Vec<_> = audio.recording_devices().collect();
    position(
        listed
            .iter()
            .map(|d| (d.index, d.id.as_str(), d.name.as_str())),
        devices.input.as_ref(),
    )
    .ok_or_else(|| "o microfone escolhido não está conectado".into())
}

fn output_position(audio: &PlatformAudio, devices: &Devices) -> Result<usize, String> {
    let listed: Vec<_> = audio.playout_devices().collect();
    position(
        listed
            .iter()
            .map(|d| (d.index, d.id.as_str(), d.name.as_str())),
        devices.output.as_ref(),
    )
    .ok_or_else(|| "a saída escolhida não está conectada".into())
}

/// Chooses the devices before a call. What is missing is left on the default.
pub fn apply(audio: &PlatformAudio, devices: &Devices) -> Result<(), String> {
    let input = input_position(audio, devices).and_then(|index| {
        audio
            .set_recording_device_by_index(index)
            .map_err(|error| format!("microfone: {error}"))
    });
    let output = output_position(audio, devices).and_then(|index| {
        audio
            .set_playout_device_by_index(index)
            .map_err(|error| format!("saída de som: {error}"))
    });
    input.and(output)
}

/// Changes devices during a call.
pub fn switch(audio: &PlatformAudio, devices: &Devices) -> Result<(), String> {
    let input = input_position(audio, devices).and_then(|index| {
        audio
            .switch_recording_device_by_index(index)
            .map_err(|error| format!("troca de microfone: {error}"))
    });
    let output = output_position(audio, devices).and_then(|index| {
        audio
            .switch_playout_device_by_index(index)
            .map_err(|error| format!("troca de saída: {error}"))
    });
    input.and(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_identifier_then_by_name() {
        let listed = [(0, "a", "Padrão"), (1, "b", "Mic USB")];
        let wanted = |id: &str, name: &str| Device {
            id: id.into(),
            name: name.into(),
        };
        let find = |device: Option<Device>| position(listed.into_iter(), device.as_ref());
        assert_eq!(find(None), Some(0));
        assert_eq!(find(Some(wanted("b", "outro"))), Some(1));
        assert_eq!(find(Some(wanted("x", "Mic USB"))), Some(1));
        assert_eq!(find(Some(wanted("x", "sumiu"))), None);
    }
}
