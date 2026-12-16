mod assets;
mod config;
mod page;
mod site;

use config::Config;
use site::Site;
use std::collections::BTreeSet;
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let drafts = std::env::args().any(|arg| arg == "--drafts");
    let config = Config::load(Path::new("hawker.toml"), drafts)?;
    let template_names = BTreeSet::from(["page.html", "list.html"]);
    let site = Site::load(Path::new("content"), &config, &template_names)?;
    for page in &site.pages {
        println!(
            "{:?}\t{:?}\t{}\t{}\t{:?}",
            page.kind, page.path, page.url, page.template, page.meta.title
        );
    }
    Ok(())
}
