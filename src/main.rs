mod post;

use anyhow::Context;
use post::load_post;

fn main() -> anyhow::Result<()> {
    let include_drafts = std::env::args().any(|arg| arg == "--drafts");
    let mut posts = Vec::new();
    for entry in std::fs::read_dir("content/posts").context("Could not read content/posts")? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            let post = load_post(&entry.path())?;
            if post.front_matter.draft && !include_drafts {
                continue;
            }
            posts.push(post);
        }
    }
    posts.sort_by_key(|post| std::cmp::Reverse(post.front_matter.date));
    for post in &posts {
        println!(
            "{} {} {}",
            post.front_matter.date, post.slug, post.front_matter.title
        );
    }
    Ok(())
}
