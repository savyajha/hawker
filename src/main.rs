mod assets;
mod config;
mod files;
mod filters;
mod hash;
mod highlight;
mod images;
mod markdown;
mod page;
mod render;
mod site;
mod styles;
mod templates;

use anyhow::Context;
use assets::Assets;
use config::Config;
use rayon::prelude::*;
use site::Site;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

fn main() -> anyhow::Result<()> {
    let drafts = std::env::args().any(|arg| arg == "--drafts");
    let config = Config::load(Path::new("hawker.toml"), drafts)?;
    let content_dir = Path::new("content");
    let assets = Arc::new(Assets::default());
    let highlighter = highlight::Highlighter::load(&config.highlighting)?;
    let tera = templates::load(
        Path::new("templates"),
        content_dir,
        Path::new("assets"),
        &config.images,
        highlighter,
        Arc::clone(&assets),
    )?;
    let template_names: BTreeSet<&str> = tera.get_template_names().collect();
    let mut site = Site::load(content_dir, &config, &template_names, assets)?;
    let hooks = markdown::Hooks::new(&tera, tera::Value::from_serializable(&config));
    let urls: BTreeMap<String, String> = site
        .pages
        .iter()
        .map(|page| (page.path.clone(), page.url.clone()))
        .collect();
    site.pages
        .par_iter_mut()
        .try_for_each(|page| -> anyhow::Result<()> {
            let snapshot = tera::Value::from_serializable(page);
            let document = markdown::Document {
                hooks: &hooks,
                page: &snapshot,
                directory: &page.path,
                urls: &urls,
                body_line: page.body_line,
            };
            page.content =
                markdown::render(&page.body, &document).with_context(|| match &page.source {
                    Some(file) => file.display().to_string(),
                    None => format!("rendering the body of {}", page.url),
                })?;
            Ok(())
        })?;
    let output_dir = Path::new("public");
    render::render(&site, &config, &tera, output_dir)?;
    let prune = std::env::args().any(|arg| arg == "--prune");
    site.assets
        .build(output_dir, Path::new(".hawker-cache"), prune)
}
