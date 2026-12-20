mod assets;
mod config;
mod files;
mod filters;
mod markdown;
mod page;
mod render;
mod site;
mod templates;

use config::Config;
use site::Site;
use std::collections::BTreeSet;
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let drafts = std::env::args().any(|arg| arg == "--drafts");
    let config = Config::load(Path::new("hawker.toml"), drafts)?;
    let tera = templates::load(Path::new("templates"))?;
    let template_names: BTreeSet<&str> = tera.get_template_names().collect();
    let mut site = Site::load(Path::new("content"), &config, &template_names)?;
    for page in &mut site.pages {
        page.content = markdown::render(&page.body);
    }
    render::render(&site, &config, &tera, Path::new("public"))
}
