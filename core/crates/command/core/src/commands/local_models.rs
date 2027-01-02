use std::path::{Path, PathBuf};

use crate::output::CoreCommandOutput;
use operit_local_models::LocalModelManifest::{LocalModelKind, LocalModelSourceKind};
use operit_local_models::LocalModelRegistry::{InstalledLocalEngine, InstalledLocalModel};
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_runtime::services::LocalModelService::{LocalModelCatalogStatus, LocalModelService};
use operit_util::RuntimeStorageLayout::{
    RUNTIME_LOCAL_ENGINES_DIR_PATH, RUNTIME_LOCAL_MODELS_DIR_PATH,
    RUNTIME_LOCAL_MODEL_REGISTRY_PATH, RUNTIME_ROOT_PATH_PREFIX,
};
use serde_json::json;

/// Runs local model repository and installation commands.
pub async fn run_local_models_command(
    application: &OperitApplication,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("test") if args.len() == 5 => {
            let settings = serde_json::from_str(&super::util::read_content_arg(
                &application.hostManager,
                &args[4],
            )?)
            .map_err(error_string)?;
            let response = local_model_service(application)?
                .runChatInference(args[1].clone(), args[2].clone(), args[3].clone(), settings)
                .await?;
            output.push_stdout_line(serde_json::to_string_pretty(&response).map_err(error_string)?);
            output.setJsonStdout(json!(response));
            Ok(())
        }
        Some("unload") if args.len() == 1 => {
            local_model_service(application)?.unloadChatModel().await?;
            output.push_stdout_line("Released cached local model weights");
            output.setJsonStdout(json!({"unloaded": true}));
            Ok(())
        }
        Some("file-engines") if args.len() == 1 => {
            let engines = local_model_service(application)?.getFileImportEngines()?;
            output.push_stdout_line(serde_json::to_string_pretty(&engines).map_err(error_string)?);
            output.setJsonStdout(json!(engines));
            Ok(())
        }
        Some("file-import") if args.len() >= 4 => {
            import_files(application, &args[1..], output).await
        }
        Some("paths") if args.len() == 1 => print_local_model_paths(application, output),
        Some("catalog") if args.len() == 1 => print_catalog(application, output).await,
        Some("show") if args.len() == 3 => {
            print_catalog_status(application, &args[1], &args[2], output).await
        }
        Some("installed") if args.len() == 1 => print_installed(application, output),
        Some("installed-show") if args.len() == 3 => {
            print_installed_model(application, &args[1], &args[2], output)
        }
        Some("install") if args.len() == 3 => {
            install_local_model(application, &args[1], &args[2], output).await
        }
        Some("install-statuses") if args.len() == 1 => print_install_statuses(application, output),
        Some("install-status") if args.len() == 3 => {
            print_install_status(application, &args[1], &args[2], output)
        }
        Some("install-cancel") if args.len() == 3 => {
            cancel_local_model_install(application, &args[1], &args[2], output)
        }
        Some("verify") if args.len() == 3 => {
            verify_installed_model(application, &args[1], &args[2], output).await
        }
        Some("delete") if args.len() == 3 => {
            delete_installed_model(application, &args[1], &args[2], output).await
        }
        Some("engine-delete") if args.len() == 3 => {
            delete_installed_engine(application, &args[1], &args[2], output).await
        }
        Some("source-get") if args.len() == 1 => print_preferred_source(application, output),
        Some("source-set") if args.len() == 2 => {
            set_preferred_source(application, &args[1], output).await
        }
        Some("hub-search") if args.len() == 2 || args.len() == 3 => search_hub_models(
            application,
            &args[1],
            args.get(2).map(String::as_str),
            output,
        ).await,
        Some("hub-import") if (2..=4).contains(&args.len()) => import_hub_model(
            application,
            &args[1],
            args.get(2).map(String::as_str),
            args.get(3).map(String::as_str),
            output,
        ).await,
        Some("custom-remove") if args.len() == 3 => {
            remove_custom_model(application, &args[1], &args[2], output).await
        }
        _ => {
            print_local_models_usage(output);
            Ok(())
        }
    }
}

/// Prints native paths used by the local model registry, models, and engines.
fn print_local_model_paths(
    application: &OperitApplication,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let runtime_root = runtime_root_dir(application)?;
    let local_models_dir = runtime_layout_path(&runtime_root, RUNTIME_LOCAL_MODELS_DIR_PATH)?;
    let local_engines_dir = runtime_layout_path(&runtime_root, RUNTIME_LOCAL_ENGINES_DIR_PATH)?;
    let registry_path = runtime_layout_path(&runtime_root, RUNTIME_LOCAL_MODEL_REGISTRY_PATH)?;

    output.push_stdout_line("Local model paths");
    output.push_stdout_line(format!("Runtime root: {}", runtime_root.display()));
    output.push_stdout_line(format!("Models: {}", local_models_dir.display()));
    output.push_stdout_line(format!("Engines: {}", local_engines_dir.display()));
    output.push_stdout_line(format!("Registry: {}", registry_path.display()));
    output.setJsonStdout(json!({
        "runtimeRoot": runtime_root.display().to_string(),
        "localModelsDir": local_models_dir.display().to_string(),
        "localEnginesDir": local_engines_dir.display().to_string(),
        "registryPath": registry_path.display().to_string()
    }));
    Ok(())
}

/// Prints local model catalog rows with current platform installation state.
async fn print_catalog(
    application: &OperitApplication,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let service = local_model_service(application)?;
    let mut statuses = service.getCatalogStatus().await?;
    statuses.sort_by(|left, right| {
        left.manifest
            .registryKey()
            .cmp(&right.manifest.registryKey())
    });
    output.push_stdout_line(format!("Catalog models: {}", statuses.len()));
    for status in &statuses {
        print_catalog_row(&status, output);
    }
    output.setJsonStdout(serde_json::to_value(&statuses).map_err(|error| error.to_string())?);
    Ok(())
}

/// Prints one catalog status record.
async fn print_catalog_status(
    application: &OperitApplication,
    model_id: &str,
    version: &str,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let status = find_catalog_status(application, model_id, version).await?;
    output.push_stdout_line("Catalog model");
    print_catalog_row(&status, output);
    output.setJsonStdout(serde_json::to_value(&status).map_err(|error| error.to_string())?);
    Ok(())
}

/// Prints installed models and engines for the current platform.
fn print_installed(
    application: &OperitApplication,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let service = local_model_service(application)?;
    let target = service.getPlatformTarget()?;
    let mut registry = service.getRegistry()?;
    registry
        .installedModels
        .sort_by_key(InstalledLocalModel::registryKey);
    registry
        .installedEngines
        .sort_by_key(InstalledLocalEngine::registryKey);
    output.push_stdout_line(format!(
        "Installed local models for {}",
        target.storageSegment()
    ));
    output.push_stdout_line(format!("Models: {}", registry.installedModels.len()));
    for model in &registry.installedModels {
        print_installed_model_row(&model, output);
    }
    output.push_stdout_line(format!("Engines: {}", registry.installedEngines.len()));
    for engine in &registry.installedEngines {
        print_installed_engine_row(&engine, output);
    }
    output.setJsonStdout(json!({
        "target": target.storageSegment(),
        "installedModels": registry.installedModels,
        "installedEngines": registry.installedEngines
    }));
    Ok(())
}

/// Prints one installed local model registry record.
fn print_installed_model(
    application: &OperitApplication,
    model_id: &str,
    version: &str,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let registry = local_model_service(application)?.getRegistry()?;
    let installed = registry
        .getInstalledModel(model_id, version)
        .ok_or_else(|| format!("installed local model not found: {model_id}@{version}"))?;
    output.push_stdout_line("Installed local model");
    print_installed_model_row(installed, output);
    output.setJsonStdout(serde_json::to_value(installed).map_err(|error| error.to_string())?);
    Ok(())
}

/// Installs one catalog model and its exact platform engine dependency.
async fn install_local_model(
    application: &OperitApplication,
    model_id: &str,
    version: &str,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let result = local_model_service(application)?
        .installModel(model_id.to_string(), version.to_string()).await?;
    output.push_stdout_line(format!(
        "Installed model {}@{}",
        result.installedModel.manifest.id, result.installedModel.manifest.version
    ));
    output.push_stdout_line(format!("Model bytes: {}", result.modelDownloadedBytes,));
    output.push_stdout_line(format!(
        "Model storage: {}",
        result.installedModel.storagePath
    ));
    output.push_stdout_line(format!(
        "Installed engine {}@{} ({})",
        result.installedEngine.manifest.id,
        result.installedEngine.manifest.version,
        result.installedEngine.artifact.target.storageSegment()
    ));
    output.push_stdout_line(format!("Engine bytes: {}", result.engineDownloadedBytes,));
    output.push_stdout_line(format!(
        "Engine storage: {}",
        result.installedEngine.storagePath
    ));
    output.setJsonStdout(serde_json::to_value(&result).map_err(|error| error.to_string())?);
    Ok(())
}

/// Prints every retained local model installation operation.
fn print_install_statuses(
    application: &OperitApplication,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let statuses = local_model_service(application)?.getInstallStatuses()?;
    output.push_stdout_line(format!("Install operations: {}", statuses.len()));
    for status in &statuses {
        print_install_status_row(status, output);
    }
    output.setJsonStdout(serde_json::to_value(&statuses).map_err(|error| error.to_string())?);
    Ok(())
}

/// Prints one local model installation operation.
fn print_install_status(
    application: &OperitApplication,
    model_id: &str,
    version: &str,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let operation_id = format!("{}@{}", model_id.trim(), version.trim());
    let status = local_model_service(application)?
        .getInstallStatus(model_id.to_string(), version.to_string())?
        .ok_or_else(|| format!("local model install operation not found: {operation_id}"))?;
    output.push_stdout_line("Install operation");
    print_install_status_row(&status, output);
    output.setJsonStdout(serde_json::to_value(&status).map_err(|error| error.to_string())?);
    Ok(())
}

/// Requests cancellation for one active local model installation.
fn cancel_local_model_install(
    application: &OperitApplication,
    model_id: &str,
    version: &str,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let status = local_model_service(application)?
        .cancelInstall(model_id.to_string(), version.to_string())?;
    output.push_stdout_line("Install cancellation requested");
    print_install_status_row(&status, output);
    output.setJsonStdout(serde_json::to_value(&status).map_err(|error| error.to_string())?);
    Ok(())
}

/// Verifies one installed model and its exact platform engine dependency.
async fn verify_installed_model(
    application: &OperitApplication,
    model_id: &str,
    version: &str,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let status =
        local_model_service(application)?.verifyModel(model_id.to_string(), version.to_string()).await?;
    output.push_stdout_line(format!(
        "Verified local model {}@{}",
        status.manifest.id, status.manifest.version
    ));
    output.push_stdout_line("Model file: verified");
    output.push_stdout_line("Engine file: verified");
    output.setJsonStdout(json!({
        "modelId": model_id,
        "version": version,
        "verifiedModel": true,
        "verifiedEngine": true,
        "status": status
    }));
    Ok(())
}

/// Deletes one installed model from the local repository.
async fn delete_installed_model(
    application: &OperitApplication,
    model_id: &str,
    version: &str,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    local_model_service(application)?.deleteModel(model_id.to_string(), version.to_string()).await?;
    output.push_stdout_line(format!("Deleted local model {model_id}@{version}"));
    output.setJsonStdout(json!({
        "modelId": model_id,
        "version": version,
        "deletedModel": true
    }));
    Ok(())
}

/// Deletes one installed engine when no installed model references it.
async fn delete_installed_engine(
    application: &OperitApplication,
    engine_id: &str,
    version: &str,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    local_model_service(application)?.deleteEngine(engine_id.to_string(), version.to_string()).await?;
    output.push_stdout_line(format!("Deleted local engine {engine_id}@{version}"));
    output.setJsonStdout(json!({
        "engineId": engine_id,
        "version": version,
        "deletedEngine": true
    }));
    Ok(())
}

/// Returns the local model service for the active application context.
fn local_model_service(application: &OperitApplication) -> Result<LocalModelService, String> {
    LocalModelService::getInstance(&application.hostManager)
}

/// Returns the runtime root directory from the active storage host.
fn runtime_root_dir(application: &OperitApplication) -> Result<PathBuf, String> {
    application.hostManager.vfs()?;
    Ok(PathBuf::from("/operitapp/data"))
}

/// Maps a runtime-layout path into a native path below the runtime root.
fn runtime_layout_path(runtime_root: &Path, layout_path: &str) -> Result<PathBuf, String> {
    let relative = layout_path
        .trim()
        .strip_prefix(RUNTIME_ROOT_PATH_PREFIX)
        .ok_or_else(|| format!("invalid runtime layout path: {layout_path}"))?;
    operit_vfs::VfsPath::joinVfsPath(&runtime_root.to_string_lossy(), relative).map(PathBuf::from)
}

/// Returns one catalog status matching an exact model id and version.
async fn find_catalog_status(
    application: &OperitApplication,
    model_id: &str,
    version: &str,
) -> Result<LocalModelCatalogStatus, String> {
    local_model_service(application)?
        .getCatalogStatus()
        .await?
        .into_iter()
        .find(|status| status.manifest.id == model_id && status.manifest.version == version)
        .ok_or_else(|| format!("local model catalog entry not found: {model_id}@{version}"))
}

/// Prints the current preferred download source.
fn print_preferred_source(
    application: &OperitApplication,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let source = local_model_service(application)?.getPreferredSource()?;
    let label = local_model_source_kind_name(&source);
    output.push_stdout_line(format!("Preferred local model source: {label}"));
    output.setJsonStdout(json!({ "preferredSource": label }));
    Ok(())
}

/// Sets the preferred download source from CLI input.
async fn set_preferred_source(
    application: &OperitApplication,
    raw_source: &str,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let source = parse_local_model_source_kind(raw_source)?;
    local_model_service(application)?.setPreferredSource(source).await?;
    let label = local_model_source_kind_name(&source);
    output.push_stdout_line(format!("Preferred local model source updated: {label}"));
    output.setJsonStdout(json!({ "preferredSource": label }));
    Ok(())
}

/// Searches Hugging Face or ModelScope repositories from the CLI.
async fn search_hub_models(
    application: &OperitApplication,
    query: &str,
    raw_source: Option<&str>,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let source = match raw_source {
        Some(raw) => Some(parse_local_model_source_kind(raw)?),
        None => None,
    };
    let results = local_model_service(application)?.searchHubModels(query.to_string(), source).await?;
    output.push_stdout_line(format!("Hub models found: {}", results.len()));
    for item in &results {
        output.push_stdout_line(format!(
            "- {} | source: {} | downloads: {} | likes: {} | {}",
            item.repository,
            local_model_source_kind_name(&item.sourceKind),
            item.downloads,
            item.likes,
            item.description
        ));
    }
    output.setJsonStdout(serde_json::to_value(&results).map_err(|error| error.to_string())?);
    Ok(())
}

/// Inspects a remote Hub repository and imports it into the local catalog.
async fn import_hub_model(
    application: &OperitApplication,
    repository: &str,
    revision: Option<&str>,
    raw_source: Option<&str>,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let source = match raw_source {
        Some(raw) => Some(parse_local_model_source_kind(raw)?),
        None => None,
    };
    let status = local_model_service(application)?.importModelFromHub(
        repository.to_string(),
        revision.map(str::to_string),
        source,
    ).await?;
    output.push_stdout_line("Imported local model into catalog");
    print_catalog_row(&status, output);
    output.setJsonStdout(serde_json::to_value(&status).map_err(|error| error.to_string())?);
    Ok(())
}

/// Removes one custom imported model from the local catalog.
async fn remove_custom_model(
    application: &OperitApplication,
    model_id: &str,
    version: &str,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    local_model_service(application)?
        .removeCustomModel(model_id.to_string(), version.to_string()).await?;
    output.push_stdout_line(format!("Removed custom model: {model_id}@{version}"));
    output.setJsonStdout(json!({
        "removed": true,
        "modelId": model_id,
        "version": version
    }));
    Ok(())
}

/// Parses a CLI source kind argument into a typed enum.
fn parse_local_model_source_kind(raw: &str) -> Result<LocalModelSourceKind, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "huggingface" | "hf" => Ok(LocalModelSourceKind::HuggingFace),
        "modelscope" | "ms" => Ok(LocalModelSourceKind::ModelScope),
        "hf-mirror" | "hfmirror" | "mirror" => Ok(LocalModelSourceKind::HfMirror),
        other => Err(format!(
            "unsupported local model source '{other}' (expected: huggingface, modelscope, hf-mirror)"
        )),
    }
}

/// Returns the stable display name for a local model source kind.
fn local_model_source_kind_name(kind: &LocalModelSourceKind) -> &'static str {
    match kind {
        LocalModelSourceKind::HuggingFace => "HuggingFace",
        LocalModelSourceKind::ModelScope => "ModelScope",
        LocalModelSourceKind::HfMirror => "HfMirror",
        LocalModelSourceKind::DirectHttp => "DirectHttp",
    }
}

/// Prints one built-in model status as a readable row.
fn print_catalog_row(status: &LocalModelCatalogStatus, output: &mut CoreCommandOutput) {
    let manifest = &status.manifest;
    let engine = catalog_engine_label(status);
    let sources = manifest
        .sources
        .iter()
        .map(|s| local_model_source_kind_name(&s.kind))
        .collect::<Vec<_>>()
        .join(",");
    output.push_stdout_line(format!(
        "- {}@{} | {} | {} bytes | license: {} | sources: {} | engine: {} | compatible: {} | model installed: {} | engine installed: {}",
        manifest.id,
        manifest.version,
        local_model_kind_name(&manifest.kind),
        manifest.declaredByteSize(),
        manifest.license,
        sources,
        engine,
        status.platformCompatible,
        status.installedModel.is_some(),
        status.installedEngine.is_some()
    ));
}

/// Prints one installed model as a readable row.
fn print_installed_model_row(model: &InstalledLocalModel, output: &mut CoreCommandOutput) {
    output.push_stdout_line(format!(
        "- model {}@{} | {} | {} bytes | installed: {} | verified: {} | {}",
        model.manifest.id,
        model.manifest.version,
        local_model_kind_name(&model.manifest.kind),
        model.manifest.declaredByteSize(),
        model.installedAtMs,
        optional_timestamp(model.verifiedAtMs),
        model.storagePath
    ));
}

/// Prints one installed engine as a readable row.
fn print_installed_engine_row(engine: &InstalledLocalEngine, output: &mut CoreCommandOutput) {
    output.push_stdout_line(format!(
        "- engine {}@{} | {} | {} bytes | installed: {} | verified: {} | {}",
        engine.manifest.id,
        engine.manifest.version,
        engine.artifact.target.storageSegment(),
        engine.artifact.byteSize,
        engine.installedAtMs,
        optional_timestamp(engine.verifiedAtMs),
        engine.storagePath
    ));
}

/// Prints one installation operation as a readable row.
fn print_install_status_row(
    status: &operit_runtime::services::LocalModelService::LocalModelInstallStatus,
    output: &mut CoreCommandOutput,
) {
    output.push_stdout_line(format!(
        "- {} | phase: {:?} | {}/{} bytes | file: {} | error: {}",
        status.operationId,
        status.phase,
        status.downloadedBytes,
        status.totalBytes,
        optional_text(status.currentFile.as_deref()),
        optional_text(status.error.as_deref())
    ));
}

/// Formats a catalog engine requirement for readable command output.
fn catalog_engine_label(status: &LocalModelCatalogStatus) -> String {
    match status.manifest.engineRequirement.as_ref() {
        Some(requirement) => format!("{}@{}", requirement.engineId, requirement.version),
        None => "none declared".to_string(),
    }
}

/// Formats an optional verification timestamp for CLI output.
fn optional_timestamp(value: Option<i64>) -> String {
    match value {
        Some(timestamp) => timestamp.to_string(),
        None => "not-verified".to_string(),
    }
}

/// Formats optional text for readable command output.
fn optional_text(value: Option<&str>) -> &str {
    match value {
        Some(text) => text,
        None => "-",
    }
}

/// Returns the stable display name for a local model kind.
fn local_model_kind_name(kind: &LocalModelKind) -> &'static str {
    match kind {
        LocalModelKind::SpeechToText => "SpeechToText",
        LocalModelKind::TextToSpeech => "TextToSpeech",
        LocalModelKind::Chat => "Chat",
        LocalModelKind::Embedding => "Embedding",
        LocalModelKind::Redaction => "Redaction",
    }
}

/// Prints local model repository command usage.
fn print_local_models_usage(output: &mut CoreCommandOutput) {
    let lines = [
        "operit2 local-models paths",
        "operit2 local-models catalog",
        "operit2 local-models show <model-id> <version>",
        "operit2 local-models installed",
        "operit2 local-models installed-show <model-id> <version>",
        "operit2 local-models install <model-id> <version>",
        "operit2 local-models install-statuses",
        "operit2 local-models install-status <model-id> <version>",
        "operit2 local-models install-cancel <model-id> <version>",
        "operit2 local-models verify <model-id> <version>",
        "operit2 local-models delete <model-id> <version>",
        "operit2 local-models engine-delete <engine-id> <version>",
        "operit2 local-models source-get",
        "operit2 local-models source-set <huggingface|modelscope|hf-mirror>",
        "operit2 local-models hub-search <query> [huggingface|modelscope|hf-mirror]",
        "operit2 local-models hub-import <owner/repo-or-url> [revision] [huggingface|modelscope|hf-mirror]",
        "operit2 local-models custom-remove <model-id> <version>",
        "operit2 local-models file-engines",
        "operit2 local-models test <model-id> <version> <prompt> <runtime-settings-json|@vfs-file>",
        "operit2 local-models unload",
        "operit2 local-models file-import <LlamaCpp|Mnn> <display-name> <vfs-file> [vfs-files...]",
    ];
    for line in lines {
        output.push_stdout_line(line);
    }
    output.setJsonStdout(json!({ "usage": lines }));
}

/// Converts a serialization failure into the command's existing string error channel.
fn error_string(error: serde_json::Error) -> String {
    error.to_string()
}

/// Streams selected VFS files with bounded reads into the existing transactional model importer.
async fn import_files(
    application: &OperitApplication,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    use operit_runtime::services::LocalModelService::LocalModelImportFile;
    use operit_util::stream::ReverseStream::ReverseStream;
    let engine = serde_json::from_value(json!(args[0])).map_err(error_string)?;
    let service = local_model_service(application)?;
    let filesystem = application.hostManager.vfs()?;
    let mut selected = Vec::new();
    let mut files = Vec::new();
    for input in &args[2..] {
        let path = crate::commands::util::command_file_path(&application.hostManager, input)?;
        let info = filesystem.fileInfo(&path)?;
        if !info.exists || info.fileType != "file" || info.size <= 0 {
            return Err(format!("Model import requires a nonempty file: {input}"));
        }
        let name = path
            .rsplit('/')
            .next()
            .ok_or("Model file has no name")?
            .to_string();
        files.push(LocalModelImportFile {
            name,
            byteLength: info.size as u64,
        });
        selected.push((path, info.size as u64));
    }
    let (mut sender, stream) = ReverseStream::channel();
    let producer = async move {
        let result = async {
            for (path, size) in selected {
                let mut offset = 0;
                while offset < size {
                    let bytes = filesystem
                        .readFileBytesRange(
                            &path,
                            offset,
                            ((size - offset).min(1024 * 1024)) as usize,
                        )
                        .map_err(ImportInputError::File)?;
                    if bytes.is_empty() {
                        return Err(ImportInputError::File(format!(
                            "Model file changed or ended during import: {path}"
                        )));
                    }
                    offset += bytes.len() as u64;
                    sender
                        .send(bytes)
                        .await
                        .map_err(ImportInputError::ConsumerClosed)?;
                }
                if filesystem
                    .fileInfo(&path)
                    .map_err(ImportInputError::File)?
                    .size
                    != size as i64
                {
                    return Err(ImportInputError::File(format!(
                        "Model file size changed during import: {path}"
                    )));
                }
            }
            sender
                .send(Vec::new())
                .await
                .map_err(ImportInputError::ConsumerClosed)?;
            Ok(())
        }
        .await;
        sender.close();
        result
    };
    // Complete the receiver even after a read failure so its transaction can remove staged files.
    let (produced, imported) = tokio::join!(
        producer,
        service
            .importModelFromFiles(engine, args[1].clone(), files, stream)
    );
    let transport_error = match produced {
        Err(ImportInputError::File(error)) => return Err(error),
        Err(ImportInputError::ConsumerClosed(error)) => Some(error),
        Ok(()) => None,
    };
    imported?;
    if let Some(error) = transport_error {
        return Err(error);
    }
    output.push_stdout_line(format!("Imported local model: {}", args[1]));
    output.setJsonStdout(
        json!({"imported": true, "displayName": args[1], "registry": service.getRegistry()?}),
    );
    Ok(())
}

/// Preserves source read failures and the importer's original rejection separately.
enum ImportInputError {
    File(String),
    ConsumerClosed(String),
}
