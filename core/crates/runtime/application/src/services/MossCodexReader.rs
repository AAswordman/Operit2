//! A short-lived stdio client. The caller cannot supply an executable, cwd,
//! RPC method, credentials, or arbitrary protocol parameters.
use super::*;
use crate::core::chat::MossContext::{cost, excerpt};

struct Client {
    child: Box<dyn ManagedRuntimeProcess>,
    clock: Arc<dyn HostRuntimeTaskSchedulerHost>,
    deadline: u64,
    id: u32,
}

impl Drop for Client {
    fn drop(&mut self) { let _ = self.child.kill(); }
}

impl Client {
    fn call(&mut self, method: &'static str, params: Value) -> Result<Value, String> {
        self.id += 1;
        self.child.writeLine(&json!({"method":method,"id":self.id,"params":params}).to_string())
            .map_err(|_| UNAVAILABLE)?;
        loop {
            let left = self.deadline.saturating_sub(now(self.clock.as_ref())?);
            if left == 0 { return Err(TIMEOUT.into()); }
            let Some(line) = self.child.readStdoutLine(left.min(500)).map_err(|_| UNAVAILABLE)? else {
                if !self.child.isRunning().map_err(|_| UNAVAILABLE)? { return Err(UNAVAILABLE.into()); }
                continue;
            };
            if line.len() > 24 * 1024 * 1024 { return Err(LARGE.into()); }
            let mut frame: Value = serde_json::from_str(&line).map_err(|_| PROTOCOL)?;
            if frame.get("method").is_some() {
                if frame.get("id").is_some() { return Err(PROTOCOL.into()); }
                continue;
            }
            if frame["id"] != self.id || !frame["result"].is_object() { return Err(PROTOCOL.into()); }
            return Ok(frame["result"].take());
        }
    }

    fn account(&mut self, node: &str) -> Result<String, String> {
        let answer = self.call("account/read", json!({"refreshToken":false}))?;
        if answer["account"]["type"] != "chatgpt" { return Err(SIGN_IN.into()); }
        let id = answer["userId"].as_str().filter(|s| !s.is_empty()).ok_or(SIGN_IN)?;
        let scope = json!([node, id, answer["account"]["workspaceName"]]);
        Ok(format!("{:x}", Sha256::digest(scope.to_string().as_bytes())))
    }
}

pub(super) fn read(
    runtime: &dyn ManagedRuntimeHost, clock: Arc<dyn HostRuntimeTaskSchedulerHost>, query: &Query,
) -> Result<(String, Value), String> {
    let deadline = now(clock.as_ref())?.saturating_add(20_000);
    let child = runtime.startRuntimeProcess(RuntimeProcessRequest {
        program: ManagedRuntimeProgram::Command("codex".into()),
        executablePath: None, args: vec!["app-server".into(), "--listen".into(), "stdio://".into()],
        cwd: Some(runtime.runtimeWorkspaceDir().map_err(|_| UNAVAILABLE)?), env: Default::default(),
    }).map_err(|_| UNAVAILABLE)?;
    let mut client = Client { child, clock, deadline, id: 0 };
    let hello = client.call("initialize", json!({
        "clientInfo":{"name":"operit2","title":"Operit2","version":env!("CARGO_PKG_VERSION")}
    }))?;
    // Earlier versions can silently ignore the account and ID filters.
    let version = hello["userAgent"].as_str().and_then(|s| s.split_once('/'))
        .and_then(|(_, v)| v.split_whitespace().next()).ok_or(PROTOCOL)?;
    let mut parts = version.split('.');
    let major = parts.next().and_then(|v| v.parse::<u32>().ok()).ok_or(PROTOCOL)?;
    let minor = parts.next().and_then(|v| v.parse::<u32>().ok()).ok_or(PROTOCOL)?;
    if (major, minor) < (0, 178) { return Err(PROTOCOL.into()); }
    client.child.writeLine(r#"{"method":"initialized"}"#).map_err(|_| UNAVAILABLE)?;
    let account = client.account(&query.node_id)?;
    if query.account.as_ref().is_some_and(|key| key != &account) { return Err(CHANGED.into()); }
    let mut filter = json!({
        "currentAccountOnly":true, "modelProviders":[], "useStateDbOnly":true,
        "archived":query.archived, "sortKey":"updated_at", "limit":16,
    });
    let page = if let Some(thread) = &query.thread {
        filter["includedThreadIds"] = json!([thread]);
        filter["limit"] = json!(1);
        let visible = client.call("thread/list", filter)?;
        if rows(&visible)?.len() != 1 || visible["data"][0]["id"].as_str() != Some(thread.as_str()) {
            return Err(CHANGED.into());
        }
        if query.action == "desktop" {
            if client.account(&query.node_id)? != account { return Err(CHANGED.into()); }
            return Ok((account, Value::Null));
        }
        let turns = client.call("thread/turns/list", json!({
            "threadId":thread, "cursor":query.cursor, "itemsView":"full",
            "sortDirection":"desc", "limit":4
        }))?;
        messages(&turns)?
    } else {
        filter["cursor"] = json!(query.cursor);
        threads(&client.call("thread/list", filter)?)?
    };
    if client.account(&query.node_id)? != account { return Err(CHANGED.into()); }
    if page.to_string().len() > 900 * 1024 { return Err(LARGE.into()); }
    Ok((account, page))
}

fn rows(response: &Value) -> Result<&[Value], String> {
    response["data"].as_array().map(Vec::as_slice).ok_or_else(|| PROTOCOL.into())
}

fn page(response: &Value, items: Vec<Value>) -> Result<Value, String> {
    let cursor = &response["nextCursor"];
    if !cursor.is_null() && !cursor.as_str().is_some_and(|c| !c.is_empty() && c.len() <= 4096) {
        return Err(PROTOCOL.into());
    }
    Ok(json!({"items":items,"next":cursor}))
}

fn threads(response: &Value) -> Result<Value, String> {
    let mut items = Vec::new();
    for row in rows(response)? {
        let id = row["id"].as_str().filter(|s| uuid::Uuid::parse_str(s).is_ok()).ok_or(PROTOCOL)?;
        let title = match row["name"].as_str().map(str::trim) {
            Some(name) if !name.is_empty() => name,
            _ => row["preview"].as_str().ok_or(PROTOCOL)?.trim(),
        };
        let project = row["cwd"].as_str().and_then(|s| s.rsplit(['/', '\\']).next());
        let updated = row["updatedAt"].as_i64().and_then(|n| n.checked_mul(1000)).ok_or(PROTOCOL)?;
        items.push(json!({"id":id, "title":excerpt(title, 130),
            "project":project.map(|name| excerpt(name, 50)), "updatedAt":updated}));
    }
    page(response, items)
}

fn messages(response: &Value) -> Result<Value, String> {
    let mut items = Vec::new();
    for turn in rows(response)? {
        if turn["itemsView"] != "full" { return Err(PROTOCOL.into()); }
        let id = turn["id"].as_str().filter(|s| !s.is_empty()).ok_or(PROTOCOL)?;
        let mut lines = Vec::new();
        let mut compacted = false;
        for item in turn["items"].as_array().ok_or(PROTOCOL)? {
            let (role, text) = match item["type"].as_str() {
                Some("userMessage") => {
                    let parts = item["content"].as_array().ok_or(PROTOCOL)?;
                    let words = parts.iter().filter(|p| p["type"] == "text")
                        .filter_map(|p| p["text"].as_str()).collect::<Vec<_>>();
                    ("user", words.join("\n"))
                }
                Some("agentMessage") if item["phase"].is_null() || item["phase"] == "final_answer" => {
                    ("assistant", item["text"].as_str().ok_or(PROTOCOL)?.to_owned())
                }
                Some("contextCompaction") => { compacted = true; continue; }
                _ => continue,
            };
            if text.trim().is_empty() { continue; }
            if text.len() > 256 * 1024 || lines.len() >= 256 { return Err(LARGE.into()); }
            lines.push(json!({"role":role,"text":text,"tokens":cost(&text)}));
        }
        let status = match turn["status"].as_str() {
            Some(s @ ("completed" | "interrupted" | "failed" | "inProgress")) => s,
            _ => return Err(PROTOCOL.into()),
        };
        items.push(json!({"id":id, "lines":lines, "compacted":compacted, "status":status}));
    }
    page(response, items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_dialogue_crosses_the_boundary() {
        let result = messages(&json!({"nextCursor":"older", "data":[
            {"id":"turn", "status":"completed", "itemsView":"full", "items":[
                {"type":"userMessage","content":[{"type":"text","text":"请检查"},{"type":"image","url":"private"}]},
                {"type":"agentMessage","phase":"commentary","text":"private"},
                {"type":"reasoning","text":"private"},
                {"type":"commandExecution","output":"private"},
                {"type":"agentMessage","phase":"final_answer","text":"已检查","memoryCitation":"private"}
            ]},
            {"id":"checkpoint","itemsView":"full","status":"completed","items":[{"type":"contextCompaction"}]}
        ]})).unwrap();
        assert!(!result.to_string().contains("private"));
        assert_eq!(result["items"][0]["lines"][0]["text"], "请检查");
        assert_eq!(result["items"][0]["lines"][1]["text"], "已检查");
        assert_eq!(result["items"][1]["compacted"], true);
        assert_eq!(result["next"], "older");
    }

    #[test]
    fn listing_never_exposes_full_path_or_preview_of_named_thread() {
        let r = threads(&json!({"data":[{"id":uuid::Uuid::new_v4().to_string(), "name":"Report",
            "preview":"private", "cwd":r"C:\private\repo", "path":"private", "updatedAt":22}]})).unwrap();
        assert!(!r.to_string().contains("private"));
        assert_eq!(r["items"][0]["project"], "repo");
        assert_eq!(r["items"][0]["updatedAt"], 22000);
    }

    #[test]
    fn rejects_unscoped_pagination_and_client_rpc() {
        let base = json!({"kind":"codex_history","nodeId":"desktop","action":"list"});
        assert!(Query::parse(&base).is_ok());
        for key in ["caller", "method", "cwd", "command", "cursor", "peer"] {
            let mut v = base.clone();
            v[key] = json!("x");
            assert!(Query::parse(&v).is_err());
        }
        assert!(Query::parse(&json!({"kind":"codex_history","nodeId":"desktop",
            "action":"turns","thread":uuid::Uuid::new_v4().to_string()})).is_err());
    }
}
