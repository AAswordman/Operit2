//! Exercises the production service without compiling unrelated application unit-test modules.
#[path = "../src/services/RuntimeDeviceSurfaceService.rs"]
mod device_surface;

/// Preserves the production DTO path when the service source is compiled as this focused fixture.
#[allow(non_snake_case)]
mod services {
    pub mod RuntimeDeviceSurfaceService {
        pub use crate::device_surface::RuntimeDeviceVideoFeedback;
    }
}

/// Keeps compressed owner data in MessagePack's binary type through the response envelope.
#[test]
fn owner_video_response_retains_binary_bytes() {
    use operit_runtime::services::RuntimeHostInteractionService::RuntimeHostInteractionResponse;
    let bytes = vec![0u8, 0, 0, 1, 10, 13, 255, 26];
    let response: RuntimeHostInteractionResponse = serde_json::from_value(serde_json::json!({
        "systemVideoRead": { "data": bytes },
    })).unwrap();
    let encoded = rmp_serde::to_vec_named(&response).unwrap();
    assert!(encoded.windows(bytes.len() + 2).any(|window| window[..2] == [0xc4, 8] && window[2..] == bytes));
    let decoded: RuntimeHostInteractionResponse = rmp_serde::from_slice(&encoded).unwrap();
    assert_eq!(decoded.systemVideoRead.unwrap().data, bytes);
}
