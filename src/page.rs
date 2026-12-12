use crate::front_matter;
use std::path::Path;

#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct FrontMatter {
    pub title: String,
    pub date: Option<jiff::civil::Date>,
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub cover_credit: Option<String>,
    pub cover_credit_url: Option<String>,
    #[serde(default)]
    pub draft: bool,
}

#[derive(Debug, serde::Serialize)]
pub struct Page {
    pub slug: String,
    pub front_matter: FrontMatter,
    #[serde(skip)]
    pub body: String,
    pub section: Option<String>,
    pub url: String,
}

impl Page {
    pub fn load(dir: &Path, section: Option<String>) -> anyhow::Result<Self> {
        let file_path = dir.join("index.md");
        let Some(slug) = dir.file_name().and_then(|name| name.to_str()) else {
            anyhow::bail!("Could not derive slug from {}", dir.display());
        };

        let (front_matter, body) = front_matter::read::<FrontMatter>(&file_path)?;
        let url = match &section {
            Some(section) => format!("/{section}/{slug}/"),
            None => format!("/{slug}/"),
        };

        Ok(Self {
            slug: slug.to_owned(),
            front_matter,
            body,
            section,
            url,
        })
    }
}
