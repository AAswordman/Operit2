//! Revocable, opaque reference to one application window. It is never a
//! display id. Capture and input resolve it on the source node, including
//! after reconnect, and must still find the original process and grant.
use operit_host_api::{AgentDesktopWindow, HostRuntimeTaskSchedulerHost, UiAutomation::UiAutomationHost};
use std::sync::{Arc, Weak, atomic::{AtomicBool, Ordering}};
use arc_swap::ArcSwapOption;

const PREFIX: &str = "moss-codex:";
const ENDED: &str = "Codex desktop access ended.";
static CURRENT: ArcSwapOption<Binding> = ArcSwapOption::const_empty();

pub(crate) struct Binding {
    key: String,
    peer: String,
    window: Arc<dyn AgentDesktopWindow>,
    source: Weak<dyn UiAutomationHost>,
    clock: Arc<dyn HostRuntimeTaskSchedulerHost>,
    allowed: Box<dyn Fn() -> bool + Send + Sync>,
    active: AtomicBool,
}

impl Binding {
    fn check(&self) -> Result<(), String> {
        if !self.active.load(Ordering::Acquire) || !(self.allowed)() {
            self.active.store(false, Ordering::Release);
            return Err(ENDED.into());
        }
        Ok(())
    }

    fn native(&self) -> Result<String, String> {
        self.check()?;
        self.window.verified_window_id().map_err(|_| {
            self.active.store(false, Ordering::Release);
            ENDED.to_string()
        })
    }
}

pub(crate) fn bind(
    window: Arc<dyn AgentDesktopWindow>, source: &Arc<dyn UiAutomationHost>,
    clock: Arc<dyn HostRuntimeTaskSchedulerHost>, peer: String,
    allowed: impl Fn() -> bool + Send + Sync + 'static,
) -> Result<String, String> {
    let key = format!("{PREFIX}{}", uuid::Uuid::new_v4());
    let binding = Arc::new(Binding {
        key: key.clone(), peer, window, source: Arc::downgrade(source), clock,
        allowed: Box::new(allowed), active: AtomicBool::new(true),
    });
    binding.native()?;
    if let Some(old) = CURRENT.swap(Some(binding)) {
        old.active.store(false, Ordering::Release);
    }
    Ok(key)
}

pub(super) fn allows_peer(key: &str, peer: &str) -> bool {
    CURRENT.load_full().is_some_and(|binding| binding.key == key
        && binding.peer == peer && binding.check().is_ok())
}

#[derive(Clone)]
pub(super) enum Target {
    Native(Option<String>),
    Agent(Arc<Binding>),
}

impl Target {
    pub(super) fn resolve(
        id: Option<String>, source: Option<&Arc<dyn UiAutomationHost>>,
    ) -> Result<Self, String> {
        let Some(key) = id.as_deref().filter(|s| s.starts_with(PREFIX)) else {
            return Ok(Self::Native(id));
        };
        let binding = CURRENT.load_full().ok_or(ENDED)?;
        let owner = binding.source.upgrade().ok_or(ENDED)?;
        if binding.key != key || !source.is_some_and(|s| Arc::ptr_eq(s, &owner)) {
            return Err(ENDED.into());
        }
        binding.check()?;
        Ok(Self::Agent(binding))
    }

    pub(super) fn native_id(&self) -> Result<Option<String>, String> {
        match self {
            Self::Native(id) => Ok(id.clone()),
            Self::Agent(binding) => binding.native().map(Some),
        }
    }

    pub(super) fn ensure_live(&self) -> Result<(), String> {
        if let Self::Agent(binding) = self { binding.native()?; }
        Ok(())
    }

    pub(super) fn label(&self) -> Option<&str> {
        match self {
            Self::Native(id) => id.as_deref(),
            Self::Agent(_) => Some("Codex"),
        }
    }

    pub(super) async fn expired(&self) {
        let Self::Agent(binding) = self else { return std::future::pending().await };
        while binding.native().is_ok() {
            if binding.clock.waitForHostRuntimeDelay(500).await.is_err() { break; }
        }
    }
}

#[test]
fn unknown_window_never_becomes_a_desktop() {
    assert!(Target::resolve(Some("moss-codex:unknown".into()), None).is_err());
    assert_eq!(Target::resolve(Some("123".into()), None).unwrap().native_id().unwrap(), Some("123".into()));
}
