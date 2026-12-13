use crate::front_matter;
use anyhow::Context;
use std::path::Path;

#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct SectionFrontMatter {
    pub title: String,
    pub description: Option<String>,
}

#[derive(Debug, serde::Serialize)]
pub struct Section {
    pub slug: String,
    pub path: String,
    pub front_matter: SectionFrontMatter,
}

impl Section {
    pub fn load(dir: &Path, path: String) -> anyhow::Result<Self> {
        let file_path = dir.join("_index.md");
        let slug = dir
            .file_name()
            .and_then(|name| name.to_str())
            .with_context(|| format!("Could not derive slug from {}", dir.display()))?;

        let front_matter = if file_path.is_file() {
            front_matter::read::<SectionFrontMatter>(&file_path)?.0
        } else {
            SectionFrontMatter {
                title: slug.to_owned(),
                description: None,
            }
        };

        Ok(Self {
            slug: slug.to_owned(),
            path,
            front_matter,
        })
    }
}
