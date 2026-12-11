use anyhow::Context;
use std::path::Path;

#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub base_url: String,
    pub title: String,
    pub description: String,
    pub author: String,
}

pub fn load_config(path: &Path) -> anyhow::Result<Config> {
    let config_contents = std::fs::read_to_string(path)
        .with_context(|| format!("unable to read {}", path.display()))?;
    let config = toml::from_str(&config_contents)
        .with_context(|| format!("failed to parse {}", path.display()))?;
    Ok(config)
}
