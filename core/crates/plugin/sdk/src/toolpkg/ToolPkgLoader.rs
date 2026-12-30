use std::borrow::Cow;
use std::io::{Cursor, Read};
use std::sync::Arc;

use crate::javascript::{ToolPkgRegistrationExecutor, ToolPkgTextResourceHost, ToolPkgConfigScope};
use crate::toolpkg::ToolPkgParser::{
    ToolPkgArchiveParser, ToolPkgEntryIndex, ToolPkgLoadResult, ToolPkgManifestPreview, ToolPkgSourceType,
};
use crate::JsPackageLoader::JsPackageLoader;

/// Loads ToolPkg archives and executes their main registration scripts.
pub struct ToolPkgLoader;

impl ToolPkgLoader {
    /// Parses one already-unwrapped ToolPkg ZIP using its trusted source classification.
    #[allow(non_snake_case)]
    pub async fn loadToolPkgFromArchiveBytes<FReportPackageLoadError>(
        archiveBytes: &[u8],
        sourceType: ToolPkgSourceType,
        sourcePath: &str,
        isBuiltIn: bool,
        configScope: ToolPkgConfigScope,
        jsEngine: &dyn ToolPkgRegistrationExecutor,
        textResources: Arc<dyn ToolPkgTextResourceHost>,
        reportPackageLoadError: FReportPackageLoadError,
    ) -> Result<ToolPkgLoadResult, String>
    where
        FReportPackageLoadError: Fn(&str, &str),
    {
        IndexedToolPkg::open(Cow::Borrowed(archiveBytes))?.load(
            sourceType, sourcePath, isBuiltIn, configScope, jsEngine, textResources, reportPackageLoadError,
        ).await
    }
}

/// Cloning a ZIP cursor shares both owned downloads and borrowed bundled assets.
#[derive(Clone)]
struct ArchiveBytes<'a>(Arc<Cow<'a, [u8]>>);

impl AsRef<[u8]> for ArchiveBytes<'_> {
    /// Exposes the original allocation to the seekable ZIP cursor.
    fn as_ref(&self) -> &[u8] { &self.0 }
}

/// One immutable archive and entry index for discovery, validation and registration.
pub struct IndexedToolPkg<'a> {
    bytes: ArchiveBytes<'a>,
    archive: zip::ZipArchive<Cursor<ArchiveBytes<'a>>>,
    index: ToolPkgEntryIndex,
    preview: ToolPkgManifestPreview,
}

impl ToolPkgTextResourceHost for IndexedToolPkg<'static> {
    /// Reads only requested entries and keeps missing paths distinct from corrupt payloads.
    fn read_toolpkg_text_resource(&self, package: &str, path: &str) -> Result<Option<String>, String> {
        if package != self.preview.manifest.toolpkgId { return Err("Registration resource owner mismatch".into()); }
        let Some(entry) = self.index.resolveEntryName(path) else { return Ok(None); };
        let mut archive = self.archive.clone();
        let mut file = archive.by_name(&entry).map_err(|error| error.to_string())?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(|error| error.to_string())?;
        crate::toolpkg::ToolPkgProtection::decodeUtf8(&bytes).map(Some)
    }
}

impl<'a> IndexedToolPkg<'a> {
    /// Moves the source into shared storage before any cursor or script can borrow it.
    pub fn open(bytes: Cow<'a, [u8]>) -> Result<Self, String> {
        let bytes = ArchiveBytes(Arc::new(bytes));
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes.clone())).map_err(|error| error.to_string())?;
        let index = ToolPkgArchiveParser::buildZipEntryIndex(&mut archive);
        let preview = ToolPkgArchiveParser::indexedManifest(&mut archive, &index)?;
        if preview.manifest.toolpkgId.trim().is_empty() { return Err("manifest.toolpkg_id is required".into()); }
        Ok(Self { bytes, archive, index, preview })
    }

    /// Returns the exact authenticated bytes for installation checks.
    pub fn bytes(&self) -> &[u8] { self.bytes.as_ref() }

    /// Exposes the metadata used to select activation and scope.
    pub fn preview(&self) -> &ToolPkgManifestPreview { &self.preview }

    /// Classifies installed archives by their original seal entry spelling.
    pub fn hasMarketSeal(&self) -> bool {
        self.archive.file_names().any(|name| name.eq_ignore_ascii_case(
            crate::toolpkg::ToolPkgProtection::MARKET_INSTALL_SEAL_ENTRY_NAME,
        ))
    }

    /// Validates catalog metadata without executing registration code.
    pub fn catalog(&self, source: ToolPkgSourceType, path: &str, builtin: bool) -> Result<ToolPkgLoadResult, String> {
        ToolPkgArchiveParser::indexedCatalog(&mut self.archive.clone(), &self.index, &self.preview, source, path, builtin)
    }

    /// Validates scope and themes before executing registration against the same captured ZIP.
    pub async fn load(
        &self, sourceType: ToolPkgSourceType, sourcePath: &str, isBuiltIn: bool,
        configScope: ToolPkgConfigScope, jsEngine: &dyn ToolPkgRegistrationExecutor,
        textResources: Arc<dyn ToolPkgTextResourceHost>, reportPackageLoadError: impl Fn(&str, &str),
    ) -> Result<ToolPkgLoadResult, String> {
        let requiredScope = self.preview.manifest.installationScope;
        let configScope = match (isBuiltIn, requiredScope) {
            (true, Some(scope)) => scope,
            (false, Some(scope)) if scope != configScope => {
                return Err(format!("ToolPkg requires {} installation scope, not {}", scope.as_str(), configScope.as_str()));
            }
            _ => configScope,
        };
        let mut archive = self.archive.clone();
        let entryIndex = &self.index;
        ToolPkgArchiveParser::indexedThemeTemplates(&mut archive, entryIndex, &self.preview, self.bytes())?;
        let archive = std::cell::RefCell::new(archive);
        ToolPkgArchiveParser::parseToolPkgFromIndexedEntries(
            entryIndex,
            |entryName| ToolPkgArchiveParser::readZipEntryText(&mut *archive.borrow_mut(), entryIndex, entryName),
            |entryName| {
                ToolPkgArchiveParser::readZipEntryPrefix(
                    &mut *archive.borrow_mut(),
                    entryIndex,
                    entryName,
                    crate::toolpkg::ToolPkgProtection::MARKET_ONLY_PROTECTION_HEADER_SIZE,
                )
            },
            sourceType,
            sourcePath,
            isBuiltIn,
            |jsContent, apiVersion, reportPackageLoadError| match JsPackageLoader::parse_with_default_api_version(jsContent, apiVersion) {
                Ok(package) => Some(package),
                Err(error) => {
                    reportPackageLoadError(String::new(), error);
                    None
                }
            },
            |mainScriptText, toolPkgId, mainScriptPath, apiVersion, environmentNames| {
                let textResources = textResources.clone();
                async move { crate::toolpkg::ToolPkgMainRegistrationScriptParser::ToolPkgMainRegistrationScriptParser::parseWithTextResources(
                    &mainScriptText,
                    &toolPkgId,
                    &mainScriptPath,
                    &apiVersion,
                    &environmentNames,
                    configScope,
                    jsEngine,
                    Some(textResources),
                ).await }
            },
            |packageName, error| reportPackageLoadError(&packageName, &error),
        ).await
    }
}
