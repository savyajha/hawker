use crate::images::{Format, Images, Variant};
use anyhow::Context;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, html::push_html};
use std::path::Path;

pub struct Hooks<'a> {
    pub tera: &'a tera::Tera,
    pub images: &'a Images<'a>,
    pub page_dir: &'a Path,
    pub front_matter: tera::Value,
}

#[derive(serde::Serialize)]
pub struct Source {
    pub mimetype: &'static str,
    pub variants: Vec<Variant>,
}

impl Hooks<'_> {
    fn image_sources(&self, src: &str) -> anyhow::Result<Vec<Source>> {
        if src.contains("://") || src.starts_with('/') {
            return Ok(Vec::new());
        }
        let source = self.page_dir.join(src);
        if !source.is_file() {
            anyhow::bail!("image {src} not found in {}", self.page_dir.display());
        }

        let mut sources = Vec::new();
        for format in [Format::Avif, Format::Jpeg] {
            let mut variants = Vec::new();
            for &width in &self.images.config.widths {
                variants.push(self.images.request(&source, width, format)?);
            }
            variants.dedup_by_key(|variant| variant.width);
            sources.push(Source {
                mimetype: format.mimetype(),
                variants,
            });
        }
        Ok(sources)
    }
}

fn collect_element<'a>(events: &mut impl Iterator<Item = Event<'a>>) -> Vec<Event<'a>> {
    let mut inner = Vec::new();
    let mut depth = 1;
    for event in events {
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        inner.push(event);
    }
    inner
}

fn plain_text(events: &[Event]) -> String {
    let mut text = String::new();
    for event in events {
        if let Event::Text(part) | Event::Code(part) = event {
            text.push_str(part);
        }
    }
    text
}

fn render_hook<'a>(
    tera: &tera::Tera,
    template: &str,
    context: &tera::Context,
) -> anyhow::Result<Event<'a>> {
    let html = tera
        .render(template, context)
        .with_context(|| format!("rendering {template}"))?;
    Ok(Event::InlineHtml(html.into()))
}

pub fn render(markdown: &str, hooks: &Hooks) -> anyhow::Result<String> {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_FOOTNOTES);
    options.insert(Options::ENABLE_STRIKETHROUGH);

    let mut parser = Parser::new_ext(markdown, options).peekable();
    let mut events = Vec::new();

    while let Some(event) = parser.next() {
        match event {
            Event::Start(Tag::Image {
                dest_url, title, ..
            }) => {
                let inner = collect_element(&mut parser);
                let block = matches!(events.last(), Some(Event::Start(Tag::Paragraph)))
                    && matches!(parser.peek(), Some(Event::End(TagEnd::Paragraph)));
                if block {
                    events.pop();
                    parser.next();
                }
                let sources = hooks.image_sources(&dest_url)?;
                let fallback = sources.last().and_then(|source| source.variants.last());
                let mut context = tera::Context::new();
                context.insert("src", &*dest_url);
                context.insert("alt", &plain_text(&inner));
                context.insert("title", &*title);
                context.insert("sources", &sources);
                context.insert("fallback", &fallback);
                context.insert("block", &block);
                context.insert("front_matter", &hooks.front_matter);
                events.push(render_hook(hooks.tera, "hooks/image.html", &context)?);
            }
            other => events.push(other),
        }
    }

    let mut html_output = String::new();
    push_html(&mut html_output, events.into_iter());
    Ok(html_output)
}
