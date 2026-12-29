//! Transient comparisons and past reviews are projections, never decisions.
//! A past review observes the facts known then, subject to revocations now.
use super::*;

pub(super) fn project(
    item: &Interest,
    valid: &BTreeSet<Submission>,
    now: i64,
    at: Option<i64>,
    overrides: Option<&[Condition]>,
) -> Result<Value, String> {
    if at.is_some() && overrides.is_some() {
        return Err("历史复评和单次假设需要分别查询。".into());
    }
    let current = evaluation::review(item, valid, now);
    if current.state == evaluation::State::SourceChanged {
        return Ok(current.output);
    }
    let mut copy = item.clone();
    let when = if let Some(at) = at {
        if at <= 0 || at > now {
            return Err("复评时间应为不晚于当前的毫秒时间戳。".into());
        }
        copy.decisions.retain(|d| d.at <= at);
        copy.observations.retain(|o| o.at <= at);
        if copy.decisions.is_empty() {
            return Err("该时刻还没有这项关注。".into());
        }
        at
    } else {
        now
    };
    let decision = copy.decisions.last_mut().ok_or(INVALID)?;
    if let Some(overrides) = overrides {
        validate_rules(&decision.reason, overrides)?;
        for override_rule in overrides {
            let rule = decision
                .conditions
                .iter_mut()
                .find(|r| {
                    r.key == override_rule.key
                        && evaluation::compatible(&r.value, &override_rule.value)
                })
                .ok_or("单次比较只能调整已有条件，注意使用相同单位和类型。")?;
            *rule = override_rule.clone();
        }
    }
    let mut result = evaluation::review(&copy, valid, when).output;
    result["offerable"] = json!(false);
    result["persisted"] = json!(false);
    if overrides.is_some() {
        result["mode"] = json!("hypothetical");
        result["standingDecision"] = current.output["decision"].clone();
        result["standingState"] = current.output["state"].clone();
        // Do not misattribute the user's permanent decision to this hypothesis.
        if let Some(map) = result.as_object_mut() {
            if let Some(hypothesis) = map.remove("decision") {
                map.insert(
                    "hypotheticalConditions".into(),
                    hypothesis["conditions"].clone(),
                );
            }
        }
    } else {
        result["mode"] = json!("history");
        result["asOf"] = json!(when);
        if let Some(map) = result.as_object_mut() {
            if let Some(status) = map.remove("status") {
                map.insert("currentStatus".into(), status);
            }
        }
    }
    Ok(result)
}
