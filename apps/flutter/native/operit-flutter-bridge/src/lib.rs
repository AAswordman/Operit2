#![allow(non_snake_case)]
//! Flutter's transport boundary around the platform-independent Core runtime.
//! PlatformRuntimeFactory selects host construction; PlatformRuntimeAbi selects ABI modules.

mod BridgeCodec;
mod BridgeExports;
mod BridgeRuntime;
mod BridgeTransport;
#[cfg(any(windows, all(target_os = "linux", not(target_env = "ohos"))))]
mod ChromeNativeHost;
#[cfg(any(target_os = "android", target_os = "ios", target_env = "ohos"))]
mod FlutterOwnerCapabilities;
#[cfg(any(target_os = "android", target_os = "ios", target_env = "ohos"))]
mod FlutterSystemOperationBridge;
#[cfg(not(target_arch = "wasm32"))]
mod LocalRuntimeTransport;
mod PlatformRuntimeAbi;
mod PlatformRuntimeFactory;

pub use BridgeExports::*;
pub use BridgeRuntime::OperitFlutterBridge;

pub(crate) use BridgeRuntime::current_time_millis_u64;

/// Runs the desktop CLI in this library's Core without creating a Flutter engine.
///
/// # Safety
/// `app_root` must point to a readable, NUL-terminated UTF-8 App directory for this call.
#[cfg(all(
    feature = "desktop-cli",
    any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos")))
))]
#[no_mangle]
pub unsafe extern "C" fn operit_desktop_cli_main(app_root: *const std::ffi::c_char) -> i32 {
    // Contain runtime creation and teardown panics as well as command panics at the ABI.
    std::panic::catch_unwind(|| {
        if app_root.is_null() {
            return 1;
        }
        let Ok(root) = std::ffi::CStr::from_ptr(app_root).to_str() else {
            return 1;
        };
        let root = std::path::PathBuf::from(root);
        operit_host_api::HostManager::setDefaultBundledResourceHost(std::sync::Arc::new(
            operit_host_native_filesystem::DirectoryBundledResourceHost::new(
                desktop_cli_asset_root(&root),
            ),
        ));
        operit_cli::run_desktop_process(root)
    })
    .unwrap_or(1)
}

/// Resolves the resource layout at the desktop ABI distribution boundary.
#[cfg(all(feature = "desktop-cli", not(target_os = "macos")))]
fn desktop_cli_asset_root(root: &std::path::Path) -> std::path::PathBuf {
    root.join("data/flutter_assets")
}

/// Resolves resources for the statically linked macOS App gateway entry point.
#[cfg(all(feature = "desktop-cli", target_os = "macos"))]
fn desktop_cli_asset_root(root: &std::path::Path) -> std::path::PathBuf {
    root.join("../Frameworks/App.framework/Resources/flutter_assets")
}
