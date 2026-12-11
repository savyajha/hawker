mod markdown;
mod post;

use anyhow::Context;
use post::load_post;

fn main() -> anyhow::Result<()> {
    let include_drafts = std::env::args().any(|arg| arg == "--drafts");
    let mut posts = Vec::new();

    let mut tera = tera::Tera::new();
    tera.load_from_glob("templates/**/*.html")
        .context("loading templates")?;

    for entry in std::fs::read_dir("content/posts").context("Could not read content/posts")? {
        let entry = entry.context("reading an entry in content/posts")?;
        if entry
            .file_type()
            .context("Could not get file type")?
            .is_dir()
        {
            let post = load_post(&entry.path())?;
            if post.front_matter.draft && !include_drafts {
                continue;
            }
            posts.push(post);
        }
    }
    posts.sort_by_key(|post| std::cmp::Reverse(post.front_matter.date));
    for post in &posts {
        let mut context = tera::Context::new();
        context.insert("post", post);
        context.insert("content", &markdown::render(&post.body));

        let page = tera
            .render("post.html", &context)
            .with_context(|| format!("rendering {}", &post.slug))?;
        let output_dir = std::path::Path::new("public/posts").join(&post.slug);
        std::fs::create_dir_all(&output_dir)
            .with_context(|| format!("familed to create directory for post {}", &post.slug))?;
        std::fs::write(output_dir.join("index.html"), page)
            .with_context(|| format!("unable to write public/posts/{}/index.html", &post.slug))?;
    }
    Ok(())
}
