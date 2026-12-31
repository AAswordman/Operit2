use std::{env, path::PathBuf};

/// Builds the UIA worker with the system Framework compiler, sharing its response file with tests.
fn build_automation(directory: &std::path::Path) {
    println!("cargo:rerun-if-changed=src/ui_automation.cs");
    println!("cargo:rerun-if-changed=src/ui_provider.cs");
    println!("cargo:rerun-if-changed=ui_automation.rsp");
    println!("cargo:rerun-if-changed=build_automation.ps1");
    let status = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", "build_automation.ps1"])
        .arg(directory.join("operit-ui-automation.exe"))
        .status().expect("Could not invoke the Windows .NET Framework compiler");
    assert!(status.success(), "Windows UI automation helper compilation failed");
}

/// Compiles the UIA, launcher, and native GPU capture/encoder helpers at build time.
fn main() {
    println!("cargo:rerun-if-changed=src/device_video.cpp");
    println!("cargo:rerun-if-changed=src/privileged_spawn.cpp");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
    let target = env::var("TARGET").unwrap();
    let tool = cc::windows_registry::find_tool(&target, "cl.exe").expect("The Windows video Host requires the MSVC toolchain");
    let directory = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    build_automation(&directory);
    let executable = directory.join("operit-device-video.exe");
    let status = tool.to_command().args(["/nologo", "/std:c++20", "/EHsc", "/O2", "/D_WIN32_WINNT=0x0A00", "/DWINVER=0x0A00"])
        .arg("src/device_video.cpp").arg(format!("/Fo{}", directory.join("device_video.obj").display()))
        .arg(format!("/Fe{}", executable.display())).args(["/link", "windowsapp.lib", "mfplat.lib", "mf.lib", "mfuuid.lib",
            "wmcodecdspuuid.lib", "d3d11.lib", "dxgi.lib", "ole32.lib", "oleaut32.lib", "user32.lib", "gdi32.lib", "dwmapi.lib"])
        .status().expect("Could not invoke the Windows video compiler");
    assert!(status.success(), "Native Windows GPU video helper compilation failed");
    let spawner = directory.join("operit-privileged-spawn.exe");
    let status = tool.to_command().args(["/nologo", "/std:c++20", "/EHsc", "/O2", "/D_WIN32_WINNT=0x0A00", "/DWINVER=0x0A00"])
        .arg("src/privileged_spawn.cpp").arg(format!("/Fo{}", directory.join("privileged_spawn.obj").display()))
        .arg(format!("/Fe{}", spawner.display())).args(["/link", "wtsapi32.lib", "advapi32.lib", "user32.lib", "shell32.lib"])
        .status().expect("Could not invoke the Windows privileged launcher compiler");
    assert!(status.success(), "Native Windows privileged launcher compilation failed");
}
