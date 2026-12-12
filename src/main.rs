mod config;
mod front_matter;
mod markdown;
mod page;
mod section;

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

    let mut posts = Vec::new();

    for entry in std::fs::read_dir("content/posts").context("Could not read content/posts")? {
        let entry = entry.context("reading an entry in content/posts")?;
        if entry
            .file_type()
            .context("Could not get file type")?
            .is_dir()
        {
            let post = Page::load(&entry.path(), Some("posts".to_owned()))?;
            if post.front_matter.draft && !include_drafts {
                continue;
            }
            posts.push(post);
        }
    }
    posts.sort_by_key(|post| std::cmp::Reverse(post.front_matter.date));

    let mut tags: BTreeMap<&str, Vec<&Page>> = BTreeMap::new();
    for post in &posts {
        for tag in &post.front_matter.tags {
            tags.entry(tag.as_str()).or_default().push(post);
        }
    }
    let tag_names: Vec<&str> = tags.keys().copied().collect();

    let mut tera = tera::Tera::new();
    tera.global_context().insert("config", &config);
    tera.global_context().insert("posts", &posts);
    tera.global_context().insert("tags", &tag_names);
    tera.load_from_glob("templates/**/*")
        .context("loading templates")?;

    let renderer = Renderer {
        tera,
        output_dir: PathBuf::from("public"),
    };

    for post in &posts {
        let mut context = tera::Context::new();
        context.insert("page", post);
        context.insert("content", &markdown::render(&post.body));
        renderer.write_page(
            "page.html",
            &context,
            &Path::new("posts").join(&post.slug).join("index.html"),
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
