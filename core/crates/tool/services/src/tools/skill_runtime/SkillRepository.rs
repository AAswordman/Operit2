use operit_vfs::VisualFileSystem::VisualFileSystem;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::runtime_support::ToolRuntimeSupport;
use crate::tools::skill::SkillManager::{BundledExternalSkillCandidate, SkillManager};
use crate::tools::skill::SkillPackage::SkillPackage;
use operit_host_api::HostManager::defaultHttpHost;
use operit_host_api::HostManager::HostManager;
use operit_host_api::{HttpRequestData};
use url::Url;

pub struct SkillRepository {
    context: HostManager,
    skillManager: SkillManager,
    filesystem: Arc<VisualFileSystem>,
    runtimeSupport: Arc<dyn ToolRuntimeSupport>,
}

#[derive(Clone, Debug)]
struct GitHubSkillTarget {
    owner: String,
    repo: String,
    refName: Option<String>,
    subDir: Option<String>,
}

impl SkillRepository {
    /// Creates a repository facade for managing installed and imported skills.
    #[allow(non_snake_case)]
    pub fn getInstance(context: &HostManager, runtimeSupport: Arc<dyn ToolRuntimeSupport>) -> Self {
        let filesystem = Arc::new(context.vfs().expect("Plugin installation requires VFS"));
        let storageHost = context
            .runtimeStorageHost
            .clone()
            .expect("Skill installation requires the runtime storage host");
        Self {
            context: context.clone(),
            skillManager: SkillManager::fromDefaultPaths(filesystem.clone(), storageHost),
            filesystem,
            runtimeSupport,
        }
    }

    /// Returns the directory where user-installed skills are stored.
    #[allow(non_snake_case)]
    pub fn getSkillsDirectoryPath(&self) -> String {
        self.skillManager.getSkillsDirectoryPath()
    }

    /// Returns all valid installed skill packages.
    #[allow(non_snake_case)]
    pub async fn getAvailableSkillPackages(&self) -> BTreeMap<String, SkillPackage> {
        self.getAvailableSkillPackagesSnapshot().await.0
    }

    /// Returns valid installed skill packages together with scan errors.
    #[allow(non_snake_case)]
    pub async fn getAvailableSkillPackagesSnapshot(
        &self,
    ) -> (BTreeMap<String, SkillPackage>, BTreeMap<String, String>) {
        self.skillManager.snapshotWithBuiltinSkills(self.runtimeSupport.as_ref()).await
    }

    /// Reads a skill's display label without changing its installation or command identity.
    #[allow(non_snake_case)]
    pub fn readSkillDisplayName(&self, skill: &SkillPackage) -> Result<String, String> {
        self.skillManager.readSkillDisplayName(skill)
    }

    /// Returns skill directory scan errors keyed by directory name.
    #[allow(non_snake_case)]
    pub async fn getSkillLoadErrors(&self) -> BTreeMap<String, String> {
        self.getAvailableSkillPackagesSnapshot().await.1
    }

    /// Lists bundled external skills that are available for installation.
    #[allow(non_snake_case)]
    pub async fn getBundledExternalSkillCandidates(&self) -> Vec<BundledExternalSkillCandidate> {
        self.skillManager
            .getBundledExternalSkillCandidates(self.runtimeSupport.as_ref()).await
    }

    /// Returns whether the installed skill differs from the bundled update source.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_internal]
    pub fn bundledSkillNeedsUpdate(&self, skill: &SkillPackage) -> Result<Option<bool>, String> {
        self.skillManager
            .bundledSkillNeedsUpdate(skill, self.runtimeSupport.as_ref())
    }

    /// Installs or explicitly updates one bundled external skill.
    #[allow(non_snake_case)]
    pub async fn importBundledExternalSkill(&self, skillName: &str) -> Result<SkillPackage, String> {
        self.skillManager
            .importBundledExternalSkill(skillName, self.runtimeSupport.as_ref()).await
    }

    /// Returns installed skill packages that are visible to AI package activation.
    #[allow(non_snake_case)]
    pub async fn getAiVisibleSkillPackages(&self) -> BTreeMap<String, SkillPackage> {
        let mut visible = BTreeMap::new();
        for (skillName, skill) in self.getAvailableSkillPackages().await {
            if self.isSkillVisibleToAi(&skillName).await {
                visible.insert(skillName, skill);
            }
        }
        visible
    }

    /// Reads the SKILL.md content for one installed skill.
    #[allow(non_snake_case)]
    pub async fn readSkillContent(&self, skillName: &str) -> Option<String> {
        self.getAvailableSkillPackages().await.get(skillName)?;
        self.skillManager.readSkillContent(skillName).await
    }

    /// Deletes one installed skill directory.
    #[allow(non_snake_case)]
    pub async fn deleteSkill(&self, skillName: &str) -> bool {
        self.skillManager.deleteSkill(skillName, self.context.runtimeSqliteHost.clone().expect("Skill deletion requires runtime SQLite")).await
    }

    /// Returns whether one skill is visible to AI package activation.
    #[allow(non_snake_case)]
    pub async fn isSkillVisibleToAi(&self, skillName: &str) -> bool {
        self.runtimeSupport.isSkillVisibleToAi(skillName).await
    }

    /// Sets whether one skill is visible to AI package activation.
    #[allow(non_snake_case)]
    pub async fn setSkillVisibleToAi(&self, skillName: &str, visible: bool) -> Result<(), String> {
        self.runtimeSupport.setSkillVisibleToAi(skillName, visible).await
    }

    /// Installs the quick plugin creator skill and marks it visible to AI.
    #[allow(non_snake_case)]
    pub async fn ensureQuickPluginCreatorSkillVisible(&self) -> Result<SkillPackage, String> {
        let skill = self
            .skillManager
            .ensureQuickPluginCreatorBundledSkill(self.runtimeSupport.as_ref()).await?;
        self.setSkillVisibleToAi(&skill.name, true).await?;
        Ok(skill)
    }

    /// Imports all skill packages from a zip archive by searching for SKILL.md.
    #[allow(non_snake_case)]
    pub async fn importSkillFromZip(&self, zipFile: &Path) -> String {
        self.importSkillFromZipWithSubDir(zipFile, None).await
    }

    /// Imports all skill packages under an optional subdirectory inside a zip archive.
    #[allow(non_snake_case)]
    pub async fn importSkillFromZipWithSubDir(
        &self,
        zipFile: &Path,
        subDirPathInZip: Option<&str>,
    ) -> String {
        let archive = (|| -> Result<Vec<u8>, String> {
            let storage = self.context.runtimeStorageHost.clone().ok_or("Runtime storage is required for skill import")?;
            let context = crate::ToolExecutionManager::ToolExecutionManager::currentToolRuntimeContext();
            let directory = context.as_ref().map(|context| context.fileDirectory(storage)).transpose()?.flatten();
            let vfs = (&self.context).vfs()?;
            let path = vfs.resolveResourcePath(directory.as_deref(), &zipFile.to_string_lossy())?;
            vfs.readFileBytes(&path)
        })();
        match archive {
            Ok(bytes) if zipFile.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("zip")) =>
                self.skillManager.importSkillArchiveBytes(&bytes, zipFile, subDirPathInZip).await,
            Ok(_) => "Only .zip files are supported".to_string(),
            Err(error) => format!("Cannot read skill file: {error}"),
        }
    }

    /// Downloads a GitHub repository zip and imports a skill from it.
    #[allow(non_snake_case)]
    pub async fn importSkillFromGitHubRepo(&self, repoUrl: &str) -> String {
        let Some(target) = parseGitHubSkillTarget(repoUrl) else {
            return "Invalid GitHub repository URL".to_string();
        };

        let refName = match target.refName.clone() {
            Some(value) => value,
            None => match getGithubDefaultBranch(&target.owner, &target.repo).await {
                Some(value) => value,
                None => {
                    return format!(
                        "Cannot determine default branch for {}/{}",
                        target.owner, target.repo
                    )
                }
            },
        };

        let zipUrl = format!(
            "https://codeload.github.com/{}/{}/zip/{}",
            target.owner,
            target.repo,
            encodePathSegment(&refName)
        );
        let archiveBytes = match downloadArchiveBytes(&zipUrl).await {
            Ok(bytes) => bytes,
            Err(error) => {
                return format!("Failed to download skill zip: {error}");
            }
        };
        let archiveLabel = PathBuf::from(format!("{}-{}.zip", target.owner, target.repo));
        self.skillManager.importSkillArchiveBytes(
            &archiveBytes,
            &archiveLabel,
            target.subDir.as_deref(),
        ).await
    }

    /// Creates a skill directly from text content and copied attachment files.
    #[allow(non_snake_case)]
    pub async fn importSkillFromDirectInput(
        &self,
        skillId: &str,
        description: &str,
        content: &str,
        attachmentPaths: &[PathBuf],
    ) -> String {
        let trimmedId = skillId.trim();
        let trimmedDescription = description.trim();
        let trimmedContent = content.trim();

        if trimmedId.is_empty() {
            return "Skill id is required".to_string();
        }
        if !isValidSkillId(trimmedId) {
            return "Skill id may only contain letters, numbers, dot, underscore, and hyphen"
                .to_string();
        }
        if trimmedContent.is_empty() {
            return "Skill content is required".to_string();
        }

        if self.getAvailableSkillPackages().await.contains_key(trimmedId) {
            return format!("Skill already exists in an installation location: {trimmedId}");
        }
        let skillsRootDir = PathBuf::from(self.getSkillsDirectoryPath());
        let skillsRootPath = hostPath(&skillsRootDir);
        if let Err(error) = self.filesystem.makeDirectory(&skillsRootPath, true) {
            return format!(
                "Failed to create skills directory {}: {}",
                skillsRootDir.to_string_lossy(),
                error
            );
        }

        let finalDir = skillsRootDir.join(trimmedId);
        let finalDirPath = hostPath(&finalDir);
        let finalDirInfo = match self.filesystem.fileExists(&finalDirPath) {
            Ok(info) => info,
            Err(error) => return format!("Failed to inspect skill directory: {}", error),
        };
        if finalDirInfo.exists {
            return format!("Skill '{}' already exists", trimmedId);
        }
        if let Err(error) = self.filesystem.makeDirectory(&finalDirPath, true) {
            return format!(
                "Failed to create skills directory {}: {}",
                finalDir.to_string_lossy(),
                error
            );
        }

        let result = self.writeDirectSkill(
            &finalDir,
            trimmedId,
            trimmedDescription,
            trimmedContent,
            attachmentPaths,
        );
        if let Err(error) = result {
            let _ = self.filesystem.deleteFile(&finalDirPath, true);
            return format!("Failed to import skill: {}", error);
        }

        if trimmedDescription.is_empty() {
            format!("Imported skill: {}", trimmedId)
        } else {
            format!("Imported skill: {} - {}", trimmedId, trimmedDescription)
        }
    }

    #[allow(non_snake_case)]
    fn writeDirectSkill(
        &self,
        finalDir: &Path,
        skillId: &str,
        description: &str,
        content: &str,
        attachmentPaths: &[PathBuf],
    ) -> Result<(), String> {
        self.filesystem
            .writeFile(
                &hostPath(&finalDir.join("SKILL.md")),
                &buildDirectSkillMarkdown(skillId, description, content),
                false,
            )
            .map_err(|error| error.to_string())?;

        if !attachmentPaths.is_empty() {
            let assetsDir = finalDir.join("assets");
            self.filesystem
                .makeDirectory(&hostPath(&assetsDir), true)
                .map_err(|error| error.to_string())?;
            let mut usedFileNames = Vec::<String>::new();
            for (index, path) in attachmentPaths.iter().enumerate() {
                let displayName = match path.file_name() {
                    Some(value) => value.to_string_lossy().to_string(),
                    None => format!("attachment_{}", index + 1),
                };
                let safeName =
                    ensureUniqueFileName(&sanitizeAttachmentName(&displayName), &mut usedFileNames);
                let storage = self.context.runtimeStorageHost.clone().ok_or("Runtime storage is required for skill attachments")?;
                let context = crate::ToolExecutionManager::ToolExecutionManager::currentToolRuntimeContext();
                let directory = context.as_ref().map(|context| context.fileDirectory(storage)).transpose()?.flatten();
                let vfs = (&self.context).vfs()?;
                let source = vfs.resolveResourcePath(directory.as_deref(), &hostPath(path))?;
                let destination = vfs.resolveResourcePath(None, &hostPath(&assetsDir.join(safeName)))?;
                vfs.copyFile(&source, &destination, false)?;
            }
        }

        Ok(())
    }
}

#[allow(non_snake_case)]
fn buildDirectSkillMarkdown(skillId: &str, description: &str, content: &str) -> String {
    let escapedName = escapeFrontMatterValue(skillId);
    let escapedDescription = escapeFrontMatterValue(description);
    format!(
        "---\nname: \"{}\"\ndescription: \"{}\"\n---\n\n{}\n",
        escapedName,
        escapedDescription,
        content.trim_end()
    )
}

#[allow(non_snake_case)]
fn escapeFrontMatterValue(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace("\r\n", "\n")
        .replace('\n', "\\n")
}

#[allow(non_snake_case)]
fn isValidSkillId(skillId: &str) -> bool {
    skillId != "."
        && skillId != ".."
        && skillId
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

#[allow(non_snake_case)]
fn sanitizeAttachmentName(rawName: &str) -> String {
    let sanitized = rawName
        .trim()
        .chars()
        .map(|ch| {
            if matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                ch
            }
        })
        .collect::<String>();
    if sanitized.trim().is_empty() {
        "attachment".to_string()
    } else {
        sanitized
    }
}

#[allow(non_snake_case)]
fn ensureUniqueFileName(baseName: &str, usedNames: &mut Vec<String>) -> String {
    if !usedNames.iter().any(|name| name == baseName) {
        usedNames.push(baseName.to_string());
        return baseName.to_string();
    }

    let dotIndex = baseName.rfind('.').filter(|index| *index > 0);
    let (prefix, extension) = match dotIndex {
        Some(index) => (&baseName[..index], &baseName[index..]),
        None => (baseName, ""),
    };
    let mut suffix = 1;
    loop {
        let candidate = format!("{}_{}{}", prefix, suffix, extension);
        if !usedNames.iter().any(|name| name == &candidate) {
            usedNames.push(candidate.clone());
            return candidate;
        }
        suffix += 1;
    }
}

#[allow(non_snake_case)]
fn parseGitHubSkillTarget(inputUrlRaw: &str) -> Option<GitHubSkillTarget> {
    let inputUrl = inputUrlRaw.trim();
    if inputUrl.is_empty() {
        return None;
    }
    let urlWithScheme = if inputUrl.starts_with("http://") || inputUrl.starts_with("https://") {
        inputUrl.to_string()
    } else {
        format!("https://{inputUrl}")
    };
    let urlNoFragment = urlWithScheme.split('#').next().unwrap_or_default();
    let url = Url::parse(urlNoFragment).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    let segments = url
        .path_segments()
        .map(|segments| segments.filter(|item| !item.is_empty()).collect::<Vec<_>>())?;

    if host == "github.com" || host.ends_with(".github.com") {
        if segments.len() < 2 {
            return None;
        }
        let owner = segments[0].to_string();
        let repo = cleanRepoName(segments[1]);
        if owner.is_empty() || repo.is_empty() {
            return None;
        }

        let mut refName = None;
        let mut subDir = None;
        if segments.len() >= 4 && (segments[2] == "tree" || segments[2] == "blob") {
            refName = Some(segments[3].to_string());
            let remainder = if segments.len() > 4 {
                segments[4..].join("/")
            } else {
                String::new()
            };
            if !remainder.is_empty() {
                subDir = if segments[2] == "blob" {
                    if remainder.ends_with("SKILL.md") || remainder.ends_with("skill.md") {
                        remainder.rsplit_once('/').map(|(dir, _)| dir.to_string())
                    } else {
                        remainder
                            .rsplit_once('/')
                            .map(|(dir, _)| dir.to_string())
                            .filter(|dir| !dir.is_empty())
                    }
                } else {
                    Some(remainder)
                };
            }
        }
        return Some(GitHubSkillTarget {
            owner,
            repo,
            refName,
            subDir,
        });
    }

    if host == "raw.githubusercontent.com" {
        if segments.len() < 4 {
            return None;
        }
        let owner = segments[0].to_string();
        let repo = cleanRepoName(segments[1]);
        let refName = Some(segments[2].to_string());
        let remainder = segments[3..].join("/");
        let subDir = if remainder.ends_with("SKILL.md") || remainder.ends_with("skill.md") {
            remainder.rsplit_once('/').map(|(dir, _)| dir.to_string())
        } else {
            remainder
                .rsplit_once('/')
                .map(|(dir, _)| dir.to_string())
                .filter(|dir| !dir.is_empty())
        };
        return Some(GitHubSkillTarget {
            owner,
            repo,
            refName,
            subDir,
        });
    }

    None
}

#[allow(non_snake_case)]
fn cleanRepoName(repoRaw: &str) -> String {
    repoRaw.trim_end_matches(".git").to_string()
}

#[allow(non_snake_case)]
async fn getGithubDefaultBranch(owner: &str, repoName: &str) -> Option<String> {
    let url = format!("https://api.github.com/repos/{owner}/{repoName}");
    let response = defaultHttpHost()
        .executeHttpRequest(HttpRequestData {
            tlsProfile: None,
            url,
            method: "GET".to_string(),
            headers: vec![
                (
                    "Accept".to_string(),
                    "application/vnd.github.v3+json".to_string(),
                ),
                ("User-Agent".to_string(), "Operit-Market".to_string()),
            ],
            body: Vec::new(),
            formFields: Vec::new(),
            fileParts: Vec::new(),
            connectTimeoutSeconds: 15,
            readTimeoutSeconds: 15,
            followRedirects: true,
            ignoreSsl: false,
            proxyHost: String::new(),
            proxyPort: 0,
        }).await
        .ok()?;
    if !(200..300).contains(&response.statusCode) {
        return None;
    }
    let value = serde_json::from_slice::<serde_json::Value>(&response.body).ok()?;
    value
        .get("default_branch")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

#[allow(non_snake_case)]
async fn downloadArchiveBytes(url: &str) -> Result<Vec<u8>, String> {
    let response = defaultHttpHost()
        .executeHttpRequest(HttpRequestData {
            tlsProfile: None,
            url: url.to_string(),
            method: "GET".to_string(),
            headers: vec![(
                "User-Agent".to_string(),
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string(),
            )],
            body: Vec::new(),
            formFields: Vec::new(),
            fileParts: Vec::new(),
            connectTimeoutSeconds: 30,
            readTimeoutSeconds: 30,
            followRedirects: true,
            ignoreSsl: false,
            proxyHost: String::new(),
            proxyPort: 0,
        }).await
        .map_err(|error| error.to_string())?;
    if !(200..300).contains(&response.statusCode) {
        return Err(format!("HTTP {}", response.statusCode));
    }
    Ok(response.body)
}

#[allow(non_snake_case)]
fn encodePathSegment(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[allow(non_snake_case)]
fn hostPath(path: &Path) -> String {
    path.to_string_lossy().to_string()
}
