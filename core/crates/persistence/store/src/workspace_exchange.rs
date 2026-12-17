//! Scoped, explicit reconciliation of two external copies. No deletes or timestamp ordering.
use crate::FileSyncPolicy::{
    ignored, validateRelative, FileSyncPolicy, MAX_POLICY_BYTES, POLICY_PATH,
};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use operit_vfs::{VfsPath, VisualFileSystem::VisualFileSystem};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_FILE: usize = 4 * 1024 * 1024;
const MAX_ITEMS: usize = 4096;
const MAX_TOTAL: u64 = 64 * 1024 * 1024;
pub type Manifest = BTreeMap<String, String>;

pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn reserved(name: &str) -> bool {
    let s = name.to_ascii_lowercase();
    s.starts_with('.')
        || s.starts_with("operit-part-")
        || matches!(
            s.as_str(),
            "target"
                | "build"
                | "dist"
                | "node_modules"
                | "__pycache__"
                | "coverage"
                | "local.properties"
                | "key.properties"
                | "credentials.json"
        )
        || [
            ".pem",
            ".key",
            ".keystore",
            ".jks",
            ".p12",
            ".apk",
            ".zip",
            ".tmp",
            ".operit-ref.json",
        ]
        .iter()
        .any(|ext| s.ends_with(ext))
}
fn validate(name: &str) -> Result<(), String> {
    validateRelative(name)?;
    if name.len() > 1024
        || name.chars().any(char::is_control)
        || name.split('/').any(|p| p.trim() != p || reserved(p))
        || VfsPath::normalizeRelativePath(name)? != name
    {
        return Err(format!("Unsupported workspace item: {name:?}"));
    }
    Ok(())
}
pub fn address(root: &str, name: &str) -> Result<String, String> {
    validate(name)?;
    if !(root.starts_with("/virtual/") || root.starts_with("/data/"))
        || VfsPath::workspaceBindingAddress(root)? != root
        || root.ends_with('/')
    {
        return Err("Select a canonical external directory".into());
    }
    let path = format!("{root}/{name}");
    if VfsPath::resolveAddress(Some(root), name)? != path {
        return Err("Workspace path changed during resolution".into());
    }
    Ok(path)
}
fn read(
    vfs: &VisualFileSystem,
    root: &str,
    path: &str,
    cap: usize,
) -> Result<Option<Vec<u8>>, String> {
    let info = vfs.syncEntry(root, path)?;
    if !info.exists {
        return Ok(None);
    }
    if info.isDirectory || info.size < 0 || info.size as u64 > cap as u64 {
        return Err(format!("Expected file up to {cap} bytes: {path}"));
    }
    let mut bytes = Vec::new();
    while bytes.len() <= info.size as usize {
        let part = vfs.readFileBytesRange(
            path,
            bytes.len() as u64,
            (info.size as usize + 1 - bytes.len()).min(256 * 1024),
        )?;
        if part.is_empty() {
            break;
        }
        bytes.extend_from_slice(&part);
    }
    if bytes.len() != info.size as usize || vfs.syncEntry(root, path)? != info {
        return Err(format!("File changed while reading {path}"));
    }
    Ok(Some(bytes))
}
struct Rules<'a> {
    vfs: &'a VisualFileSystem,
    root: &'a str,
    policy: FileSyncPolicy,
    filters: Vec<Gitignore>,
}
impl<'a> Rules<'a> {
    fn load(vfs: &'a VisualFileSystem, root: &'a str) -> Result<Self, String> {
        address(root, "probe")?;
        let policy: FileSyncPolicy = match read(
            vfs,
            root,
            &format!("{root}/{POLICY_PATH}"),
            MAX_POLICY_BYTES,
        )? {
            Some(raw) => {
                serde_json::from_slice(&raw).map_err(|e| format!("Invalid sync policy: {e}"))?
            }
            None => FileSyncPolicy::default(),
        };
        if policy.version != 1 {
            return Err("Unsupported sync policy".into());
        }
        let mut result = Self {
            vfs,
            root,
            policy,
            filters: Vec::new(),
        };
        result.add(root, result.policy.exclude.clone())?;
        for name in result.policy.ignoreFiles.clone() {
            validateRelative(&name)?;
            result.ignore_file(root, &name)?;
        }
        Ok(result)
    }
    fn add(&mut self, dir: &str, lines: Vec<String>) -> Result<(), String> {
        let mut builder = GitignoreBuilder::new(dir);
        for line in lines {
            builder.add_line(None, &line).map_err(|e| e.to_string())?;
        }
        self.filters
            .push(builder.build().map_err(|e| e.to_string())?);
        Ok(())
    }
    fn ignore_file(&mut self, dir: &str, name: &str) -> Result<(), String> {
        if let Some(raw) = read(
            self.vfs,
            self.root,
            &format!("{dir}/{name}"),
            MAX_POLICY_BYTES,
        )? {
            let text = String::from_utf8(raw).map_err(|e| e.to_string())?;
            self.add(dir, text.lines().map(str::to_owned).collect())?;
        }
        Ok(())
    }
    fn enter(&mut self, path: &str) -> Result<(), String> {
        if self.policy.ignoreFiles.iter().any(|p| p == ".gitignore") {
            self.ignore_file(path, ".gitignore")?;
        }
        Ok(())
    }
    fn check(&mut self, name: &str, directory: bool) -> Result<(), String> {
        validate(name)?;
        let mut path = self.root.to_string();
        let mut parts = name.split('/').peekable();
        while let Some(part) = parts.next() {
            path.push('/');
            path.push_str(part);
            if ignored(&self.filters, &path, directory || parts.peek().is_some()) {
                return Err(format!("Excluded by workspace policy: {name}"));
            }
            if parts.peek().is_some() {
                self.enter(&path)?;
            }
        }
        Ok(())
    }
    fn limit(&self) -> usize {
        self.policy
            .maxFileBytes
            .min(MAX_FILE as u64)
            .min(self.policy.maxTotalBytes) as usize
    }
}

struct Scan<'a> {
    rules: Rules<'a>,
    files: Manifest,
    bytes: u64,
    visited: usize,
}
impl Scan<'_> {
    fn walk(&mut self, name: &str, depth: usize) -> Result<(), String> {
        self.visited += 1;
        if depth > 48 || self.visited > MAX_ITEMS * 4 {
            return Err("Select a smaller workspace subtree".into());
        }
        let root = self.rules.root;
        let vfs = self.rules.vfs;
        let path = if name == "." {
            root.to_string()
        } else {
            address(root, name)?
        };
        let info = vfs.syncEntry(root, &path)?;
        if !info.exists {
            return Err(format!("Entry disappeared: {name}"));
        }
        if name != "." && ignored(&self.rules.filters, &path, info.isDirectory) {
            return Ok(());
        }
        if info.isDirectory {
            let saved = self.rules.filters.len();
            if name != "." {
                self.rules.enter(&path)?;
            }
            for entry in vfs.listFiles(&path)? {
                if reserved(&entry.name) {
                    continue;
                }
                if entry.name.contains(['/', '\u{fffd}']) {
                    return Err("Unsupported path encoding".into());
                }
                let child = if name == "." {
                    entry.name
                } else {
                    format!("{name}/{}", entry.name)
                };
                self.walk(&child, depth + 1)?;
            }
            self.rules.filters.truncate(saved);
        } else {
            let data = read(vfs, root, &path, self.rules.limit())?.ok_or("File disappeared")?;
            self.bytes += data.len() as u64;
            if self.bytes > self.rules.policy.maxTotalBytes.min(MAX_TOTAL)
                || self.files.len() >= MAX_ITEMS
            {
                return Err("Sync limit exceeded. Select a smaller subtree".into());
            }
            if self.files.insert(name.to_owned(), digest(&data)).is_some() {
                return Err("Duplicate file in workspace".into());
            }
        }
        Ok(())
    }
}
/// Hash exactly one selected file or subtree. Missing scope is allowed on one endpoint.
pub fn scan(vfs: &VisualFileSystem, root: &str, scope: &str) -> Result<Manifest, String> {
    let mut rules = Rules::load(vfs, root)?;
    if scope != "." {
        let info = vfs.syncEntry(root, &address(root, scope)?)?;
        rules.check(scope, info.isDirectory)?;
        if !info.exists {
            return Ok(Manifest::new());
        }
    }
    let mut scan = Scan {
        rules,
        files: Manifest::new(),
        visited: 0,
        bytes: 0,
    };
    scan.walk(scope, 0)?;
    Ok(scan.files)
}
/// Recheck the target's own policy, old version and complete incoming content on its owner.
pub fn publish(
    vfs: &VisualFileSystem,
    root: &str,
    name: &str,
    expected: Option<&str>,
    incoming: &str,
    bytes: &[u8],
) -> Result<Option<String>, String> {
    let mut rules = Rules::load(vfs, root)?;
    rules.check(name, false)?;
    if bytes.len() > rules.limit() || digest(bytes) != incoming {
        return Err("Source changed since preview or exceeds local limit".into());
    }
    let path = address(root, name)?;
    let old = read(vfs, root, &path, rules.limit())?;
    if old.as_deref().map(digest).as_deref() != expected {
        return Err("Destination changed since preview".into());
    }
    if expected == Some(incoming) {
        return Ok(None);
    }
    vfs.syncPublish(root, &path, old.as_deref(), bytes)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Equal,
    Push,
    Pull,
    Conflict,
    Deletion,
}
pub fn plan(
    scope: &str,
    local: &Manifest,
    peer: &Manifest,
    base: &Manifest,
) -> Result<BTreeMap<String, Action>, String> {
    use Action::*;
    if scope != "." {
        validate(scope)?;
    }
    let in_scope = |name: &str| {
        scope == "."
            || name == scope
            || name.strip_prefix(scope).is_some_and(|v| v.starts_with('/'))
    };
    for files in [local, peer] {
        if files.len() > MAX_ITEMS {
            return Err("Manifest too large".into());
        }
        for (name, hash) in files {
            validate(name)?;
            if !in_scope(name) || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("Invalid workspace manifest".into());
            }
        }
    }
    let names = local.keys().chain(peer.keys()).collect::<BTreeSet<_>>();
    let mut folded = BTreeSet::new();
    let mut actions = BTreeMap::new();
    for name in names {
        let lower = name.to_lowercase();
        if !folded.insert(lower) {
            return Err(format!("Ambiguous file casing: {name}"));
        }
        let action = match (local.get(name), peer.get(name), base.get(name)) {
            (Some(a), Some(b), _) if a == b => Equal,
            (Some(_), None, None) => Push,
            (None, Some(_), None) => Pull,
            (Some(_), Some(b), Some(c)) if b == c => Push,
            (Some(a), Some(_), Some(c)) if a == c => Pull,
            (Some(_), Some(_), _) => Conflict,
            _ => Deletion,
        };
        actions.insert(name.clone(), action);
    }
    for name in &folded {
        if name
            .match_indices('/')
            .any(|(i, _)| folded.contains(&name[..i]))
        {
            return Err(format!("File/directory conflict: {name}"));
        }
    }
    Ok(actions)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use operit_host_native_filesystem::PosixFileSystemHost;
    use std::{fs, sync::Arc};
    fn pair(test: impl FnOnce(&VisualFileSystem, &str, &str)) {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let vfs = VisualFileSystem::builtinOnly(
            Arc::new(PosixFileSystemHost::new()),
            root.clone(),
            root.join("ws"),
        );
        let dirs = ["a", "b"].map(|name| {
            let dir = root.join(name);
            fs::create_dir_all(&dir).unwrap();
            VfsPath::nativePathToVfs(dir.to_str().unwrap()).unwrap()
        });
        test(&vfs, &dirs[0], &dirs[1]);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn parallel_changes_and_interrupted_retry() {
        pair(|v, a, b| {
            for (dir, file, data) in [
                (a, "x", "1"),
                (a, "y", "2"),
                (b, "x", "1"),
                (b, "z", "3"),
                (a, "conflict", "left"),
                (b, "conflict", "right"),
            ] {
                v.writeFileBytes(&format!("{dir}/{file}"), data.as_bytes())
                    .unwrap();
            }
            let left = scan(v, a, ".").unwrap();
            let right = scan(v, b, ".").unwrap();
            let mut base = Manifest::new();
            let todo = plan(".", &left, &right, &base).unwrap();
            assert_eq!(todo["conflict"], Action::Conflict);
            assert_eq!(todo["y"], Action::Push);
            assert_eq!(todo["z"], Action::Pull);
            publish(v, b, "y", None, &left["y"], b"2").unwrap();
            let retry = plan(".", &left, &scan(v, b, ".").unwrap(), &base).unwrap();
            assert_eq!(retry["y"], Action::Equal);
            publish(v, a, "z", None, &right["z"], b"3").unwrap();
            base.extend(left.clone());
            base.remove("conflict");
            base.insert("z".into(), right["z"].clone());
            v.writeFileBytes(&format!("{b}/x"), b"new").unwrap();
            v.deleteFile(&format!("{a}/y"), false).unwrap();
            v.writeFileBytes(&format!("{a}/z"), b"L").unwrap();
            v.writeFileBytes(&format!("{b}/z"), b"R").unwrap();
            let todo = plan(
                ".",
                &scan(v, a, ".").unwrap(),
                &scan(v, b, ".").unwrap(),
                &base,
            )
            .unwrap();
            assert_eq!(todo["x"], Action::Pull);
            assert_eq!(todo["y"], Action::Deletion);
            assert_eq!(todo["z"], Action::Conflict);
            let backup = publish(v, a, "x", Some(&base["x"]), &digest(b"new"), b"new")
                .unwrap()
                .unwrap();
            assert_eq!(v.readFile(&format!("{a}/{backup}")).unwrap(), "1");
            assert_eq!(scan(v, a, ".").unwrap().len(), 3);
        });
    }
    #[test]
    fn changes_after_review_are_preserved() {
        pair(|v, a, _| {
            let path = format!("{a}/doc");
            v.writeFileBytes(&path, b"live").unwrap();
            for old in [None, Some(digest(b"old"))] {
                assert!(publish(v, a, "doc", old.as_deref(), &digest(b"mine"), b"mine").is_err());
            }
            assert!(publish(
                v,
                a,
                "doc",
                Some(&digest(b"live")),
                &digest(b"mine"),
                b"changed"
            )
            .is_err());
            assert!(v.syncPublish(a, &path, Some(b"old"), b"mine").is_err());
            assert!(v.syncPublish(a, &path, None, b"mine").is_err());
            assert_eq!(v.readFile(&path).unwrap(), "live");
            publish(v, a, "中文/empty", None, &digest(b""), b"").unwrap();
            assert_eq!(scan(v, a, "中文").unwrap()["中文/empty"], digest(b""));
        });
    }
    #[test]
    fn policy_and_peer_scope_fail_closed() {
        pair(|v, a, _| {
            v.writeFileBytes(&format!("{a}/.gitignore"), b"private/\n")
                .unwrap();
            v.makeDirectory(&format!("{a}/sub"), true).unwrap();
            v.writeFileBytes(&format!("{a}/sub/.gitignore"), b"*.log\n")
                .unwrap();
            v.makeDirectory(&format!("{a}/.operit"), true).unwrap();
            v.writeFileBytes(
                &format!("{a}/.operit/sync.json"),
                br#"{"version":1,"exclude":["out/"],"maxFileBytes":8}"#,
            )
            .unwrap();
            for path in [
                "../x",
                ".git/config",
                "a/../z",
                "build/main",
                "a:b",
                "private/notes",
                "sub/test.log",
                "out/file",
            ] {
                assert!(
                    publish(v, a, path, None, &digest(b"x"), b"x").is_err(),
                    "{path}"
                );
            }
            assert!(publish(v, a, "data", None, &digest(b"123456789"), b"123456789").is_err());
            let file = |name: &str| Manifest::from([(name.to_string(), digest(b"x"))]);
            for path in ["doc2/file", "../x", "doc/.env"] {
                assert!(plan("doc", &Manifest::new(), &file(path), &Manifest::new()).is_err());
            }
            assert!(plan(".", &file("a"), &file("A"), &Manifest::new()).is_err());
            assert!(plan(".", &file("a"), &file("a/b"), &Manifest::new()).is_err());
        });
    }
}
