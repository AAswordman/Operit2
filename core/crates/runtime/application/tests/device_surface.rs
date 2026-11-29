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
