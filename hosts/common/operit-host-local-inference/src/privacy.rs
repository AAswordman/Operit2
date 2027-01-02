use arc_swap::{ArcSwap, ArcSwapOption};
use operit_host_contract::{FileSource, HostError, HostResult, LocalPrivacyDetection};
use operit_local_models::{
    LocalModelCatalog::LocalModelCatalog, LocalModelManifest::LocalModelFile,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::Arc;
use tokenizers::{Encoding, Tokenizer, TruncationParams};
use tract_onnx::pb::{tensor_proto::DataType, GraphProto, NodeProto, TensorProto};
use tract_onnx::prelude::*;
use tract_onnx::tract_core::internal::{bail, ensure, format_err};
use tract_onnx::tract_core::tract_linalg::multithread::Executor;

const WINDOW: usize = 128;
const STRIDE: usize = 32;
// Export order is O, then B/I pairs for each entity in export.json.
const LABELS: [&str; 13] = [
    "PER",
    "LOC",
    "ORG",
    "USER",
    "HOST",
    "SECRET",
    "EMAIL",
    "PHONE",
    "ID",
    "ACCOUNT",
    "URL",
    "PATH",
    "SENSITIVE",
];
const CLASSES: usize = 1 + LABELS.len() * 2;

// 4,096 × 128 × 27 f32 scores occupy at most 54 MiB of tensor data.
const MAX_WINDOWS: usize = 4096;
type WindowKey = [u8; 32];

#[derive(Clone, Default)]
struct WindowCache {
    logits: im::HashMap<WindowKey, Arc<Tensor>>,
    order: im::Vector<WindowKey>,
}

struct Classifier {
    model: TypedRunnableModel<TypedModel>,
    tokenizer: Tokenizer,
    windows: ArcSwap<WindowCache>,
}

/// Verifies both capabilities on every call, including calls with no input texts.
pub(super) fn detect(
    model: &dyn FileSource,
    tokenizer: &dyn FileSource,
    texts: &[String],
) -> HostResult<Vec<LocalPrivacyDetection>> {
    let catalog = LocalModelCatalog::redaction();
    let [modelFile, tokenizerFile, ..] = catalog.files.as_slice() else {
        return Err(HostError::new("Privacy model catalog is incomplete"));
    };
    let model = readVerified(model, modelFile)?;
    let tokenizer = readVerified(tokenizer, tokenizerFile)?;
    let classifier = verifiedClassifier(model, tokenizer)?;
    texts
        .iter()
        .map(|text| detectText(&classifier, text))
        .collect()
}

/// Publishes one plan and tokenizer for the catalog's pinned pair of SHA-256 digests.
fn verifiedClassifier(model: Vec<u8>, tokenizer: Vec<u8>) -> HostResult<Arc<Classifier>> {
    static CLASSIFIER: ArcSwapOption<Classifier> = ArcSwapOption::const_empty();
    if let Some(classifier) = CLASSIFIER.load_full() {
        return Ok(classifier);
    }
    let mut tokenizer = Tokenizer::from_bytes(tokenizer)
        .map_err(|_| HostError::new("Invalid privacy tokenizer"))?;
    tokenizer
        .with_truncation(Some(TruncationParams {
            max_length: WINDOW,
            stride: STRIDE,
            ..Default::default()
        }))
        .map_err(|_| HostError::new("Invalid privacy tokenizer window"))?;
    // Pad the three tensors directly to keep tokenizers' parallel padding out of this worker.
    tokenizer.with_padding(None);
    let model = loadModel(model)
        .map_err(|error| HostError::new(format!("Cannot load privacy ONNX model: {error:#}")))?;
    let classifier = Arc::new(Classifier {
        model,
        tokenizer,
        windows: ArcSwap::default(),
    });
    // Concurrent cold starts use the same winner without waiting for another worker.
    let previous = CLASSIFIER.compare_and_swap(&None::<Arc<Classifier>>, Some(classifier.clone()));
    Ok(previous.as_ref().cloned().unwrap_or(classifier))
}

/// Reads and verifies the exact bytes that will be parsed for inference.
fn readVerified(source: &dyn FileSource, file: &LocalModelFile) -> HostResult<Vec<u8>> {
    let bytes = source.readBytes()?;
    if bytes.len() as u64 != file.byteSize
        || !file
            .sha256
            .eq_ignore_ascii_case(&format!("{:x}", Sha256::digest(&bytes)))
    {
        return Err(HostError::new(format!(
            "Privacy artifact integrity check failed for {}",
            file.relativePath
        )));
    }
    Ok(bytes)
}

/// Loads the verified round-eight ONNX graph into a single-threaded tract plan.
fn loadModel(bytes: Vec<u8>) -> TractResult<TypedRunnableModel<TypedModel>> {
    let onnx = onnx();
    let mut proto = onnx.proto_model_for_read(&mut bytes.as_slice())?;
    drop(bytes);
    let graph = proto
        .graph
        .as_mut()
        .ok_or_else(|| format_err!("Missing ONNX graph"))?;
    foldWeights(graph)?;
    let model = onnx.model_for_proto_model(&proto)?;
    drop(proto);
    let model = model.into_optimized()?;
    SimplePlan::new_with_options(
        model,
        &PlanOptions {
            executor: Some(Executor::SingleThread),
            ..Default::default()
        },
    )
}

/// Folds constant per-channel DequantizeLinear nodes, which tract treats as per-tensor.
fn foldWeights(graph: &mut GraphProto) -> TractResult<()> {
    let mut tensors: BTreeMap<_, _> = std::mem::take(&mut graph.initializer)
        .into_iter()
        .map(|tensor| (tensor.name.clone(), tensor))
        .collect();
    for node in std::mem::take(&mut graph.node) {
        if node.op_type == "DequantizeLinear" {
            let tensor = unpackWeight(&node, &mut tensors)?;
            tensors.insert(tensor.name.clone(), tensor);
        } else {
            graph.node.push(node);
        }
    }
    graph.initializer = tensors.into_values().collect();
    Ok(())
}

/// Expands one signed INT8 matrix using the export's per-row or per-column scale and zero point.
fn unpackWeight(
    node: &NodeProto,
    tensors: &mut BTreeMap<String, TensorProto>,
) -> TractResult<TensorProto> {
    let [weight, scale, zero] = node.input.as_slice() else {
        bail!("Invalid privacy DequantizeLinear inputs");
    };
    let [output] = node.output.as_slice() else {
        bail!("Invalid privacy DequantizeLinear output");
    };
    let [axis] = node.attribute.as_slice() else {
        bail!("Missing privacy DequantizeLinear axis");
    };
    ensure!(
        axis.name == "axis" && matches!(axis.i, 0 | 1),
        "Invalid privacy quantization axis"
    );
    let axis = axis.i as usize;
    let mut take = |name: &str| {
        tensors
            .remove(name)
            .ok_or_else(|| format_err!("Missing privacy weight initializer {name}"))
    };
    let weight = take(weight)?;
    let scale = take(scale)?;
    let zero = take(zero)?;
    ensure!(weight.dims.len() == 2, "Expected a privacy weight matrix");
    let rows = usize::try_from(weight.dims[0])?;
    let columns = usize::try_from(weight.dims[1])?;
    let channels = weight.dims[axis];
    let channelCount = usize::try_from(channels)?;
    ensure!(
        weight.data_type == DataType::Int8 as i32
            && scale.data_type == DataType::Float as i32
            && zero.data_type == DataType::Int8 as i32
            && scale.dims == [channels]
            && zero.dims == [channels]
            && rows.checked_mul(columns) == Some(weight.raw_data.len())
            && channelCount.checked_mul(4) == Some(scale.raw_data.len())
            && zero.raw_data.len() == channelCount,
        "Invalid privacy quantized weight layout"
    );
    let scales: Vec<_> = scale
        .raw_data
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        .collect();
    let raw_data = weight
        .raw_data
        .iter()
        .enumerate()
        .flat_map(|(index, &value)| {
            let channel = if axis == 0 {
                index / columns
            } else {
                index % columns
            };
            let centered = i16::from(value as i8) - i16::from(zero.raw_data[channel] as i8);
            (f32::from(centered) * scales[channel]).to_le_bytes()
        })
        .collect();
    Ok(TensorProto {
        name: output.clone(),
        dims: weight.dims,
        data_type: DataType::Float as i32,
        raw_data,
        ..Default::default()
    })
}

/// Keys the three unpadded u32 sequences that uniquely determine the padded i64 tensors.
fn windowKey(inputs: [&[u32]; 3]) -> WindowKey {
    let mut hash = Sha256::new();
    for values in inputs {
        hash.update(values.len().to_le_bytes());
        hash.update(bytemuck::cast_slice::<u32, u8>(values));
    }
    hash.finalize().into()
}

/// Shares the original f32 output tensor, independent of the source text and byte offsets.
fn windowLogits(classifier: &Classifier, window: &Encoding) -> HostResult<Arc<Tensor>> {
    let inputs = [
        window.get_ids(),
        window.get_attention_mask(),
        window.get_type_ids(),
    ];
    let key = windowKey(inputs);
    if let Some(logits) = classifier.windows.load().logits.get(&key) {
        return Ok(logits.clone());
    }
    let inputs = inputs
        .into_iter()
        .map(windowTensor)
        .collect::<TractResult<TVec<_>>>()
        .map_err(|_| HostError::new("Invalid privacy model inputs"))?;
    let mut outputs = classifier
        .model
        .run(inputs)
        .map_err(|_| HostError::new("Privacy ONNX inference failed"))?;
    let [output] = outputs.as_slice() else {
        return Err(HostError::new("Unexpected privacy model outputs"));
    };
    if output.shape() != [1, WINDOW, CLASSES] {
        return Err(HostError::new("Unexpected privacy logits shape"));
    }
    let logits = outputs.pop().unwrap().into_arc_tensor();
    // Persistent collections share untouched nodes. A racing insertion never repeats inference.
    classifier.windows.rcu(|current| {
        if current.logits.contains_key(&key) {
            return current.clone();
        }
        let mut next = (**current).clone();
        if next.order.len() == MAX_WINDOWS {
            let oldest = next.order.pop_front().unwrap();
            next.logits.remove(&oldest);
        }
        next.order.push_back(key);
        next.logits.insert(key, logits.clone());
        Arc::new(next)
    });
    Ok(logits)
}

/// Accumulates overlapping predictions using the current text's UTF-8 byte ranges.
fn detectText(classifier: &Classifier, text: &str) -> HostResult<LocalPrivacyDetection> {
    let encoding = classifier
        .tokenizer
        .encode(text, true)
        .map_err(|_| HostError::new("Privacy tokenization failed"))?;
    let mut votes = BTreeMap::<_, [f32; CLASSES]>::new();
    let mut decoder = SpanDecoder::default();
    let mut tokens = 0;
    for window in std::iter::once(&encoding).chain(encoding.get_overflowing()) {
        let Some(&first) = window
            .get_offsets()
            .iter()
            .find(|(start, end)| start != end)
        else {
            continue;
        };
        // WordPiece windows advance in source order. Keep the overlap and the active BIO span.
        let overlap = votes.split_off(&first);
        decoder.consume(std::mem::replace(&mut votes, overlap));
        let logits = windowLogits(classifier, window)?;
        let scores = logits
            .as_slice::<f32>()
            .map_err(|_| HostError::new("Invalid privacy logits type"))?;
        for (&(start, end), scores) in window
            .get_offsets()
            .iter()
            .zip(scores.chunks_exact(CLASSES))
        {
            if start == end {
                continue;
            }
            tokens += 1;
            if start > end || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
                return Err(HostError::new("Invalid privacy token byte offsets"));
            }
            for (sum, &score) in votes
                .entry((start, end))
                .or_insert([0.0; CLASSES])
                .iter_mut()
                .zip(scores)
            {
                *sum += score;
                if !sum.is_finite() {
                    return Err(HostError::new("Non-finite privacy logits"));
                }
            }
        }
    }
    decoder.consume(votes);
    decoder.finishSpan();
    // Each overflow repeats STRIDE text tokens. Special tokens have empty offsets.
    Ok(LocalPrivacyDetection {
        tokens: (tokens - STRIDE * encoding.get_overflowing().len()) as u64,
        spans: decoder.spans,
    })
}

/// Builds a right-padded int64 input with round-eight's pad ID and type ID of zero.
fn windowTensor(values: &[u32]) -> TractResult<TValue> {
    ensure!(values.len() <= WINDOW, "Oversized privacy token window");
    let mut padded = [0i64; WINDOW];
    for (slot, &value) in padded.iter_mut().zip(values) {
        *slot = i64::from(value);
    }
    Ok(Tensor::from_shape(&[1, WINDOW], &padded)?.into())
}

#[derive(Default)]
struct SpanDecoder {
    spans: Vec<(usize, usize, String)>,
    active: Option<(usize, usize, &'static str)>,
}

impl SpanDecoder {
    /// Decodes finalized votes, starting a span on B or on I without a matching active label.
    fn consume(&mut self, votes: BTreeMap<(usize, usize), [f32; CLASSES]>) {
        for ((start, end), scores) in votes {
            let best =
                (1..CLASSES).fold(0, |best, i| if scores[i] > scores[best] { i } else { best });
            if best == 0 {
                self.finishSpan();
                continue;
            }
            let label = LABELS[(best - 1) / 2];
            if best % 2 == 0 {
                if let Some((_, activeEnd, activeLabel)) = &mut self.active {
                    if *activeLabel == label {
                        *activeEnd = end;
                        continue;
                    }
                }
            }
            self.finishSpan();
            self.active = Some((start, end, label));
        }
    }

    /// Emits the active span once its final token has been decoded.
    fn finishSpan(&mut self) {
        if let Some((start, end, label)) = self.active.take() {
            self.spans.push((start, end, label.to_owned()));
        }
    }
}
