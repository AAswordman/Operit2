use operit_host_api::AtomicCounter::AtomicU64;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::Ordering;
use arc_swap::ArcSwapOption;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::AppLogger::AppLogger;
use crate::ImagePoolManager::{decode_base64, encode_base64};

const TAG: &str = "MediaPoolManager";
const MAX_INPUT_BYTES: usize = 20 * 1024 * 1024;

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct MediaData {
    pub base64: String,
    pub mime_type: String,
}

#[derive(Debug, Clone)]
struct PoolState {
    max_pool_size: usize,
    media_pool: HashMap<String, Arc<MediaData>>,
    order: VecDeque<String>,
}

impl Default for PoolState {
    fn default() -> Self {
        Self {
            max_pool_size: DEFAULT_POOL_SIZE,
            media_pool: HashMap::new(),
            order: VecDeque::new(),
        }
    }
}

const DEFAULT_POOL_SIZE: usize = 12;
static STATE: ArcSwapOption<PoolState> = ArcSwapOption::const_empty();
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// Publishes a complete pool update, recomputing only when another update wins the race.
fn update_state(mut update: impl FnMut(&mut PoolState)) {
    STATE.rcu(|current| {
        let mut next = current.as_deref().cloned().unwrap_or_default();
        update(&mut next);
        Some(Arc::new(next))
    });
}

pub struct MediaPoolManager;

impl MediaPoolManager {
    /// Sets the maximum number of media entries retained in memory.
    pub fn set_max_pool_size(value: usize) {
        if value > 0 {
            update_state(|state| state.max_pool_size = value);
            AppLogger::v_with_level(TAG, &format!("pool size limit updated: {value}"), crate::AppLogger::VERBOSE_LEVEL_4);
        }
    }

    /// Registers media bytes for model input.
    pub fn add_media_bytes(bytes: &[u8], mime_type: &str) -> String {
        if bytes.is_empty() {
            AppLogger::e(TAG, "media bytes must not be empty");
            return "error".to_string();
        }
        if bytes.len() > MAX_INPUT_BYTES {
            AppLogger::e(
                TAG,
                &format!("media input too large: bytes={}", bytes.len()),
            );
            return "error".to_string();
        }
        Self::insert(MediaData {
            base64: encode_base64(&bytes),
            mime_type: mime_type.to_string(),
        })
    }

    pub fn add_media_from_base64(base64: &str, mime_type: &str) -> String {
        let bytes = decode_base64(base64);
        if bytes.is_empty() {
            AppLogger::e(TAG, "media base64 must decode to non-empty bytes");
            return "error".to_string();
        }
        if bytes.len() > MAX_INPUT_BYTES {
            AppLogger::e(
                TAG,
                &format!("media base64 decoded too large: bytes={}", bytes.len()),
            );
            return "error".to_string();
        }
        Self::insert(MediaData {
            base64: encode_base64(&bytes),
            mime_type: mime_type.to_string(),
        })
    }

    pub fn get_media(id: &str) -> Option<MediaData> {
        STATE.load().as_ref()?.media_pool.get(id).map(|data| (**data).clone())
    }

    pub fn remove_media(id: &str) {
        update_state(|state| {
            state.media_pool.remove(id);
            state.order.retain(|item| item != id);
        });
    }

    fn insert(data: MediaData) -> String {
        let id = new_id();
        let data = Arc::new(data);
        update_state(|state| {
            state.order.push_back(id.clone());
            state.media_pool.insert(id.clone(), data.clone());
            trim(state);
        });
        id
    }
}

/// Evicts the oldest registrations until the configured capacity is met.
fn trim(state: &mut PoolState) {
    while state.media_pool.len() > state.max_pool_size {
        if let Some(id) = state.order.pop_front() {
            state.media_pool.remove(&id);
        } else {
            break;
        }
    }
}

fn new_id() -> String {
    let millis = operit_host_api::TimeUtils::currentTimeMillisU128();
    let sequence = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    format!("{millis:x}-{sequence:x}")
}
