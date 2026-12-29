use super::*;
use operit_tools::runtime_support::{RuntimeCoreNodeRouteState, RuntimeCoreNodeStatus};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Performance {
    successes: u32,
    attempts: u32,
    average_ms: i64,
    updated: i64,
}

impl Performance {
    fn record(&mut self, success: bool, elapsed: i64, now: i64) {
        if now - self.updated >= 30 * DAY {
            *self = Self::default();
        }
        if self.attempts >= 32 {
            self.successes /= 2;
            self.attempts /= 2;
        }
        self.attempts += 1;
        self.successes += u32::from(success);
        self.average_ms += (elapsed.clamp(0, 120_000) - self.average_ms) / i64::from(self.attempts);
        self.updated = now;
    }
}

fn available(node: &RuntimeCoreNodeStatus) -> bool {
    node.reachable
        && node.canExecute
        && operit_tools::tools::MossBrowserTool::supports_browser(&node.platform)
}

pub(crate) fn browser_devices(routes: &RuntimeCoreNodeRouteState) -> Value {
    let devices = routes
        .nodes
        .iter()
        .filter(|node| available(node))
        .map(|node| json!({"nodeId": node.nodeId, "name": node.displayName, "platform": node.platform}))
        .collect::<Vec<_>>();
    json!({"devices": devices})
}

fn choose(data: &Preferences, routes: &RuntimeCoreNodeRouteState, now: i64) -> Result<String, String> {
    if edits::conflicts(data).contains("routes/browser") {
        return Err(edits::CONFLICT.into());
    }
    if let Some(preferred) = get(data, "routes/browser")?.filter(|item| item.visible(true, now)) {
        return routes
            .nodes
            .iter()
            .find(|node| node.nodeId == preferred.text && available(node))
            .map(|node| node.nodeId.clone())
            .ok_or_else(|| {
                "The preferred browser device is unavailable.".into()
            });
    }
    if routes.nodes.iter().any(|node| node.nodeId == routes.currentNodeId && available(node)) {
        return Ok(routes.currentNodeId.clone());
    }
    let meta = state(data)?;
    let candidates = routes.nodes.iter().filter(|node| available(node));
    let mut scored = candidates
        .map(|node| {
            let sample = meta
                .browser
                .get(&node.nodeId)
                .filter(|sample| sample.updated + 30 * DAY > now && meta.learning);
            let score = match sample {
                Some(sample) => (
                    (sample.successes + 1) * 1000 / (sample.attempts + 2),
                    -sample.average_ms,
                ),
                None => (500, 0),
            };
            (score, node)
        })
        .collect::<Vec<_>>();
    scored.sort_by(|(left, a), (right, b)| right.cmp(left)
        .then_with(|| a.relayHops.unwrap_or_default().cmp(&b.relayHops.unwrap_or_default()))
        .then_with(|| a.nodeId.cmp(&b.nodeId)));
    scored.first().map(|(_, node)| node.nodeId.clone())
        .ok_or_else(|| "No online browser device can execute this task.".into())
}

pub(crate) fn browser_node(storage: Storage, routes: &RuntimeCoreNodeRouteState) -> Result<String, String> {
    let data = store(storage).data().map_err(|err| err.to_string())?;
    choose(&data, routes, currentTimeMillis())
}

pub(crate) fn record_browser(
    storage: Storage,
    node: &str,
    success: bool,
    elapsed: i64,
) -> Result<(), String> {
    let now = currentTimeMillis();
    let path = format!("routes/observed/{node}");
    let hash = fingerprint(&path);
    let meta = state(&store(storage.clone()).data().map_err(|err| err.to_string())?)?;
    if !meta.learning || meta.forgotten.contains(&hash) {
        return Ok(());
    }
    write(storage, |data, meta| {
        if !meta.learning || meta.forgotten.contains(&hash) {
            return Ok(());
        }
        let sample = meta.browser.entry(node.to_string()).or_default();
        sample.record(success, elapsed, now);
        let entry = Entry {
            path,
            text: format!(
                "浏览器导航成功 {}/{} 次，平均耗时 {} ms。",
                sample.successes, sample.attempts, sample.average_ms
            ),
            shared: false,
            confirmed: true,
            source: Origin::Learned,
            version: 0,
            updated_at: now,
            expires_at: Some(now + 30 * DAY),
            evidence: vec![now],
            supporting: Vec::new(),
            observations: Vec::new(),
            feedback: None,
            history: Vec::new(),
        };
        save(data, entry, None).map(|_| ())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str) -> RuntimeCoreNodeStatus {
        RuntimeCoreNodeStatus {
            nodeId: id.into(),
            displayName: id.into(),
            userName: String::new(),
            platform: "windows".into(),
            model: String::new(),
            reachable: true,
            canExecute: true,
            relayHops: None,
            relayPath: None,
        }
    }

    #[test]
    fn only_live_devices_compete_and_explicit_preferences_take_precedence() {
        let mut data = Preferences::default();
        let mut routes = RuntimeCoreNodeRouteState {
            currentNodeId: "server".into(),
            nodes: vec![device("desk"), device("server")],
        };
        routes.nodes[1].platform = "linux".into();
        assert_eq!(choose(&data, &routes, 101).unwrap(), "server");
        routes.currentNodeId = "phone".into();
        assert_eq!(choose(&data, &routes, 101).unwrap(), "desk");
        let mut meta = State::default();
        meta.browser
            .entry("desk".into())
            .or_default()
            .record(true, 200, 100);
        data.set(&stringPreferencesKey(META), json!(meta));
        assert_eq!(choose(&data, &routes, 101).unwrap(), "desk");
        assert_eq!(choose(&data, &routes, 100 + 30 * DAY).unwrap(), "desk");
        routes.nodes[0].canExecute = false;
        assert_eq!(choose(&data, &routes, 101).unwrap(), "server");
        routes.nodes[0].canExecute = true;
        data.set(
            &key("routes/browser"),
            json!({
                "path":"routes/browser", "text":"server", "source":"user",
                "confirmed":true, "shared":false, "version":1, "updatedAt":100, "evidence":[], "history":[]
            }),
        );
        assert_eq!(choose(&data, &routes, 101).unwrap(), "server");
        routes.nodes[1].reachable = false;
        assert!(choose(&data, &routes, 101).is_err());
        assert_eq!(browser_devices(&routes)["devices"].as_array().unwrap().len(), 1);
    }
}
