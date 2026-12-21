//! Model parameters and tool declarations exchanged with prompt hooks.
use crate::chat::llmprovider::AIService::AiServiceError;
use operit_model::ModelParameter::{ModelParameter, ParameterCategory, ParameterValueType};
use operit_model::ToolPrompt::{ToolParameterSchema, ToolPrompt};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

pub(in crate::chat) fn serialize_model_parameters(
    modelParameters: &[ModelParameter<Value>],
) -> Vec<HashMap<String, Value>> {
    modelParameters
        .iter()
        .map(|parameter| {
            HashMap::from([
                ("id".to_string(), json!(parameter.id.clone())),
                ("name".to_string(), json!(parameter.name.clone())),
                ("apiName".to_string(), json!(parameter.apiName.clone())),
                ("description".to_string(), json!(parameter.description.clone())),
                ("defaultValue".to_string(), parameter.defaultValue.clone()),
                ("currentValue".to_string(), parameter.currentValue.clone()),
                ("isEnabled".to_string(), json!(parameter.isEnabled)),
                (
                    "valueType".to_string(),
                    json!(format!("{:?}", parameter.valueType)),
                ),
                ("minValue".to_string(), json!(parameter.minValue.clone())),
                ("maxValue".to_string(), json!(parameter.maxValue.clone())),
                ("category".to_string(), json!(format!("{:?}", parameter.category))),
                ("isCustom".to_string(), json!(parameter.isCustom)),
            ])
        })
        .collect()
}

/// Rebuilds request parameters from a finalize-stage prompt hook result.
///
/// Hooks receive every parameter through `serialize_model_parameters`
/// and return the complete edited list, so this strict round trip replaces
/// `runtime.modelParameters` for the request and every later tool round.
pub(in crate::chat) fn deserialize_model_parameters(
    modelParameters: &[HashMap<String, Value>],
) -> Result<Vec<ModelParameter<Value>>, String> {
    fn field<'a>(parameter: &'a HashMap<String, Value>, name: &str) -> Result<&'a Value, String> {
        parameter
            .get(name)
            .ok_or_else(|| format!("Prompt-hook model parameter field {name} is missing"))
    }
    let text = |parameter: &HashMap<String, Value>, name: &str| -> Result<String, String> {
        serde_json::from_value(field(parameter, name)?.clone())
            .map_err(|error| format!("Prompt-hook model parameter field {name}: {error}"))
    };
    let value = |parameter: &HashMap<String, Value>, name: &str| -> Result<Value, String> {
        Ok(field(parameter, name)?.clone())
    };
    let flag = |parameter: &HashMap<String, Value>, name: &str| -> Result<bool, String> {
        serde_json::from_value(field(parameter, name)?.clone())
            .map_err(|error| format!("Prompt-hook model parameter field {name}: {error}"))
    };
    let optional_value = |parameter: &HashMap<String, Value>, name: &str| -> Result<Option<Value>, String> {
        Ok(match field(parameter, name)? {
            Value::Null => None,
            value => Some(value.clone()),
        })
    };
    let mut parsed = Vec::with_capacity(modelParameters.len());
    for parameter in modelParameters {
        parsed.push(ModelParameter {
            id: text(parameter, "id")?,
            name: text(parameter, "name")?,
            apiName: text(parameter, "apiName")?,
            description: text(parameter, "description")?,
            defaultValue: value(parameter, "defaultValue")?,
            currentValue: value(parameter, "currentValue")?,
            isEnabled: flag(parameter, "isEnabled")?,
            valueType: parse_prompt_hook_parameter_value_type(&text(parameter, "valueType")?)?,
            minValue: optional_value(parameter, "minValue")?,
            maxValue: optional_value(parameter, "maxValue")?,
            category: parse_prompt_hook_parameter_category(&text(parameter, "category")?)?,
            isCustom: flag(parameter, "isCustom")?,
        });
    }
    Ok(parsed)
}

/// Maps one serialized parameter value type back to its enum form without accepting unknown names.
fn parse_prompt_hook_parameter_value_type(value: &str) -> Result<ParameterValueType, String> {
    match value {
        "INT" => Ok(ParameterValueType::INT),
        "FLOAT" => Ok(ParameterValueType::FLOAT),
        "STRING" => Ok(ParameterValueType::STRING),
        "BOOLEAN" => Ok(ParameterValueType::BOOLEAN),
        "OBJECT" => Ok(ParameterValueType::OBJECT),
        _ => Err(format!(
            "Prompt-hook model parameter value type is unknown: {value}"
        )),
    }
}

/// Maps one serialized parameter category back to its enum form without accepting unknown names.
fn parse_prompt_hook_parameter_category(value: &str) -> Result<ParameterCategory, String> {
    match value {
        "GENERATION" => Ok(ParameterCategory::GENERATION),
        "CREATIVITY" => Ok(ParameterCategory::CREATIVITY),
        "REPETITION" => Ok(ParameterCategory::REPETITION),
        "OTHER" => Ok(ParameterCategory::OTHER),
        _ => Err(format!(
            "Prompt-hook model parameter category is unknown: {value}"
        )),
    }
}

#[cfg(test)]
mod prompt_hook_model_parameter_tests {
    use super::{deserialize_model_parameters, serialize_model_parameters};
    use operit_model::ModelParameter::{ModelParameter, ParameterCategory, ParameterValueType};
    use serde_json::{json, Value};

    fn sample() -> ModelParameter<Value> {
        ModelParameter {
            id: "temperature".into(),
            name: "Temperature".into(),
            apiName: "temperature".into(),
            description: "Sampling temperature".into(),
            defaultValue: Value::from(1.0),
            currentValue: Value::from(0.7),
            isEnabled: true,
            valueType: ParameterValueType::FLOAT,
            minValue: Some(Value::from(0.0)),
            maxValue: Some(Value::from(2.0)),
            category: ParameterCategory::CREATIVITY,
            isCustom: false,
        }
    }

    /// Round-trips every serialized field so hook edits survive the rebuild.
    #[test]
    fn model_parameters_round_trip_through_hook_payload() {
        let temperature = sample();
        let serialized = serialize_model_parameters(&[temperature.clone()]);
        let rebuilt = deserialize_model_parameters(&serialized).unwrap();
        assert_eq!(rebuilt.len(), 1);
        assert_eq!(rebuilt[0], temperature);
    }

    /// Rejects unknown enum names and missing fields instead of silently dropping parameters.
    #[test]
    fn model_parameter_rebuild_rejects_unknown_enums_and_missing_fields() {
        let serialized = serialize_model_parameters(&[sample()]);
        let mut corrupted = serialized.clone();
        corrupted[0].insert("valueType".into(), json!("DECIMAL"));
        assert!(deserialize_model_parameters(&corrupted).is_err());

        let mut incomplete = serialized;
        incomplete[0].remove("currentValue");
        assert!(deserialize_model_parameters(&incomplete).is_err());

        let mut unbounded = serialize_model_parameters(&[sample()]);
        unbounded[0].insert("minValue".into(), Value::Null);
        unbounded[0].insert("maxValue".into(), Value::Null);
        let rebuilt = deserialize_model_parameters(&unbounded).unwrap();
        assert_eq!(rebuilt[0].minValue, None);
        assert_eq!(rebuilt[0].maxValue, None);
    }
}

pub(in crate::chat) fn serialize_tools(toolPrompts: &[ToolPrompt]) -> Vec<HashMap<String, Value>> {
    toolPrompts
        .iter()
        .map(|tool| {
            HashMap::from([
                ("categoryName".to_string(), json!("")),
                ("name".to_string(), json!(tool.name.clone())),
                ("description".to_string(), json!(tool.description.clone())),
                ("parameters".to_string(), json!(tool.parameters.clone())),
                ("details".to_string(), json!(tool.details.clone())),
                ("notes".to_string(), json!(tool.notes.clone())),
                (
                    "parametersStructured".to_string(),
                    json!(serialize_tool_parameters(tool.parametersStructured.as_ref())),
                ),
            ])
        })
        .collect()
}

fn serialize_tool_parameters(
    parametersStructured: Option<&Vec<ToolParameterSchema>>,
) -> Vec<HashMap<String, Value>> {
    match parametersStructured {
        Some(parametersStructured) => parametersStructured
            .iter()
            .map(|parameter| {
                HashMap::from([
                    ("name".to_string(), json!(parameter.name.clone())),
                    ("type".to_string(), json!(parameter.r#type.clone())),
                    ("description".to_string(), json!(parameter.description.clone())),
                    ("required".to_string(), json!(parameter.required)),
                    ("default".to_string(), json!(parameter.default.clone())),
                ])
            })
            .collect(),
        None => Vec::new(),
    }
}

/// Rejects malformed hook descriptors instead of dropping tools or fabricating schemas.
pub(in crate::chat) fn deserialize_tools(
    toolItems: Vec<HashMap<String, Value>>,
) -> Result<Vec<ToolPrompt>, AiServiceError> {
    let mut names = BTreeSet::new();
    toolItems
        .into_iter()
        .map(|item| {
            let value = serde_json::to_value(item)
                .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
            let tool: ToolPrompt = serde_json::from_value(value).map_err(|error| {
                AiServiceError::RequestFailed(format!("Invalid prompt hook tool: {error}"))
            })?;
            if tool.name.trim().is_empty() || !names.insert(tool.name.clone()) {
                return Err(AiServiceError::RequestFailed(format!(
                    "Invalid or duplicate prompt tool: {}",
                    tool.name
                )));
            }
            Ok(tool)
        })
        .collect()
}
