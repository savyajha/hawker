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
    pub front_matter: SectionFrontMatter,
}

fn split_yaml_front_matter(text: &str) -> Option<(&str, &str)> {
    text.strip_prefix("---\n")?.split_once("\n---\n")
}

impl Section {
    pub fn load(dir: &Path) -> anyhow::Result<Self> {
        let file_path = dir.join("_index.md");
        let Some(slug) = dir.file_name().and_then(|name| name.to_str()) else {
            anyhow::bail!("Could not derive slug from {}", dir.display());
        };

        let front_matter: SectionFrontMatter = if file_path.is_file() {
            let file_contents = std::fs::read_to_string(&file_path)
                .with_context(|| format!("reading {}", file_path.display()))?;

            let Some((yaml_raw, _)) = split_yaml_front_matter(&file_contents) else {
                anyhow::bail!("no frontmatter in {}", file_path.display());
            };

            serde_saphyr::from_str(yaml_raw)
                .with_context(|| format!("parsing front matter in {}", file_path.display()))?
        } else {
            SectionFrontMatter {
                title: slug.to_owned(),
                description: None,
            }
        };

        Ok(Self {
            slug: slug.to_owned(),
            front_matter,
        })
    }
}
