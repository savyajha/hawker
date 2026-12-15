use crate::files;
use crate::images::Format;
use crate::markdown;
use crate::section::Section;
use crate::site::Site;
use crate::styles;
use crate::{config::Config, filters};
use anyhow::Context;
use rayon::prelude::*;
use std::path::{Path, PathBuf};

const CARD_WIDTH: u32 = 1200;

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
        let page = self
            .tera
            .render(template, context)
            .with_context(|| format!("rendering {template}"))?;
        files::write(&self.output_dir.join(relative_output), page.as_bytes())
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

fn load_templates(config: &Config, stylesheet: &str) -> anyhow::Result<tera::Tera> {
    let mut tera = tera::Tera::new();
    tera.register_filter("date", filters::date);
    tera.register_filter("json_encode", filters::json_encode);
    tera.add_raw_template("hooks/image.html", include_str!("hooks/image.html"))
        .context("loading built-in templates")?;
    tera.global_context().insert("config", config);
    tera.global_context().insert("stylesheet", &stylesheet);
    tera.load_from_glob("templates/**/*")
        .context("loading templates")?;
    Ok(tera)
}

pub fn render(site: &mut Site, config: &Config, output_dir: &Path) -> anyhow::Result<()> {
    match std::fs::remove_dir_all(output_dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).with_context(|| format!("clearing {}", output_dir.display()));
        }
    }

    copy_static(Path::new("static"), output_dir)?;
    let stylesheet = styles::build(Path::new("assets/css/styles.css"), output_dir)?;

    let images = crate::images::Images {
        config: &config.images,
        output_dir,
        cache_dir: Path::new(".hawker-cache/images"),
    };

    let mut tera = load_templates(config, &stylesheet)?;

    site.pages
        .par_iter_mut()
        .try_for_each(|page| -> anyhow::Result<()> {
            let hooks = markdown::Hooks {
                tera: &tera,
                images: &images,
                page_dir: &page.dir,
                front_matter: tera::Value::from_serializable(&page.front_matter),
            };
            page.content = markdown::render(&page.body, &hooks)?;
            if let Some(image) = &page.front_matter.image {
                page.card =
                    Some(images.request(&page.dir.join(image), CARD_WIDTH, Format::Jpeg)?);
            }
            Ok(())
        })?;

    site.sections
        .par_iter_mut()
        .try_for_each(|(_, section)| -> anyhow::Result<()> {
            let hooks = markdown::Hooks {
                tera: &tera,
                images: &images,
                page_dir: &section.dir,
                front_matter: tera::Value::from_serializable(&section.front_matter),
            };
            section.content = markdown::render(&section.body, &hooks)?;
            Ok(())
        })?;

    let tags = site.tags();
    let tag_names: Vec<&str> = tags.keys().copied().collect();

    let dated_pages = site.dated_pages();
    let sections: Vec<&Section> = site.sections.values().collect();

    tera.global_context().insert("pages", &site.pages);
    tera.global_context().insert("dated_pages", &dated_pages);
    tera.global_context().insert("sections", &sections);
    tera.global_context().insert("tags", &tag_names);

    let renderer = Renderer {
        tera,
        output_dir: output_dir.to_path_buf(),
    };

    site.pages
        .par_iter()
        .try_for_each(|page| -> anyhow::Result<()> {
            let mut context = tera::Context::new();
            context.insert("page", page);
            context.insert("content", &page.content);
            renderer.write_page(
                "page.html",
                &context,
                &Path::new(page.url.trim_matches('/')).join("index.html"),
            )
        })?;

    site.sections
        .par_iter()
        .try_for_each(|(name, section)| -> anyhow::Result<()> {
            let mut context = tera::Context::new();
            context.insert("section", section);
            context.insert("pages", &site.section_pages(name)?);
            renderer.write_page(
                "section.html",
                &context,
                &Path::new(name).join("index.html"),
            )
        })?;

    tags.par_iter()
        .try_for_each(|(current_tag, tagged_posts)| -> anyhow::Result<()> {
            let mut context = tera::Context::new();
            context.insert("tag", current_tag);
            context.insert("tagged_posts", tagged_posts);
            renderer.write_page(
                "tag.html",
                &context,
                &Path::new("tags").join(current_tag).join("index.html"),
            )
        })?;

    let empty = tera::Context::new();
    renderer.write_page("index.html", &empty, Path::new("index.html"))?;
    renderer.write_page("404.html", &empty, Path::new("404.html"))?;
    renderer.write_page("sitemap.xml", &empty, Path::new("sitemap.xml"))?;
    renderer.write_page("atom.xml", &empty, Path::new("atom.xml"))?;

    Ok(())
}
