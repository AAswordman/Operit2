//! A decision compares independent observations of the SAME product or project
//! variant. An unreachable source, an expired observation and disagreement
//! must never be mistaken for a negative answer or a successful check.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum State {
    Unknown,
    Partial,
    Blocked,
    Conflict,
    Met,
    SourceChanged,
}

pub(super) fn compatible(expected: &Fact, actual: &Fact) -> bool {
    std::mem::discriminant(expected) == std::mem::discriminant(actual)
}

fn compare(rule: &Condition, actual: &Fact) -> bool {
    use Operator::*;
    match (rule.op, actual, &rule.value) {
        (Eq, left, right) => left == right,
        (Lt, Fact::Number(a), Fact::Number(b)) => a < b,
        (Lte, Fact::Number(a), Fact::Number(b)) => a <= b,
        (Gt, Fact::Number(a), Fact::Number(b)) => a > b,
        (Gte, Fact::Number(a), Fact::Number(b)) => a >= b,
        _ => false,
    }
}

fn rule_summary(rule: &Condition, actual: &Fact, met: bool) -> Value {
    let mut result = json!({"key":rule.key,"value":actual,"met":met});
    if let (Fact::Number(goal), Fact::Number(amount)) = (&rule.value, actual) {
        result["targetMinusValue"] = json!(goal.checked_sub(*amount));
    }
    result
}

pub(super) struct Review {
    pub state: State,
    pub output: Value,
    pub offer: Option<String>,
}

fn visible(origin: &Option<Submission>, valid: &BTreeSet<Submission>) -> bool {
    origin.as_ref().is_none_or(|s| valid.contains(s))
}

fn provenance(origin: &Option<Submission>) -> Value {
    match origin {
        Some(s) => json!({"kind":"user","timestamp":s.timestamp}),
        None => json!({"kind":"local"}),
    }
}

pub(super) fn decision(row: &Decision, valid: &BTreeSet<Submission>) -> Value {
    if !visible(&row.submission, valid) {
        return json!({"version":row.version,"sourceChanged":true});
    }
    json!({"version":row.version,"at":row.at,"reason":row.reason,
        "conditions":row.conditions,"origin":provenance(&row.submission)})
}

pub(super) fn evidence(row: &Observation, valid: &BTreeSet<Submission>, now: i64) -> Value {
    if let Some(at) = row.withdrawn_at {
        return json!({"version":row.version,"withdrawnAt":at});
    }
    if !visible(&row.submission, valid) {
        return json!({"version":row.version,"sourceChanged":true});
    }
    json!({"version":row.version, "at":row.at, "observedAt":row.observed_at,
      "expiresAt":row.expires_at,"expired":row.expires_at.is_some_and(|end|end<=now),
      "source":row.source, "variant":row.variant, "facts":row.facts,"origin":provenance(&row.submission)})
}

fn aggregate(states: &[State]) -> State {
    if states.contains(&State::Conflict) {
        return State::Conflict;
    }
    if states.contains(&State::Blocked) {
        return State::Blocked;
    }
    if states.is_empty() || states.iter().all(|s| *s == State::Unknown) {
        return State::Unknown;
    }
    if states.contains(&State::Unknown) || states.contains(&State::Partial) {
        return State::Partial;
    }
    State::Met
}

/// Title visibility and pagination depend only on the two decision sources.
pub(super) fn current<'a>(item: &'a Interest, valid: &BTreeSet<Submission>) -> Option<&'a Decision> {
    let latest = item.decisions.last().expect("store validates the decision history");
    (visible(&item.decisions[0].submission, valid) && visible(&latest.submission, valid))
        .then_some(latest)
}

/// For each source keep the newest observation per field. Pick the winner
/// BEFORE visibility checks, so retracting a new claim never revives an old one.
pub(super) fn review(item: &Interest, valid: &BTreeSet<Submission>, now: i64) -> Review {
    let mut output = json!({"id":item.id,"version":item.version,"status":item.status,
         "updatedAt":item.updated_at,"scope":"local","offerable":false});
    let Some(rules) = current(item, valid) else {
        output["state"] = json!(State::SourceChanged);
        output["summary"] = json!("决定原文已变更或不可用，已停止引用。");
        return Review { state: State::SourceChanged, output, offer: None };
    };
    output["title"] = json!(item.title);
    output["decision"] = decision(rules, valid);
    let mut slots: BTreeMap<(&str, &str, &str), &Observation> = BTreeMap::new();
    for row in &item.observations {
        for key in row.facts.keys() {
            if !rules.conditions.iter().any(|r| &r.key == key) {
                continue;
            }
            let slot = (row.variant.as_str(), key.as_str(), row.source.as_str());
            let newest = slots.entry(slot).or_insert(row);
            if (newest.observed_at, newest.version) < (row.observed_at, row.version) {
                *newest = row;
            }
        }
    }
    let mut groups: BTreeMap<&str, BTreeMap<&str, Vec<(&Observation, &Fact)>>> = BTreeMap::new();
    for ((variant, key, _), row) in slots {
        if row.withdrawn_at.is_some()
            || row.observed_at > now
            || row.expires_at.is_some_and(|end| end <= now)
            || !visible(&row.submission, valid)
        {
            continue;
        }
        if let Some(fact) = row.facts[key].as_ref() {
            groups
                .entry(variant)
                .or_default()
                .entry(key)
                .or_default()
                .push((row, fact));
        }
    }
    let mut variants = Vec::new();
    let mut states = Vec::new();
    let mut matches = Vec::new();
    for (variant, fields) in groups {
        let mut checks = Vec::new();
        let mut verdicts = Vec::new();
        let mut signature = BTreeMap::new();
        for rule in &rules.conditions {
            let Some(claims) = fields.get(rule.key.as_str()) else {
                verdicts.push(State::Unknown);
                checks.push(json!({"key":rule.key,"state":State::Unknown}));
                continue;
            };
            let first = claims[0].1;
            let (state, mut check) = if claims.iter().any(|(_, value)| *value != first)
                || !compatible(&rule.value, first)
            {
                (State::Conflict, json!({"key":rule.key}))
            } else {
                signature.insert(rule.key.as_str(), first);
                let met = compare(rule, first);
                (if met { State::Met } else { State::Blocked }, rule_summary(rule, first, met))
            };
            check["state"] = json!(state);
            check["evidence"]=Value::Array(claims.iter().map(|(o,v)|json!({
                "version":o.version,"source":o.source,"value":v, "observedAt":o.observed_at,
                "expiresAt":o.expires_at,"origin":provenance(&o.submission)
            })).collect());
            checks.push(check);
            verdicts.push(state);
        }
        let state = aggregate(&verdicts);
        if state == State::Met {
            matches.push((variant, signature));
        }
        states.push(state);
        let mut result = json!({"variant":variant,"state":state});
        result["checks"] = Value::Array(checks);
        variants.push(result);
    }
    let state = if !matches.is_empty() {
        State::Met
    } else if states.contains(&State::Conflict) {
        State::Conflict
    } else if states.contains(&State::Partial) {
        State::Partial
    } else {
        aggregate(&states)
    };
    let description = match state {
        State::Met => "已有同一版本的证据满足全部条件。",
        State::Blocked => "当前证据未达到条件。",
        State::Partial => "只有部分条件得到验证，不能跨版本拼接证据。",
        State::Unknown => "尚无可用的当前证据。",
        State::Conflict => "资料之间有冲突，需核对来源。",
        State::SourceChanged => unreachable!(),
    };
    output["state"] = json!(state);
    output["variants"] = Value::Array(variants);
    output["summary"] = json!(description);
    let offer = if state == State::Met && item.status == Status::Active {
        // The exact same conclusion remains one suggestion across duplicate
        // reports, metadata updates and application restarts.
        let key = super::super::fingerprint(&json!([rules.conditions, matches]).to_string());
        (item.last_offer.as_ref() != Some(&key)).then_some(key)
    } else {
        None
    };
    output["offerable"] = json!(offer.is_some());
    Review {
        state,
        output,
        offer,
    }
}
