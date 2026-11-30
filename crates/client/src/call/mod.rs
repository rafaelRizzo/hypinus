//! Being inside a room. Media runs on its own threads with its own async runtime;
//! the screen only sends commands and receives what changed.

mod screen;
mod system_audio;
mod video;

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    thread,
};

use futures::channel::mpsc::UnboundedSender;
use libwebrtc::{
    audio_source::{AudioSourceOptions, native::NativeAudioSource},
    audio_track::RtcAudioTrack,
};
use livekit::{PlatformAudio, prelude::*};
use tokio::sync::mpsc;

pub use screen::{Preview, QUALITIES, Quality, Source, SourceKind, preview, sources};
pub use video::{Picture, Screens};

use crate::settings::{self, Devices};

#[derive(Clone, Debug)]
pub struct ShareRequest {
    pub source: Source,
    pub quality: Quality,
    /// Send what the computer plays, except what this app plays.
    pub system_audio: bool,
}

pub enum Command {
    Mute(bool),
    Deafen(bool),
    Share(ShareRequest),
    StopShare,
    Devices(Devices),
    /// Whose shared screen to receive and draw, this member's own included.
    Watch(Option<String>),
    /// How loud one voice or screen is played, from 0 to 1, by `settings::volume_key`.
    Volume(String, f32),
    Leave,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Peer {
    pub name: String,
    /// Who this is even after changing names, see `person`.
    pub person: String,
    pub me: bool,
    pub muted: bool,
    pub speaking: bool,
    pub sharing: bool,
    /// The shared screen comes with sound.
    pub sound: bool,
}

pub enum Update {
    Connected,
    Peers(Vec<Peer>),
    /// A screen this member is sharing started or stopped.
    Sharing(bool),
    /// There is a newer picture in `Screens`.
    Frame,
    Notice(String),
    /// The call is over, with the reason when it was not asked for.
    Ended(Option<String>),
}

/// The screen's end of a call. Dropping it leaves the room.
pub struct Call {
    commands: mpsc::UnboundedSender<Command>,
    pub screens: Screens,
}

impl Call {
    /// A call connected to nothing, for the demonstration screens.
    #[cfg(debug_assertions)]
    pub fn idle() -> Self {
        let (commands, _) = mpsc::unbounded_channel();
        Self {
            commands,
            screens: Screens::default(),
        }
    }

    pub fn send(&self, command: Command) {
        // Fails only after the call ended, when nothing is left to command.
        let _ = self.commands.send(command);
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        self.send(Command::Leave);
    }
}

/// Opening the audio of a room while another one closes it hangs the library for
/// good: entering and leaving take turns.
static DEVICE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
type Turn = Option<tokio::sync::MutexGuard<'static, ()>>;

/// `volumes` is what was chosen before for the people of this server.
pub fn join(
    url: String,
    token: String,
    volumes: HashMap<String, f32>,
    updates: UnboundedSender<Update>,
) -> Call {
    let (commands, received) = mpsc::unbounded_channel();
    let screens = Screens::default();
    let shared = screens.clone();
    thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build();
        // Outlives the session: the audio is released inside it.
        let mut turn = None;
        let ended = match runtime {
            Ok(runtime) => runtime.block_on(session(
                url, token, volumes, received, &updates, shared, &mut turn,
            )),
            Err(error) => Err(error.to_string()),
        };
        let _ = updates.unbounded_send(Update::Ended(ended.err()));
    });
    Call { commands, screens }
}

fn failed(what: &str) -> impl Fn(&dyn std::fmt::Display) -> String {
    let what = what.to_string();
    move |error| format!("{what}: {error}")
}

/// What is being shared right now. Dropping it stops the capture threads.
struct Sharing {
    video: screen::Capture,
    track: LocalVideoTrack,
    video_sid: TrackSid,
    audio: Option<(system_audio::Loopback, TrackSid)>,
}

async fn stop_sharing(room: &Room, sharing: &mut Option<Sharing>) {
    let Some(sharing) = sharing.take() else {
        return;
    };
    let participant = room.local_participant();
    drop(sharing.video);
    let _ = participant.unpublish_track(&sharing.video_sid).await;
    if let Some((loopback, sid)) = sharing.audio {
        drop(loopback);
        let _ = participant.unpublish_track(&sid).await;
    }
}

async fn start_sharing(
    room: &Room,
    request: ShareRequest,
) -> Result<(Sharing, Option<String>), String> {
    let participant = room.local_participant();
    let (capture, source) = screen::start(request.source, request.quality).await?;
    let track = LocalVideoTrack::create_video_track("tela", source);
    let publication = participant
        .publish_track(
            LocalTrack::Video(track.clone()),
            screen::publish_options(request.quality),
        )
        .await
        .map_err(|e| failed("não foi possível compartilhar")(&e))?;
    let mut warning = None;
    let mut audio = None;
    if request.system_audio {
        let source = NativeAudioSource::new(
            AudioSourceOptions::default(),
            system_audio::SAMPLE_RATE,
            system_audio::CHANNELS,
            200,
        );
        match system_audio::start(source.clone()) {
            Ok(loopback) => {
                let track = LocalAudioTrack::create_audio_track(
                    "som-do-computador",
                    livekit::webrtc::audio_source::RtcAudioSource::Native(source),
                );
                let options = TrackPublishOptions {
                    source: TrackSource::ScreenshareAudio,
                    // Music and video sound are not speech: do not cut silences.
                    dtx: false,
                    ..Default::default()
                };
                match participant
                    .publish_track(LocalTrack::Audio(track), options)
                    .await
                {
                    Ok(publication) => audio = Some((loopback, publication.sid())),
                    Err(error) => warning = Some(format!("sem o som do computador: {error}")),
                }
            }
            Err(error) => warning = Some(format!("sem o som do computador: {error}")),
        }
    }
    Ok((
        Sharing {
            video: capture,
            track,
            video_sid: publication.sid(),
            audio,
        },
        warning,
    ))
}

/// The member id the server put in the token, marked so as not to pass for a name.
/// An older server sends none: the name is what is left.
fn person(participant: &RemoteParticipant) -> String {
    let id = participant.metadata();
    if id.is_empty() {
        participant.identity().to_string()
    } else {
        format!("#{id}")
    }
}

/// Who is in the room, this member first, then by name.
fn peers(room: &Room, speaking: &HashSet<String>, muted: bool, sharing: bool) -> Vec<Peer> {
    let me = room.local_participant().identity().to_string();
    let mut peers: Vec<Peer> = room
        .remote_participants()
        .values()
        .map(|participant| {
            let publications = participant.track_publications();
            let name = participant.identity().to_string();
            Peer {
                muted: publications
                    .values()
                    .filter(|p| p.source() == TrackSource::Microphone)
                    .all(|p| p.is_muted()),
                sharing: publications
                    .values()
                    .any(|p| p.source() == TrackSource::Screenshare),
                sound: publications
                    .values()
                    .any(|p| p.source() == TrackSource::ScreenshareAudio),
                speaking: speaking.contains(&name),
                me: false,
                person: person(participant),
                name,
            }
        })
        .collect();
    peers.sort_by(|a, b| a.name.cmp(&b.name));
    peers.insert(
        0,
        Peer {
            speaking: speaking.contains(&me),
            me: true,
            muted,
            sharing,
            sound: false,
            person: me.clone(),
            name: me,
        },
    );
    peers
}

/// Picture and sound of a shared screen: only received when asked to watch.
fn of_screen(publication: &RemoteTrackPublication) -> bool {
    matches!(
        publication.source(),
        TrackSource::Screenshare | TrackSource::ScreenshareAudio
    )
}

fn choose(room: &Room, watched: Option<&str>) {
    for participant in room.remote_participants().values() {
        let identity = participant.identity().to_string();
        let wanted = watched == Some(identity.as_str());
        for publication in participant.track_publications().values() {
            if of_screen(publication) {
                publication.set_subscribed(wanted);
            }
        }
    }
}

/// Draws this member's own screen only while they look at it: converting every
/// frame costs processor.
fn preview_own(
    room: &Room,
    task: &mut Option<tokio::task::JoinHandle<()>>,
    sharing: Option<&Sharing>,
    watched: Option<&str>,
    screens: &Screens,
    updates: &UnboundedSender<Update>,
) {
    let me = room.local_participant().identity().to_string();
    match sharing.filter(|_| watched == Some(me.as_str())) {
        Some(sharing) if task.is_none() => {
            *task = Some(tokio::spawn(video::watch(
                sharing.track.rtc_track(),
                me,
                screens.clone(),
                updates.clone(),
            )));
        }
        Some(_) => {}
        None => {
            if let Some(task) = task.take() {
                task.abort();
                screens.remove(&me);
            }
        }
    }
}

/// Plays a remote voice or screen as loud as the member chose for it.
fn level(
    track: &RtcAudioTrack,
    source: TrackSource,
    owner: &RemoteParticipant,
    volumes: &HashMap<String, f32>,
) {
    let stream = source == TrackSource::ScreenshareAudio;
    if let Some(volume) = volumes.get(&settings::volume_key(&person(owner), stream)) {
        track.set_volume((*volume).into());
    }
}

/// The same for everything already arriving.
fn levels(room: &Room, volumes: &HashMap<String, f32>) {
    for participant in room.remote_participants().values() {
        for publication in participant.track_publications().values() {
            if let Some(RemoteTrack::Audio(track)) = publication.track() {
                level(
                    &track.rtc_track(),
                    publication.source(),
                    participant,
                    volumes,
                );
            }
        }
    }
}

/// Deafening stops what others send from arriving at all.
fn hear(room: &Room, hear: bool) {
    for participant in room.remote_participants().values() {
        for publication in participant.track_publications().values() {
            if publication.kind() == TrackKind::Audio {
                publication.set_enabled(hear);
            }
        }
    }
}

async fn session(
    url: String,
    token: String,
    mut volumes: HashMap<String, f32>,
    mut commands: mpsc::UnboundedReceiver<Command>,
    updates: &UnboundedSender<Update>,
    screens: Screens,
    turn: &mut Turn,
) -> Result<(), String> {
    *turn = Some(DEVICE.lock().await);
    // Before connecting: the library then captures, plays and cancels echo itself.
    let audio = PlatformAudio::new().map_err(|e| failed("áudio indisponível")(&e))?;
    let devices = settings::load().devices;
    if let Err(error) = settings::apply(&audio, &devices) {
        let _ = updates.unbounded_send(Update::Notice(error));
    }

    let (room, mut events) = Room::connect(&url, &token, RoomOptions::default())
        .await
        .map_err(|e| failed("não foi possível entrar na sala")(&e))?;
    let tell = |update| {
        let _ = updates.unbounded_send(update);
    };
    tell(Update::Connected);

    let microphone = LocalAudioTrack::create_audio_track("microfone", audio.rtc_source());
    let options = TrackPublishOptions {
        source: TrackSource::Microphone,
        ..Default::default()
    };
    if let Err(error) = room
        .local_participant()
        .publish_track(LocalTrack::Audio(microphone.clone()), options)
        .await
    {
        tell(Update::Notice(format!("microfone indisponível: {error}")));
    }

    let (mut muted, mut deaf) = (false, false);
    let mut speaking = HashSet::new();
    let mut sharing: Option<Sharing> = None;
    let mut decoding: HashMap<TrackSid, tokio::task::JoinHandle<()>> = HashMap::new();
    let mut watched: Option<String> = None;
    let mut own = None;
    // Screens already being shared wait for the member to choose.
    choose(&room, None);
    tell(Update::Peers(peers(&room, &speaking, muted, false)));
    // In: others may now enter or leave.
    *turn = None;

    let ended = loop {
        tokio::select! {
            command = commands.recv() => match command {
                None | Some(Command::Leave) => break Ok(()),
                Some(Command::Mute(mute)) => {
                    muted = mute;
                    if mute { microphone.mute() } else { microphone.unmute() }
                }
                Some(Command::Volume(key, volume)) => {
                    volumes.insert(key, volume);
                    levels(&room, &volumes);
                }
                Some(Command::Deafen(deafen)) => {
                    deaf = deafen;
                    hear(&room, !deaf);
                }
                Some(Command::Share(request)) => {
                    preview_own(&room, &mut own, None, None, &screens, updates);
                    stop_sharing(&room, &mut sharing).await;
                    match start_sharing(&room, request).await {
                        Ok((started, warning)) => {
                            sharing = Some(started);
                            if let Some(warning) = warning {
                                tell(Update::Notice(warning));
                            }
                        }
                        Err(error) => tell(Update::Notice(error)),
                    }
                    preview_own(&room, &mut own, sharing.as_ref(), watched.as_deref(), &screens, updates);
                    tell(Update::Sharing(sharing.is_some()));
                }
                Some(Command::StopShare) => {
                    preview_own(&room, &mut own, None, None, &screens, updates);
                    stop_sharing(&room, &mut sharing).await;
                    tell(Update::Sharing(false));
                }
                Some(Command::Devices(devices)) => {
                    if let Err(error) = settings::switch(&audio, &devices) {
                        tell(Update::Notice(error));
                    }
                }
                Some(Command::Watch(owner)) => {
                    watched = owner;
                    choose(&room, watched.as_deref());
                    preview_own(&room, &mut own, sharing.as_ref(), watched.as_deref(), &screens, updates);
                }
            },
            event = events.recv() => match event {
                None => break Err("a sala foi encerrada".into()),
                Some(RoomEvent::Disconnected { reason }) => {
                    break Err(format!("você saiu da sala ({reason:?})"));
                }
                Some(RoomEvent::ActiveSpeakersChanged { speakers }) => {
                    speaking = speakers.iter().map(|p| p.identity().to_string()).collect();
                }
                Some(RoomEvent::TrackPublished { publication, participant }) => {
                    if of_screen(&publication) {
                        let identity = participant.identity().to_string();
                        publication.set_subscribed(watched.as_deref() == Some(identity.as_str()));
                    }
                }
                Some(RoomEvent::TrackSubscribed { track, publication, participant }) => {
                    match track {
                        RemoteTrack::Video(track) => {
                            let owner = participant.identity().to_string();
                            let task = tokio::spawn(video::watch(
                                track.rtc_track(),
                                owner,
                                screens.clone(),
                                updates.clone(),
                            ));
                            decoding.insert(publication.sid(), task);
                        }
                        RemoteTrack::Audio(track) => {
                            level(&track.rtc_track(), publication.source(), &participant, &volumes);
                            if deaf {
                                publication.set_enabled(false);
                            }
                        }
                    }
                }
                Some(RoomEvent::TrackUnsubscribed { publication, participant, .. }) => {
                    if let Some(task) = decoding.remove(&publication.sid()) {
                        task.abort();
                        screens.remove(&participant.identity().to_string());
                        tell(Update::Frame);
                    }
                }
                Some(_) => {}
            },
        }
        tell(Update::Peers(peers(
            &room,
            &speaking,
            muted,
            sharing.is_some(),
        )));
    };

    *turn = Some(DEVICE.lock().await);
    stop_sharing(&room, &mut sharing).await;
    for task in decoding.into_values().chain(own) {
        task.abort();
    }
    let _ = room.close().await;
    ended
}

/// Latest picture of each shared screen, by who shares it.
pub(crate) type Pictures = Arc<Mutex<HashMap<String, Picture>>>;

/// Two members in a real room of a local LiveKit: one shares, the other receives.
#[cfg(test)]
mod live {
    use std::time::{Duration, Instant};

    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as BASE64};
    use futures::channel::mpsc::{UnboundedReceiver, unbounded};
    use hmac::{Hmac, KeyInit, Mac};

    use super::*;
    use crate::settings::Devices;

    const URL: &str = "ws://127.0.0.1:7880";

    fn token(identity: &str, room: &str) -> String {
        let var = |name| std::env::var(name).expect("LiveKit keys in the environment");
        let (key, secret) = (var("LIVEKIT_API_KEY"), var("LIVEKIT_API_SECRET"));
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let claims = serde_json::json!({
            "iss": key, "sub": identity, "exp": now + 120, "nbf": now - 10,
            "video": { "roomJoin": true, "room": room, "canPublish": true, "canSubscribe": true },
        });
        let header = BASE64.encode(br#"{"alg":"HS256","typ":"JWT"}"#);
        let body = format!("{header}.{}", BASE64.encode(claims.to_string()));
        let mut mac = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(body.as_bytes());
        format!("{body}.{}", BASE64.encode(mac.finalize().into_bytes()))
    }

    fn enter(identity: &str, room: &str) -> (Call, UnboundedReceiver<Update>) {
        let (updates, received) = unbounded();
        let call = join(URL.into(), token(identity, room), HashMap::new(), updates);
        // Nothing of this machine is heard while testing.
        call.send(Command::Mute(true));
        call.send(Command::Deafen(true));
        (call, received)
    }

    /// Waits until `done` accepts an update, failing on timeout or end of call.
    fn until(
        step: &str,
        updates: &mut UnboundedReceiver<Update>,
        mut done: impl FnMut(&Update) -> bool,
    ) {
        println!("passo: {step}");
        let deadline = Instant::now() + Duration::from_secs(25);
        while Instant::now() < deadline {
            match updates.try_recv() {
                Ok(update) => {
                    if let Update::Notice(notice) = &update {
                        println!("aviso: {notice}");
                    }
                    if let Update::Ended(reason) = &update {
                        panic!("a chamada acabou: {reason:?}");
                    }
                    if done(&update) {
                        return;
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        panic!("tempo esgotado: {step}");
    }

    /// What the listener heard of one kind of track.
    #[derive(Default)]
    struct Heard {
        samples: Vec<i16>,
    }

    impl Heard {
        /// Strength of one frequency (Goertzel), relative to full scale.
        fn tone(&self, hertz: f32) -> f32 {
            let coefficient = 2. * (std::f32::consts::TAU * hertz / 48_000.).cos();
            let (mut previous, mut before) = (0f32, 0f32);
            for sample in &self.samples {
                let current = f32::from(*sample) / 32768. + coefficient * previous - before;
                before = previous;
                previous = current;
            }
            let power = previous * previous + before * before - coefficient * previous * before;
            power.max(0.).sqrt() * 2. / self.samples.len().max(1) as f32
        }
    }

    type Ears = std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, Heard>>>;

    /// A third participant that only measures what arrives, by kind of track.
    fn listen(room: String, ears: Ears, seconds: u64) -> std::thread::JoinHandle<()> {
        use libwebrtc::audio_stream::native::NativeAudioStream;
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            runtime.block_on(async {
                let token = token("ouvinte", &room);
                let (room, mut events) = Room::connect(URL, &token, RoomOptions::default())
                    .await
                    .expect("ouvinte entra");
                let end = tokio::time::sleep(Duration::from_secs(seconds));
                tokio::pin!(end);
                loop {
                    tokio::select! {
                        _ = &mut end => break,
                        event = events.recv() => {
                            let Some(RoomEvent::TrackSubscribed { track, publication, .. }) = event else {
                                continue;
                            };
                            let RemoteTrack::Audio(track) = track else { continue };
                            let kind = format!("{:?}", publication.source());
                            let ears = ears.clone();
                            tokio::spawn(async move {
                                let mut stream = NativeAudioStream::new(track.rtc_track(), 48_000, 1);
                                while let Some(frame) = futures::StreamExt::next(&mut stream).await {
                                    ears.lock()
                                        .unwrap()
                                        .entry(kind.clone())
                                        .or_default()
                                        .samples
                                        .extend_from_slice(&frame.data);
                                }
                            });
                        }
                    }
                }
                let _ = room.close().await;
            });
        })
    }

    /// Sound of the computer arrives, the app's own sound does not, the microphone
    /// keeps arriving and devices can be changed. A 600 Hz tone must be playing from
    /// a process that is not this one.
    #[test]
    #[ignore = "needs LiveKit, audio devices and a 600 Hz tone from outside"]
    fn sound_of_the_computer_arrives_without_our_own() {
        let room = format!("som-{}", std::process::id());
        let (ana, mut updates) = enter("ana", &room);
        until("ana entra", &mut updates, |u| {
            matches!(u, Update::Connected)
        });
        ana.send(Command::Mute(false));

        let ears: Ears = Ears::default();
        let listener = listen(room.clone(), ears.clone(), 12);
        std::thread::sleep(Duration::from_secs(1));

        // A tone played by this very process, which must be left out of the capture.
        let device = rodio::DeviceSinkBuilder::open_default_sink().expect("alto-falante");
        let own = rodio::Player::connect_new(device.mixer());
        own.append(rodio::source::Source::amplify(
            rodio::source::SineWave::new(1700.),
            0.05,
        ));

        let screen = sources()
            .into_iter()
            .find(|s| s.kind == SourceKind::Screen)
            .expect("a screen");
        ana.send(Command::Share(ShareRequest {
            source: screen,
            quality: QUALITIES[0],
            system_audio: true,
        }));
        until("ana compartilha com som", &mut updates, |u| {
            matches!(u, Update::Sharing(true))
        });
        std::thread::sleep(Duration::from_secs(4));

        // Every microphone and speaker of the machine, one after the other.
        let (inputs, outputs) = crate::settings::audio_devices().expect("dispositivos");
        println!("microfones: {}, saídas: {}", inputs.len(), outputs.len());
        let before = ears
            .lock()
            .unwrap()
            .get("Microphone")
            .map_or(0, |h| h.samples.len());
        for index in 0..inputs.len().max(outputs.len()) {
            let devices = Devices {
                input: inputs.get(index % inputs.len().max(1)).cloned(),
                output: outputs.get(index % outputs.len().max(1)).cloned(),
            };
            println!(
                "troca para: {} / {}",
                devices.input.as_ref().map_or("-", |d| &d.name),
                devices.output.as_ref().map_or("-", |d| &d.name)
            );
            ana.send(Command::Devices(devices));
            std::thread::sleep(Duration::from_millis(900));
        }
        let mut refused = Vec::new();
        ana.send(Command::Devices(Devices::default()));
        std::thread::sleep(Duration::from_secs(1));
        while let Ok(update) = updates.try_recv() {
            if let Update::Notice(notice) = update {
                println!("aviso: {notice}");
                refused.push(notice);
            }
        }
        own.stop();
        listener.join().unwrap();

        let ears = ears.lock().unwrap();
        let microphone = ears.get("Microphone").expect("microfone chegou");
        let computer = ears
            .get("ScreenshareAudio")
            .expect("som do computador chegou");
        let seconds = |h: &Heard| h.samples.len() as f32 / 48_000.;
        println!(
            "microfone: {:.1}s recebidos, {:.1}s depois de começar as trocas",
            seconds(microphone),
            (microphone.samples.len() - before) as f32 / 48_000.
        );
        let (outside, inside) = (computer.tone(600.), computer.tone(1700.));
        println!(
            "som do computador: {:.1}s, tom de fora {outside:.5}, tom do app {inside:.5}",
            seconds(computer)
        );
        assert!(refused.is_empty(), "troca recusada: {refused:?}");
        assert!(
            microphone.samples.len() > before + 48_000,
            "microfone parou"
        );
        assert!(outside > 0.002, "o som de outro programa não chegou");
        assert!(inside < outside / 10., "o som do próprio app vazou: eco");
    }

    /// What this process alone sends to the speakers, as mono samples.
    #[cfg(windows)]
    fn played_by_this_process(milliseconds: u64) -> Vec<i16> {
        use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat, initialize_mta};

        std::thread::spawn(move || {
            initialize_mta().ok().unwrap();
            let mut client =
                AudioClient::new_application_loopback_client(std::process::id(), true).unwrap();
            let format = WaveFormat::new(32, 32, SampleType::Float, 48_000, 1, None);
            let mode = StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: 200_000,
            };
            client
                .initialize_client(&format, Direction::Capture, mode, None)
                .unwrap();
            let event = client.set_get_eventhandle().unwrap();
            let capture = client.get_audiocaptureclient().unwrap();
            client.start_stream().unwrap();
            let mut bytes = std::collections::VecDeque::new();
            let end = Instant::now() + Duration::from_millis(milliseconds);
            while Instant::now() < end {
                capture.read_from_device_to_deque(&mut bytes).unwrap();
                let _ = event.wait_for_event(100);
            }
            client.stop_stream().unwrap();
            let bytes: Vec<u8> = bytes.into();
            let (words, _) = bytes.as_chunks::<4>();
            words
                .iter()
                .map(|w| (f32::from_le_bytes(*w) * 32767.) as i16)
                .collect()
        })
        .join()
        .unwrap()
    }

    /// A voice sent by someone else comes out of the app's playback, and stops
    /// coming out when the member deafens. Plays a quiet tone for a few seconds.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs LiveKit and audio devices"]
    fn the_voice_of_others_is_played() {
        use libwebrtc::audio_frame::AudioFrame;
        use livekit::webrtc::audio_source::RtcAudioSource;

        let room = format!("voz-{}", std::process::id());
        let (ana, mut updates) = enter("ana", &room);
        until("ana entra", &mut updates, |u| {
            matches!(u, Update::Connected)
        });
        ana.send(Command::Deafen(false));

        // Bruno "speaks": a 600 Hz tone as microphone, never played by itself.
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let name = room.clone();
        let speaker = std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            runtime.block_on(async {
                let (room, _events) =
                    Room::connect(URL, &token("bruno", &name), RoomOptions::default())
                        .await
                        .expect("bruno entra");
                let source =
                    NativeAudioSource::new(AudioSourceOptions::default(), 48_000, 1, 1_000);
                let track = LocalAudioTrack::create_audio_track(
                    "voz",
                    RtcAudioSource::Native(source.clone()),
                );
                let options = TrackPublishOptions {
                    source: TrackSource::Microphone,
                    dtx: false,
                    ..Default::default()
                };
                room.local_participant()
                    .publish_track(LocalTrack::Audio(track), options)
                    .await
                    .expect("publica a voz");
                let mut sent = 0u64;
                while stopped.try_recv().is_err() {
                    let data: Vec<i16> = (sent..sent + 480)
                        .map(|n| {
                            let angle = std::f32::consts::TAU * 600. * n as f32 / 48_000.;
                            (angle.sin() * 1600.) as i16
                        })
                        .collect();
                    sent += 480;
                    let frame = AudioFrame {
                        data: data.into(),
                        sample_rate: 48_000,
                        num_channels: 1,
                        samples_per_channel: 480,
                    };
                    source.capture_frame(&frame).await.expect("envia");
                }
                let _ = room.close().await;
            });
        });

        std::thread::sleep(Duration::from_secs(3));
        let heard = Heard {
            samples: played_by_this_process(2_000),
        }
        .tone(600.);
        ana.send(Command::Deafen(true));
        std::thread::sleep(Duration::from_secs(1));
        let deafened = Heard {
            samples: played_by_this_process(2_000),
        }
        .tone(600.);
        stop.send(()).unwrap();
        speaker.join().unwrap();

        println!("voz na reprodução: {heard:.5}, com a sala silenciada: {deafened:.5}");
        assert!(heard > 0.002, "a voz do outro não chegou à reprodução");
        assert!(deafened < heard / 10., "silenciar a sala não calou");
    }

    /// Driven from outside with a token of a real server, which then removes it.
    #[test]
    #[ignore = "needs HYPINU_E2E_TOKEN from a running server"]
    fn is_removed_when_access_ends() {
        let token = std::env::var("HYPINU_E2E_TOKEN").expect("a token");
        let (updates, mut received) = unbounded();
        let call = join(URL.into(), token, HashMap::new(), updates);
        call.send(Command::Mute(true));
        call.send(Command::Deafen(true));
        let deadline = Instant::now() + Duration::from_secs(45);
        while Instant::now() < deadline {
            match received.try_recv() {
                Ok(Update::Connected) => println!("conectado"),
                Ok(Update::Ended(reason)) => {
                    println!("removido: {reason:?}");
                    return;
                }
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        panic!("continuou na sala");
    }

    #[test]
    #[ignore = "needs a LiveKit server on this machine and a screen"]
    fn a_shared_screen_reaches_the_other_member() {
        let room = format!("teste-{}", std::process::id());
        let (ana, mut ana_updates) = enter("ana", &room);
        until("ana entra", &mut ana_updates, |u| {
            matches!(u, Update::Connected)
        });
        let (bob, mut bob_updates) = enter("bob", &room);
        until(
            "bob entra e ve ana",
            &mut bob_updates,
            |u| matches!(u, Update::Peers(peers) if peers.len() == 2),
        );

        let screen = sources()
            .into_iter()
            .find(|s| s.kind == SourceKind::Screen)
            .expect("a screen");
        for (index, quality) in QUALITIES.into_iter().enumerate() {
            ana.send(Command::Share(ShareRequest {
                source: screen.clone(),
                quality,
                // Once is enough to prove the computer's sound can be captured.
                system_audio: index == 0,
            }));
            until("ana compartilha", &mut ana_updates, |u| {
                matches!(u, Update::Sharing(true))
            });
            let mut frames = 0;
            let mut size = (0, 0);
            let started = Instant::now();
            until("bob recebe", &mut bob_updates, |u| {
                if matches!(u, Update::Frame) {
                    bob.screens.acknowledge();
                }
                if matches!(u, Update::Frame)
                    && let Some(picture) = bob.screens.get("ana")
                {
                    frames += 1;
                    size = (picture.width, picture.height);
                }
                // The encoder starts small and grows to the chosen size.
                size.1 > 0 && started.elapsed() > Duration::from_secs(6)
            });
            println!(
                "{}: recebido {}x{}, {frames} quadros em {:.1}s",
                quality.label,
                size.0,
                size.1,
                started.elapsed().as_secs_f32()
            );
            assert!(size.1 <= quality.height);
            ana.send(Command::StopShare);
            until("ana para", &mut ana_updates, |u| {
                matches!(u, Update::Sharing(false))
            });
            until(
                "bob ve parar",
                &mut bob_updates,
                |u| matches!(u, Update::Peers(peers) if peers.iter().all(|p| !p.sharing)),
            );
        }
    }
}
