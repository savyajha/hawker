use crate::page::Page;
use crate::section::Section;
use anyhow::Context;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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

fn subdirectories(dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut subdirs = Vec::new();
    for entry in
        std::fs::read_dir(dir).with_context(|| format!("could not read {}", dir.display()))?
    {
        let subdir = entry.with_context(|| format!("reading an entry in {}", dir.display()))?;
        if subdir.file_type()?.is_dir() {
            subdirs.push(subdir.path());
        }
    }
    subdirs.sort();
    Ok(subdirs)
}

fn classify(dir: &Path) -> anyhow::Result<DirectoryKind> {
    if dir.join("index.md").is_file() {
        return Ok(DirectoryKind::Page);
    } else if dir.join("_index.md").is_file() || !subdirectories(dir)?.is_empty() {
        return Ok(DirectoryKind::Section);
    }
    Ok(DirectoryKind::Empty)
}

impl Site {
    pub fn load(content_dir: &Path, include_drafts: bool) -> anyhow::Result<Self> {
        let mut pages: Vec<Page> = Vec::new();
        let mut sections: BTreeMap<String, Section> = BTreeMap::new();
        for dir in subdirectories(content_dir)? {
            match classify(&dir)? {
                DirectoryKind::Page => {
                    pages.push(Page::load(&dir, None)?);
                }
                DirectoryKind::Section => {
                    let section = Section::load(&dir)?;
                    for child in subdirectories(&dir)? {
                        match classify(&child)? {
                            DirectoryKind::Page => {
                                pages.push(Page::load(&child, Some(section.slug.clone()))?);
                            }
                            DirectoryKind::Section => {
                                anyhow::bail!(
                                    "nested sections are not supported: {}",
                                    child.display()
                                );
                            }
                            DirectoryKind::Empty => {
                                eprintln!("warning: skipping {}, no index.md", child.display());
                            }
                        }
                    }
                    sections.insert(section.slug.clone(), section);
                }
                DirectoryKind::Empty => {
                    eprintln!("warning: skipping {}, no index.md", dir.display());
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
            anyhow::bail!("section {name} mixes dated and undated pages")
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
}
