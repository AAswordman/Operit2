//! Golden tree milestones are independent from the active memory providers.
use super::*;

// A drawing parameter for the local editor only. The data store merges keys
// independently, so an older, disconnected editor cannot retract a milestone.
// No per-message IDs, text, timestamps or topic names are recorded here.
pub(super) fn tree_extent(items: &[Entry], conflicts: &BTreeSet<&str>, now: i64) -> u16 {
    let mut topics = BTreeSet::new();
    let mut days = BTreeSet::new();
    let mut learned = 0usize;
    for item in items {
        let topic = root(&item.path);
        if conflicts.contains(item.path.as_str())
            || !item.visible(true, now)
            || item.feedback.as_ref().is_some_and(|f| !f.helpful)
            || matches!(topic, "devices" | "current" | "routes" | "pending")
            || item.path == GREETING
            || item.path == ASSISTANT_NAME
        {
            continue;
        }
        topics.insert(topic);
        if item.updated_at > 0 && item.updated_at <= now {
            days.insert(item.updated_at / DAY);
        }
        if matches!(topic, "skills" | "experiences") {
            let successes = item
                .observations
                .iter()
                .filter(|o| o.success)
                .take(2)
                .count();
            if successes == 2 || item.feedback.as_ref().is_some_and(|f| f.helpful) {
                learned += 1;
            }
        }
    }
    // Distinct domains and days matter. Duplicating one day's entries in
    // one directory must not turn a new sprout into a fully grown tree.
    let coverage = (topics.len() as f64 / 7.0).min(1.0);
    let continuity = ((days.len() as f64 / 45.0).min(1.0)).sqrt();
    let practice = ((learned as f64 / 12.0).min(1.0)).sqrt();
    (1000.0 * (0.39 * coverage + 0.41 * continuity + 0.20 * practice)).round() as u16
}

const TREE_MARK: &str = "tree/reached/";

pub(super) fn reached(data: &Preferences) -> u16 {
    data.iterEntries()
        .filter_map(|(key, value)| {
            let mark = key.strip_prefix(TREE_MARK)?.parse::<u16>().ok()?;
            (mark <= 1000 && value.as_bool() == Some(true)).then_some(mark)
        })
        .max()
        .unwrap_or(0)
}

pub(super) fn remember_extent(data: &mut Preferences, extent: u16) {
    if extent > reached(data) {
        data.set(&stringPreferencesKey(&format!("{TREE_MARK}{extent}")), true);
    }
}
