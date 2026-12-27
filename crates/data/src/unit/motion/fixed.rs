use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fixed {
    /// Height of components without a mount above the ground. Optics are at the top of the body instead.
    #[serde(default = "raised")]
    #[schemars(extend("least" = "0m", "most" = "1km"))]
    pub height: Length,
    /// Width, height and length of the body, which stands on the ground. It replaces `size`.
    #[serde(default)]
    #[schemars(extend("above" = "0m", "most" = "1km"))]
    pub body: Option<[Length; 3]>,
}

fn raised() -> Length {
    Length(5.0)
}
