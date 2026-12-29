/// Builds native inference engines and links the configured C++ runtime.
fn main() {
    println!("cargo:rerun-if-env-changed=OPERIT_ENABLE_LLAMA");
    println!("cargo:rerun-if-env-changed=OPERIT_ENABLE_MNN");
    let llama = enabled("OPERIT_ENABLE_LLAMA");
    let mnn = enabled("OPERIT_ENABLE_MNN");
    println!("cargo:rerun-if-changed=native");
    println!("cargo:rerun-if-env-changed=OPERIT_LLAMA_SOURCE");
    println!("cargo:rerun-if-env-changed=OPERIT_MNN_SOURCE");
    println!("cargo:rerun-if-env-changed=OPERIT_KLEIDIAI_SOURCE");
    for variable in [
        "ANDROID_NDK_HOME",
        "ANDROID_NDK_ROOT",
        "ANDROID_NDK",
        "OHOS_NATIVE_HOME",
    ] {
        println!("cargo:rerun-if-env-changed={variable}");
    }
    #[cfg(feature = "native-llm")]
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32") {
        let mut config = cmake::Config::new("native");
        config.define("OPERIT_ENABLE_LLAMA", if llama { "ON" } else { "OFF" });
        config.define("OPERIT_ENABLE_MNN", if mnn { "ON" } else { "OFF" });
        config.profile("Release").build_target("operit_local_llm");
        // cmake-rs copies cc's LC_ALL=C compiler delta onto the native build;
        // C.UTF-8 keeps FetchContent archives with non-ASCII entry names
        // extractable on hosts without generated locales (Debian 12).
        config.env("LC_ALL", "C.UTF-8");
        // Prevent nested native builds from exhausting memory on large CI workers.
        if std::env::var_os("CMAKE_BUILD_PARALLEL_LEVEL").is_none() {
            let threads = std::thread::available_parallelism()
                .map(|n| n.get().min(8))
                .unwrap_or(2);
            config.env("CMAKE_BUILD_PARALLEL_LEVEL", threads.to_string());
            // cmake-rs passes NUM_JOBS as --parallel, overriding the CMake env var.
            let jobs = std::env::var("NUM_JOBS")
                .ok()
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(threads);
            std::env::set_var("NUM_JOBS", jobs.min(threads).to_string());
        }
        for (env, option) in [
            ("OPERIT_LLAMA_SOURCE", "FETCHCONTENT_SOURCE_DIR_LLAMA"),
            ("OPERIT_MNN_SOURCE", "FETCHCONTENT_SOURCE_DIR_MNN"),
            ("OPERIT_KLEIDIAI_SOURCE", "KLEIDIAI_SRC_DIR"),
        ] {
            if let Some(path) = std::env::var_os(env) {
                config.define(option, path);
            }
        }
        let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
        let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
        let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap();
        if os == "android" {
            let ndk = ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT", "ANDROID_NDK"]
                .into_iter()
                .find_map(std::env::var_os)
                .expect("Set ANDROID_NDK_HOME to build embedded local LLM engines for Android");
            let abi = match arch.as_str() {
                "aarch64" => "arm64-v8a",
                "arm" => "armeabi-v7a",
                "x86_64" => "x86_64",
                "x86" => "x86",
                _ => panic!("Unsupported Android architecture: {arch}"),
            };
            config
                .generator("Ninja")
                .define(
                    "CMAKE_TOOLCHAIN_FILE",
                    std::path::PathBuf::from(ndk).join("build/cmake/android.toolchain.cmake"),
                )
                .define("ANDROID_ABI", abi)
                .define("ANDROID_PLATFORM", "android-23")
                .define("ANDROID_STL", "c++_static");
        } else if target_env == "ohos" {
            let sdk = std::path::PathBuf::from(
                std::env::var_os("OHOS_NATIVE_HOME")
                    .expect("Set OHOS_NATIVE_HOME to the native OpenHarmony SDK directory"),
            );
            let abi = match arch.as_str() {
                "aarch64" => "arm64-v8a",
                "x86_64" => "x86_64",
                _ => panic!("Unsupported OHOS architecture: {arch}"),
            };
            config
                .generator("Ninja")
                .define(
                    "CMAKE_TOOLCHAIN_FILE",
                    sdk.join("build/cmake/ohos.toolchain.cmake"),
                )
                // Use one explicit libc++ directory across OHOS SDK layouts.
                .cxxflag("-nostdinc++")
                .define(
                    "CMAKE_CXX_STANDARD_INCLUDE_DIRECTORIES",
                    sdk.join("llvm/include/c++/v1"),
                )
                .define("OHOS_ARCH", abi)
                .define("OHOS_STL", "c++_static");
        } else if os == "windows" && target_env == "msvc" && arch == "aarch64" {
            // ggml requires Clang to select an ARM baseline independent of the build CPU.
            config
                .generator("Ninja")
                .define("CMAKE_C_COMPILER", "clang-cl")
                .define("CMAKE_CXX_COMPILER", "clang-cl")
                .define("CMAKE_ASM_COMPILER", "clang-cl")
                .define("CMAKE_C_COMPILER_TARGET", "aarch64-pc-windows-msvc")
                .define("CMAKE_CXX_COMPILER_TARGET", "aarch64-pc-windows-msvc")
                .define("CMAKE_ASM_COMPILER_TARGET", "aarch64-pc-windows-msvc")
                .define("GGML_CPU_ARM_ARCH", "armv8-a")
                // MNN's pinned KleidiAI kernels use assembler macros unsupported by COFF.
                .define("MNN_KLEIDIAI", "OFF");
        }
        let windows = os == "windows";
        let shared = windows || os == "android" || target_env == "ohos";
        let out_dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        // Keep fetched sources and object paths below Windows' native tool limits.
        // Different pinned sources or overrides cannot share FetchContent state.
        let mut build_id = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(&out_dir, &mut build_id);
        let manifest_dir =
            std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
        for source_name in ["CMakeLists.txt", "PatchMnnBuild.cmake"] {
            let source = std::fs::read(manifest_dir.join("native").join(source_name))
                .expect("read local inference build definition");
            std::hash::Hash::hash(&source, &mut build_id);
        }
        for key in ["OPERIT_LLAMA_SOURCE", "OPERIT_MNN_SOURCE", "OPERIT_KLEIDIAI_SOURCE",
            "OPERIT_ENABLE_LLAMA", "OPERIT_ENABLE_MNN"] {
            std::hash::Hash::hash(&std::env::var_os(key), &mut build_id);
        }
        let repo_root = manifest_dir
            .ancestors()
            .nth(3)
            .expect("Local models must be built from hosts/common/operit-host-local-inference");
        config.out_dir(
            repo_root
                .join("target/local-llm")
                .join(format!("{:016x}", std::hash::Hasher::finish(&build_id))),
        );
        let profile_dir = out_dir
            .ancestors()
            .nth(3)
            .expect("Cargo OUT_DIR must be under the profile build directory");
        if shared {
            // Place the shared engine beside Cargo's executable and bridge artifacts.
            config.define("OPERIT_LOCAL_LLM_RUNTIME_DIR", profile_dir);
        }
        let output = config.build();
        let build = output.join("build");
        let mut names = vec!["operit_local_llm"];
        if !shared {
            if llama || mnn { names.extend(["llama-common", "llama-common-base", "cpp-httplib", "llama", "ggml", "ggml-cpu", "ggml-base"]); }
            if mnn { names.push("MNN"); }
        }
        /// Locates one exact native library filename in CMake's target output.
        fn find(dir: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
            let entries = std::fs::read_dir(dir).ok()?;
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if let Some(found) = find(&path, name) {
                        return Some(found);
                    }
                } else if path.file_name().and_then(|n| n.to_str()) == Some(name) {
                    return Some(path);
                }
            }
            None
        }
        // Cargo's cache may be restored without the repository's short CMake
        // work tree. Keep every archive and import library in that Cargo unit.
        let link_dir = out_dir.join("native-link");
        std::fs::create_dir_all(&link_dir).expect("create native inference link directory");
        for name in names {
            let file = if target_env == "msvc" {
                format!("{name}.lib")
            } else if windows {
                format!("lib{name}.dll.a")
            } else if shared {
                format!("lib{name}.so")
            } else {
                format!("lib{name}.a")
            };
            let path = if shared && !windows {
                let path = profile_dir.join(&file);
                assert!(path.is_file(), "native inference library missing: {file}");
                path
            } else {
                let archive = find(&build, &file)
                    .unwrap_or_else(|| panic!("native inference library missing: {file}"));
                let staged = link_dir.join(&file);
                std::fs::copy(&archive, &staged)
                    .unwrap_or_else(|e| panic!("cannot stage native inference library {file}: {e}"));
                staged
            };
            println!("cargo:rerun-if-changed={}", path.display());
            println!(
                "cargo:rustc-link-search=native={}",
                path.parent().unwrap().display()
            );
            let kind = if shared { "dylib" } else { "static" };
            println!("cargo:rustc-link-lib={kind}={name}");
        }
        if shared {
            if windows {
                let runtime = profile_dir.join("operit_local_llm.dll");
                assert!(runtime.is_file(), "native inference runtime missing: {}", runtime.display());
                println!("cargo:rerun-if-changed={}", runtime.display());
            }
            return;
        }
        match os.as_str() {
            "macos" | "ios" => {
                println!("cargo:rustc-link-lib=c++");
                println!("cargo:rustc-link-lib=framework=Accelerate");
            }
            _ => {
                let libraries = std::fs::read_to_string(build.join("operit_cxx_runtime.txt"))
                    .expect("CMake must report the configured C++ runtime");
                for library in libraries.lines() {
                    println!("cargo:rustc-link-lib={library}");
                }
                println!("cargo:rustc-link-lib=pthread");
                println!("cargo:rustc-link-lib=dl");
            }
        }
    }
}

/// Reads explicit backend build switches and rejects misspelled values.
fn enabled(name: &str) -> bool {
    match std::env::var(name).as_deref() {
        Err(std::env::VarError::NotPresent) => true,
        Ok("1" | "true" | "ON") => true,
        Ok("0" | "false" | "OFF") => false,
        value => panic!("{name} must be 1/0, true/false or ON/OFF, got {value:?}"),
    }
}
