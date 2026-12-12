mod config;
mod front_matter;
mod markdown;
mod page;
mod section;
mod site;

use std::{collections::BTreeMap, path::Path, path::PathBuf};

use anyhow::Context;
use config::load_config;
use page::Page;

struct Renderer {
    tera: tera::Tera,
    output_dir: PathBuf,
}

impl Renderer {
    fn write_page(
        &self,
        template: &str,
        context: &tera::Context,
        relative_output: &Path,
    ) -> anyhow::Result<()> {
        let path_file = self.output_dir.join(relative_output);
        let page = self
            .tera
            .render(template, context)
            .with_context(|| format!("rendering {template}"))?;
        if let Some(path_dir) = &path_file.parent() {
            std::fs::create_dir_all(path_dir)
                .with_context(|| format!("failed to create directory {}", path_dir.display()))?;
        }
        std::fs::write(&path_file, page)
            .with_context(|| format!("unable to write {}", path_file.display()))?;
        Ok(())
    }
}

fn main() -> anyhow::Result<()> {
    let include_drafts = std::env::args().any(|arg| arg == "--drafts");
    let config = load_config(std::path::Path::new("hawker.toml"))?;

    match std::fs::remove_dir_all("public") {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("clearing public/"),
    }

    let site = site::Site::load(Path::new("content"), include_drafts)?;
    let mut tags: BTreeMap<&str, Vec<&Page>> = BTreeMap::new();
    for post in &site.pages {
        for tag in &post.front_matter.tags {
            tags.entry(tag.as_str()).or_default().push(post);
        }
    }
    for tagged in tags.values_mut() {
        tagged.sort_by_key(|page| std::cmp::Reverse(page.front_matter.date));
    }
    let tag_names: Vec<&str> = tags.keys().copied().collect();

    let dated_pages = site.dated_pages();
    let sections: Vec<&section::Section> = site.sections.values().collect();
    let mut tera = tera::Tera::new();
    tera.global_context().insert("config", &config);
    tera.global_context().insert("pages", &site.pages);
    tera.global_context().insert("dated_pages", &dated_pages);
    tera.global_context().insert("sections", &sections);
    tera.global_context().insert("tags", &tag_names);
    tera.load_from_glob("templates/**/*")
        .context("loading templates")?;

    let renderer = Renderer {
        tera,
        output_dir: PathBuf::from("public"),
    };

    for page in &site.pages {
        let mut context = tera::Context::new();
        context.insert("page", page);
        context.insert("content", &markdown::render(&page.body));
        renderer.write_page(
            "page.html",
            &context,
            &Path::new(page.url.trim_matches('/')).join("index.html"),
        )?;
    }

    for (name, section) in &site.sections {
        let mut context = tera::Context::new();
        context.insert("section", section);
        context.insert("pages", &site.section_pages(name)?);
        renderer.write_page(
            "section.html",
            &context,
            &Path::new(name).join("index.html"),
        )?;
    }

    for (current_tag, tagged_posts) in &tags {
        let mut context = tera::Context::new();
        context.insert("tag", current_tag);
        context.insert("tagged_posts", tagged_posts);
        renderer.write_page(
            "tag.html",
            &context,
            &Path::new("tags").join(current_tag).join("index.html"),
        )?;
    }

    let empty = tera::Context::new();
    renderer.write_page("index.html", &empty, Path::new("index.html"))?;
    renderer.write_page("404.html", &empty, Path::new("404.html"))?;
    renderer.write_page("sitemap.xml", &empty, Path::new("sitemap.xml"))?;
    Ok(())
}
