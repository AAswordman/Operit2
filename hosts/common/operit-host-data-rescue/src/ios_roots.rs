//! iOS app containers move across installations. Only the suffix belongs in the registry.
use std::path::Path;
use uuid::Uuid;

/// Treats the two system aliases for the mobile data volume as the same parent.
fn canonical(path: &str) -> &str {
    if path.starts_with("/private/var/") {
        &path[8..]
    } else {
        path
    }
}

/// Separates the platform-owned container prefix from the app-owned directory.
fn container(path: &str) -> Option<(&str, &str)> {
    let (parent, tail) = canonical(path).split_once("/Containers/Data/Application/")?;
    let (id, suffix) = tail.split_once('/').unwrap_or((tail, ""));
    (id.len() == 36 && Uuid::parse_str(id).is_ok()).then_some((parent, suffix))
}

/// Maps legacy absolute and stored relative roots without accessing an old container.
pub(super) fn root(default_runtime: &Path, path: &str, persist: bool) -> Result<String, String> {
    let home = default_runtime
        .to_str()
        .and_then(|s| s.strip_suffix("/Library/Application Support/Operit2/runtime"))
        .ok_or("Invalid iOS default runtime directory")?;
    if path.is_empty() {
        return Ok(String::new());
    }
    let relative = if path.starts_with('/') {
        if let Some(suffix) = canonical(path)
            .strip_prefix(canonical(home))
            .and_then(|s| s.strip_prefix('/'))
        {
            suffix
        } else {
            match (container(home), container(path)) {
                (Some((current, "")), Some((old, suffix))) if old == current => suffix,
                _ => return Ok(path.to_owned()),
            }
        }
    } else {
        path
    };
    if relative.split('/').any(|s| matches!(s, "" | "." | "..")) || relative.contains('\0') {
        return Err("Invalid iOS container-relative storage path".into());
    }
    Ok(if persist {
        relative.to_owned()
    } else {
        format!("{home}/{relative}")
    })
}

/// Exercises the production path codec without requiring an iOS filesystem or Swift mocks.
#[test]
fn bootstrap_ios_container_relocation() {
    let base = "/var/mobile/Containers/Data/Application";
    let old = format!("{base}/AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA");
    let current = format!("{base}/BBBBBBBB-BBBB-BBBB-BBBB-BBBBBBBBBBBB");
    let runtime = format!("{current}/Library/Application Support/Operit2/runtime");
    for suffix in [
        "Library/Application Support/Operit2/runtime",
        "Library/Application Support/Operit2/workspaces",
        "Documents/my data",
    ] {
        for from in [
            format!("{old}/{suffix}"),
            format!("/private{old}/{suffix}"),
            format!("{current}/{suffix}"),
            suffix.to_owned(),
        ] {
            let resolved = root(Path::new(&runtime), &from, false).unwrap();
            assert_eq!(resolved, format!("{current}/{suffix}"));
            assert_eq!(root(Path::new(&runtime), &resolved, true).unwrap(), suffix);
            assert_eq!(
                root(Path::new(&format!("/private{runtime}")), &from, false).unwrap(),
                format!("/private{current}/{suffix}")
            );
        }
    }
    for external in [
        "/external/runtime",
        "/var/mobile/Containers/Shared/AppGroup/other/data",
        "/other/Containers/Data/Application/AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA/Documents/x",
    ] {
        assert_eq!(root(Path::new(&runtime), external, true).unwrap(), external);
        assert_eq!(root(Path::new(&runtime), external, false).unwrap(), external);
    }
    assert!(root(Path::new(&runtime), "../other/runtime", false).is_err());
    assert!(root(Path::new(&runtime), &format!("{old}/../other/runtime"), false).is_err());
}
