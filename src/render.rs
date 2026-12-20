use crate::config::Config;
use crate::files;
use crate::site::Site;
use anyhow::Context;
use std::path::{Path, PathBuf};

fn output_path(output_dir: &Path, url: &str) -> PathBuf {
    let relative = url.trim_start_matches('/');
    if url.ends_with('/') {
        output_dir.join(relative).join("index.html")
    } else {
        output_dir.join(relative)
    }
}

pub fn render(
    site: &Site,
    config: &Config,
    tera: &tera::Tera,
    output_dir: &Path,
) -> anyhow::Result<()> {
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)
            .with_context(|| format!("clearing {}", output_dir.display()))?;
    }
    for page in &site.pages {
        let mut context = tera::Context::new();
        context.insert("config", config);
        context.insert("page", page);
        context.insert("pages", &site.members(page)?);

        let html = tera
            .render(&page.template, &context)
            .with_context(|| format!("rendering {} with {}", page.url, page.template))?;
        files::write(&output_path(output_dir, &page.url), html.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_map_to_files() {
        let out = Path::new("public");
        assert_eq!(output_path(out, "/"), Path::new("public/index.html"));
        assert_eq!(
            output_path(out, "/posts/why-odhcpd/"),
            Path::new("public/posts/why-odhcpd/index.html")
        );
        assert_eq!(output_path(out, "/404.html"), Path::new("public/404.html"));
    }
}
