use super::*;

/// Owns only attachment dependencies while asynchronous preparation releases the chat holder.
pub(super) struct ChatAttachmentTask {
    filesystem: Arc<VisualFileSystem>,
    toolHandler: Option<AIToolHandler>,
    attachments: MutableStateFlow<Vec<AttachmentInfo>>,
    selectedChatId: StateFlow<Option<String>>,
    originChatId: Option<String>,
    chatId: Result<String, String>,
    toastEventFlow: MutableStateFlow<Option<ChatToastEvent>>,
}

impl ChatAttachmentTask {
    /// Captures the originating composer and tool handles without cloning the chat core.
    pub(super) fn new(core: &mut ChatServiceCore) -> Self {
        let selectedChatId = core.chatHistoryDelegate.currentChatIdFlow();
        let originChatId = selectedChatId.value();
        let chatId = originChatId.clone()
            .ok_or_else(|| "File attachments require a selected chat".to_string())
            .and_then(|chatId| {
                core.chatHistoryDelegate.requireChatExists(&chatId)?;
                Ok(chatId)
            });
        Self {
            filesystem: core.filesystem.clone(),
            toolHandler: core.enhancedAiService.as_ref().map(|service| service.tool_handler.clone()),
            attachments: core.attachmentFlow(originChatId.clone()),
            selectedChatId,
            originChatId,
            chatId,
            toastEventFlow: core.messageProcessingDelegate.toastEventFlow.clone(),
        }
    }

    /// Returns the tool handler captured from the originating runtime.
    fn runtimeToolHandler(&self) -> AIToolHandler {
        self.toolHandler.as_ref()
            .expect("ChatServiceCore requires an enhanced AI service for runtime tool access")
            .clone()
    }

    /// Emits an attachment result through the live composer toast flow.
    fn showToast(&self, message: String) {
        self.toastEventFlow.set_value(Some(ChatToastEvent { chatId: self.originChatId.clone(), message }));
    }

    /// Returns the real chat validated before any asynchronous attachment work started.
    fn attachmentChatId(&self) -> Result<String, String> {
        self.chatId.clone()
    }

    /// Applies one completion to the live list, never to a pre-await attachment snapshot.
    fn appendAttachment(&self, attachment: AttachmentInfo, replace: bool) -> Result<bool, String> {
        if self.selectedChatId.value() != self.originChatId {
            return Err("Chat changed while preparing the attachment".to_string());
        }
        let mut added = false;
        self.attachments.update(|attachments| {
            added = false;
            if replace {
                attachments.retain(|item| item.filePath != attachment.filePath);
            }
            if !attachments.iter().any(|item| item.filePath == attachment.filePath) {
                attachments.push(attachment.clone());
                added = true;
            }
        });
        Ok(added)
    }

    /// Publishes a completion and its toast only after checking the originating composer.
    fn completeAttachment(&self, attachment: AttachmentInfo, replace: bool, message: String) {
        match self.appendAttachment(attachment, replace) {
            Ok(true) => self.showToast(message),
            Ok(false) => {},
            Err(error) => self.showToast(error),
        }
    }

    /// Adds a file, pasted text, pasted image, package, screen capture, notification capture, or location capture as an attachment.
    pub(super) async fn handleAttachment(&mut self, _filePath: String) {
        // Keep independent attachment futures out of the caller’s stack frame.
        if let Some(content) = _filePath.strip_prefix(PASTED_TEXT_ATTACHMENT_PREFIX) {
            self.attachPastedText(content.to_string());
            return;
        }
        if let Some(payloadJson) = _filePath.strip_prefix(PASTED_IMAGE_ATTACHMENT_PREFIX) {
            Box::pin(self.attachPastedImage(payloadJson)).await;
            return;
        }

        let filePath = _filePath.trim();
        if filePath.is_empty() {
            self.showToast("无法添加空附件路径".to_string());
            return;
        }

        if filePath == "screen_capture" {
            Box::pin(self.captureScreenContent()).await;
            return;
        }
        if filePath == "notifications_capture" {
            Box::pin(self.captureNotifications(10)).await;
            return;
        }
        if filePath == "location_capture" {
            Box::pin(self.captureLocation(true)).await;
            return;
        }
        if let Some(packageName) = filePath.strip_prefix(PACKAGE_ATTACHMENT_PREFIX) {
            Box::pin(self.attachPackageInternal(packageName.trim())).await;
            return;
        }
        if let Some(relativePath) = filePath.strip_prefix(WORKSPACE_MENTION_ATTACHMENT_PREFIX) {
            match Box::pin(self.attachWorkspaceMentionInternal(relativePath)).await {
                Ok(fileName) => {
                    self.showToast(format!("已添加工作区引用: {fileName}"));
                }
                Err(message) => {
                    self.showToast(message);
                }
            }
            return;
        }

        match self.createAttachmentInfo(filePath) {
            Ok(attachmentInfo) => {
                let fileName = attachmentInfo.fileName.clone();
                self.completeAttachment(attachmentInfo, false, format!("已添加附件: {fileName}"));
            }
            Err(message) => {
                self.showToast(message);
            }
        }
    }

    /// Adds the supplied pasted text as an in-memory plain-text attachment.
    #[allow(non_snake_case)]
    fn attachPastedText(&mut self, content: String) {
        let attachmentInfo = AttachmentInfo {
            vfsPath: None,
            nodeId: None,
            filePath: format!("pasted_text_{}", uuid::Uuid::new_v4()),
            fileName: "pasted_text.txt".to_string(),
            mimeType: "text/plain".to_string(),
            fileSize: content.len() as i64,
            content,
        };
        self.completeAttachment(attachmentInfo, false, "已添加粘贴文本附件".to_string());
    }

    /// Adds the supplied pasted image as a persisted chat-attachment file.
    #[allow(non_snake_case)]
    async fn attachPastedImage(&mut self, payloadJson: &str) {
        let payload: PastedImageAttachmentPayload = match serde_json::from_str(payloadJson) {
            Ok(value) => value,
            Err(error) => {
                self.showToast(format!("添加粘贴图片失败: {error}"));
                return;
            }
        };
        let fileName = payload.file_name.trim().replace('"', "'");
        if fileName.is_empty() {
            self.showToast("添加粘贴图片失败: 文件名为空".to_string());
            return;
        }
        let mimeType = payload.mime_type.trim().to_ascii_lowercase();
        if !mimeType.starts_with("image/") {
            self.showToast(format!("添加粘贴图片失败: 不支持的类型 {mimeType}"));
            return;
        }
        let decoded = match STANDARD.decode(payload.base64_content.trim().as_bytes()) {
            Ok(bytes) if !bytes.is_empty() => bytes,
            Ok(_) => {
                self.showToast("添加粘贴图片失败: 图片内容为空".to_string());
                return;
            }
            Err(error) => {
                self.showToast(format!("添加粘贴图片失败: {error}"));
                return;
            }
        };
        let fileSize = decoded.len() as i64;
        if payload.file_size > 0 && payload.file_size != fileSize {
            self.showToast("添加粘贴图片失败: 图片大小不一致".to_string());
            return;
        }
        let chatId = match self.attachmentChatId() {
            Ok(value) => value,
            Err(message) => {
                self.showToast(message);
                return;
            }
        };
        let result = async {
            let context = self.toolHandler.as_ref()
                .ok_or("Chat runtime is not ready for file attachments")?.getContext();
            crate::services::AttachmentTransferManager::AttachmentTransferManager::getInstance(&context)?
                .importBytesAttachment(chatId, fileName, &decoded).await
        }.await;
        let mut attachmentInfo = match result {
            Ok(value) => value,
            Err(message) => {
                self.showToast(message);
                return;
            }
        };
        if !attachmentInfo.fileName.ends_with(operit_store::FileSyncPolicy::REFERENCE_SUFFIX) {
            attachmentInfo.mimeType = mimeType;
        }
        self.completeAttachment(attachmentInfo, false, "已添加粘贴图片附件".to_string());
    }

    /// Captures and recognizes screen text through the configured system host.
    #[allow(non_snake_case)]
    async fn captureScreenContent(&mut self) {
        let mut toolHandler = self.runtimeToolHandler();
        let result = toolHandler
            .executeTool(AITool {
                name: "capture_screenshot".to_string(),
                parameters: Vec::new(),
            })
            .await;
        if !result.success {
            self.showToast(format!("添加屏幕内容失败: {}", toolFailureMessage(&result)));
            return;
        }

        let screenshotPath = result.result.toString().trim().to_string();
        if screenshotPath.is_empty() {
            self.showToast("添加屏幕内容失败: 截图失败".to_string());
            return;
        }

        let screenshotBytes = match self.filesystem.readFileBytes(&screenshotPath) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.showToast(format!("添加屏幕内容失败: {}", error.to_string()));
                return;
            }
        };
        let positionInfo = match image::load_from_memory(&screenshotBytes) {
            Ok(image) if image.width() > 0 && image.height() > 0 => {
                let width = image.width();
                let height = image.height();
                format!("【位置】full_screen; image_px={}x{}", width, height)
            }
            _ => "【位置】full_screen".to_string(),
        };

        let ocrText =
            OCRUtils::recognizeText(&toolHandler.getContext(), &screenshotPath, OCRQuality::HIGH).await;
        let ocrText = ocrText.trim().to_string();
        if ocrText.is_empty() {
            self.showToast("添加屏幕内容失败: 未识别到屏幕文字".to_string());
            return;
        }

        let captureId = format!("screen_ocr_{}", uuid::Uuid::new_v4());
        let content = format!("屏幕内容{positionInfo}\n\n{ocrText}\n\n{OCR_INLINE_INSTRUCTION}");
        let attachmentInfo = AttachmentInfo {
            vfsPath: None,
            nodeId: None,
            filePath: captureId,
            fileName: "screen_content.txt".to_string(),
            mimeType: "text/plain".to_string(),
            fileSize: content.len() as i64,
            content,
        };
        self.completeAttachment(attachmentInfo, false, "已添加屏幕内容".to_string());

        if let Err(error) = self.filesystem.deleteFile(&screenshotPath, false) {
            AppLogger::w(
                "ChatServiceCore",
                &format!("cannot remove captured screenshot: {}", error.to_string()),
            );
        }
    }

    /// Captures current notifications through the originating runtime's tool handler.
    #[allow(non_snake_case)]
    async fn captureNotifications(&mut self, limit: i32) {
        let mut toolHandler = self.runtimeToolHandler();
        let result = toolHandler
            .executeTool(AITool {
                name: "get_notifications".to_string(),
                parameters: vec![
                    ToolParameter {
                        name: "limit".to_string(),
                        value: limit.to_string(),
                    },
                    ToolParameter {
                        name: "include_ongoing".to_string(),
                        value: "true".to_string(),
                    },
                ],
            })
            .await;
        if !result.success {
            self.showToast(format!("添加当前通知失败: {}", toolFailureMessage(&result)));
            return;
        }

        let content = result.result.toString();
        let attachmentInfo = AttachmentInfo {
            vfsPath: None,
            nodeId: None,
            filePath: format!("notifications_{}", uuid::Uuid::new_v4()),
            fileName: "notifications.json".to_string(),
            mimeType: "application/json".to_string(),
            fileSize: content.len() as i64,
            content,
        };
        self.completeAttachment(attachmentInfo, false, "已添加当前通知".to_string());
    }

    /// Attaches current coordinates without requesting an implicit reverse-geocoding service.
    #[allow(non_snake_case)]
    async fn captureLocation(&mut self, highAccuracy: bool) {
        let mut toolHandler = self.runtimeToolHandler();
        let result = toolHandler
            .executeTool(AITool {
                name: "get_device_location".to_string(),
                parameters: vec![
                    ToolParameter {
                        name: "high_accuracy".to_string(),
                        value: highAccuracy.to_string(),
                    },
                    ToolParameter {
                        name: "timeout".to_string(),
                        value: "10".to_string(),
                    },
                    ToolParameter {
                        name: "include_address".to_string(),
                        value: "false".to_string(),
                    },
                ],
            })
            .await;
        if !result.success {
            self.showToast(format!("添加当前位置失败: {}", toolFailureMessage(&result)));
            return;
        }

        let content = result.result.toString();
        let attachmentInfo = AttachmentInfo {
            vfsPath: None,
            nodeId: None,
            filePath: format!("location_{}", uuid::Uuid::new_v4()),
            fileName: "location.json".to_string(),
            mimeType: "application/json".to_string(),
            fileSize: content.len() as i64,
            content,
        };
        self.completeAttachment(attachmentInfo, false, "已添加当前位置".to_string());
    }

    /// Prepares a package and replaces only its matching live attachment entry.
    #[allow(non_snake_case)]
    async fn attachPackageInternal(&mut self, packageName: &str) {
        if packageName.is_empty() {
            self.showToast(format!("添加包失败: {packageName}"));
            return;
        }

        let toolHandler = self.runtimeToolHandler();
        let packageManager = toolHandler.getOrCreatePackageManager();
        if RuntimePackageManager::prepareMcpPackage(&packageManager, packageName).await.is_err() {
            self.showToast(format!("添加包失败: {packageName}"));
            return;
        }
        let isStandardPackage;
        let isSkillPackage;
        let isMcpPackage;
        {
            let packageManagerGuard = packageManager.load_full();
            isStandardPackage = packageManagerGuard
                .getAvailablePackages()
                .contains_key(packageName)
                && !packageManagerGuard.isToolPkgContainer(packageName);
            isMcpPackage = packageManagerGuard
                .getAvailableServerPackages()
                .contains_key(packageName);
        }
        isSkillPackage =
            SkillRepository::getInstance(&toolHandler.getContext(), toolHandler.runtimeSupport())
                .getAiVisibleSkillPackages()
                .contains_key(packageName);

        if !isStandardPackage && !isSkillPackage && !isMcpPackage {
            self.showToast(format!("添加包失败: {packageName}"));
            return;
        }

        if isStandardPackage {
            let enabled = operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packageManager, |owner| owner.enablePackage(packageName)).await;
            enabled.await;
        }
        let packageContent = {
            operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packageManager, |owner| owner.usePackage(packageName)).await
        };
        if isPackageAttachmentError(packageName, &packageContent) {
            self.showToast(format!("添加包失败: {packageName}"));
            return;
        }

        let attachmentInfo = AttachmentInfo {
            vfsPath: None,
            nodeId: None,
            filePath: packageAttachmentPath(packageName),
            fileName: packageAttachmentDisplayName(packageName),
            mimeType: "text/plain".to_string(),
            fileSize: packageContent.len() as i64,
            content: packageContent,
        };
        self.completeAttachment(attachmentInfo, true, format!("已添加包: {packageName}"));
    }

    /// Adds a workspace mention as an in-memory plain-text attachment.
    #[allow(non_snake_case)]
    async fn attachWorkspaceMentionInternal(&mut self, relativePath: &str) -> Result<String, String> {
        let normalizedRelativePath = VfsPath::normalizeRelativePath(relativePath)?;
        if normalizedRelativePath.is_empty() {
            return Err("无法添加工作区引用: 路径为空".to_string());
        }
        let chatId = self.attachmentChatId()?;
        let handler = self.runtimeToolHandler();
        let service = crate::services::WorkspaceService::WorkspaceService::new(&handler.getContext(), handler.clone());
        let (mimeType, content) = service.workspaceMentionContent(&chatId, &normalizedRelativePath).await?;
        let attachmentInfo = AttachmentInfo {
            vfsPath: None,
            nodeId: None,
            filePath: workspaceMentionAttachmentPath(&normalizedRelativePath),
            fileName: normalizedRelativePath.clone(),
            mimeType,
            fileSize: content.len() as i64,
            content,
        };
        self.appendAttachment(attachmentInfo, true)?;
        Ok(normalizedRelativePath)
    }

    /// Copies a selected file into its chat-owned attachment directory.
    #[allow(non_snake_case)]
    fn createAttachmentInfo(&self, filePath: &str) -> Result<AttachmentInfo, String> {
        let chatId = self.attachmentChatId()?;
        let source = resolveAttachmentPath(filePath)?.to_string_lossy().into_owned();
        let context = self.toolHandler.as_ref().ok_or("Chat runtime is not ready for file attachments")?.getContext();
        crate::services::AttachmentTransferManager::AttachmentTransferManager::getInstance(&context)?.importNativeAttachment(chatId, source)
    }
}
