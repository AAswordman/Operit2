#[path = "AUDIO_RS_PATH"]
mod audio;
use std::ffi::c_void;
use std::sync::Mutex;
static OUTPUT: Mutex<Vec<i16>> = Mutex::new(Vec::new());
#[no_mangle]
extern "C" fn operit_audio_speaker_open(rate: u32, handle: *mut *mut c_void) -> i32 {
    assert_eq!(rate, 16000);
    unsafe { *handle = 1usize as *mut c_void; } 0
}
#[no_mangle]
extern "C" fn operit_audio_speaker_write(_: *mut c_void, data: *const i16, length: usize, written: *mut usize) -> i32 {
    assert_eq!(length, 512, "short IDF writes can create zero-length DMA descriptors");
    OUTPUT.lock().unwrap().extend_from_slice(unsafe {std::slice::from_raw_parts(data,length/2)});
    unsafe { *written = length; } 0
}
#[no_mangle]
extern "C" fn operit_audio_speaker_close(_: *mut c_void) {}
#[test]
fn packet_boundaries_preserve_samples_and_pad_only_the_tail() {
    OUTPUT.lock().unwrap().clear();
    let samples: Vec<i16> = (0..8000).map(|i| ((i*251)%65536) as i16).collect();
    let mut speaker = audio::native::Speaker::open(16000).unwrap();
    // WavDecoder emits 128 samples plus arbitrary packet tails, even one sample.
    let mut at = 0;
    for count in [1,127,1002,1,17,4096,2756] {
        speaker.write_pcm16(&samples[at..at+count]).unwrap(); at+=count;
    }
    assert_eq!(at,samples.len()); speaker.finish().unwrap();
    let output = OUTPUT.lock().unwrap();
    assert_eq!(&output[..samples.len()], samples.as_slice());
    assert!(output[samples.len()..].iter().all(|&v|v==0));
    assert_eq!(output.len(), samples.len().div_ceil(256)*256+8*256);
}
