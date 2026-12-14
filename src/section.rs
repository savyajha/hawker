use crate::front_matter;
use anyhow::Context;
use std::path::{Path, PathBuf};

#[derive(Debug, serde::Deserialize, serde::Serialize)]
pub struct SectionFrontMatter {
    pub title: String,
    pub description: Option<String>,
    #[serde(flatten)]
    pub extra: front_matter::Extra,
}

#[derive(Debug, serde::Serialize)]
pub struct Section {
    pub slug: String,
    pub path: String,
    pub front_matter: SectionFrontMatter,
    #[serde(skip)]
    pub body: String,
    pub content: String,
    #[serde(skip)]
    pub dir: PathBuf,
}

impl Section {
    pub fn load(dir: &Path, path: String) -> anyhow::Result<Self> {
        let file_path = dir.join("_index.md");
        let slug = dir
            .file_name()
            .and_then(|name| name.to_str())
            .with_context(|| format!("Could not derive slug from {}", dir.display()))?;

        let (front_matter, body) = if file_path.is_file() {
            front_matter::read::<SectionFrontMatter>(&file_path)?
        } else {
            (
                SectionFrontMatter {
                    title: slug.to_owned(),
                    description: None,
                    extra: front_matter::Extra::new(),
                },
                String::new(),
            )
        };

        Ok(Self {
            slug: slug.to_owned(),
            path,
            front_matter,
            body,
            content: String::new(),
            dir: dir.to_path_buf(),
        })
    }
}
