//! A library identifies a user-selected collection, independently from an MCP
//! implementation or a deployment node. The name is the only identifier sent
//! to the remote device. The server name always stays with its local owner.
use super::*;
use futures_util::stream::{self, StreamExt};
use std::collections::BTreeSet;

#[path = "MossLibraryResults.rs"]
mod results;
const INVALID: &str =
    "资料库名称限 1–32 个文字、数字、短横线或下划线。联合检索请选择不同的已授权资料库，最多四个。";
const MISSING: &str = "当前设备没有授权这份资料库。请在部署和使用设备核对相同的资料库名称。";
const STALE_GROUP: &str = "组合内的资料库授权已变化，请重新确认联合检索范围。";
const PREFIX: &str = "library:";
const GROUP: &str = "group:";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Library {
    binding: Binding,
    revision: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Group {
    // The group cannot silently switch to another dataset after re-binding.
    grants: BTreeMap<String, String>,
    revision: String,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Libraries {
    items: BTreeMap<String, Library>,
    groups: BTreeMap<String, Group>,
}

fn name(id: &str) -> Result<&str, String> {
    if id.chars().count() > 32
        || !id.chars().any(char::is_alphanumeric)
        || !id
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
        || super::super::MossMemoryService::sensitive(id)
    {
        return Err(INVALID.into());
    }
    Ok(id)
}

impl Libraries {
    pub(super) fn set(
        &mut self,
        id: &str,
        server: String,
        target: String,
        enabled: bool,
    ) -> Result<(), String> {
        let id = name(id)?;
        if !enabled {
            self.items.remove(id);
            return Ok(());
        }
        if target.trim().is_empty() {
            return Err(INVALID.into());
        }
        let binding = Binding {
            target,
            server,
            enabled,
        };
        if self.items.get(id).is_some_and(|s| s.binding == binding) {
            return Ok(());
        }
        self.items.insert(
            id.into(),
            Library {
                binding,
                revision: uuid::Uuid::new_v4().to_string(),
            },
        );
        Ok(())
    }

    fn grants(&self, ids: &[String]) -> Result<BTreeMap<String, String>, String> {
        if !(1..=4).contains(&ids.len()) {
            return Err(INVALID.into());
        }
        let mut selected = BTreeMap::new();
        let mut local = BTreeSet::new();
        for alias in ids {
            let library = self
                .items
                .get(name(alias)?)
                .filter(|v| v.binding.enabled)
                .ok_or(MISSING)?;
            if selected
                .insert(alias.clone(), library.revision.clone())
                .is_some()
            {
                return Err(INVALID.into());
            }
            // Never send the same search twice to a known local deployment.
            if !library.binding.server.is_empty()
                && !local.insert((&library.binding.target, &library.binding.server))
            {
                return Err("两份资料库绑定到了相同的本机服务，请保留一份。".into());
            }
        }
        Ok(selected)
    }

    pub(super) fn set_group(&mut self, id: &str, ids: &[String]) -> Result<(), String> {
        name(id)?;
        if ids.is_empty() {
            self.groups.remove(id);
            return Ok(());
        }
        if ids.len() < 2 {
            return Err(INVALID.into());
        }
        let grants = self.grants(ids)?;
        if self.groups.get(id).is_some_and(|g| g.grants == grants) {
            return Ok(());
        }
        self.groups.insert(
            id.to_string(),
            Group {
                grants,
                revision: uuid::Uuid::new_v4().to_string(),
            },
        );
        Ok(())
    }

    fn current(&self, alias: &str, stamp: &str) -> bool {
        self.items
            .get(alias)
            .is_some_and(|l| l.binding.enabled && l.revision == stamp)
    }
    pub(super) fn same_group(&self, previous:&Self, name:&str)->bool {
        self.groups.get(name).is_some_and(|g| previous.groups.get(name)==Some(g))
    }

    fn approved(&self, group: &Group) -> bool {
        group
            .grants
            .iter()
            .all(|(id, stamp)| self.current(id, stamp))
    }

    pub(super) fn hints(&self) -> Vec<String> {
        let mut hints = Vec::new();
        for (id, library) in &self.items {
            if library.binding.enabled && name(id).is_ok() {
                hints.push(format!(
                    "library:{id} (only this named memory library, query)"
                ));
            }
        }
        for (id, group) in &self.groups {
            if self.approved(group)
                && name(id).is_ok()
                && group.grants.keys().all(|id| name(id).is_ok())
            {
                let sources = group.grants.keys().cloned().collect::<Vec<_>>().join(", ");
                hints.push(format!("group:{id} (only when user requests this combined scope: {sources}. Same query to each library. Report coverage separately, missing is unknown)"));
            }
        }
        hints
    }

    pub(super) fn view(&self) -> Value {
        let items=self.items.iter().map(|(id,l)|json!({
            "id":id,"target":l.binding.target,"server":l.binding.server,"revision":l.revision
        })).collect::<Vec<_>>();
        let groups = self
            .groups
            .iter()
            .map(|(id, g)| {
                json!({
                    "id":id,"libraries":g.grants.keys().collect::<Vec<_>>(),
                    "approved":self.approved(g),"revision":g.revision
                })
            })
            .collect::<Vec<_>>();
        json!({"items":items,"groups":groups})
    }

    pub(super) fn explain_group(&self, id: &str) -> Result<Value, String> {
        let key = name(id.strip_prefix(GROUP).ok_or(INVALID)?)?;
        let group = self.groups.get(key).ok_or(MISSING)?;
        Ok(
            json!({"kind":"library_group","id":id,"enabled":self.approved(group),
            "reason":if self.approved(group){"unverified"}else{"grant_changed"},
            "libraries":group.grants.keys().collect::<Vec<_>>(),"background":false,
            "querySent":false,"probe":"not_run","ordinaryChat":"separate_permissions"}),
        )
    }
}

// A group is never a remote operation. Each member uses an independent,
// authenticated probe and the narrowly defined moss_recall call.
pub(super) fn spec(id: &str) -> Result<&'static Connector, String> {
    if let Some(alias) = id.strip_prefix(PREFIX) {
        name(alias)?;
        return catalog::get("moss-memory");
    }
    catalog::get(id)
}

pub(super) fn binding<'a>(data: &'a Settings, id: &str) -> Option<&'a Binding> {
    if let Some(alias) = id.strip_prefix(PREFIX) {
        return data.libraries.items.get(alias).map(|l| &l.binding);
    }
    data.bindings.get(id)
}

pub(super) fn stamp<'a>(data: &'a Settings, id: &str) -> Result<&'a str, String> {
    if let Some(alias) = id.strip_prefix(PREFIX) {
        return data
            .libraries
            .items
            .get(name(alias)?)
            .filter(|l| l.binding.enabled)
            .map(|l| l.revision.as_str())
            .ok_or_else(|| MISSING.into());
    }
    Ok(&data.revision)
}

pub(super) fn unchanged(data: &Settings, id: &str, expected: &str) -> Result<(), String> {
    if stamp(data, id).is_ok_and(|s| s == expected) {
        Ok(())
    } else {
        Err(CHANGED.into())
    }
}

pub(super) async fn group(
    handler: &AIToolHandler,
    caller: &str,
    id: &str,
    input: Option<String>,
    data: &Settings,
) -> Result<Value, String> {
    let alias = name(id.strip_prefix(GROUP).ok_or(INVALID)?)?;
    let group = data.libraries.groups.get(alias).ok_or(MISSING)?;
    if !data.libraries.approved(group) {
        return Err(STALE_GROUP.into());
    }
    let ids = group.grants.keys().cloned().collect::<Vec<_>>();
    search(
        handler,
        caller,
        &ids,
        input.ok_or("资料组合只支持显式查询，请单独检查各资料库的连接。")?,
        data,
        Some(alias),
    )
    .await
}

pub(super) async fn search(
    handler: &AIToolHandler,
    caller: &str,
    ids: &[String],
    input: String,
    data: &Settings,
    group: Option<&str>,
) -> Result<Value, String> {
    let grants = data.libraries.grants(ids)?;
    catalog::get("moss-memory")?.arguments(&input)?;
    let storage = host(handler)?;
    let state = routes(handler, &storage, caller)?;
    // grants() admits a maximum of four members. Own each alias across await.
    let pending = stream::FuturesUnordered::new();
    for alias in grants.keys().cloned() {
        let input = input.clone();
        let id = format!("{PREFIX}{alias}");
        let binding = &data.libraries.items[&alias].binding;
        let availability = results::availability(&state, binding);
        pending.push(async move {
            if let Some(status) = availability {
                return (alias, Err(status));
            }
            let reply = queries::single(handler, caller, &id, Some(input), data, group)
                .await
                .map_err(|error| results::classify_error(&error));
            (alias, reply)
        });
    }
    let answers = pending.collect::<BTreeMap<_, _>>().await;
    let current = read(storage.as_ref())?;
    if let Some(group) = group {
        if current.libraries.groups.get(group) != data.libraries.groups.get(group) {
            return Err(STALE_GROUP.into());
        }
    }
    let result = results::collect(answers, |alias, node| {
        current.libraries.current(alias, &grants[alias])
            && queries::verify(handler, caller, node).is_ok()
    });
    Ok(result)
}

#[cfg(test)]
#[path = "MossLibraryTests.rs"]
mod tests;
