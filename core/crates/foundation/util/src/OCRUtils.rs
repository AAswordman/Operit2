use crate::AppLogger::AppLogger;
use operit_host_api::HostManager::HostManager;
use operit_host_api::{FileSource, OCRLanguage, OCRQuality};

const TAG: &str = "OCRUtils";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    LATIN,
    CHINESE,
    JAPANESE,
    KOREAN,
}

impl Language {
    fn toHostLanguage(self) -> OCRLanguage {
        match self {
            Language::LATIN => OCRLanguage::Latin,
            Language::CHINESE => OCRLanguage::Chinese,
            Language::JAPANESE => OCRLanguage::Japanese,
            Language::KOREAN => OCRLanguage::Korean,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    LOW,
    HIGH,
}

impl Quality {
    fn toHostQuality(self) -> OCRQuality {
        match self {
            Quality::LOW => OCRQuality::Low,
            Quality::HIGH => OCRQuality::High,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OCRResult {
    Success(String),
    Error(String),
}

impl OCRResult {
    #[allow(non_snake_case)]
    pub fn getFullText(&self) -> String {
        match self {
            OCRResult::Success(text) => text.clone(),
            OCRResult::Error(_) => String::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct OCRUtils;

impl OCRUtils {
    #[allow(non_snake_case)]
    async fn recognizeTextFromPathInternal(
        context: &HostManager,
        source: &dyn FileSource,
        language: Language,
        quality: Quality,
        logError: bool,
    ) -> OCRResult {
        let host = match context.systemOperationHost.as_ref() {
            Some(host) => host,
            None => {
                let message = "SystemOperationHost is required for OCR".to_string();
                if logError {
                    AppLogger::e(TAG, &message);
                }
                return OCRResult::Error(message);
            }
        };
        match host.recognizeText(
            source,
            language.toHostLanguage(),
            quality.toHostQuality(),
        ).await {
            Ok(text) => OCRResult::Success(text),
            Err(error) => {
                if logError {
                    AppLogger::e(TAG, &format!("Text recognition failed: {}", error.message));
                }
                OCRResult::Error(error.message)
            }
        }
    }

    #[allow(non_snake_case)]
    pub async fn recognizeTextFromPath(
        context: &HostManager,
        imagePath: &str,
        language: Language,
        quality: Quality,
    ) -> OCRResult {
        match context.vfs().and_then(|vfs| vfs.fileResource(None, imagePath)) {
            Ok(source) => Self::recognizeTextFromPathInternal(context, &source, language, quality, true).await,
            Err(error) => OCRResult::Error(error),
        }
    }

    #[allow(non_snake_case)]
    pub async fn recognizeText(context: &HostManager, imagePath: &str, quality: Quality) -> String {
        let source = match context.vfs().and_then(|vfs| vfs.fileResource(None, imagePath)) {
            Ok(source) => source,
            Err(error) => {
                AppLogger::e(TAG, &error);
                return String::new();
            }
        };
        Self::recognizeFile(context, &source, quality).await
    }

    /// Recognizes a file capability without exposing its storage backend to the caller.
    pub async fn recognizeFile(context: &HostManager, source: &dyn FileSource, quality: Quality) -> String {
        let latinResult = Self::recognizeTextFromPathInternal(
            context,
            source,
            Language::LATIN,
            quality,
            false,
        ).await;
        let chineseResult = Self::recognizeTextFromPathInternal(
            context,
            source,
            Language::CHINESE,
            quality,
            false,
        ).await;

        let latinText = match latinResult {
            OCRResult::Success(text) => text,
            OCRResult::Error(_) => String::new(),
        };
        let chineseText = match chineseResult {
            OCRResult::Success(text) => text,
            OCRResult::Error(_) => String::new(),
        };

        if latinText.is_empty() {
            return chineseText;
        }
        if chineseText.is_empty() {
            return latinText;
        }
        if latinText == chineseText {
            return latinText;
        }
        format!("{latinText}\n{chineseText}")
    }

    #[allow(non_snake_case)]
    pub async fn recognizeTextWithLanguage(
        context: &HostManager,
        imagePath: &str,
        language: Language,
        quality: Quality,
    ) -> String {
        match Self::recognizeTextFromPath(context, imagePath, language, quality).await {
            OCRResult::Success(text) => text,
            OCRResult::Error(message) => {
                AppLogger::e(TAG, &format!("Text recognition failed: {message}"));
                String::new()
            }
        }
    }
}
