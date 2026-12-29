//! The application owns a bare SHA-256 repository containing loose Git objects.
//! All paths go through the identity's RuntimeStorageHost, including on mobile.
//! Format references: https://git-scm.com/docs/gitformat-loose and gitformat-pack.
use super::*;
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use operit_host_api::RuntimeStorageLayout::RUNTIME_MOSS_DIR_PATH;
use std::io::{Read, Write};

const HEAD: &str = "refs/heads/main";
const CONFIG: &str = "[core]\n\tbare = true\n\trepositoryformatversion = 1\n[extensions]\n\tobjectformat = sha256\n[gc]\n\tauto = 0\n";
const MAX_OBJECT: usize = 8 * 1024 * 1024;
pub(super) type Files = BTreeMap<String, String>;

pub(super) struct Repo<'a>(pub(super) &'a dyn RuntimeStorageHost);

fn file(relative: &str) -> String {
    format!("{RUNTIME_MOSS_DIR_PATH}/growth.git/{relative}")
}

pub(super) fn check_id(id: &str) -> Result<(), String> {
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return Err("Invalid Moss Git object ID.".into());
    }
    Ok(())
}

fn object_file(id: &str) -> Result<String, String> {
    check_id(id)?;
    Ok(file(&format!("objects/{}/{}", &id[..2], &id[2..])))
}

fn encode(kind: &str, body: &[u8]) -> (String, Vec<u8>) {
    let mut raw = format!("{kind} {}\0", body.len()).into_bytes();
    raw.extend_from_slice(body);
    (format!("{:x}", Sha256::digest(&raw)), raw)
}

pub(super) fn blob_id(text: &str) -> String {
    encode("blob", text.as_bytes()).0
}

pub(super) struct Commit {
    pub tree: String,
    pub parent: Option<String>,
    pub change: Change,
}

impl Repo<'_> {
    pub fn head(&self) -> Result<Option<String>, String> {
        if !self.0.exists(&file(HEAD)).map_err(|e| e.to_string())? {
            if self.0.exists(&file("packed-refs")).map_err(|e| e.to_string())? {
                return Err("Moss requires its application-managed loose Git references.".into());
            }
            return Ok(None);
        }
        let bytes = self.0.readBytes(&file(HEAD)).map_err(|e| e.to_string())?;
        let id = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?.trim();
        check_id(id)?;
        Ok(Some(id.into()))
    }

    fn put(&self, kind: &str, body: &[u8]) -> Result<String, String> {
        if body.len() > MAX_OBJECT { return Err("Moss Git object exceeds its size limit.".into()); }
        let (id, raw) = encode(kind, body);
        let path = object_file(&id)?;
        if !self.0.exists(&path).map_err(|e| e.to_string())? {
            let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
            z.write_all(&raw).map_err(|e| e.to_string())?;
            let bytes = z.finish().map_err(|e| e.to_string())?;
            self.0.writeBytesAtomically(&path, &bytes).map_err(|e| e.to_string())?;
        }
        Ok(id)
    }

    fn read(&self, kind: &str, id: &str) -> Result<Vec<u8>, String> {
        let compressed = self.0.readBytes(&object_file(id)?).map_err(|e| e.to_string())?;
        let mut raw = Vec::new();
        ZlibDecoder::new(compressed.as_slice()).take((MAX_OBJECT + 64) as u64)
            .read_to_end(&mut raw).map_err(|e| e.to_string())?;
        let zero = raw.iter().position(|b| *b == 0).ok_or("Invalid Moss Git object header.")?;
        let body = &raw[zero + 1..];
        if body.len() > MAX_OBJECT || &raw[..zero] != format!("{kind} {}", body.len()).as_bytes()
            || format!("{:x}", Sha256::digest(&raw)) != id {
            return Err("Moss Git object failed verification.".into());
        }
        Ok(body.to_vec())
    }

    pub fn text(&self, id: &str) -> Result<String, String> {
        String::from_utf8(self.read("blob", id)?).map_err(|e| e.to_string())
    }

    pub fn commit(&self, id: &str) -> Result<Commit, String> {
        let raw = String::from_utf8(self.read("commit", id)?).map_err(|e| e.to_string())?;
        let (headers, message) = raw.split_once("\n\n").ok_or("Invalid Moss commit.")?;
        let tree = headers.lines().next().and_then(|s| s.strip_prefix("tree ")).ok_or("Missing Moss tree.")?;
        check_id(tree)?;
        let parent = headers.lines().find_map(|s| s.strip_prefix("parent "));
        if let Some(oid) = parent { check_id(oid)?; }
        let (_, record) = message.split_once("\n\n").ok_or("Missing Moss change.")?;
        let change: Change = serde_json::from_str(record).map_err(|e| e.to_string())?;
        change.validate()?;
        Ok(Commit { tree: tree.into(), parent: parent.map(str::to_owned), change })
    }

    // The trailing slash is the Git sort key for directories, never part of the on-disk name.
    fn read_tree(&self, id: &str) -> Result<Files, String> {
        let bytes = self.read("tree", id)?;
        let mut rest = bytes.as_slice();
        let mut items = Files::new();
        while !rest.is_empty() {
            let end = rest.iter().position(|b| *b == 0).ok_or("Invalid Moss tree entry.")?;
            let entry = std::str::from_utf8(&rest[..end]).map_err(|e| e.to_string())?;
            let (mode, name) = entry.split_once(' ').ok_or("Missing Moss tree mode.")?;
            if name.is_empty() || name.contains('/') || matches!(name, "." | ".." | ".git") {
                return Err("Invalid Moss Git path.".into());
            }
            let key = match mode {
                "100644" => name.into(),
                "40000" => format!("{name}/"),
                _ => return Err("Unsupported Moss Git entry.".into()),
            };
            let oid = rest.get(end + 1..end + 33).ok_or("Incomplete Moss tree entry.")?;
            let mut id = String::with_capacity(64);
            for byte in oid {
                use std::fmt::Write as _;
                write!(&mut id, "{byte:02x}").expect("writing to String cannot fail");
            }
            if items.insert(key, id).is_some() { return Err("Duplicate Moss Git path.".into()); }
            rest = &rest[end + 33..];
        }
        Ok(items)
    }

    fn write_tree(&self, items: &Files) -> Result<String, String> {
        let mut bytes = Vec::new();
        for (key, id) in items {
            let entry = match key.strip_suffix('/') {
                Some(dir) => format!("40000 {dir}\0"),
                None => format!("100644 {key}\0"),
            };
            bytes.extend_from_slice(entry.as_bytes());
            check_id(id)?;
            for i in (0..64).step_by(2) {
                bytes.push(u8::from_str_radix(&id[i..i+2], 16).map_err(|e| e.to_string())?);
            }
        }
        self.put("tree", &bytes)
    }

    fn flatten(&self, id: &str, prefix: &str, depth: usize, out: &mut Files) -> Result<(), String> {
        if depth > 5 { return Err("Invalid Moss Git tree depth.".into()); }
        for (key, oid) in self.read_tree(id)? {
            let name = format!("{prefix}{key}");
            if name.ends_with('/') {
                self.flatten(&oid, &name, depth + 1, out)?;
            } else {
                let path = if name == "identity/persona.md" { "persona" } else {
                    name.strip_suffix("/SKILL.md").ok_or("Unexpected file in Moss history.")?
                };
                check_path(path)?;
                out.insert(path.to_owned(), oid);
            }
        }
        Ok(())
    }

    pub fn files(&self, commit: &Commit) -> Result<Files, String> {
        let mut out = Files::new();
        self.flatten(&commit.tree, "", 0, &mut out)?;
        Ok(out)
    }

    pub fn lookup(&self, commit: &Commit, path: &str) -> Result<Option<String>, String> {
        let mut tree = commit.tree.clone();
        let name = filename(path);
        let mut parts = name.split('/').peekable();
        while let Some(part) = parts.next() {
            let mut entries = self.read_tree(&tree)?;
            if parts.peek().is_none() { return Ok(entries.remove(part)); }
            let Some(child) = entries.remove(&format!("{part}/")) else { return Ok(None); };
            tree = child;
        }
        Err("Missing Moss path.".into())
    }

    fn replace(&self, tree: Option<&str>, path: &str, blob: Option<&str>) -> Result<Option<String>, String> {
        let mut items = match tree { Some(id) => self.read_tree(id)?, None => Files::new() };
        let (key, target) = match path.split_once('/') {
            Some((dir, rest)) => {
                let key = format!("{dir}/");
                let child = self.replace(items.get(&key).map(String::as_str), rest, blob)?;
                (key, child)
            }
            None => (path.to_owned(), blob.map(str::to_owned)),
        };
        match target {
            Some(oid) => { items.insert(key, oid); }
            None => { items.remove(&key); }
        }
        if items.is_empty() { return Ok(None); }
        self.write_tree(&items).map(Some)
    }

    pub fn append(&self, previous: Option<&str>, tree: Option<&str>, change: &Change,
                  content: Option<&str>) -> Result<(String, String), String> {
        change.validate()?;
        let blob = content.map(|text| self.put("blob", text.as_bytes())).transpose()?;
        if blob != change.after { return Err("Moss content changed during capture.".into()); }
        let path = filename(&change.path);
        let next = match self.replace(tree, &path, blob.as_deref())? {
            Some(tree) => tree,
            None => self.write_tree(&Files::new())?,
        };
        let mut commit = format!("tree {next}\n");
        if let Some(parent) = previous { commit.push_str(&format!("parent {parent}\n")); }
        let identity = format!("Moss <moss@localhost> {} +0000", change.at / 1000);
        let record = serde_json::to_string(change).map_err(|e| e.to_string())?;
        commit.push_str(&format!("author {identity}\ncommitter {identity}\n\n{} {}\n\n{record}\n",
            change.action, change.path));
        let id = self.put("commit", commit.as_bytes())?;
        Ok((id, next))
    }

    pub fn publish(&self, old: Option<&str>, new: &str) -> Result<(), String> {
        if self.head()?.as_deref() != old {
            return Err("Moss history changed. Refresh before continuing.".into());
        }
        if old.is_none() {
            self.0.writeBytesAtomically(&file("config"), CONFIG.as_bytes()).map_err(|e| e.to_string())?;
            self.0.writeBytesAtomically(&file("HEAD"), b"ref: refs/heads/main\n").map_err(|e| e.to_string())?;
        }
        self.0.writeBytesAtomically(&file(HEAD), format!("{new}\n").as_bytes()).map_err(|e| e.to_string())
    }
}

fn filename(path: &str) -> String {
    if path == "persona" { "identity/persona.md".to_owned() } else { format!("{path}/SKILL.md") }
}
