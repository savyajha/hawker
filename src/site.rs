use crate::config::FrontMatterConfig;
use crate::front_matter;
use crate::page::Page;
use crate::section::Section;
use anyhow::Context;
use std::collections::BTreeMap;
use std::path::Path;
use walkdir::WalkDir;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DirectoryKind {
    Page,
    Section,
    Empty,
}

#[derive(Debug)]
pub struct Site {
    pub pages: Vec<Page>,
    pub sections: BTreeMap<String, Section>,
}

fn has_subdirectory(dir: &Path) -> anyhow::Result<bool> {
    Ok(std::fs::read_dir(dir)
        .with_context(|| format!("could not read {}", dir.display()))?
        .filter_map(Result::ok)
        .any(|entry| entry.path().is_dir()))
}

fn classify(dir: &Path) -> anyhow::Result<DirectoryKind> {
    if dir.join("index.md").is_file() {
        return Ok(DirectoryKind::Page);
    } else if dir.join("_index.md").is_file() || has_subdirectory(dir)? {
        return Ok(DirectoryKind::Section);
    }
    Ok(DirectoryKind::Empty)
}

fn relative_path(content_dir: &Path, dir: &Path) -> anyhow::Result<String> {
    let text = dir
        .strip_prefix(content_dir)?
        .to_str()
        .with_context(|| format!("{} is not valid UTF-8", dir.display()))?;
    Ok(text.to_owned())
}

fn section_of(content_dir: &Path, dir: &Path) -> anyhow::Result<Option<String>> {
    let Some(parent) = dir.parent() else {
        return Ok(None);
    };
    let path = relative_path(content_dir, parent)?;
    Ok(if path.is_empty() { None } else { Some(path) })
}

impl Site {
    pub fn load(
        content_dir: &Path,
        include_drafts: bool,
        settings: &FrontMatterConfig,
    ) -> anyhow::Result<Self> {
        let allowed = settings.extra_keys.as_deref();
        let mut pages: Vec<Page> = Vec::new();
        let mut sections: BTreeMap<String, Section> = BTreeMap::new();
        let mut walker = WalkDir::new(content_dir)
            .min_depth(1)
            .follow_links(true)
            .sort_by_file_name()
            .into_iter();

        while let Some(entry) = walker.next() {
            let entry = entry.with_context(|| format!("walking {}", content_dir.display()))?;
            if !entry.file_type().is_dir() {
                continue;
            }
            let dir = entry.path();

            match classify(dir)? {
                DirectoryKind::Page => {
                    let page = Page::load(dir, section_of(content_dir, dir)?)?;
                    front_matter::check_extra_keys(
                        &page.front_matter.extra,
                        allowed,
                        &dir.join("index.md"),
                    )?;
                    pages.push(page);
                    walker.skip_current_dir();
                }
                DirectoryKind::Section => {
                    let path = relative_path(content_dir, dir)?;
                    let section = Section::load(dir, path.clone())?;
                    front_matter::check_extra_keys(
                        &section.front_matter.extra,
                        allowed,
                        &dir.join("_index.md"),
                    )?;
                    sections.insert(path, section);
                }
                DirectoryKind::Empty => {
                    eprintln!("warning: skipping {}: nothing to load", dir.display());
                }
            }
        }
        pages.retain(|page| include_drafts || !page.front_matter.draft);
        Ok(Site { pages, sections })
    }

    pub fn section_pages(&self, name: &str) -> anyhow::Result<Vec<&Page>> {
        let mut pages: Vec<&Page> = self
            .pages
            .iter()
            .filter(|page| page.section.as_deref() == Some(name))
            .collect();
        let dated = pages
            .iter()
            .filter(|page| page.front_matter.date.is_some())
            .count();
        if dated == pages.len() {
            pages.sort_by_key(|page| std::cmp::Reverse(page.front_matter.date));
        } else if dated == 0 {
            pages.sort_by(|a, b| a.front_matter.title.cmp(&b.front_matter.title));
        } else {
            anyhow::bail!("section {name} mixes dated and undated pages");
        }
        Ok(pages)
    }

    pub fn dated_pages(&self) -> Vec<&Page> {
        let mut pages: Vec<&Page> = self
            .pages
            .iter()
            .filter(|page| page.front_matter.date.is_some())
            .collect();
        pages.sort_by_key(|page| std::cmp::Reverse(page.front_matter.date));
        pages
    }

    pub fn tags(&self) -> BTreeMap<&str, Vec<&Page>> {
        let mut tags: BTreeMap<&str, Vec<&Page>> = BTreeMap::new();
        for page in &self.pages {
            for tag in &page.front_matter.tags {
                tags.entry(tag.as_str()).or_default().push(page);
            }
        }
        for tagged in tags.values_mut() {
            tagged.sort_by_key(|page| std::cmp::Reverse(page.front_matter.date));
        }
        tags
    }
}
