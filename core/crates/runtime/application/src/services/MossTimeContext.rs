//! Read-only time cues from actual user turns. A late task result, app resume or
//! multiple foreground replicas do not start another timer or send a message.
use super::*;
use chrono::{DateTime, FixedOffset};

fn cues(times: &[i64], offset: FixedOffset, options: &Modules) -> Value {
    let mut signals = json!({});
    let [latest, previous, ..] = times else {
        return signals;
    };
    if previous <= &0 || previous >= latest {
        return signals;
    }
    let Some(now) = DateTime::from_timestamp_millis(*latest) else {
        return signals;
    };
    let Some(before) = DateTime::from_timestamp_millis(*previous) else {
        return signals;
    };
    let days = (now.with_timezone(&offset).date_naive()
        - before.with_timezone(&offset).date_naive())
    .num_days();
    let minutes = (latest - previous) / 60_000;
    if options.time_anchor && (minutes >= 120 || days > 0) {
        signals["elapsedMinutesBetweenUserTurns"] = json!(minutes);
        signals["localCalendarDays"] = json!(days);
    }
    if options.initiative {
        let mut pace: Vec<_> = times[1..]
            .windows(2)
            .filter_map(|w| w[0].checked_sub(w[1]))
            .filter(|d| *d >= 3_600_000)
            .collect();
        pace.sort_unstable();
        let usual = match pace.len() {
            0..=1 => 24 * 60,
            n => pace[n / 2] / 60_000,
        };
        if minutes >= (usual * 2).clamp(24 * 60, 7 * 24 * 60) {
            signals["returningUser"] = json!(true);
        }
    }
    signals
}

pub(crate) fn enrich(
    result: &mut String,
    storage: &dyn RuntimeStorageHost,
    history: &ChatHistoryManager,
) -> Result<(), String> {
    let options = modules(storage)?;
    if !options.time_anchor && !options.initiative {
        return Ok(());
    }
    let times = history.mossRecentUserTimes().map_err(|e| e.to_string())?;
    let host_time =
        DateTime::parse_from_rfc3339(&operit_host_api::TimeUtils::currentLocalDateTime())
            .map_err(|e| e.to_string())?;
    let signals = cues(&times, *host_time.offset(), &options);
    if signals == json!({}) {
        return Ok(());
    }
    let (prefix, notes) = result
        .rsplit_once('\n')
        .ok_or("Missing MOSS context envelope.")?;
    let mut fields: Value = serde_json::from_str(notes).map_err(|e| e.to_string())?;
    fields["interactionTiming"] = signals;
    let advice = if fields["interactionTiming"]["returningUser"] == true {
        " If this is an open-ended greeting on return, you may offer to pick up a previous thread. Respect direct questions. Never claim the user was absent or that you monitored them, and never send messages autonomously."
    } else {
        ""
    };
    *result = format!(
        "{prefix}{advice}\n{}",
        fields
            .to_string()
            .replace('<', "\\u003c")
            .replace('>', "\\u003e")
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn intervals_follow_actual_user_turns_and_local_midnight() {
        let offset = FixedOffset::east_opt(8 * 3600).unwrap();
        let ms = DateTime::parse_from_rfc3339("2026-12-27T00:01:00+08:00")
            .unwrap()
            .timestamp_millis();
        let mut options = Modules::default();
        assert_eq!(cues(&[ms], offset, &options), json!({}));
        assert_eq!(cues(&[ms, ms + 1], offset, &options), json!({}));
        assert_eq!(
            cues(&[ms, ms - 120_000], offset, &options)["localCalendarDays"],
            1
        );
        let gap = [ms, ms - 3 * 86_400_000];
        assert!(cues(&gap, offset, &options).get("returningUser").is_none());
        options.time_anchor = false;
        options.initiative = true;
        assert_eq!(cues(&gap, offset, &options), json!({"returningUser":true}));
        assert_eq!(cues(&[ms, ms - 120_000], offset, &options), json!({}));
    }
}
