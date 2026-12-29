//! Per-identity automatic learning policy. Read access, automatic learning,
//! manual edits, sharing and Space replication are separate controls.
use super::{json, Modules, Value};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub(super) enum Mode {
    #[default]
    Linked,
    On,
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Gate {
    mode: Mode,
    since: i64,
    revision: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    personal: Gate,
    projects: Gate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Session {
    pub(crate) personal: Option<i64>,
    pub(crate) projects: Option<i64>,
    revisions: (u64, u64),
}

impl Session {
    pub(crate) fn earliest(self) -> Option<i64> {
        self.personal.into_iter().chain(self.projects).min()
    }
    pub(crate) fn allows(self, category: &str, at: i64) -> bool {
        match category {
            "preferences" => self.personal,
            "experiences" | "skills" => self.projects,
            _ => None,
        }
        .is_some_and(|since| at > since)
    }
}

impl Modules {
    pub(crate) fn learning_session(&self) -> Session {
        let Policy { personal, projects } = self.learning;
        // Existing installations pause background collection when native
        // memory is disabled. Independent project learning requires opt-in.
        let linked = projects.mode == Mode::Linked;
        Session {
            personal: (self.native_memory && personal.mode != Mode::Off)
                .then_some(self.native_memory_since.max(personal.since)),
            projects: (self.projects
                && projects.mode != Mode::Off
                && (!linked || self.native_memory))
                .then_some(if linked {
                    self.native_memory_since.max(projects.since)
                } else {
                    projects.since
                }),
            revisions: (personal.revision, projects.revision),
        }
    }

    pub(super) fn set_learning(
        &mut self,
        source: &str,
        mode: Mode,
        now: i64,
    ) -> Result<(), String> {
        let before = self.learning_session();
        let gate = match source {
            "personal" if mode != Mode::Linked => &mut self.learning.personal,
            "projects" => &mut self.learning.projects,
            _ => return Err("学习来源为 personal 或 projects。只有项目学习支持 linked。".into()),
        };
        if gate.mode == mode {
            return Ok(());
        }
        gate.mode = mode;
        self.update_boundaries(before, now)
    }

    pub(super) fn update_boundaries(&mut self, before: Session, now: i64) -> Result<(), String> {
        let next = self.learning_session();
        for (old, new, gate) in [
            (before.personal, next.personal, &mut self.learning.personal),
            (before.projects, next.projects, &mut self.learning.projects),
        ] {
            if old.is_some() != new.is_some() {
                gate.revision = gate
                    .revision
                    .checked_add(1)
                    .ok_or("学习会话版本已超出上限。")?;
                if new.is_some() {
                    gate.since = gate.since.max(now)
                }
            } else if let (Some(old), Some(new)) = (old, new) {
                // Unlinking a service never grants retrospective permission.
                gate.since = gate.since.max(old.max(new));
            }
        }
        Ok(())
    }
    pub(super) fn learning_summary(&self, master: bool) -> Value {
        let session = self.learning_session();
        let view = |gate: Gate, since: Option<i64>| {
            json!({
                "mode":gate.mode, "enabled":master && since.is_some(),
                "since":since,"revision":gate.revision
            })
        };
        json!({"master":master,
          "personal":view(self.learning.personal,session.personal),
          "projects":view(self.learning.projects,session.projects)})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learning_pause_is_independent_and_never_catches_up() {
        let mut m = Modules::default();
        let start = m.learning_session();
        assert!(start.allows("preferences", 10) && start.allows("skills", 10));
        m.set_learning("personal", Mode::Off, 20).unwrap();
        let paused = m.learning_session();
        assert_ne!(paused, start);
        assert!(!paused.allows("preferences", 30));
        assert!(paused.allows("experiences", 30));
        assert_eq!(paused.earliest(), Some(0));
        m.set_learning("personal", Mode::On, 40).unwrap();
        let resumed = m.learning_session();
        assert!(!resumed.allows("preferences", 40));
        assert!(resumed.allows("preferences", 41));
        assert!(resumed.allows("skills", 30));
        m.set_learning("personal", Mode::On, 50).unwrap();
        assert_eq!(m.learning_session(), resumed);
        m.set_learning("personal", Mode::Off, 50).unwrap();
        m.set_learning("personal", Mode::On, 50).unwrap();
        assert_ne!(m.learning_session(), resumed);
        assert_eq!(m.learning_summary(false)["projects"]["enabled"], false);
        assert_eq!(m.learning_summary(true)["projects"]["enabled"], true);
    }

    #[test]
    fn project_learning_requires_its_source_and_independent_consent() {
        let mut m = Modules::default();
        m.set("native_memory", false, 10).unwrap();
        assert_eq!(m.learning_session().earliest(), None);
        m.set_learning("projects", Mode::On, 40).unwrap();
        assert!(m.learning_session().allows("skills", 41));
        assert!(!m.learning_session().allows("skills", 40));
        assert!(!m.learning_session().allows("preferences", 41));
        m.set("projects", false, 55).unwrap();
        assert_eq!(m.learning_session().earliest(), None);
        m.set("projects", true, 70).unwrap();
        assert!(!m.learning_session().allows("experiences", 60));
        m.set("native_memory", true, 80).unwrap();
        assert!(m.learning_session().allows("experiences", 75));
        m.set_learning("projects", Mode::Linked, 90).unwrap();
        let linked = m.learning_session();
        assert!(!linked.allows("skills", 75));
        m.set_learning("projects", Mode::On, 100).unwrap();
        assert!(!m.learning_session().allows("skills", 75));
        assert!(!m.learning_session().allows("not-a-source", 110));
        let saved = serde_json::to_string(&m).unwrap();
        assert_eq!(
            serde_json::from_str::<Modules>(&saved)
                .unwrap()
                .learning_session(),
            m.learning_session()
        );
    }
}
