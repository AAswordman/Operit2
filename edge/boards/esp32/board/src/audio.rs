//! Board audio I/O and hardware signal conversion; no container or speech protocol parsing.
//! Native PDM capture and I2S playback use the board audio component configuration.
#[derive(Default)]
pub struct MicrophonePcm {
    previous: i32,
    filtered: i32,
}
impl MicrophonePcm {
    /// Remove PDM capture DC offset before emitting little-endian PCM16.
    pub fn sample16(&mut self, left: i16) -> i16 {
        let input = left as i32;
        let filtered = input - self.previous + self.filtered * 127 / 128;
        self.previous = input;
        self.filtered = filtered;
        filtered.clamp(i16::MIN as i32, i16::MAX as i32) as i16
    }
}
#[cfg(target_os = "espidf")]
pub mod native {
    use std::ffi::c_void;
    unsafe extern "C" {
        fn operit_audio_mic_open(handle: *mut *mut c_void) -> i32;
        fn operit_audio_mic_read(
            handle: *mut c_void,
            buffer: *mut c_void,
            length: usize,
            read: *mut usize,
        ) -> i32;
        fn operit_audio_mic_close(handle: *mut c_void);
        fn operit_audio_speaker_open(rate: u32, handle: *mut *mut c_void) -> i32;
        fn operit_audio_speaker_write(
            handle: *mut c_void,
            buffer: *const i16,
            length: usize,
            written: *mut usize,
        ) -> i32;
        fn operit_audio_speaker_close(handle: *mut c_void);
    }
    fn check(code: i32) -> Result<(), String> {
        if code == 0 {
            Ok(())
        } else if code == -20000 {
            Err("Microphone PCM queue overflow".into())
        } else if code <= -10000 {
            Err(format!(
                "Microphone RX overrun (max read gap {} ms)",
                -10000 - code
            ))
        } else {
            Err(format!("Audio driver error {code}"))
        }
    }
    #[repr(C)]
    pub struct CaptureBlock {
        pub samples: [i16; 256],
    }
    const _: () = assert!(std::mem::size_of::<CaptureBlock>() == 512);
    pub struct Microphone(*mut c_void);
    // Each handle is exclusively owned by one scheduler task; no concurrent calls.
    unsafe impl Send for Microphone {}
    impl Microphone {
        pub fn open() -> Result<Self, String> {
            let mut handle = std::ptr::null_mut();
            check(unsafe { operit_audio_mic_open(&mut handle) })?;
            Ok(Self(handle))
        }
        pub fn read(&mut self) -> Result<CaptureBlock, String> {
            let mut block = CaptureBlock { samples: [0; 256] };
            let mut read = 0;
            check(unsafe {
                operit_audio_mic_read(
                    self.0,
                    (&mut block as *mut CaptureBlock).cast(),
                    std::mem::size_of::<CaptureBlock>(),
                    &mut read,
                )
            })?;
            if read != std::mem::size_of::<CaptureBlock>() {
                return Err("Invalid microphone PCM block".into());
            }
            Ok(block)
        }
    }

    impl Drop for Microphone {
        fn drop(&mut self) {
            unsafe { operit_audio_mic_close(self.0) }
        }
    }
    pub struct Speaker(*mut c_void, [i16; 256], usize);
    unsafe impl Send for Speaker {}
    impl Speaker {
        pub fn open(rate: u32) -> Result<Self, String> {
            let mut handle = std::ptr::null_mut();
            check(unsafe { operit_audio_speaker_open(rate, &mut handle) })?;
            Ok(Self(handle, [0; 256], 0))
        }
        fn write(&mut self, mut samples: &[i16]) -> Result<(), String> {
            while !samples.is_empty() {
                let mut written = 0;
                check(unsafe {
                    operit_audio_speaker_write(
                        self.0,
                        samples.as_ptr(),
                        std::mem::size_of_val(samples),
                        &mut written,
                    )
                })?;
                if written == 0 || written > std::mem::size_of_val(samples) || written % 2 != 0 {
                    return Err("Speaker made no progress".into());
                }
                samples = &samples[written / 2..];
            }
            Ok(())
        }
        /// Preserve PCM16 across transport boundaries; the native driver applies output gain.
        pub fn write_pcm16(&mut self, samples: &[i16]) -> Result<(), String> {
            for &sample in samples {
                self.1[self.2] = sample;
                self.2 += 1;
                if self.2 == self.1.len() {
                    let output = self.1;
                    self.write(&output)?;
                    self.2 = 0;
                }
            }
            Ok(())
        }
        pub fn finish(&mut self) -> Result<(), String> {
            if self.2 != 0 {
                self.1[self.2..].fill(0);
                let output = self.1;
                self.write(&output)?;
                self.2 = 0;
            }
            for _ in 0..8 {
                self.write(&[0; 256])?;
            }
            Ok(())
        }
    }
    impl Drop for Speaker {
        fn drop(&mut self) {
            unsafe { operit_audio_speaker_close(self.0) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn microphone_sign_and_dc_removal() {
        assert!(MicrophonePcm::default().sample16(i16::MAX) > 0);
        assert!(MicrophonePcm::default().sample16(i16::MIN) < 0);
        let mut filter = MicrophonePcm::default();
        for _ in 0..4096 {
            filter.sample16(256);
        }
        assert!(filter.sample16(256).abs() < 128);
    }
}
