//! Handles image preview requests carried by the binary file tool.

use super::{fileExtension, parameterBool, AITool, StandardFileSystemTools, ToolResult};
use operit_util::ImageBitmapLimiter::ImageBitmapLimiter;

impl StandardFileSystemTools {
    /// Dispatches the existing binary request to the requested reader.
    pub async fn dispatchBinaryRead(&self, tool: &AITool) -> ToolResult {
        if !parameterBool(tool, "image_thumbnail") {
            return self.readFileBinary(tool).await;
        }

        self.readBinaryContent(tool, |vfs, path| async move {
            // Preserve vector and animated sources for the display codec.
            match fileExtension(&path).as_str() {
                "jpg" | "jpeg" | "png" | "bmp" | "heic" | "heif" => {
                    ImageBitmapLimiter::read_thumbnail(move || vfs.readFileBytes(&path)).await
                }
                _ => vfs.readFileBytes(&path),
            }
        })
        .await
    }
}
