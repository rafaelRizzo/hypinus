# vendor

Copies of `libwebrtc` 0.4.2 and `webrtc-sys` 0.3.55 (LiveKit, Apache-2.0) with one
addition: `RtcAudioTrack::set_volume`, the playback volume of each remote track.
Neither crate offers it. Search for `set_volume` in the four patched files.

The folders `libwebrtc/` and `test/` of `webrtc-sys` were left out: only used to
build WebRTC itself.

When updating `livekit`: copy the new versions and apply the same addition, or
remove this folder and `[patch.crates-io]` if upstream offers it by then.
