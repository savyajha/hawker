mod assets;
mod config;
mod files;
mod filters;
mod hash;
mod highlight;
mod markdown;
mod page;
mod render;
mod site;
mod templates;

use anyhow::Context;
use assets::Assets;
use config::Config;
use site::Site;
use std::collections::BTreeSet;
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
        &config.images,
        highlighter,
        Arc::clone(&assets),
    )?;
    let template_names: BTreeSet<&str> = tera.get_template_names().collect();
    let mut site = Site::load(content_dir, &config, &template_names, assets)?;
    let hooks = markdown::Hooks::new(&tera, tera::Value::from_serializable(&config));
    for page in &mut site.pages {
        let snapshot = tera::Value::from_serializable(page);
        page.content = markdown::render(&page.body, &hooks, &snapshot)
            .with_context(|| format!("rendering the body of {}", page.url))?;
    }
    render::render(&site, &config, &tera, Path::new("public"))
}
