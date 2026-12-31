use super::*;
use operit_model::PluginExtensionTarget::PluginExtensionTarget;
use serde_json::Value;

impl ChatHistoryManager {
    /// Reserves one execution generation without freezing persisted conversation configuration.
    pub async fn beginChatExecution(
        &self,
        chatId: &str,
    ) -> ChatHistoryManagerResult<crate::ChatExecutionLease::ChatExecutionLease> {
        Ok(self.database.store().beginChatExecution(chatId).await?)
    }

    /// Reads one authenticated owner's object from an exact persisted record.
    pub async fn readPluginExtension(
        &self,
        owner: &str,
        target: &PluginExtensionTarget,
    ) -> ChatHistoryManagerResult<Option<Value>> {
        if owner.trim().is_empty() {
            return Err(ChatHistoryManagerError::IllegalArgument(
                "Plugin extension owner must be nonempty".to_string(),
            ));
        }
        Ok(self.readPluginExtensions(target).await?.get(owner).cloned())
    }

    /// Updates only one owner namespace with transactionally recorded sync state.
    pub async fn writePluginExtension(
        &self,
        owner: &str,
        target: &PluginExtensionTarget,
        value: Value,
    ) -> ChatHistoryManagerResult<()> {
        self.syncStore
            .mutatePluginExtension(owner, target, Some(value)).await?;
        Ok(())
    }

    /// Removes only the requesting owner's namespace and returns whether it existed.
    pub async fn deletePluginExtension(
        &self,
        owner: &str,
        target: &PluginExtensionTarget,
    ) -> ChatHistoryManagerResult<bool> {
        Ok(self.syncStore.mutatePluginExtension(owner, target, None).await?)
    }

    /// Loads the complete generic map for internal lifecycle drafts without interpreting plugin data.
    pub async fn readPluginExtensions(
        &self,
        target: &PluginExtensionTarget,
    ) -> ChatHistoryManagerResult<BTreeMap<String, Value>> {
        Ok(self.syncStore.readPluginExtensions(target).await?)
    }

    /// Loads one exact revision's persisted fields and parts without consulting the selected revision or role name.
    pub async fn loadChatMessageVariant(
        &self,
        chatId: &str,
        messageTimestamp: i64,
        variantIndex: i32,
    ) -> ChatHistoryManagerResult<ChatMessage> {
        let target = PluginExtensionTarget::Message {
            chatId: chatId.to_string(),
            messageTimestamp,
            variantIndex,
        };
        target
            .validate()
            .map_err(ChatHistoryManagerError::IllegalArgument)?;
        let snapshot = self.messageDao.getSnapshot(
            chatId,
            "SELECT * FROM messages WHERE chatId = ?1 AND timestamp = ?2",
            sqliteParams![chatId, messageTimestamp],
            SnapshotParts::All,
        ).await?;
        let base = snapshot.messages.into_iter().next().ok_or_else(|| {
            ChatHistoryManagerError::IllegalArgument(format!(
                "Message does not exist: {chatId}:{messageTimestamp}"
            ))
        })?;
        let variants = snapshot.variants;
        let parts: Vec<_> = snapshot
            .parts
            .into_iter()
            .filter(|part| part.variantIndex == variantIndex)
            .map(MessagePartEntity::intoMessagePart)
            .collect();
        if variantIndex == 0 {
            let mut message = base.toChatMessage(parts);
            message.selectedVariantIndex = 0;
            message.variantCount = variants.len() as i32 + 1;
            return Ok(message);
        }
        let variant = variants
            .iter()
            .find(|variant| variant.variantIndex == variantIndex)
            .ok_or_else(|| {
                ChatHistoryManagerError::IllegalArgument(format!(
                    "Variant does not exist: {chatId}:{messageTimestamp}:{variantIndex}"
                ))
            })?;
        Ok(variant.applyTo(
            base.toChatMessage(Vec::new()),
            parts,
            variants.len() as i32 + 1,
        ))
    }
}
