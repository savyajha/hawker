use anyhow::Context;
use serde::de::DeserializeOwned;
use std::path::Path;

fn split_yaml_front_matter(text: &str) -> Option<(&str, &str)> {
    text.strip_prefix("---\n")?.split_once("\n---\n")
}

pub fn read<T: DeserializeOwned>(path: &Path) -> anyhow::Result<(T, String)> {
    let file_contents =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;

    let Some((yaml_raw, body)) = split_yaml_front_matter(&file_contents) else {
        anyhow::bail!("no frontmatter in {}", path.display());
    };

    let front_matter = serde_saphyr::from_str(yaml_raw)
        .with_context(|| format!("parsing front matter in {}", path.display()))?;

    Ok((front_matter, body.to_owned()))
}
