/// Resolves a visible device/request name or a one-based list position.
pub fn select_link_choice(
    choices: &[&str],
    selector: Option<&str>,
    kind: &str,
) -> Result<usize, String> {
    if let Some(selector) = selector {
        let matches: Vec<_> = choices
            .iter()
            .enumerate()
            .filter(|(_, name)| **name == selector)
            .map(|(index, _)| index)
            .collect();
        match matches.as_slice() {
            [index] => return Ok(*index),
            [] => {
                if let Ok(number) = selector.parse::<usize>() {
                    if number > 0 && number <= choices.len() {
                        return Ok(number - 1);
                    }
                }
            }
            _ => {
                return Err(format!(
                    "Ambiguous {kind} name: {selector}. Choose a number:\n{}",
                    link_choices(choices)
                ))
            }
        }
    } else if choices.len() == 1 {
        return Ok(0);
    }
    if choices.is_empty() {
        return Err(format!("No {kind} available"));
    }
    let reason = if selector.is_some() {
        "No matching"
    } else {
        "Choose a"
    };
    Err(format!(
        "{reason} {kind}; pass its name or number:\n{}",
        link_choices(choices)
    ))
}

/// Formats numbered choices for terminal clients without reading terminal input.
pub fn link_choices(choices: &[&str]) -> String {
    choices
        .iter()
        .enumerate()
        .map(|(index, name)| format!("  {}. {name}", index + 1))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Resolves exact protocol identities before applying the terminal's name and number selector.
pub(super) fn select_link_reference(
    choices: &[(&str, &str)],
    selector: Option<&str>,
    kind: &str,
) -> Result<usize, String> {
    if let Some(selector) = selector {
        if let Some(index) = choices.iter().position(|(id, _)| *id == selector) {
            return Ok(index);
        }
    }
    select_link_choice(
        &choices.iter().map(|(_, name)| *name).collect::<Vec<_>>(),
        selector,
        kind,
    )
}
