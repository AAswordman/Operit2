use serde::{Deserialize, Serialize};

use crate::ModelConfigData::ModelListedSpec;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelOption {
    pub id: String,
    pub name: String,
    /// What the provider's own list said of the model, when it said anything.
    #[serde(default)]
    pub listed: ModelListedSpec,
}
