use anyhow::Context;
use std::path::Path;

#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct FrontMatter {
    pub title: String,
    pub date: jiff::civil::Date,
    pub description: String,
    pub tags: Vec<String>,
    pub cover_credit: Option<String>,
    pub cover_credit_url: Option<String>,
    #[serde(default)]
    pub draft: bool,
}

#[derive(Debug, serde::Serialize)]
pub struct Post {
    pub slug: String,
    pub front_matter: FrontMatter,
    #[serde(skip)]
    pub body: String,
}

fn split_yaml_front_matter(text: &str) -> Option<(&str, &str)> {
    text.strip_prefix("---\n")?.split_once("\n---\n")
}

pub fn load_post(dir: &Path) -> anyhow::Result<Post> {
    let file_path = dir.join("index.md");
    let Some(slug) = dir.file_name().and_then(|name| name.to_str()) else {
        anyhow::bail!("Could not derive slug from {}", dir.display());
    };
    let file_contents = std::fs::read_to_string(&file_path)
        .with_context(|| format!("reading {}", file_path.display()))?;

    let Some((yaml_raw, body)) = split_yaml_front_matter(&file_contents) else {
        anyhow::bail!("no frontmatter in {}", file_path.display());
    };

    let front_matter: FrontMatter = serde_saphyr::from_str(yaml_raw)
        .with_context(|| format!("parsing front matter in {}", file_path.display()))?;

    Ok(Post {
        slug: slug.to_owned(),
        front_matter,
        body: body.to_owned(),
    })
}
