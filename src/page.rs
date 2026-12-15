use crate::front_matter;
use crate::images::Variant;
use anyhow::Context;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const WORDS_PER_MINUTE: usize = 200;

#[derive(Debug, serde::Deserialize, serde::Serialize)]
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
    #[serde(flatten)]
    pub extra: front_matter::Extra,
    pub image: Option<String>,
}

#[derive(Debug, serde::Serialize)]
pub struct Page {
    pub slug: String,
    pub front_matter: FrontMatter,
    #[serde(skip)]
    pub body: String,
    pub section: Option<String>,
    pub url: String,
    pub content: String,
    #[serde(skip)]
    pub assets: Vec<PathBuf>,
    #[serde(skip)]
    pub dir: PathBuf,
    pub reading_time: usize,
    pub card: Option<Variant>,
}

impl Page {
    pub fn load(dir: &Path, section: Option<String>) -> anyhow::Result<Self> {
        let file_path = dir.join("index.md");
        let slug = dir
            .file_name()
            .and_then(|name| name.to_str())
            .with_context(|| format!("Could not derive slug from {}", dir.display()))?;
        let (front_matter, body) = front_matter::read::<FrontMatter>(&file_path)?;
        let reading_time = body
            .split_whitespace()
            .count()
            .div_ceil(WORDS_PER_MINUTE)
            .max(1);
        let url = match &section {
            Some(section) => format!("/{section}/{slug}/"),
            None => format!("/{slug}/"),
        };
        let assets: Vec<PathBuf> = WalkDir::new(dir)
            .min_depth(1)
            .sort_by_file_name()
            .into_iter()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_file())
            .map(walkdir::DirEntry::into_path)
            .filter(|path| path != &file_path)
            .collect();

        Ok(Self {
            slug: slug.to_owned(),
            front_matter,
            body,
            section,
            url,
            content: String::new(),
            assets,
            dir: dir.to_path_buf(),
            reading_time,
            card: None,
        })
    }
}
