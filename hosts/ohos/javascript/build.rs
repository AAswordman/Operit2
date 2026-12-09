use std::{env, path::PathBuf};

/// Links the OHOS-owned C ABI and engine compiled together by the platform build recipe.
fn main() {
    println!("cargo:rerun-if-env-changed=OPERIT_OHOS_V8_BUILD");
    println!("cargo:rerun-if-changed=src/bridge.cc");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("ohos") {
        return;
    }
    let build = PathBuf::from(
        env::var_os("OPERIT_OHOS_V8_BUILD")
            .expect("Set OPERIT_OHOS_V8_BUILD to the chromium_v8 build directory"),
    );
    for name in ["liboperit_ohos_javascript.a", "libv8_monolith.a"] {
        let archive = build.join("obj").join(name);
        assert!(
            archive.is_file(),
            "The OHOS V8 build is missing {}",
            archive.display()
        );
        println!("cargo:rerun-if-changed={}", archive.display());
    }
    println!(
        "cargo:rustc-link-search=native={}",
        build.join("obj").display()
    );
    println!("cargo:rustc-link-lib=static=operit_ohos_javascript");
    println!("cargo:rustc-link-lib=static=v8_monolith");
}
