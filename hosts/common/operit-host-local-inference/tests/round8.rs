use operit_host_contract::{FileInfo, FileSource, HostError, HostResult, LocalInferenceHost};
use operit_host_local_inference::NativeLocalInferenceHost;
use std::path::PathBuf;

struct Artifact {
    path: PathBuf,
    corrupt: bool,
}

impl FileSource for Artifact {
    /// Supplies a virtual identity for the local test fixture.
    fn vfsPath(&self) -> &str {
        "/round8/artifact"
    }

    /// Reads the real fixture, optionally changing one byte without changing its length.
    fn readBytes(&self) -> HostResult<Vec<u8>> {
        let mut bytes = std::fs::read(&self.path).map_err(|err| HostError::new(err.to_string()))?;
        if self.corrupt {
            bytes[0] ^= 1;
        }
        Ok(bytes)
    }

    /// Rejects reads outside the capability exercised by this test.
    fn readBytesRange(&self, _: u64, _: usize) -> HostResult<Vec<u8>> {
        Err(HostError::new("Use readBytes for the privacy fixture"))
    }

    /// Rejects metadata access for this fixture.
    fn fileInfo(&self) -> HostResult<FileInfo> {
        Err(HostError::new("Privacy fixtures do not provide metadata"))
    }

    /// Rejects native path resolution for this fixture.
    fn nativePath(&self) -> HostResult<String> {
        Err(HostError::new(
            "Privacy fixtures do not provide native paths",
        ))
    }
}

/// Checks real round-eight inference through the Host contract, including overflow and UTF-8 offsets.
#[test]
#[ignore = "set OPERIT_ROUND8_DIR to the round-eight TinyBERT export directory"]
fn round8_detects_privacy() {
    let root = PathBuf::from(std::env::var_os("OPERIT_ROUND8_DIR").expect("Set OPERIT_ROUND8_DIR"));
    let mut model = Artifact {
        path: root.join("model.int8_weights.onnx"),
        corrupt: false,
    };
    let mut tokenizer = Artifact {
        path: root.join("tokenizer/tokenizer.json"),
        corrupt: false,
    };
    let host = NativeLocalInferenceHost::new();
    let host: &dyn LocalInferenceHost = &host;
    let filler = "这是一段普通说明。";
    let text = format!(
        "{}联系人张三。{}邮箱是 alice@example.com。",
        filler.repeat(11),
        filler.repeat(4)
    );
    let short = "联系人张三。";
    let detections = host
        .detectLocalPrivacy(
            &model,
            &tokenizer,
            &[short.into(), String::new(), text.clone(), short.repeat(30)],
        )
        .unwrap();
    assert_eq!(detections.len(), 4);
    assert_eq!(detections[3].tokens, 180);
    assert_eq!(detections[0].tokens, 6);
    assert_eq!(detections[1].tokens, 0);
    assert_eq!(
        detections[0].spans,
        [("联系人".len(), "联系人张三".len(), "PER".into())]
    );
    assert!(detections[1].spans.is_empty());
    for (entity, label) in [("张三", "PER"), ("alice@example.com", "EMAIL")] {
        let start = text.find(entity).unwrap();
        let expected = (start, start + entity.len(), label.into());
        assert!(
            detections[2].spans.contains(&expected),
            "Missing {expected:?} in {:?}",
            detections[2].spans
        );
    }

    model.corrupt = true;
    let error = host
        .detectLocalPrivacy(&model, &tokenizer, &[])
        .unwrap_err();
    assert!(error
        .to_string()
        .contains("integrity check failed for model.int8_weights.onnx"));
    model.corrupt = false;
    tokenizer.corrupt = true;
    let error = host
        .detectLocalPrivacy(&model, &tokenizer, &[])
        .unwrap_err();
    assert!(error
        .to_string()
        .contains("integrity check failed for tokenizer.json"));
}
