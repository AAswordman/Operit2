use std::fs;
use std::path::Path;

use operit_runtime::services::ArchiveTransferManager::{StagedArchive, StagedArchiveFile};
use operit_runtime::services::SnapshotImportManager::JsonModelSelection;
use operit_util::stream::ReverseStream::ReverseStream;
use tokio::io::AsyncReadExt;

use super::*;
use crate::core_proxy::CliCore;

const SNAPSHOT_IMPORT_CHUNK_BYTES: usize = 64 * 1024;
const EXPORT_CHATS_USAGE: &str = "operit2 cli export chats <path> <chat-id>...";
const EXPORT_MODELS_USAGE: &str =
    "operit2 cli export models <path> <provider-id> <model-id> [<provider-id> <model-id>]...";

/// Runs export commands for memories, chats, models, and snapshots.
pub(super) async fn run_export_command(core: &mut CliCore, args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        print_export_usage();
        return Ok(());
    }
    match args[0].as_str() {
        "memory" => {
            let path = args
                .get(1)
                .ok_or_else(|| "usage: operit2 export memory <path> <owner-key>".to_string())?;
            let ownerKey = memory_owner_key_arg_for_transfer(args.get(2))?;
            let result = run_memory_plugin_command(core, &ownerKey, &["export".to_string()]).await?;
            let content = result.get("content").and_then(serde_json::Value::as_str)
                .ok_or("Memory plugin export result is missing content")?;
            write_text(path, content)?;
            if cli_json_mode() {
                emit_cli_json(serde_json::json!({ "path": Path::new(path), "format": "memory" }));
            } else {
                println!("Exported memories to {}", Path::new(path).display());
            }
            Ok(())
        }
        "chat" => {
            let usage = "usage: operit2 cli export chat <path> [<chat-id>]";
            let path = args.get(1).ok_or(usage)?;
            if args.len() > 3 {
                return Err(usage.to_string());
            }
            if let Some(chat_id) = args.get(2) {
                let file = core
                    .services_snapshot_import_manager()
                    .exportChatJson(chat_id.clone())
                    .await
                    .map_err(|error| error.to_string())?;
                return export_staged_archive(core, path, file, "chat").await;
            }
            let content = core
                .chat_runtime_holder_main()
                .exportChatHistoriesToJson()
                .await
                .map_err(|error| error.to_string())?;
            write_text(path, &content)?;
            if cli_json_mode() {
                emit_cli_json(serde_json::json!({ "path": Path::new(path), "format": "chat" }));
            } else {
                println!("Exported chats to {}", Path::new(path).display());
            }
            Ok(())
        }
        "chats" => {
            let [_, path, _, ..] = args else {
                return Err(format!("usage: {EXPORT_CHATS_USAGE}"));
            };
            let file = core
                .services_snapshot_import_manager()
                .exportChatsJson(args[2..].to_vec())
                .await
                .map_err(|error| error.to_string())?;
            export_staged_archive(core, path, file, "chats").await
        }
        "model" => {
            let [_, path, provider_id, model_id] = args else {
                return Err("usage: operit2 cli export model <path> <provider-id> <model-id>".to_string());
            };
            let file = core
                .services_snapshot_import_manager()
                .exportModelJson(provider_id.clone(), model_id.clone())
                .await
                .map_err(|error| error.to_string())?;
            export_staged_archive(core, path, file, "model").await
        }
        "models" => {
            let (path, selections) = match args {
                [_, path, selections @ ..] if !selections.is_empty() && selections.len() % 2 == 0 => {
                    (path, selections)
                }
                _ => return Err(format!("usage: {EXPORT_MODELS_USAGE}")),
            };
            let models = selections
                .chunks_exact(2)
                .map(|pair| JsonModelSelection {
                    providerId: pair[0].clone(),
                    modelId: pair[1].clone(),
                })
                .collect();
            let file = core
                .services_snapshot_import_manager()
                .exportModelsJson(models)
                .await
                .map_err(|error| error.to_string())?;
            export_staged_archive(core, path, file, "models").await
        }
        "snapshot" => export_snapshot(core, args.get(1)).await,
        _ => {
            print_export_usage();
            Ok(())
        }
    }
}

/// Runs import commands for memories, chats, JSON files, and snapshots.
pub(super) async fn run_import_command(core: &mut CliCore, args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        print_import_usage();
        return Ok(());
    }
    match args[0].as_str() {
        "memory" => {
            let path = args.get(1).ok_or_else(|| {
                "usage: operit2 import memory <path> <SKIP|UPDATE|CREATE_NEW> <owner-key>"
                    .to_string()
            })?;
            let strategy = args.get(2).ok_or("Memory import strategy is required")?.clone();
            let ownerKey = memory_owner_key_arg_for_transfer(args.get(3))?;
            let content = read_text(path)?;
            let result = run_memory_plugin_command(core, &ownerKey, &["import".to_string(), strategy, content]).await?;
            let report = result.get("result").ok_or("Memory plugin import result is missing its report")?;
            if cli_json_mode() {
                emit_cli_json(report.clone());
            } else {
                println!("Imported memory backup for {}", ownerKey);
                println!("{}", serde_json::to_string_pretty(report).map_err(|error| error.to_string())?);
            }
            Ok(())
        }
        "chat" => {
            let path = args
                .get(1)
                .ok_or_else(|| "usage: operit2 import chat <path>".to_string())?;
            let content = read_text(path)?;
            let result = core
                .chat_runtime_holder_main()
                .importChatHistoriesFromJson(content)
                .await
                .map_err(|error| error.to_string())?;
            if cli_json_mode() {
                emit_cli_json(serde_json::json!(result));
            } else {
                println!("New chats: {}", result.new);
                println!("Updated chats: {}", result.updated);
                println!("Skipped chats: {}", result.skipped);
            }
            Ok(())
        }
        "json" => {
            let [_, path] = args else {
                return Err("usage: operit2 cli import json <path>".to_string());
            };
            import_json(core, path).await
        }
        "snapshot" => import_snapshot(core, &args[1..]).await,
        "operit1-snapshot" => import_operit1_snapshot(core, args.get(1)).await,
        _ => {
            print_import_usage();
            Ok(())
        }
    }
}

/// Runs backup creation, restoration, and inspection commands.
pub(super) async fn run_backup_command(core: &mut CliCore, args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        print_backup_usage();
        return Ok(());
    }
    match args[0].as_str() {
        "create" => export_snapshot(core, args.get(1)).await,
        "restore" => import_snapshot(core, &args[1..]).await,
        "repair-owner" => {
            let mut manager = core.services_snapshot_import_manager();
            match &args[1..] {
                [] => {
                    let owners = manager.detachedSnapshotOwners().await.map_err(|e| e.to_string())?;
                    if cli_json_mode() { emit_cli_json(serde_json::json!(owners)); }
                    else { for owner in owners { println!("{owner}"); } }
                }
                [owner] => {
                    manager.repairSnapshotOwner(owner.clone()).await.map_err(|e| e.to_string())?;
                    if cli_json_mode() { emit_cli_json(serde_json::json!({"restartRequired": true})); }
                    else { println!("Restart Core to apply the binding change for {owner}."); }
                }
                _ => return Err("usage: operit2 cli backup repair-owner [node-id]".into()),
            }
            Ok(())
        }
        "inspect" => {
            let path = args
                .get(1)
                .ok_or_else(|| "usage: operit2 backup inspect <snapshot-zip-path>".to_string())?;
            let archive = stageArchiveUpload(core, path).await?;
            let result = core
                .services_snapshot_import_manager()
                .inspectRawSnapshot(archive.clone())
                .await
                .map_err(|error| error.to_string());
            let manifest = finishStagedArchive(core, &archive, result).await?;
            if cli_json_mode() {
                emit_cli_json(serde_json::json!(manifest));
            } else {
                println!("Snapshot format: {}", manifest.formatVersion);
                println!("Created: {}", manifest.createdAt);
                println!("Files ({}):", manifest.includes.len());
                for path in manifest.includes {
                    println!("  {path}");
                }
            }
            Ok(())
        }
        "inspect-operit1-snapshot" => {
            let path = args.get(1).ok_or_else(|| {
                "usage: operit2 backup inspect-operit1-snapshot <snapshot-zip-path>".to_string()
            })?;
            let archive = stageArchiveUpload(core, path).await?;
            let result = core
                .services_snapshot_import_manager()
                .inspectOperit1Snapshot(archive.clone())
                .await
                .map_err(|error| error.to_string());
            let preview = finishStagedArchive(core, &archive, result).await?;
            if cli_json_mode() {
                emit_cli_json(serde_json::json!(preview));
            } else {
                println!("Package: {}", preview.packageName);
                println!("Chats: {}", preview.chatCount);
                println!("Messages: {}", preview.messageCount);
                println!("Imported files: {}", preview.importedFileCount);
                println!(
                    "Imported external files: {}",
                    preview.importedExternalFileCount
                );
                println!("Detected domains: {}", preview.detectedDomains.join(", "));
                println!(
                    "Model configurations: {}",
                    preview.modelConfig.configs.len()
                );
                for config in preview.modelConfig.configs {
                    println!("  {} ({})", config.name, config.configId);
                }
                for datastoreFile in preview.datastoreFiles {
                    println!(
                        "  datastore {}: {} keys",
                        datastoreFile.fileName, datastoreFile.keyCount
                    );
                }
            }
            Ok(())
        }
        _ => {
            print_backup_usage();
            Ok(())
        }
    }
}

/// Copies a host-backed snapshot to the requested file without loading its bytes into memory.
async fn export_snapshot(core: &mut CliCore, path: Option<&String>) -> Result<(), String> {
    let path = path.ok_or_else(|| "usage: operit2 export snapshot <path>".to_string())?;
    let file = core
        .services_snapshot_import_manager()
        .exportRawSnapshot()
        .await
        .map_err(|error| error.to_string())?;
    export_staged_archive(core, path, file, "snapshot").await
}

/// Saves an exported archive and reports its destination and size.
async fn export_staged_archive(
    core: &mut CliCore,
    path: &str,
    file: StagedArchiveFile,
    format: &str,
) -> Result<(), String> {
    let bytes = save_staged_archive(core, path, file).await?;
    if cli_json_mode() {
        emit_cli_json(serde_json::json!({ "path": Path::new(path), "bytes": bytes, "format": format }));
    } else {
        println!("Exported {format} to {} ({bytes} bytes)", Path::new(path).display());
    }
    Ok(())
}

/// Copies a staged file, verifies its length, and discards the archive on success or failure.
async fn save_staged_archive(
    core: &mut CliCore,
    path: &str,
    file: StagedArchiveFile,
) -> Result<i64, String> {
    let result = (|| {
        if let Some(parent) = Path::new(path)
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let written = fs::copy(&file.fileReference, path).map_err(|error| error.to_string())?;
        if i64::try_from(written).map_err(|error| error.to_string())? != file.archive.byteLength {
            return Err("Saved file length does not match the staged archive".to_string());
        }
        Ok(file.archive.byteLength)
    })();
    finishStagedArchive(core, &file.archive, result).await
}

/// Inspects and imports a staged Operit JSON file and reports the imported IDs.
async fn import_json(core: &mut CliCore, path: &str) -> Result<(), String> {
    let archive = stageArchiveUpload(core, path).await?;
    let result = async {
        let preview = core
            .services_snapshot_import_manager()
            .inspectJson(archive.clone())
            .await
            .map_err(|error| error.to_string())?;
        let ids = core
            .services_snapshot_import_manager()
            .importJson(archive.clone())
            .await
            .map_err(|error| error.to_string())?;
        Ok((preview, ids))
    }
    .await;
    let (preview, ids) = finishStagedArchive(core, &archive, result).await?;
    let kind = preview.kind.as_str();
    let json = cli_json_mode();
    match kind {
        "chat" | "model" => {
            let [id] = ids.as_slice() else {
                return Err(format!("Expected one ID for {kind} JSON, got {}", ids.len()));
            };
            if json {
                emit_cli_json(serde_json::json!({
                    "path": Path::new(path),
                    "id": id,
                    "kind": kind,
                    "name": preview.name,
                    "messageCount": preview.messageCount,
                }));
            } else {
                println!("Imported {kind} {} ({id})", preview.name);
            }
        }
        "chats" | "models" => {
            if json {
                emit_cli_json(serde_json::json!({
                    "path": Path::new(path),
                    "ids": ids,
                    "kind": kind,
                    "name": preview.name,
                    "itemCount": preview.itemCount,
                    "messageCount": preview.messageCount,
                }));
            } else {
                println!("Imported {} {kind}", preview.itemCount);
                println!("First item: {}", preview.name);
                println!("IDs:");
                for id in ids {
                    println!("  {id}");
                }
            }
        }
        _ => return Err(format!("Unsupported Operit JSON kind: {kind}")),
    }
    if !json && matches!(kind, "chat" | "chats") {
        println!("Messages: {}", preview.messageCount);
    }
    Ok(())
}

/// Restores a raw runtime snapshot from a local archive file.
async fn import_snapshot(core: &mut CliCore, args: &[String]) -> Result<(), String> {
    let (path, rebind) = match args {
        [path] => (path, false),
        [path, flag] if flag == "--rebind" => (path, true),
        _ => return Err("usage: operit2 cli import snapshot <path> [--rebind]".into()),
    };
    let archive = stageArchiveUpload(core, path).await?;
    let mut manager = core.services_snapshot_import_manager();
    let result = if rebind {
        manager.restoreAndRebindRawSnapshot(archive.clone()).await
    } else {
        manager.restoreRawSnapshot(archive.clone()).await
    }.map_err(|error| error.to_string());
    finishStagedArchive(core, &archive, result).await?;
    if cli_json_mode() {
        emit_cli_json(serde_json::json!({ "path": Path::new(path), "format": "snapshot" }));
    } else {
        println!("Imported snapshot from {}", Path::new(path).display());
        if rebind { println!("Restart Core to apply the restored bindings."); }
    }
    Ok(())
}

/// Imports an Operit1 snapshot and reports the structured migration result.
async fn import_operit1_snapshot(core: &mut CliCore, path: Option<&String>) -> Result<(), String> {
    let path = path
        .ok_or_else(|| "usage: operit2 import operit1-snapshot <snapshot-zip-path>".to_string())?;
    let archive = stageArchiveUpload(core, path).await?;
    let importResult = async {
        core.services_snapshot_import_manager()
            .inspectOperit1Snapshot(archive.clone())
            .await
            .map_err(|error| error.to_string())?;
        core.services_snapshot_import_manager()
            .importOperit1Snapshot(archive.clone(), None)
            .await
            .map_err(|error| error.to_string())
    }
    .await;
    let result = finishStagedArchive(core, &archive, importResult).await?;
    if cli_json_mode() {
        emit_cli_json(serde_json::json!(result));
    } else {
        println!("Imported chats: {}", result.importedChats);
        println!("Imported messages: {}", result.importedMessages);
        println!("Imported memories: {}", result.importedMemories);
        println!("Imported files: {}", result.importedFiles);
        println!("Imported external files: {}", result.importedExternalFiles);
        println!("Imported workspaces: {}", result.importedWorkspaces);
        let skipped = result.modelConfig.iter().flat_map(|config| &config.skippedFields);
        for issue in result.issues.iter().chain(skipped) {
            println!("Import issue: {issue}");
        }
    }
    Ok(())
}

/// Streams one local archive file through the generated reverse-stream API.
async fn stageArchiveUpload(core: &mut CliCore, path: &str) -> Result<StagedArchive, String> {
    let byteLength = i64::try_from(fs::metadata(path).map_err(|error| error.to_string())?.len())
        .map_err(|_| format!("archive is too large: {}", Path::new(path).display()))?;
    let archiveId = core
        .services_archive_transfer_manager()
        .beginArchiveUpload(byteLength)
        .await
        .map_err(|error| error.to_string())?;
    let (mut sender, bytes) = ReverseStream::channel();
    let uploadPath = path.to_string();
    let producer = tokio::spawn(async move {
        let mut file = tokio::fs::File::open(&uploadPath)
            .await
            .map_err(|error| error.to_string())?;
        let mut buffer = vec![0u8; SNAPSHOT_IMPORT_CHUNK_BYTES];
        loop {
            let read = file
                .read(&mut buffer)
                .await
                .map_err(|error| error.to_string())?;
            if read == 0 {
                break;
            }
            sender.send(buffer[..read].to_vec()).await?;
        }
        sender.close();
        Ok::<(), String>(())
    });
    let result = async {
        core.services_archive_transfer_manager()
            .writeArchiveUpload(archiveId.clone(), bytes)
            .await
            .map_err(|error| error.to_string())?;
        producer
            .await
            .map_err(|error| format!("archive upload producer failed: {error}"))??;
        core.services_archive_transfer_manager()
            .completeArchiveUpload(archiveId.clone(), byteLength)
            .await
            .map_err(|error| error.to_string())
    }
    .await;
    match result {
        Ok(archive) => Ok(archive),
        Err(error) => {
            let mut messages = vec![error];
            if let Err(discardError) = core
                .services_archive_transfer_manager()
                .discardArchiveUpload(archiveId)
                .await
            {
                messages.push(format!("failed to discard archive upload: {discardError}"));
            }
            Err(messages.join("; "))
        }
    }
}

/// Discards one staged archive after its terminal consumer operation completes or fails.
async fn finishStagedArchive<T>(
    core: &mut CliCore,
    archive: &StagedArchive,
    result: Result<T, String>,
) -> Result<T, String> {
    let discardResult = core
        .services_archive_transfer_manager()
        .discardArchiveUpload(archive.archiveId.clone())
        .await
        .map_err(|error| error.to_string());
    match (result, discardResult) {
        (Ok(value), Ok(())) => Ok(value),
        (Ok(_), Err(discardError)) => {
            Err(format!("failed to discard staged archive: {discardError}"))
        }
        (Err(operationError), Ok(())) => Err(operationError),
        (Err(operationError), Err(discardError)) => Err(format!(
            "{operationError}; failed to discard staged archive: {discardError}"
        )),
    }
}

/// Requires the explicit memory scope passed to a file transfer.
fn memory_owner_key_arg_for_transfer(value: Option<&String>) -> Result<String, String> {
    value
        .map(|ownerKey| ownerKey.trim().to_string())
        .filter(|ownerKey| !ownerKey.is_empty())
        .ok_or_else(|| "owner-key is required, use character:<id> or shared:<id>".to_string())
}

/// Delegates memory file transfers to the registered plugin command and preserves explicit failures.
async fn run_memory_plugin_command(core: &mut CliCore, ownerKey: &str, operation: &[String]) -> Result<serde_json::Value, String> {
    let (namespace, ownerId) = ownerKey.split_once(':').ok_or("Memory owner must be character:<id> or shared:<id>")?;
    if !matches!(namespace, "character" | "shared") || ownerId.trim().is_empty() {
        return Err("Memory owner must be character:<id> or shared:<id>".to_string());
    }
    let mut args = vec!["memory".to_string(), namespace.to_string(), ownerId.to_string()];
    args.extend_from_slice(operation);
    args.push("--json".to_string());
    let output = core.runCoreCommand(&args).await.map_err(core_command_error_message)?;
    let result: serde_json::Value = serde_json::from_str(&output.stdout).map_err(|error| error.to_string())?;
    if result.get("ok") == Some(&serde_json::Value::Bool(false)) {
        let message = result.get("error").and_then(|error| error.get("message"))
            .and_then(serde_json::Value::as_str).ok_or("Plugin command failure is missing its message")?;
        return Err(message.to_string());
    }
    Ok(result)
}

fn read_text(path: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| error.to_string())
}

fn write_text(path: &str, content: &str) -> Result<(), String> {
    if let Some(parent) = Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
    }
    fs::write(path, content).map_err(|error| error.to_string())
}

/// Prints export command usage in the selected output format.
pub(super) fn print_export_usage() {
    if cli_json_mode() {
        emit_cli_json(serde_json::json!({ "usage": "operit2 cli export <memory|chat|chats|model|models|snapshot>" }));
        return;
    }
    println!("operit2 cli export memory <path> <owner-key>");
    println!("operit2 cli export chat <path>");
    println!("operit2 cli export chat <path> <chat-id>");
    println!("{EXPORT_CHATS_USAGE}");
    println!("operit2 cli export model <path> <provider-id> <model-id>");
    println!("{EXPORT_MODELS_USAGE}");
    println!("operit2 cli export snapshot <path>");
}

/// Prints import command usage in the selected output format.
pub(super) fn print_import_usage() {
    if cli_json_mode() {
        emit_cli_json(
            serde_json::json!({ "usage": "operit2 cli import <memory|chat|json|snapshot|operit1-snapshot>" }),
        );
        return;
    }
    println!("operit2 cli import memory <path> <SKIP|UPDATE|CREATE_NEW> <owner-key>");
    println!("operit2 cli import chat <path>");
    println!("operit2 cli import json <path>");
    println!("operit2 cli import snapshot <path> [--rebind]");
    println!("operit2 cli import operit1-snapshot <snapshot-zip-path>");
}

/// Prints backup command usage in the selected output format.
fn print_backup_usage() {
    if cli_json_mode() {
        emit_cli_json(
            serde_json::json!({ "usage": "operit2 cli backup <create|restore|inspect|inspect-operit1-snapshot>" }),
        );
        return;
    }
    println!("operit2 cli backup create <snapshot-zip-path>");
    println!("operit2 cli backup restore <snapshot-zip-path> [--rebind]");
    println!("operit2 cli backup repair-owner [node-id]");
    println!("operit2 cli backup inspect <snapshot-zip-path>");
    println!("operit2 cli backup inspect-operit1-snapshot <snapshot-zip-path>");
}
