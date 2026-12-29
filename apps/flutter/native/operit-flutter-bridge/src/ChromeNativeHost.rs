//! Chrome's stdio helper starts no UI or second Core.
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use serde_json::{json, Value};

const EXTENSION_ORIGIN: &str = "chrome-extension://ajelpdgfflpbdelhcaijbdbilmiffkmi/";

fn read_connect_request(origin: Option<&str>, input: &mut impl Read) -> Result<bool, String> {
    if origin != Some(EXTENSION_ORIGIN) {
        return Err("Unrecognized Chrome extension origin.".into());
    }
    let mut length = [0; 4];
    input.read_exact(&mut length).map_err(|error| error.to_string())?;
    let length = u32::from_ne_bytes(length) as usize;
    if !(1..=1024).contains(&length) {
        return Err("Invalid Chrome native message size.".into());
    }
    let mut message = vec![0; length];
    input.read_exact(&mut message).map_err(|error| error.to_string())?;
    let request: Value = serde_json::from_slice(&message).map_err(|error| error.to_string())?;
    if request == json!({ "kind": "connect" }) { return Ok(false); }
    if cfg!(windows) && request == json!({ "kind": "connect_automatic" }) { return Ok(true); }
    Err("Unsupported Chrome native message.".into())
}

fn request_ticket(input: &mut impl Read) -> Result<String, String> {
    let automatic = read_connect_request(std::env::args().nth(1).as_deref(), input)?;
    use crate::PlatformRuntimeFactory::platform;
    let (default_root, _) = platform::default_native_storage_roots()?;
    let raw = crate::PlatformRuntimeAbi::RuntimeBootstrapStore::readNativeRuntimeBootstrapConfig(default_root);
    let envelope: Value = serde_json::from_str(&raw).map_err(|error| error.to_string())?;
    let settings = envelope["value"].as_str().ok_or("请先在桌面端完成 Operit 初始化。")?;
    let settings: Value = serde_json::from_str(settings).map_err(|error| error.to_string())?;
    if settings["confirmed"] != true {
        return Err("请先在桌面端完成 Operit 初始化。".into());
    }
    let root = |key: &str| -> Result<PathBuf, &str> {
        let path = settings[key].as_str().map(str::trim).map(Path::new)
            .filter(|path| path.is_absolute()).ok_or("Operit 的存储位置尚未设置。")?;
        // Match the desktop runner's lexical normalization before deriving the IPC namespace.
        let mut normalized = PathBuf::new();
        for component in path.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => { normalized.pop(); }
                other => normalized.push(other.as_os_str()),
            }
        }
        Ok(normalized)
    };
    let identity = settings["activeIdentityId"].as_str().filter(|value| !value.is_empty())
        .ok_or("请先在桌面端选择 Operit 身份。")?;
    platform::desktop_gateway::chrome_ticket(&root("runtimeRoot")?, &root("workspaceRoot")?, identity.into(), automatic)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_host_admits_only_the_extension_connect_message() {
        let message = br#"{"kind":"connect"}"#;
        let encoded = [(message.len() as u32).to_ne_bytes().as_slice(), message].concat();
        assert!(read_connect_request(Some(EXTENSION_ORIGIN), &mut encoded.as_slice()).is_ok());
        assert!(read_connect_request(Some("https://example.com"), &mut encoded.as_slice()).is_err());
        assert!(read_connect_request(Some(EXTENSION_ORIGIN), &mut 1025_u32.to_ne_bytes().as_slice()).is_err());
        let extra = br#"{"kind":"connect","identityId":"other"}"#;
        let encoded = [(extra.len() as u32).to_ne_bytes().as_slice(), extra].concat();
        assert!(read_connect_request(Some(EXTENSION_ORIGIN), &mut encoded.as_slice()).is_err());
    }
}

#[no_mangle]
pub extern "C" fn operit_moss_chrome_native_main() -> i32 {
    let reply = match std::panic::catch_unwind(|| request_ticket(&mut io::stdin().lock())) {
        Ok(Ok(ticket)) => json!({ "ticket": ticket }),
        Ok(Err(error)) => json!({ "error": error }),
        Err(_) => json!({ "error": "Operit Chrome native host could not start." }),
    };
    let bytes = reply.to_string();
    let mut output = io::stdout().lock();
    match output.write_all(&(bytes.len() as u32).to_ne_bytes())
        .and_then(|_| output.write_all(bytes.as_bytes()))
        .and_then(|_| output.flush()) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}
