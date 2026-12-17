use super::*;
use operit_store::workspace_exchange::{self as exchange, Manifest, MAX_FILE};
use serde_json::{json, Value};

pub(super) struct Guard {
    root: String,
    name: String,
    old: Option<String>,
}
impl Guard {
    pub(super) fn parse(
        tool: &AITool,
        vfs: &VisualFileSystem,
        path: &str,
        size: i64,
    ) -> Result<Option<Self>, String> {
        if !tool.parameters.iter().any(|p| {
            matches!(
                p.name.as_str(),
                "workspace_root" | "workspace_file" | "previous_sha256"
            )
        }) {
            return Ok(None);
        }
        let root = parameterValue(tool, "workspace_root");
        let name = parameterValue(tool, "workspace_file");
        let previous = parameterValue(tool, "previous_sha256");
        if exchange::address(&root, &name)? != path || size > MAX_FILE as i64 {
            return Err("Invalid guarded transfer".into());
        }
        let old = match previous.as_str() {
            "absent" => None,
            s if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) => Some(previous),
            _ => return Err("Missing destination version".into()),
        };
        let info = vfs.syncEntry(&root, path)?;
        if info.exists != old.is_some() || info.isDirectory {
            return Err("Destination changed since preview".into());
        }
        Ok(Some(Self { root, name, old }))
    }
    pub(super) fn publish(&self, session: &TransferSession, hash: &str) -> Result<Value, String> {
        let vfs = &session.filesystem;
        let info = vfs.syncEntry(&self.root, &session.tempPath)?;
        if !info.exists || info.isDirectory || info.size != session.received {
            return Err("Staged transfer changed".into());
        }
        let bytes = vfs.readFileBytesRange(&session.tempPath, 0, MAX_FILE + 1)?;
        let backup = exchange::publish(
            vfs,
            &self.root,
            &self.name,
            self.old.as_deref(),
            hash,
            &bytes,
        )?;
        Ok(json!({"sha256":hash,"size":bytes.len(),"backup":backup,"guardedV1":true}))
    }
}
impl StandardFileSystemTools {
    pub(super) async fn workspace_step(
        &self,
        op: FileTransferOperation,
        tool: &AITool,
    ) -> ToolResult {
        let tools = self.clone();
        let call = tool.clone();
        tokio::task::spawn_blocking(move || match op {
            FileTransferOperation::Manifest => {
                let root = parameterValue(&call, "workspace_root");
                let scope = parameterValue(&call, "scope");
                match exchange::scan(&tools.transferVfs(), &root, &scope) {
                    Ok(files) => {
                        toolData(&call, jsonResult(json!({"guardedV1":true,"files":files})))
                    }
                    Err(e) => toolError(&call, e),
                }
            }
            FileTransferOperation::ReadChunk => tools.fsReadChunk(&call),
            FileTransferOperation::Begin => tools.fsTransferBegin(&call),
            FileTransferOperation::Chunk => tools.fsTransferChunk(&call),
            FileTransferOperation::Commit => tools.fsTransferCommit(&call),
            FileTransferOperation::PushFile => toolError(&call, "Expected transfer step".into()),
        })
        .await
        .unwrap_or_else(|e| toolError(tool, e.to_string()))
    }
    async fn exchange_step(
        &self,
        node: Option<&str>,
        op: FileTransferOperation,
        params: Value,
    ) -> Result<Value, String> {
        let name = match op {
            FileTransferOperation::Manifest => FS_MANIFEST_TOOL,
            FileTransferOperation::Begin => FS_TRANSFER_BEGIN_TOOL,
            FileTransferOperation::Chunk => FS_TRANSFER_CHUNK_TOOL,
            FileTransferOperation::Commit => FS_TRANSFER_COMMIT_TOOL,
            FileTransferOperation::ReadChunk => FS_READ_CHUNK_TOOL,
            _ => return Err("Invalid exchange operation".into()),
        };
        if let Some(node) = node {
            return self.executeInternalTool(node, name, params).await;
        }
        let parameters = params
            .as_object()
            .ok_or("Invalid exchange request")?
            .iter()
            .map(|(name, value)| ToolParameter {
                name: name.clone(),
                value: value
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| value.to_string()),
            })
            .collect();
        let result = self
            .workspace_step(
                op,
                &AITool {
                    name: name.into(),
                    parameters,
                },
            )
            .await;
        if !result.success {
            return Err(result
                .error
                .unwrap_or_else(|| "Workspace transfer failed".into()));
        }
        match result.result {
            ToolResultData::JsonResultData(data) => Ok(data.value),
            _ => Err("Unexpected transfer response".into()),
        }
    }
    /// The manifest also negotiates conditional publication. No unguarded fallback.
    pub async fn workspace_manifest(
        &self,
        node: Option<&str>,
        root: &str,
        scope: &str,
    ) -> Result<Manifest, String> {
        let mut response = self
            .exchange_step(
                node,
                FileTransferOperation::Manifest,
                json!({"workspace_root":root,"scope":scope}),
            )
            .await?;
        if response["guardedV1"] != true {
            return Err("Both devices need workspace sync support".into());
        }
        serde_json::from_value(response["files"].take()).map_err(|e| e.to_string())
    }
    /// Stream a reviewed version using identical conditional receive semantics in both directions.
    pub async fn workspace_copy(
        &self,
        source: (Option<&str>, &str),
        target: (Option<&str>, &str),
        name: &str,
        hash: &str,
        old: Option<&str>,
    ) -> Result<Option<String>, String> {
        use FileTransferOperation::*;
        let path = exchange::address(source.1, name)?;
        let out = exchange::address(target.1, name)?;
        let mut offset = 0;
        let mut id = None;
        let mut size = 0;
        loop {
            let chunk = self
                .exchange_step(
                    source.0,
                    ReadChunk,
                    json!({"source_path":path,"offset":offset,"length":TRANSFER_CHUNK_BYTES}),
                )
                .await?;
            let total = chunk["totalSize"]
                .as_u64()
                .filter(|n| *n <= MAX_FILE as u64)
                .ok_or("Invalid source size")?;
            if id.is_none() {
                size = total;
                let begin=self.exchange_step(target.0,Begin,json!({"destination_path":out,"expected_size":size,"workspace_root":target.1,"workspace_file":name,"previous_sha256":old.unwrap_or("absent")})).await?;
                if begin["guardedV1"] != true {
                    return Err("Receiver did not confirm conditional publication".into());
                }
                id = Some(
                    begin["transferId"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .ok_or("Missing receive session")?
                        .to_owned(),
                );
            }
            if total != size {
                return Err("Source size changed".into());
            }
            let content = chunk["contentBase64"]
                .as_str()
                .ok_or("Missing transfer chunk")?;
            if content.len() > TRANSFER_CHUNK_BYTES.div_ceil(3) * 4 {
                return Err("Oversized transfer chunk".into());
            }
            if size > 0 {
                let result = self
                    .exchange_step(
                        target.0,
                        Chunk,
                        json!({"transfer_id":id,"offset":offset,"content_base64":content}),
                    )
                    .await?;
                offset = result["written"]
                    .as_u64()
                    .filter(|n| *n > offset && *n <= size)
                    .ok_or("Invalid transfer progress")?;
            }
            if offset == size {
                break;
            }
        }
        let done = self
            .exchange_step(
                target.0,
                Commit,
                json!({"transfer_id":id,"expected_sha256":hash}),
            )
            .await?;
        if done["guardedV1"] != true || done["sha256"] != hash || done["size"] != size {
            return Err("Publication not confirmed. Preview again".into());
        }
        Ok(done["backup"].as_str().map(str::to_string))
    }
}
