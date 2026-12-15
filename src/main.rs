mod assets;
mod config;
mod files;
mod filters;
mod front_matter;
mod images;
mod markdown;
mod page;
mod render;
mod section;
mod site;
mod styles;

use config::load_config;
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let include_drafts = std::env::args().any(|arg| arg == "--drafts");
    let config = load_config(Path::new("hawker.toml"))?;
    let mut site = site::Site::load(Path::new("content"), include_drafts, &config.front_matter)?;
    render::render(&mut site, &config, Path::new("public"))
}
