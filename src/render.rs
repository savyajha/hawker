use crate::config::Config;
use crate::files;
use crate::site::Site;
use anyhow::Context;
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const SITE_TEMPLATES: [&str; 3] = ["sitemap.xml", "atom.xml", "robots.txt"];

fn output_path(output_dir: &Path, url: &str) -> PathBuf {
    let relative = url.trim_start_matches('/');
    if url.ends_with('/') {
        output_dir.join(relative).join("index.html")
    } else {
        output_dir.join(relative)
    }
}

fn copy_static(static_dir: &Path, output_dir: &Path) -> anyhow::Result<()> {
    if !static_dir.is_dir() {
        return Ok(());
    }
    for entry in walkdir::WalkDir::new(static_dir).follow_links(true) {
        let entry = entry.with_context(|| format!("walking {}", static_dir.display()))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let target = output_dir.join(entry.path().strip_prefix(static_dir)?);
        files::copy(entry.path(), &target)?;
    }
    Ok(())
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
    copy_static(Path::new("static"), output_dir)?;

    let config = tera::Value::from_serializable(config);
    let converted: Vec<tera::Value> = site
        .pages
        .par_iter()
        .map(tera::Value::from_serializable)
        .collect();
    let all_pages = tera::Value::from(converted);
    let site_value = tera::Value::from(BTreeMap::from([("pages", all_pages.clone())]));
    let pages = all_pages.as_array().unwrap_or_default();

    site.pages
        .par_iter()
        .zip(pages)
        .try_for_each(|(page, value)| -> anyhow::Result<()> {
            let members: Vec<tera::Value> = site
                .members(page)?
                .into_iter()
                .map(|index| pages[index].clone())
                .collect();
            let mut context = tera::Context::new();
            context.insert_value("config", config.clone());
            context.insert_value("site", site_value.clone());
            context.insert_value("page", value.clone());
            context.insert_value("pages", tera::Value::from(members));

            let html = tera
                .render(&page.template, &context)
                .with_context(|| format!("rendering {} with {}", page.url, page.template))?;
            files::write(&output_path(output_dir, &page.url), html.as_bytes())
        })?;

    let mut context = tera::Context::new();
    context.insert_value("config", config);
    context.insert_value("site", site_value);
    context.insert_value("pages", all_pages);
    for name in SITE_TEMPLATES {
        if tera.get_template_names().any(|template| template == name) {
            let text = tera
                .render(name, &context)
                .with_context(|| format!("rendering {name}"))?;
            files::write(&output_dir.join(name), text.as_bytes())?;
        }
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
