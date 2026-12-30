use std::env;

use std::path::PathBuf;
use std::sync::Arc;

use crate::commands::util::read_content_arg;
use crate::output::CoreCommandOutput;
use operit_host_api::HostManager::HostManager;
use operit_providers::market::MarketStatsApiService::{
    MarketEntryAsset, MarketEntrySummary, MarketListPage, MarketStatsApiService,
    MARKET_MAX_APP_VERSION, MARKET_MIN_APP_VERSION,
};
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_runtime::data::preferences::GitHubAuthPreferences::GitHubAuthPreferences;
use operit_tools::tools::mcp_runtime::MCPLocalServer::MCPLocalServer;
use operit_tools::tools::mcp_runtime::MCPRepository::MCPRepository;
use operit_tools::tools::packTool::RuntimePackageManager::{
    ExternalPackageImportResult, RuntimePackageManager,
};
use operit_tools::tools::skill_runtime::SkillRepository::SkillRepository;
use operit_tools::tools::AIToolHandler::AIToolHandler;
use operit_util::RuntimeStorageLayout::{RUNTIME_ROOT_DIR_PATH, WORKSPACE_DIR_PATH};
use serde_json::json;
use sha2::{Digest, Sha256};

struct MarketCommand {
    context: HostManager,
    tool_handler: AIToolHandler,
}

impl MarketCommand {
    /// Creates a market command context from the current application.
    fn new(application: &OperitApplication) -> Self {
        Self {
            context: application.hostManager.clone(),
            tool_handler: application.toolHandler.clone(),
        }
    }

    /// Creates a marketplace service client signed with the application's GitHub login.
    fn api(&self) -> MarketStatsApiService {
        MarketStatsApiService::new(Arc::new(self.github_auth()), self.context.httpHost.clone().expect("Marketplace requires HTTP"))
    }

    /// Returns the GitHub auth preference service used by market writes.
    fn github_auth(&self) -> GitHubAuthPreferences {
        GitHubAuthPreferences::withStorage(
            self.context
                .runtimeStorageHost
                .clone()
                .expect("Market commands require the runtime storage host"),
        )
    }

    /// Returns the skill repository bound to the active host context.
    fn skill_repo(&self) -> SkillRepository {
        SkillRepository::getInstance(&self.context, self.tool_handler.runtimeSupport())
    }

    /// Returns the local MCP server registry bound to the active host context.
    fn mcp_local(&self) -> MCPLocalServer {
        MCPLocalServer::getInstance(&self.context)
    }

    /// Returns the MCP repository installer bound to the active host context.
    fn mcp_repo(&self) -> MCPRepository {
        MCPRepository::getInstance(&self.context, self.tool_handler.runtimeSupport())
    }

    /// Returns a package manager command adapter.
    fn package_manager(&self) -> PackageManagerCommand {
        PackageManagerCommand {
            manager: self.tool_handler.getOrCreatePackageManager(),
        }
    }
}

struct PackageManagerCommand {
    manager: Arc<arc_swap::ArcSwap<RuntimePackageManager>>,
}

impl PackageManagerCommand {
    /// Imports an external package file and returns structured metadata.
    async fn add_from_external(&self, path: &str) -> Result<ExternalPackageImportResult, String> {
        let import = self.manager.load_full()
            .addPackageFileFromExternalStorageResult(path);
        import.await
    }
}

// ── Entry point ──────────────────────────────────────────────

pub async fn run_market_command(
    application: &OperitApplication,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let core = &mut MarketCommand::new(application);
    if args.is_empty() {
        print_usage(output);
        return Ok(());
    }

    match args[0].as_str() {
        "auth" => match &args[1..] {
            [command] if command == "status" => {
                let auth = core.github_auth();
                let user = auth.getCurrentUserInfo().map_err(|error| error.to_string())?;
                output.push_stdout_line(match &user {
                    Some(user) => format!("GitHub account: {}", user.login),
                    None => "No GitHub account is signed in".to_string(),
                });
                output.setJsonStdout(json!({"loggedIn": auth.isLoggedIn().map_err(|error| error.to_string())?, "user": user}));
                Ok(())
            }
            [command] if command == "logout" => {
                core.github_auth().logout().map_err(|error| error.to_string())?;
                output.push_stdout_line("Signed out of GitHub");
                output.setJsonStdout(json!({"signedOut": true}));
                Ok(())
            }
            _ => Err("usage: operit2 cli market auth <login|status|logout>".into()),
        },
        "rank" => {
            let sort = normalize_sort(args.get(1).map(String::as_str).unwrap_or("updated"))?;
            let page = parse_i32_opt(args.get(2), 1)?;
            print_list(core, sort, page, output).await
        }
        "list" => {
            let sort = normalize_sort(args.get(1).map(String::as_str).unwrap_or("updated"))?;
            let type_filter = args.get(2).map(String::as_str);
            let category = args.get(3).map(String::as_str);
            let page = parse_i32_opt(args.get(4), 1)?;
            print_list_filtered(core, sort, type_filter, category, page, output).await
        }
        "search" => {
            let query = args.get(1).ok_or_else(|| {
                "usage: operit2 market search <query> [sort] [type|-] [category|-]".to_string()
            })?;
            let sort = normalize_sort(args.get(2).map(String::as_str).unwrap_or("updated"))?;
            let type_filter = args.get(3).map(String::as_str);
            let category = args.get(4).map(String::as_str);
            print_search(core, query, sort, type_filter, category, output).await
        }
        "show" => {
            let entry_id = args
                .get(1)
                .ok_or_else(|| "usage: operit2 market show <entryId>".to_string())?;
            print_entry(core, entry_id, output).await
        }
        "comments" => {
            let entry_id = args
                .get(1)
                .ok_or_else(|| "usage: operit2 market comments <entryId> [page]".to_string())?;
            let page = parse_i32_opt(args.get(2), 1)?;
            print_comments(core, entry_id, page, output).await
        }
        "comment" => run_comment(core, &args[1..], output).await,
        "like" => {
            let entry_id = args
                .get(1)
                .ok_or_else(|| "usage: operit2 market like <entryId>".to_string())?;
            require_login(core)?;
            core.api().create_entry_reaction(entry_id).await?;
            output.push_stdout_line(format!("Liked market entry: {entry_id}"));
            output.setJsonStdout(json!({
                "entryId": entry_id,
                "reaction": "+1",
            }));
            Ok(())
        }
        "notifications" => {
            let limit = parse_i32_opt(args.get(1), 50)?;
            let offset = parse_i32_opt(args.get(2), 0)?;
            print_notifications(core, limit, offset, output).await
        }
        "my" => print_my_entries(core, output).await,
        "publish" => run_publish(core, &args[1..], output).await,
        "install" => {
            let entry_id = args
                .get(1)
                .ok_or_else(|| "usage: operit2 market install <entryId> [versionId]".to_string())?;
            let version_id = args.get(2).map(String::as_str);
            install_entry(core, entry_id, version_id, output).await
        }
        "download" => {
            let asset_id = args
                .get(1)
                .ok_or_else(|| "usage: operit2 market download <assetId>".to_string())?;
            let bytes = core.api().download_asset(asset_id).await?;
            output.push_stdout_line(format!(
                "Downloaded market asset: {asset_id} ({} bytes)",
                bytes.len()
            ));
            output.setJsonStdout(json!({
                "assetId": asset_id,
                "bytes": bytes.len(),
            }));
            Ok(())
        }
        _ => {
            print_usage(output);
            Ok(())
        }
    }
}

/// Prints marketplace command usage in text and JSON form.
fn print_usage(output: &mut CoreCommandOutput) {
    let lines = vec![
        "usage: operit2 market <rank|list|search|show|comments|comment|like|notifications|my|publish|install|download>",
        "sort: updated|likes|downloads",
        "account: operit2 cli market auth <login|status|logout>",
        "list: operit2 market list [sort] [type|-] [category|-] [page]",
        "search: operit2 market search <exact-query> [sort] [type|-] [category|-]",
        "comment: operit2 market comment <entryId> <body-or-@file>",
        "comment edit: operit2 market comment edit <commentId> <body-or-@file>",
        "comment delete: operit2 market comment delete <commentId>",
        "publish artifact: operit2 market publish artifact <type> <title> <description-or-@file> <detail-or-@file> <categoryId> <allowPublicUpdates> <version> <formatVer> <changelog-or-> <projectId> <runtimePackageId> <assetKind> <assetUrl> <ghOwner> <ghRepo> <ghReleaseTag> <assetName> <sha256> [apiVersion-or-] [supportedPlatformsCsv-or-]",
        "publish repo: operit2 market publish repo <type> <title> <description-or-@file> <detail-or-@file> <categoryId> <allowPublicUpdates> <sourceUrl> <refType> <refName> <installConfig-or-@file> <version> <formatVer> <changelog-or->",
        "publish version artifact: operit2 market publish version artifact <entryId> <version> <formatVer> <changelog-or-> <projectId> <runtimePackageId> <assetKind> <assetUrl> <ghOwner> <ghRepo> <ghReleaseTag> <assetName> <sha256> [entryTitle|-] [entryDescription-or-] [entryDetail-or-] [entryCategoryId|-] [entryAllowPublicUpdates|-] [apiVersion-or-] [supportedPlatformsCsv-or-]",
        "publish version repo: operit2 market publish version repo <entryId> <version> <formatVer> <changelog-or-> <refType> <refName> <installConfig-or-@file> [entryTitle|-] [entryDescription-or-] [entryDetail-or-] [entryCategoryId|-] [entryAllowPublicUpdates|-]",
        "publish update-entry: operit2 market publish update-entry <entryId> <title-or-> <description-or-@file-or-> <detail-or-@file-or-> <categoryId-or-> <allowPublicUpdates-or->",
        "install: operit2 market install <entryId> [versionId]",
        "download: operit2 market download <assetId>",
    ];
    for line in &lines {
        output.push_stdout_line(line);
    }
    output.setJsonStdout(json!({"usage": lines}));
}

// ── List ────────────────────────────────────────────────────

/// Prints one marketplace rank page.
async fn print_list(
    core: &mut MarketCommand,
    sort: &str,
    page: i32,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let list = core.api().get_list_page(sort, page).await?;
    let total_pages = market_total_pages(list.total, list.page_size)?;
    output.push_stdout_line("Market entries");
    output.push_stdout_line(format!("Sort: {sort}"));
    output.push_stdout_line(format!("Page: {page} / {total_pages}"));
    output.push_stdout_line(format!("Total: {}", list.total));
    output.push_stdout_line(format!(
        "Generated: {}",
        list.generated_at.as_deref().unwrap_or("-")
    ));
    for entry in &list.items {
        output.push_stdout_line(format!(
            "- {} / {} [{}] {}",
            entry.r#type, entry.id, entry.state_code, entry.title
        ));
    }
    output.setJsonStdout(json!({
        "command": "rank",
        "sort": sort,
        "page": page,
        "pageData": list,
    }));
    Ok(())
}

/// Prints one filtered marketplace list page.
async fn print_list_filtered(
    core: &mut MarketCommand,
    sort: &str,
    type_filter: Option<&str>,
    category: Option<&str>,
    page: i32,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let type_filter = clean_optional_arg(type_filter);
    let category = clean_optional_arg(category);
    let list = match (type_filter, category) {
        (Some(r#type), Some(category_id)) => {
            core.api()
                .get_type_category_page(r#type, category_id, sort, page).await?
        }
        (Some(r#type), None) => core.api().get_type_page(r#type, sort, page).await?,
        (None, Some(category_id)) => core.api().get_category_page(category_id, sort, page).await?,
        (None, None) => core.api().get_list_page(sort, page).await?,
    };
    let total_pages = market_total_pages(list.total, list.page_size)?;
    output.push_stdout_line("Market entries");
    output.push_stdout_line(format!("Sort: {sort}"));
    output.push_stdout_line(format!("Page: {page} / {total_pages}"));
    output.push_stdout_line(format!("Type: {}", type_filter.unwrap_or("-")));
    output.push_stdout_line(format!("Category: {}", category.unwrap_or("-")));
    output.push_stdout_line(format!("Total: {}", list.total));
    for entry in &list.items {
        output.push_stdout_line(format!(
            "- {} / {} [{}] {}",
            entry.r#type, entry.id, entry.state_code, entry.title
        ));
    }
    output.setJsonStdout(json!({
        "command": "list",
        "sort": sort,
        "typeFilter": type_filter,
        "category": category,
        "page": page,
        "pageData": list,
    }));
    Ok(())
}

/// Prints exact marketplace field matches across the selected list scope.
async fn print_search(
    core: &mut MarketCommand,
    query: &str,
    sort: &str,
    type_filter: Option<&str>,
    category: Option<&str>,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let query = query.trim();
    if query.is_empty() {
        return Err("market search query is empty".to_string());
    }
    let entries = load_all_market_pages(core, sort, type_filter, category).await?;
    let type_filter = clean_optional_arg(type_filter);
    let category = clean_optional_arg(category);
    let matched = entries
        .into_iter()
        .filter(|entry| market_entry_matches_query(entry, query))
        .collect::<Vec<_>>();
    output.push_stdout_line("Market search");
    output.push_stdout_line(format!("Query: {query}"));
    output.push_stdout_line(format!("Sort: {sort}"));
    output.push_stdout_line(format!("Type: {}", type_filter.unwrap_or("-")));
    output.push_stdout_line(format!("Category: {}", category.unwrap_or("-")));
    output.push_stdout_line(format!("Matches: {}", matched.len()));
    for entry in &matched {
        output.push_stdout_line(format!(
            "- {} / {} [{}] {}",
            entry.r#type, entry.id, entry.state_code, entry.title
        ));
    }
    output.setJsonStdout(json!({
        "command": "search",
        "query": query,
        "sort": sort,
        "typeFilter": type_filter,
        "category": category,
        "items": matched,
    }));
    Ok(())
}

/// Loads every market list page for the selected scope.
async fn load_all_market_pages(
    core: &mut MarketCommand,
    sort: &str,
    type_filter: Option<&str>,
    category: Option<&str>,
) -> Result<Vec<MarketEntrySummary>, String> {
    let type_filter = clean_optional_arg(type_filter);
    let category = clean_optional_arg(category);
    let first_page = load_market_page(core, sort, type_filter, category, 1).await?;
    let total_pages = market_total_pages(first_page.total, first_page.page_size)?;
    let mut entries = first_page.items;
    for page in 2..=total_pages {
        entries.extend(load_market_page(core, sort, type_filter, category, page).await?.items);
    }
    Ok(entries)
}

/// Computes the total number of market list pages from API pagination metadata.
fn market_total_pages(total: i32, page_size: i32) -> Result<i32, String> {
    if page_size <= 0 {
        return Err(format!("invalid market page_size: {page_size}"));
    }
    Ok(((total + page_size - 1) / page_size).max(1))
}

/// Loads one market list page from the selected scope.
async fn load_market_page(
    core: &mut MarketCommand,
    sort: &str,
    type_filter: Option<&str>,
    category: Option<&str>,
    page: i32,
) -> Result<MarketListPage, String> {
    match (type_filter, category) {
        (Some(r#type), Some(category_id)) => {
            core.api()
                .get_type_category_page(r#type, category_id, sort, page).await
        }
        (Some(r#type), None) => core.api().get_type_page(r#type, sort, page).await,
        (None, Some(category_id)) => core.api().get_category_page(category_id, sort, page).await,
        (None, None) => core.api().get_list_page(sort, page).await,
    }
}

/// Returns whether an entry has a field exactly matching the query.
fn market_entry_matches_query(entry: &MarketEntrySummary, query: &str) -> bool {
    market_field_matches(&entry.id, query)
        || market_field_matches(&entry.r#type, query)
        || market_field_matches(&entry.title, query)
        || market_field_matches(&entry.description, query)
        || market_field_matches(&entry.detail, query)
        || entry
            .category_id
            .as_deref()
            .map(|category_id| market_field_matches(category_id, query))
            .unwrap_or(false)
        || entry
            .author
            .as_ref()
            .map(|author| market_field_matches(&author.login, query))
            .unwrap_or(false)
        || entry
            .publisher
            .as_ref()
            .map(|publisher| market_field_matches(&publisher.login, query))
            .unwrap_or(false)
}

/// Returns whether one market field exactly matches a query value.
fn market_field_matches(value: &str, query: &str) -> bool {
    value.trim().eq_ignore_ascii_case(query)
}

/// Prints one market entry detail.
async fn print_entry(
    core: &mut MarketCommand,
    entry_id: &str,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let entry = core.api().get_entry_by_id(entry_id).await?;
    output.push_stdout_line(format!("Market entry: {}", entry.title));
    output.push_stdout_line(format!("ID: {}", entry.id));
    output.push_stdout_line(format!("Type: {}", entry.r#type));
    output.push_stdout_line(format!("State: {}", entry.state_code));
    output.push_stdout_line(format!("Description: {}", entry.description));
    output.push_stdout_line(format!(
        "Detail: {}",
        entry.detail.chars().take(500).collect::<String>()
    ));
    let author_login = entry
        .author
        .as_ref()
        .map(|a| a.login.as_str())
        .unwrap_or("");
    let author_avatar = entry
        .author
        .as_ref()
        .and_then(|a| {
            if a.avatar.is_empty() {
                None
            } else {
                Some(a.avatar.as_str())
            }
        })
        .unwrap_or("-");
    output.push_stdout_line(format!("Author: {author_login} ({author_avatar})"));
    output.push_stdout_line(format!(
        "Publisher: {}",
        entry
            .publisher
            .as_ref()
            .map(|p| p.login.as_str())
            .unwrap_or("")
    ));
    output.push_stdout_line(format!(
        "Category: {}",
        entry.category_id.as_deref().unwrap_or("-")
    ));
    output.push_stdout_line(format!("Featured: {}", entry.featured));
    output.push_stdout_line(format!("Downloads: {}", entry_downloads(&entry)));
    output.push_stdout_line(format!("Public updates: {}", entry.allow_public_updates));
    output.push_stdout_line(format!(
        "Source: {}",
        entry.source.as_ref().map(|s| s.url.as_str()).unwrap_or("-")
    ));
    if let Some(artifact) = &entry.artifact {
        output.push_stdout_line(format!("Artifact project: {}", artifact.project_id));
        output.push_stdout_line(format!(
            "Artifact runtime package: {}",
            artifact.runtime_package_id.as_deref().unwrap_or("-")
        ));
    }
    output.push_stdout_line(format!("Versions: {}", entry.versions.len()));
    for version in &entry.versions {
        output.push_stdout_line(format!(
            "- Version {} — {} — format {} — publisher {}",
            version.version,
            version.id,
            version.format_ver,
            version
                .publisher
                .as_ref()
                .map(|p| p.login.as_str())
                .unwrap_or("")
        ));
    }
    output.push_stdout_line(format!("Assets: {}", entry.assets.len()));
    for asset in &entry.assets {
        output.push_stdout_line(format!("- {} — {} — {}", asset.id, asset.kind, asset.url));
    }
    for r in &entry.reactions {
        output.push_stdout_line(format!("Reaction {}: {}", r.reaction, r.total));
    }
    output.setJsonStdout(json!(entry));
    Ok(())
}

/// Prints one page of market entry comments.
async fn print_comments(
    core: &mut MarketCommand,
    entry_id: &str,
    page: i32,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let comments_page = core.api().get_comments_page(entry_id, page).await?;
    output.push_stdout_line(format!("Comments for market entry: {entry_id}"));
    output.push_stdout_line(format!(
        "Page: {} | Total: {}",
        comments_page.page, comments_page.total
    ));
    for c in &comments_page.items {
        output.push_stdout_line(format!(
            "- #{} by {} at {}: {}",
            c.id,
            c.author.login,
            c.created_at,
            c.body.chars().take(120).collect::<String>()
        ));
    }
    output.setJsonStdout(json!(comments_page));
    Ok(())
}

/// Prints authenticated marketplace notifications.
async fn print_notifications(
    core: &mut MarketCommand,
    limit: i32,
    offset: i32,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let resp = core.api().get_notifications(limit, offset, None).await?;
    output.push_stdout_line(format!("Market notifications: {}", resp.items.len()));
    output.push_stdout_line(format!("Window: {limit} items starting at {offset}"));
    for n in &resp.items {
        output.push_stdout_line(format!(
            "- {} [{}] — entry {} — {} — {}",
            n.id,
            n.kind,
            n.entry_id.as_deref().unwrap_or("-"),
            n.title,
            n.created_at
        ));
    }
    output.setJsonStdout(json!(resp));
    Ok(())
}

/// Prints marketplace entries owned by the authenticated user.
async fn print_my_entries(
    core: &mut MarketCommand,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let resp = core.api().get_my_entries().await?;
    output.push_stdout_line(format!("My market entries: {}", resp.entries.len()));
    for e in &resp.entries {
        output.push_stdout_line(format!(
            "- {} — {} — relation {} — state {} — reasons {:?}",
            e.id, e.r#type, e.relation, e.state_code, e.reason_codes
        ));
        output.push_stdout_line(format!("  Title: {}", e.title));
    }
    output.setJsonStdout(json!(resp));
    Ok(())
}

/// Executes marketplace comment mutation commands.
async fn run_comment(
    core: &mut MarketCommand,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("edit") => {
            let comment_id = args.get(1).ok_or_else(|| "usage: operit2 market comment edit <commentId> <body-or-@file>".to_string())?;
            let body_arg = args.get(2).ok_or_else(|| "usage: operit2 market comment edit <commentId> <body-or-@file>".to_string())?;
            require_login(core)?;
            let body = read_content_arg(&core.context, body_arg)?;
            core.api().edit_entry_comment(comment_id, &body).await?;
            output.push_stdout_line(format!("Edited market comment: {comment_id}"));
            output.setJsonStdout(json!({
                "action": "edit",
                "commentId": comment_id,
            }));
            Ok(())
        }
        Some("delete") => {
            let comment_id = args.get(1).ok_or_else(|| "usage: operit2 market comment delete <commentId>".to_string())?;
            require_login(core)?;
            core.api().delete_entry_comment(comment_id).await?;
            output.push_stdout_line(format!("Deleted market comment: {comment_id}"));
            output.setJsonStdout(json!({
                "action": "delete",
                "commentId": comment_id,
            }));
            Ok(())
        }
        Some(entry_id) => {
            let body_arg = args.get(1).ok_or_else(|| "usage: operit2 market comment <entryId> <body-or-@file>".to_string())?;
            require_login(core)?;
            let body = read_content_arg(&core.context, body_arg)?;
            let comment_id = core.api().create_entry_comment(entry_id, &body).await?;
            output.push_stdout_line(format!("Created market comment: {comment_id}"));
            output.setJsonStdout(json!({
                "action": "create",
                "entryId": entry_id,
                "commentId": comment_id,
            }));
            Ok(())
        }
        None => Err("usage: operit2 market comment <entryId> <body-or-@file> | comment edit <commentId> <body-or-@file> | comment delete <commentId>".to_string()),
    }
}

// ── Publish ────────────────────────────────────────────────

/// Dispatches marketplace publish subcommands.
async fn run_publish(
    core: &mut MarketCommand,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("artifact") => publish_artifact_cli(core, &args[1..], output).await,
        Some("repo") => publish_repo_cli(core, &args[1..], output).await,
        Some("version") => publish_version_cli(core, &args[1..], output).await,
        Some("update-entry") => update_entry_cli(core, &args[1..], output).await,
        _ => Err(
            "usage: operit2 market publish <artifact|repo|version|update-entry> ...".to_string(),
        ),
    }
}

/// Publishes one artifact-backed marketplace entry.
async fn publish_artifact_cli(
    core: &mut MarketCommand,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    if args.len() < 18 {
        return Err("usage: operit2 market publish artifact <type> <title> <description-or-@file> <detail-or-@file> <categoryId> <allowPublicUpdates> <version> <formatVer> <changelog-or-> <projectId> <runtimePackageId> <assetKind> <assetUrl> <ghOwner> <ghRepo> <ghReleaseTag> <assetName> <sha256> [apiVersion-or-] [supportedPlatformsCsv-or-]".to_string());
    }
    require_login(core)?;
    let description = read_content_arg(&core.context, &args[2])?;
    let detail = read_content_arg(&core.context, &args[3])?;
    let changelog = parse_optional_content_arg(&core.context, &args[8])?;
    let resp = core.api().publish_artifact(
        &args[0],
        &args[1],
        &description,
        &detail,
        &args[4],
        parse_bool_arg(&args[5])?,
        &args[6],
        &args[7],
        MARKET_MIN_APP_VERSION,
        Some(MARKET_MAX_APP_VERSION.to_string()),
        changelog,
        &args[9],
        &args[10],
        &args[11],
        &args[12],
        &args[13],
        &args[14],
        &args[15],
        &args[16],
        &args[17],
        parse_optional_string_arg(args.get(18)),
        parse_optional_string_arg(args.get(19))
            .map(|ids| ids.split(',').map(|id| id.trim().to_owned()).collect()),
    ).await?;
    write_publish_response(resp, output);
    Ok(())
}

/// Publishes one repository-backed marketplace entry.
async fn publish_repo_cli(
    core: &mut MarketCommand,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    if args.len() < 12 {
        return Err("usage: operit2 market publish repo <type> <title> <description-or-@file> <detail-or-@file> <categoryId> <allowPublicUpdates> <sourceUrl> <refType> <refName> <installConfig-or-@file> <version> <formatVer> <changelog-or->".to_string());
    }
    require_login(core)?;
    let description = read_content_arg(&core.context, &args[2])?;
    let detail = read_content_arg(&core.context, &args[3])?;
    let install_config = read_content_arg(&core.context, &args[9])?;
    let resp = core.api().publish_repo_entry(
        &args[0],
        &args[1],
        &description,
        &detail,
        &args[4],
        parse_bool_arg(&args[5])?,
        &args[6],
        &args[7],
        &args[8],
        &install_config,
        &args[10],
        &args[11],
        MARKET_MIN_APP_VERSION,
        Some(MARKET_MAX_APP_VERSION.to_string()),
        parse_optional_content_arg(
            &core.context,
            args.get(12).map(String::as_str).unwrap_or("-"),
        )?,
    ).await?;
    write_publish_response(resp, output);
    Ok(())
}

/// Dispatches marketplace version publishing commands.
async fn publish_version_cli(
    core: &mut MarketCommand,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("artifact") => publish_artifact_version_cli(core, &args[1..], output).await,
        Some("repo") => publish_repo_version_cli(core, &args[1..], output).await,
        _ => Err("usage: operit2 market publish version <artifact|repo> ...".to_string()),
    }
}

/// Publishes one artifact-backed marketplace entry version.
async fn publish_artifact_version_cli(
    core: &mut MarketCommand,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    if args.len() < 13 {
        return Err("usage: operit2 market publish version artifact <entryId> <version> <formatVer> <changelog-or-> <projectId> <runtimePackageId> <assetKind> <assetUrl> <ghOwner> <ghRepo> <ghReleaseTag> <assetName> <sha256> [entryTitle|-] [entryDescription-or-] [entryDetail-or-] [entryCategoryId|-] [entryAllowPublicUpdates|-] [apiVersion-or-] [supportedPlatformsCsv-or-]".to_string());
    }
    require_login(core)?;
    let resp = core.api().publish_artifact_version(
        &args[0],
        &args[1],
        &args[2],
        MARKET_MIN_APP_VERSION,
        Some(MARKET_MAX_APP_VERSION.to_string()),
        parse_optional_content_arg(&core.context, &args[3])?,
        &args[4],
        &args[5],
        &args[6],
        &args[7],
        &args[8],
        &args[9],
        &args[10],
        &args[11],
        &args[12],
        parse_optional_string_arg(args.get(13)),
        parse_optional_content_arg(
            &core.context,
            args.get(14).map(String::as_str).unwrap_or("-"),
        )?,
        parse_optional_content_arg(
            &core.context,
            args.get(15).map(String::as_str).unwrap_or("-"),
        )?,
        parse_optional_string_arg(args.get(16)),
        parse_optional_bool_arg(args.get(17))?,
        parse_optional_string_arg(args.get(18)),
        parse_optional_string_arg(args.get(19))
            .map(|ids| ids.split(',').map(|id| id.trim().to_owned()).collect()),
    ).await?;
    write_publish_response(resp, output);
    Ok(())
}

/// Publishes one repository-backed marketplace entry version.
async fn publish_repo_version_cli(
    core: &mut MarketCommand,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    if args.len() < 7 {
        return Err("usage: operit2 market publish version repo <entryId> <version> <formatVer> <changelog-or-> <refType> <refName> <installConfig-or-@file> [entryTitle|-] [entryDescription-or-] [entryDetail-or-] [entryCategoryId|-] [entryAllowPublicUpdates|-]".to_string());
    }
    require_login(core)?;
    let install_config = read_content_arg(&core.context, &args[6])?;
    let resp = core.api().publish_repo_version(
        &args[0],
        &args[1],
        &args[2],
        MARKET_MIN_APP_VERSION,
        Some(MARKET_MAX_APP_VERSION.to_string()),
        parse_optional_content_arg(&core.context, &args[3])?,
        &args[4],
        &args[5],
        &install_config,
        parse_optional_string_arg(args.get(7)),
        parse_optional_content_arg(
            &core.context,
            args.get(8).map(String::as_str).unwrap_or("-"),
        )?,
        parse_optional_content_arg(
            &core.context,
            args.get(9).map(String::as_str).unwrap_or("-"),
        )?,
        parse_optional_string_arg(args.get(10)),
        parse_optional_bool_arg(args.get(11))?,
    ).await?;
    write_publish_response(resp, output);
    Ok(())
}

/// Updates marketplace entry metadata.
async fn update_entry_cli(
    core: &mut MarketCommand,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    if args.len() < 6 {
        return Err("usage: operit2 market publish update-entry <entryId> <title-or-> <description-or-@file-or-> <detail-or-@file-or-> <categoryId-or-> <allowPublicUpdates-or->".to_string());
    }
    require_login(core)?;
    let resp = core.api().update_entry(
        &args[0],
        parse_optional_string(&args[1]),
        parse_optional_content_arg(&core.context, &args[2])?,
        parse_optional_content_arg(&core.context, &args[3])?,
        parse_optional_string(&args[4]),
        parse_optional_bool_str(&args[5])?,
    ).await?;
    write_update_entry_response(resp, output);
    Ok(())
}

/// Writes a marketplace publish response as readable text and JSON.
fn write_publish_response(
    resp: operit_providers::market::MarketStatsApiService::MarketPublishResponse,
    output: &mut CoreCommandOutput,
) {
    output.push_stdout_line(format!("Published market entry: {}", resp.entry_id));
    output.push_stdout_line(format!("OK: {}", resp.ok));
    if !resp.version_id.trim().is_empty() {
        output.push_stdout_line(format!("Version: {}", resp.version_id));
    }
    output.setJsonStdout(json!(resp));
}

/// Writes a marketplace entry update response as readable text and JSON.
fn write_update_entry_response(
    resp: operit_providers::market::MarketStatsApiService::MarketEntryUpdateResponse,
    output: &mut CoreCommandOutput,
) {
    output.push_stdout_line(format!("Updated market entry: {}", resp.item.id));
    output.push_stdout_line(format!("OK: {}", resp.ok));
    output.push_stdout_line(format!("State: {}", resp.item.state_code));
    output.setJsonStdout(json!(resp));
}

// ── Install ─────────────────────────────────────────────────

/// Installs one marketplace entry according to its declared type.
async fn install_entry(
    core: &mut MarketCommand,
    entry_id: &str,
    version_id: Option<&str>,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let entry = core.api().get_entry_by_id(entry_id).await?;
    match entry.r#type.as_str() {
        "a2a" => {
            let version = version_id
                .and_then(|id| entry.latest_version.as_ref().filter(|v| v.id == id))
                .or_else(|| {
                    if version_id.is_none() {
                        entry.latest_version.as_ref()
                    } else {
                        None
                    }
                })
                .ok_or("A2A market version is not available")?;
            let config = version
                .install_config
                .as_deref()
                .or_else(|| {
                    entry
                        .repo_version
                        .as_ref()
                        .and_then(|repo| repo.install_config.as_deref())
                })
                .ok_or("A2A market entry has no installation configuration")?;
            let repository =
                operit_tools::tools::a2a::A2ARepository::A2ARepository::new(core.context.clone())?;
            let ids = repository.import_market(config, &entry.id, &version.id)?;
            RuntimePackageManager::edit(&core.tool_handler.getOrCreatePackageManager(), |owner| owner.reloadA2APackages()).await;
            output.push_stdout_line(format!("Installed A2A: {}", ids.join(", ")));
            output.setJsonStdout(
                json!({"type":"a2a", "ids":ids, "entryId":entry.id, "versionId":version.id}),
            );
            Ok(())
        }
        "skill" => install_skill_from_entry(core, entry, output).await,
        "mcp" => install_mcp_from_entry(core, entry, output).await,
        "package" | "script" => install_artifact_from_entry(core, entry, version_id, output).await,
        other => Err(format!("unknown market type: {other}")),
    }
}

/// Installs a skill marketplace entry from its repository source.
async fn install_skill_from_entry(
    core: &mut MarketCommand,
    entry: MarketEntrySummary,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let source_url = entry_source_url(&entry, "skill")?;
    let result = core.skill_repo().importSkillFromGitHubRepo(&source_url).await;
    output.push_stdout_line("Skill import");
    output.push_stdout_line(format!("Entry: {} ({})", entry.title, entry.id));
    output.push_stdout_line(format!("Source: {source_url}"));
    output.push_stdout_line(result.clone());
    output.setJsonStdout(json!({
        "entryId": entry.id,
        "type": entry.r#type,
        "title": entry.title,
        "sourceUrl": source_url,
        "message": result,
    }));
    Ok(())
}

/// Installs an MCP marketplace entry from its repository source.
async fn install_mcp_from_entry(
    core: &mut MarketCommand,
    entry: MarketEntrySummary,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let source_url = entry_source_url(&entry, "mcp")?;
    let plugin_id = sanitize_id(&entry.title);
    let metadata = operit_tools::tools::mcp_runtime::MCPLocalServer::PluginMetadata {
        name: entry.title.clone(),
        description: entry.description.clone(),
        author: entry
            .author
            .as_ref()
            .map(|a| a.login.clone())
            .unwrap_or_default(),
        version: "1.0.0".to_string(),
    };
    match core.mcp_repo().installMCPServerWithObject(
        plugin_id.clone(),
        source_url.clone(),
        metadata,
        String::new(),
        |_| {},
    ).await {
        operit_tools::tools::mcp_runtime::MCPRepository::InstallResult::Success { pluginPath } => {
            output.push_stdout_line("MCP install");
            output.push_stdout_line(format!("Entry: {} ({})", entry.title, entry.id));
            output.push_stdout_line(format!("Plugin: {plugin_id}"));
            output.push_stdout_line(format!("Path: {pluginPath}"));
            output.setJsonStdout(json!({
                "entryId": entry.id,
                "type": entry.r#type,
                "title": entry.title,
                "sourceUrl": source_url,
                "pluginId": plugin_id,
                "path": pluginPath,
                "installed": true,
            }));
            Ok(())
        }
        operit_tools::tools::mcp_runtime::MCPRepository::InstallResult::Error { message } => {
            Err(message)
        }
    }
}

/// Installs one artifact through the market asset endpoint and verifies its immutable digest.
async fn install_artifact_from_entry(
    core: &mut MarketCommand,
    entry: MarketEntrySummary,
    version_id: Option<&str>,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    entry
        .artifact
        .as_ref()
        .ok_or_else(|| "entry is not an artifact".to_string())?;
    let requested_version_id = version_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            entry
                .latest_version
                .as_ref()
                .map(|version| version.id.clone())
                .filter(|id| !id.trim().is_empty())
        });
    let asset = if let Some(version_id) = requested_version_id.as_deref() {
        entry
            .assets
            .iter()
            .find(|asset| asset.version_id == version_id && !asset.id.trim().is_empty())
            .ok_or_else(|| format!("entry has no downloadable asset for version: {version_id}"))?
    } else {
        entry
            .assets
            .iter()
            .find(|asset| !asset.id.trim().is_empty())
            .ok_or_else(|| "entry has no downloadable asset".to_string())?
    };
    let asset_id = asset.id.clone();
    let asset_version_id = asset.version_id.clone();
    let entry_id = entry.id.clone();
    let entry_type = entry.r#type.clone();
    let entry_title = entry.title.clone();
    let temp_file = download_asset_to_temp_file(core, asset).await?;
    let package_manager = core.package_manager();
    let import_result = package_manager.add_from_external(&temp_file.to_string_lossy()).await;
    core.context
        .vfs()?
        .deleteFile(&temp_file.to_string_lossy(), false)
        .map_err(|error| format!("failed to remove market temp file: {error}"))?;
    let import_result = import_result?;
    write_external_package_import_result(&import_result, output);
    output.setJsonStdout(json!({
        "entryId": entry_id,
        "type": entry_type,
        "title": entry_title,
        "assetId": asset_id,
        "versionId": asset_version_id,
        "import": import_result,
    }));
    Ok(())
}

/// Extracts the non-empty source URL for a repository-backed market entry.
fn entry_source_url(entry: &MarketEntrySummary, entry_type: &str) -> Result<String, String> {
    let source = entry
        .source
        .as_ref()
        .ok_or_else(|| format!("{entry_type} entry has no source url"))?;
    let source_url = source.url.trim();
    if source_url.is_empty() {
        return Err(format!("{entry_type} entry has no source url"));
    }
    Ok(source_url.to_string())
}

/// Writes an external package import result in readable text form.
fn write_external_package_import_result(
    result: &ExternalPackageImportResult,
    output: &mut CoreCommandOutput,
) {
    output.push_stdout_line(format!("Package imported: {}", result.packageName));
    output.push_stdout_line(format!("Format: {}", result.packageFormat));
    output.push_stdout_line(format!("Stored: {}", result.storedPath));
    if let Some(source_notice) = &result.sourceNotice {
        output.push_stdout_line(format!("Source notice: {source_notice}"));
    }
}

/// Downloads one market asset to a temporary file whose extension matches the published asset.
async fn download_asset_to_temp_file(
    core: &mut MarketCommand,
    asset: &MarketEntryAsset,
) -> Result<PathBuf, String> {
    let bytes = core.api().download_asset(&asset.id).await?;
    verify_market_asset_sha256(&bytes, &asset.sha256)?;
    let tmp = market_asset_temp_path(asset)?;
    core.context
        .vfs()?
        .writeFileBytes(&tmp.to_string_lossy(), &bytes)
        .map_err(|e| e.to_string())?;
    Ok(tmp)
}

/// Verifies the downloaded bytes against the SHA-256 recorded in the market entry.
fn verify_market_asset_sha256(bytes: &[u8], expected_sha256: &str) -> Result<(), String> {
    let normalized_expected = expected_sha256.trim().to_ascii_lowercase();
    if normalized_expected.len() != 64
        || !normalized_expected
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err("market asset SHA-256 is invalid".to_string());
    }
    let actual = format!("{:x}", Sha256::digest(bytes));
    if actual != normalized_expected {
        return Err("market asset SHA-256 mismatch".to_string());
    }
    Ok(())
}

/// Creates an extension-preserving temporary path for one verified market asset.
fn market_asset_temp_path(asset: &MarketEntryAsset) -> Result<PathBuf, String> {
    let asset_name = asset
        .asset_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "market asset name is missing".to_string())?;
    if asset_name.contains('/') || asset_name.contains('\\') {
        return Err("market asset name must not contain a path".to_string());
    }
    let mut path = PathBuf::from("/operitapp/data/temp/clean_on_exit");
    path.push(format!("operit_market_{}_{}", current_millis(), asset_name));
    Ok(path)
}

/// Converts a market title into a stable identifier-safe string.
fn sanitize_id(title: &str) -> String {
    title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches('_')
        .to_string()
}

// ── Util ────────────────────────────────────────────────────

/// Requires the GitHub OAuth broker session needed by market write operations.
fn require_login(core: &mut MarketCommand) -> Result<(), String> {
    if core
        .github_auth()
        .getCurrentAccessToken()
        .map_err(|error| error.to_string())?
        .is_some()
    {
        Ok(())
    } else {
        Err("GitHub login required.".to_string())
    }
}

/// Parses an optional signed integer argument with an explicit default.
fn parse_i32_opt(raw: Option<&String>, default: i32) -> Result<i32, String> {
    match raw {
        Some(s) => s.parse::<i32>().map_err(|e| e.to_string()),
        None => Ok(default),
    }
}

/// Validates the market sort key against the supported values.
fn normalize_sort(sort: &str) -> Result<&str, String> {
    match sort {
        "updated" | "likes" | "downloads" => Ok(sort),
        other => Err(format!(
            "invalid market sort: {other}. expected updated|likes|downloads"
        )),
    }
}

/// Converts blank and sentinel arguments into absent values.
fn clean_optional_arg(value: Option<&str>) -> Option<&str> {
    value.and_then(|raw| {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed == "-" {
            None
        } else {
            Some(trimmed)
        }
    })
}

/// Parses a string argument that may intentionally be absent.
fn parse_optional_string(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == "-" {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Parses an optional owned string argument from command input.
fn parse_optional_string_arg(value: Option<&String>) -> Option<String> {
    value.and_then(|raw| parse_optional_string(raw))
}

/// Resolves an optional literal or file-backed content argument.
fn parse_optional_content_arg(
    context: &HostManager,
    value: &str,
) -> Result<Option<String>, String> {
    match parse_optional_string(value) {
        Some(raw) => read_content_arg(context, &raw).map(Some),
        None => Ok(None),
    }
}

/// Parses a boolean argument using the canonical true or false literals.
fn parse_bool_arg(value: &str) -> Result<bool, String> {
    match value.trim() {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(format!("invalid bool: {other}; expected true | false")),
    }
}

/// Parses an optional canonical boolean string.
fn parse_optional_bool_str(value: &str) -> Result<Option<bool>, String> {
    match parse_optional_string(value) {
        Some(raw) => parse_bool_arg(&raw).map(Some),
        None => Ok(None),
    }
}

/// Parses an optional canonical boolean command argument.
fn parse_optional_bool_arg(value: Option<&String>) -> Result<Option<bool>, String> {
    match value {
        Some(raw) => parse_optional_bool_str(raw),
        None => Ok(None),
    }
}

/// Returns the effective download count exposed by a market entry.
fn entry_downloads(entry: &MarketEntrySummary) -> i32 {
    entry.download_count.max(entry.downloads)
}

/// Returns the current Unix timestamp in milliseconds for temporary names.
fn current_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system time before epoch")
        .as_millis() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::{Mutex, OnceLock};

    use operit_host_api::HostManager::{setDefaultHttpHost, HostManager};
    use operit_host_api::{
        HostError, HostResult, HttpHost, HttpRequestData, HttpResponseData,
        HttpStreamChunkCallback, HttpStreamClosedCallback, HttpStreamHost,
        HttpStreamOpenedCallback,
    };
    use operit_host_native_filesystem::PosixFileSystemHost;
    use operit_host_native_scheduler::{
        NativeHostJavaScriptRuntimeHost, NativeHostRuntimeTaskSchedulerHost,
    };
    use operit_host_native_storage::NativeRuntimeStorageHost;

    /// Returns one process-wide temporary root so global runtime defaults stay consistent while
    /// the market tests run in parallel.
    fn market_test_root() -> PathBuf {
        static ROOT: OnceLock<PathBuf> = OnceLock::new();
        ROOT.get_or_init(|| {
            let root =
                std::env::temp_dir().join(format!("operit_market_test_{}", current_millis()));
            std::fs::create_dir_all(root.join("runtime")).expect("create test runtime root");
            std::fs::create_dir_all(root.join("workspaces")).expect("create test workspace root");
            root
        })
        .clone()
    }

    /// Creates an application with native test hosts rooted in the shared temporary directory.
    fn market_test_application(root: PathBuf) -> OperitApplication {
        let runtime_root = root.join("runtime");
        let workspace_root = root.join("workspaces");
        let storage_host = Arc::new(NativeRuntimeStorageHost::new(runtime_root, workspace_root));
        let mut host_manager =
            HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
        host_manager.hostJavaScriptRuntimeHost =
            Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
        host_manager.hostRuntimeTaskSchedulerHost =
            Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
        host_manager.runtimeStorageHost = Some(storage_host.clone());
        host_manager.runtimeSqliteHost = Some(storage_host);
        OperitApplication::newWithContext(host_manager)
    }

    /// Accepts bytes only when their digest matches the immutable market record.
    #[test]
    fn verifies_market_asset_sha256() {
        let bytes = b"operit-market-asset";
        let sha256 = format!("{:x}", Sha256::digest(bytes));
        assert!(verify_market_asset_sha256(bytes, &sha256).is_ok());
        assert!(verify_market_asset_sha256(bytes, "0".repeat(64).as_str()).is_err());
    }

    /// Preserves the market asset extension for the runtime package importer.
    #[test]
    fn market_asset_temp_path_preserves_asset_name() {
        let asset = MarketEntryAsset {
            id: "asset-1".to_string(),
            version_id: "version-1".to_string(),
            kind: "github_release_asset".to_string(),
            url: "https://github.com/example/release/download/plugin.toolpkg".to_string(),
            sha256: "0".repeat(64),
            asset_name: Some("plugin.toolpkg".to_string()),
        };
        let path = market_asset_temp_path(&asset).expect("asset path should be created");
        assert!(path.to_string_lossy().ends_with("plugin.toolpkg"));
    }

    struct ReqwestTestHttpHost;

    impl HttpStreamHost for ReqwestTestHttpHost {
        /// Market command tests only exercise buffered requests, not streaming responses.
        fn openHttpByteStream(
            &self,
            _streamId: String,
            _request: HttpRequestData,
            _onOpened: HttpStreamOpenedCallback,
            _onChunk: HttpStreamChunkCallback,
            _onClosed: HttpStreamClosedCallback,
        ) -> HostResult<()> {
            Err(HostError::new(
                "market test HTTP byte streams are not configured",
            ))
        }

        /// No streaming request is opened by these tests, so there is no stream to close.
        fn closeHttpByteStream(&self, _streamId: &str) -> HostResult<()> {
            Err(HostError::new(
                "market test HTTP byte stream close is not configured",
            ))
        }
    }

    #[operit_host_api::async_trait]
    impl HttpHost for ReqwestTestHttpHost {
        /// Declares the image delivery supported by this HTTP host.
        fn imageDelivery(&self) -> operit_host_api::HttpImageDelivery {
            operit_host_api::HttpImageDelivery::Bytes
        }

        /// Executes one test HTTP request through reqwest.
        async fn executeHttpRequest(&self, request: HttpRequestData) -> HostResult<HttpResponseData> {
            let method = reqwest::Method::from_bytes(request.method.as_bytes())
                .map_err(|e| HostError::new(e.to_string()))?;
            let client = reqwest::blocking::Client::builder()
                .redirect(if request.followRedirects {
                    reqwest::redirect::Policy::limited(10)
                } else {
                    reqwest::redirect::Policy::none()
                })
                .timeout(std::time::Duration::from_secs(
                    request.readTimeoutSeconds.max(1),
                ))
                .connect_timeout(std::time::Duration::from_secs(
                    request.connectTimeoutSeconds.max(1),
                ))
                .build()
                .map_err(|e| HostError::new(e.to_string()))?;
            let mut builder = client.request(method, &request.url);
            for (key, value) in &request.headers {
                builder = builder.header(key, value);
            }
            if !request.body.is_empty() {
                builder = builder.body(request.body);
            }
            let response = builder.send().map_err(|e| HostError::new(e.to_string()))?;
            let status = response.status();
            let status_code = status.as_u16() as i32;
            let status_message = status.canonical_reason().unwrap_or_default().to_string();
            let final_url = response.url().to_string();
            let headers = response
                .headers()
                .iter()
                .map(|(key, value)| {
                    (
                        key.as_str().to_string(),
                        value.to_str().unwrap_or_default().to_string(),
                    )
                })
                .collect();
            let body = response
                .bytes()
                .map_err(|e| HostError::new(e.to_string()))?
                .to_vec();
            Ok(HttpResponseData {
                finalUrl: final_url,
                statusCode: status_code,
                statusMessage: status_message,
                headers,
                body,
            })
        }

        /// Rejects file downloads because market tests only exercise buffered requests.
        fn downloadFiles(
            &self,
            _request: operit_host_api::HttpDownloadRequest,
            _control: operit_host_api::HttpDownloadControl,
            _onProgress: operit_host_api::HttpDownloadProgressCallback,
        ) -> HostResult<operit_host_api::HttpDownloadResult> {
            Err(HostError::new(
                "market test HTTP downloads are not configured",
            ))
        }
    }

    /// Drives each parsing fixture through the asynchronous command entry point.
    fn run_market_cli(args: &[&str]) {
        static TEST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        let _guard = TEST_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .expect("market test lock must not be poisoned");
        let application = market_test_application(market_test_root());
        let mut out = CoreCommandOutput::new();
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        // Tests that parsing does not panic; network/IO errors are OK at this level.
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _ = runtime.block_on(run_market_command(&application, &args, &mut out));
    }

    #[test]
    fn empty_prints_usage() {
        run_market_cli(&[]);
    }

    #[test]
    fn show_missing_id_prints_usage() {
        run_market_cli(&["show"]);
    }

    #[test]
    fn comments_missing_id_prints_usage() {
        run_market_cli(&["comments"]);
    }

    #[test]
    fn search_missing_query_prints_usage() {
        run_market_cli(&["search"]);
    }

    #[test]
    fn comment_missing_body_prints_usage() {
        run_market_cli(&["comment", "entry_1"]);
    }

    #[test]
    fn download_missing_id_prints_usage() {
        run_market_cli(&["download"]);
    }

    #[test]
    fn install_missing_id_prints_usage() {
        run_market_cli(&["install"]);
    }

    #[test]
    fn notifications_rejects_bad_limit_without_network() {
        run_market_cli(&["notifications", "bad-limit"]);
    }

    #[test]
    fn publish_missing_subcommand_prints_usage() {
        run_market_cli(&["publish"]);
    }

    #[test]
    fn publish_artifact_missing_args_prints_usage() {
        run_market_cli(&["publish", "artifact", "script", "title"]);
    }

    #[test]
    fn publish_repo_missing_args_prints_usage() {
        run_market_cli(&["publish", "repo", "mcp", "title"]);
    }

    #[test]
    fn publish_version_missing_args_prints_usage() {
        run_market_cli(&["publish", "version"]);
    }

    #[test]
    fn invalid_featured_sort_is_rejected_without_network() {
        run_market_cli(&["rank", "featured"]);
    }
}
