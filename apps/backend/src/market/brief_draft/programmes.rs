use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Deserialize)]
struct Catalogue {
    specialties: Vec<Specialty>,
}
#[derive(Deserialize)]
struct Specialty {
    recommendations: Vec<Programme>,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Programme {
    pub programme_id: String,
    pub title: String,
    pub issuer: String,
    pub source_url: String,
    pub rationale: String,
}

pub(super) static PROGRAMMES: LazyLock<Vec<Programme>> = LazyLock::new(|| {
    serde_json::from_str::<Catalogue>(marketplace_chain::discovery::RECOMMENDATIONS)
        .expect("bundled qualification catalogue")
        .specialties
        .into_iter()
        .flat_map(|s| s.recommendations)
        .collect()
});
