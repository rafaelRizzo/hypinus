//! Volume of everything this app plays, the same slider of the Windows mixer,
//! which also remembers it. The audio library has no volume per person.

#[cfg(windows)]
pub use os::{set_volume, volume};

#[cfg(windows)]
mod os {
    use windows::{
        Win32::{
            Media::Audio::{
                DEVICE_STATE_ACTIVE, IAudioSessionManager, IMMDevice, IMMDeviceEnumerator,
                ISimpleAudioVolume, MMDeviceEnumerator, eConsole, eRender,
            },
            System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
        },
        core::Result,
    };

    fn devices() -> Result<IMMDeviceEnumerator> {
        // SAFETY: plain COM calls. Initializing again, in another mode too, is harmless.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        }
    }

    /// This process's default session, where the call is played.
    fn session(device: &IMMDevice) -> Result<ISimpleAudioVolume> {
        // SAFETY: no pointers given, the interfaces are reference counted.
        unsafe {
            device
                .Activate::<IAudioSessionManager>(CLSCTX_ALL, None)?
                .GetSimpleAudioVolume(None, 0)
        }
    }

    /// From 0 to 1, on the default output.
    pub fn volume() -> Option<f32> {
        let enumerator = devices().ok()?;
        // SAFETY: as above.
        unsafe {
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            session(&device).ok()?.GetMasterVolume().ok()
        }
    }

    /// On every output, so that it holds whichever one the member chose.
    pub fn set_volume(level: f32) -> Result<()> {
        let enumerator = devices()?;
        // SAFETY: the index stays below the count, a null context names no sender.
        unsafe {
            let outputs = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for index in 0..outputs.GetCount()? {
                session(&outputs.Item(index)?)?
                    .SetMasterVolume(level.clamp(0., 1.), std::ptr::null())?;
            }
        }
        Ok(())
    }
}
