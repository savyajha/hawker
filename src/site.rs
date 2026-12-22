use crate::assets::Assets;
use crate::config::Config;
use crate::page::{Kind, Page};
use anyhow::Context;
use std::cmp::Ordering;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use walkdir::WalkDir;

#[derive(Debug)]
pub struct Site {
    pub pages: Vec<Page>,
    pub assets: Arc<Assets>,
}

/// A directory's place in the site: its location relative to the content directory.
fn relative_path(content_dir: &Path, dir: &Path) -> anyhow::Result<String> {
    let text = dir
        .strip_prefix(content_dir)?
        .to_str()
        .with_context(|| format!("{} is not valid UTF-8", dir.display()))?;
    Ok(text.to_owned())
}

fn ensure_list(
    pages: &mut BTreeMap<String, Page>,
    path: String,
    taxonomies: &BTreeSet<String>,
    template_names: &BTreeSet<&str>,
) -> anyhow::Result<()> {
    if let Entry::Vacant(slot) = pages.entry(path) {
        let path = slot.key().clone();
        let kind = Kind::list(&path, taxonomies);
        slot.insert(Page::new(kind, path, None, template_names)?);
    }
    Ok(())
}

fn check_extra_keys(page: &Page, config: &Config) -> anyhow::Result<()> {
    let Some(allowed) = &config.front_matter.extra_keys else {
        return Ok(());
    };
    for key in page.meta.extra.keys() {
        if !allowed.contains(key) && !config.taxonomies.contains(key) {
            anyhow::bail!("unknown front matter key `{key}` in /{}/", page.path);
        }
    }
    Ok(())
}

fn default_order(a: &Page, b: &Page) -> Ordering {
    b.meta
        .date
        .cmp(&a.meta.date)
        .then_with(|| a.meta.title.cmp(&b.meta.title))
        .then_with(|| a.path.cmp(&b.path))
}

impl Site {
    pub fn members(&self, list: &Page) -> anyhow::Result<Vec<usize>> {
        let mut members = Vec::new();
        for (index, page) in self.pages.iter().enumerate() {
            let belongs = match list.kind {
                Kind::Home | Kind::Section | Kind::Taxonomy => {
                    page.kind != Kind::Error && page.parent() == Some(list.path.as_str())
                }
                Kind::Term => {
                    let (taxonomy, term) = list.path.rsplit_once('/').unwrap_or_default();
                    page.terms(taxonomy)?.iter().any(|entry| entry == term)
                }
                Kind::Leaf | Kind::Error => false,
            };
            if belongs {
                members.push(index);
            }
        }

        Ok(members)
    }

    pub fn load(
        content_dir: &Path,
        config: &Config,
        template_names: &BTreeSet<&str>,
        assets: Arc<Assets>,
    ) -> anyhow::Result<Self> {
        let mut pages: BTreeMap<String, Page> = BTreeMap::new();
        let taxonomies = &config.taxonomies;
        let mut walker = WalkDir::new(content_dir)
            .follow_links(true)
            .sort_by_file_name()
            .into_iter();

        while let Some(entry) = walker.next() {
            let entry = entry.with_context(|| format!("walking {}", content_dir.display()))?;
            if !entry.file_type().is_dir() {
                continue;
            }
            let dir = entry.path();
            let path = relative_path(content_dir, dir)?;

            match Kind::classify(dir, &path, taxonomies)? {
                Some(kind @ (Kind::Leaf | Kind::Error)) => {
                    let source = dir.join("index.md");
                    let page = Page::new(kind, path.clone(), Some(source), template_names)?;
                    check_extra_keys(&page, config)?;
                    if page.meta.draft && !config.drafts {
                        walker.skip_current_dir();
                        continue;
                    }
                    for taxonomy in taxonomies {
                        for term in page.terms(taxonomy)? {
                            ensure_list(&mut pages, taxonomy.clone(), taxonomies, template_names)?;
                            ensure_list(
                                &mut pages,
                                format!("{taxonomy}/{term}"),
                                taxonomies,
                                template_names,
                            )?;
                        }
                    }
                    pages.insert(path, page);
                    walker.skip_current_dir();
                }
                Some(kind) => {
                    let index = dir.join("_index.md");
                    let source = index.is_file().then_some(index);
                    let page = Page::new(kind, path.clone(), source, template_names)?;
                    check_extra_keys(&page, config)?;
                    pages.insert(path, page);
                }
                None => eprintln!("warning: skipping {}: nothing to load", dir.display()),
            }
        }

        let mut pages: Vec<Page> = pages.into_values().collect();
        pages.sort_by(default_order);

        Ok(Self { pages, assets })
    }
}
