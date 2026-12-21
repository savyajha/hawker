use anyhow::Context;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct FrontMatterConfig {
    pub extra_keys: Option<Vec<String>>,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ImageConfig {
    pub widths: Vec<u32>,
    pub jpeg_quality: u8,
    pub avif_quality: u8,
    pub avif_speed: u8,
}

impl Default for ImageConfig {
    fn default() -> Self {
        Self {
            widths: vec![480, 768, 1200, 1600],
            jpeg_quality: 80,
            avif_quality: 70,
            avif_speed: 6,
        }
    }
}

#[derive(Debug, Default, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct HighlightConfig {
    pub light_theme: Option<String>,
    pub dark_theme: Option<String>,
    pub themes: Vec<PathBuf>,
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub base_url: String,
    pub title: String,
    pub description: String,
    pub author: String,
    #[serde(default)]
    pub images: ImageConfig,
    #[serde(default)]
    pub highlighting: HighlightConfig,
    #[serde(default)]
    pub extra: toml::Table,
    #[serde(default)]
    pub front_matter: FrontMatterConfig,
    #[serde(default)]
    pub taxonomies: BTreeSet<String>,
    #[serde(skip)]
    pub drafts: bool,
}

impl Config {
    pub fn load(path: &Path, drafts: bool) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("unable to read {}", path.display()))?;
        let mut config: Self =
            toml::from_str(&text).with_context(|| format!("failed to parse {}", path.display()))?;
        config.drafts = drafts;
        Ok(config)
    }
}
