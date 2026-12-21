use anyhow::Context;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd, html::push_html};
use std::collections::BTreeSet;
use std::iter::Peekable;

pub struct Hooks<'a> {
    tera: &'a tera::Tera,
    kinds: BTreeSet<&'a str>,
    config: tera::Value,
}

impl<'a> Hooks<'a> {
    pub fn new(tera: &'a tera::Tera, config: tera::Value) -> Self {
        let kinds = tera
            .get_template_names()
            .filter_map(|name| name.strip_prefix("hooks/")?.strip_suffix(".html"))
            .collect();
        Self {
            tera,
            kinds,
            config,
        }
    }
}

struct Rewritten<'a> {
    events: Vec<Event<'a>>,
    plain_text: String,
}

fn describe(tag: &Tag) -> Option<(&'static str, tera::Context)> {
    let mut context = tera::Context::new();
    let kind = match tag {
        Tag::Heading { level, .. } => {
            context.insert("level", &(*level as u8));
            "heading"
        }
        Tag::Link {
            dest_url, title, ..
        } => {
            context.insert("url", dest_url.as_ref());
            context.insert("title", title.as_ref());
            "link"
        }
        Tag::Image {
            dest_url, title, ..
        } => {
            context.insert("url", dest_url.as_ref());
            context.insert("title", title.as_ref());
            "image"
        }
        Tag::CodeBlock(kind) => {
            let info = match kind {
                CodeBlockKind::Fenced(info) => info.as_ref(),
                CodeBlockKind::Indented => "",
            };
            context.insert("info", info);
            "codeblock"
        }
        _ => return None,
    };
    Some((kind, context))
}

fn rewrite<'a>(
    parser: &mut Peekable<impl Iterator<Item = Event<'a>>>,
    hooks: &Hooks,
    page: &tera::Value,
) -> anyhow::Result<Rewritten<'a>> {
    let mut events = Vec::new();
    let mut plain_text = String::new();
    let mut depth = 0_usize;
    let mut held_paragraph = false;

    while let Some(event) = parser.next() {
        match event {
            Event::Start(Tag::Paragraph)
                if hooks.kinds.contains("image")
                    && matches!(parser.peek(), Some(Event::Start(Tag::Image { .. }))) =>
            {
                held_paragraph = true;
            }
            Event::Start(tag) => {
                let hook = describe(&tag).filter(|(kind, _)| hooks.kinds.contains(kind));
                let Some((kind, mut context)) = hook else {
                    depth += 1;
                    events.push(Event::Start(tag));
                    continue;
                };

                let inner = rewrite(parser, hooks, page)?;

                let block =
                    held_paragraph && matches!(parser.peek(), Some(Event::End(TagEnd::Paragraph)));
                if block {
                    parser.next();
                } else if held_paragraph {
                    depth += 1;
                    events.push(Event::Start(Tag::Paragraph));
                }
                held_paragraph = false;
                if kind == "image" {
                    context.insert("block", &block);
                }

                let mut text = String::new();
                push_html(&mut text, inner.events.into_iter());
                context.insert("text", &text);
                context.insert("plain_text", &inner.plain_text);
                context.insert("page", page);
                context.insert("config", &hooks.config);

                let template = format!("hooks/{kind}.html");
                let html = hooks
                    .tera
                    .render(&template, &context)
                    .with_context(|| format!("rendering {template}"))?;
                events.push(Event::Html(html.into()));
                plain_text.push_str(&inner.plain_text);
            }
            Event::End(end) => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
                events.push(Event::End(end));
            }
            other => {
                match &other {
                    Event::Text(text) | Event::Code(text) => plain_text.push_str(text),
                    Event::SoftBreak | Event::HardBreak => plain_text.push(' '),
                    _ => {}
                }
                events.push(other);
            }
        }
    }

    Ok(Rewritten { events, plain_text })
}

pub fn render(markdown: &str, hooks: &Hooks, page: &tera::Value) -> anyhow::Result<String> {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_FOOTNOTES);
    options.insert(Options::ENABLE_STRIKETHROUGH);

    let mut parser = Parser::new_ext(markdown, options).peekable();
    let rewritten = rewrite(&mut parser, hooks, page)?;
    let mut html = String::new();
    push_html(&mut html, rewritten.events.into_iter());
    Ok(html)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_with(templates: &[(&str, &str)], markdown: &str) -> String {
        let mut tera = tera::Tera::new();
        tera.add_raw_templates(templates.iter().copied()).unwrap();
        let page = tera::Value::from_serializable(&serde_json::json!({ "title": "A page" }));
        render(markdown, &Hooks::new(&tera, tera::Value::none()), &page).unwrap()
    }

    #[test]
    fn without_hooks_markdown_renders_as_usual() {
        let html = render_with(&[], "A [link](/x/) and `code`.");
        assert_eq!(
            html,
            "<p>A <a href=\"/x/\">link</a> and <code>code</code>.</p>\n"
        );
    }

    #[test]
    fn hooks_apply_inside_hooks_and_plain_text_survives() {
        let templates = [
            (
                "hooks/heading.html",
                "<h{{ level }} data-text=\"{{ plain_text }}\">{{ text | safe }}</h{{ level }}>",
            ),
            (
                "hooks/link.html",
                "<a class=\"hooked\" href=\"{{ url }}\">{{ text | safe }}</a>",
            ),
        ];
        let html = render_with(&templates, "## A [fine](/x/) heading");
        assert_eq!(
            html,
            "<h2 data-text=\"A fine heading\">A <a class=\"hooked\" href=\"/x/\">fine</a> heading</h2>"
        );
    }

    #[test]
    fn a_hook_can_read_the_page() {
        let hook = (
            "hooks/image.html",
            "<img src=\"{{ url }}\" alt=\"{{ plain_text }}\" data-page=\"{{ page.title }}\">",
        );
        let html = render_with(&[hook], "![A cat](cat.jpg)");
        assert_eq!(
            html,
            "<img src=\"cat.jpg\" alt=\"A cat\" data-page=\"A page\">"
        );
    }

    const IMAGE: (&str, &str) = (
        "hooks/image.html",
        "{% if block %}<figure><img src=\"{{ url }}\"></figure>{% else %}<img src=\"{{ url }}\">{% endif %}",
    );

    #[test]
    fn an_image_alone_in_a_paragraph_replaces_it() {
        let html = render_with(&[IMAGE], "Before.\n\n![A cat](cat.jpg)\n\nAfter.");
        assert_eq!(
            html,
            "<p>Before.</p>\n<figure><img src=\"cat.jpg\"></figure>\n<p>After.</p>\n"
        );
    }

    #[test]
    fn an_image_with_company_stays_in_its_paragraph() {
        let html = render_with(
            &[IMAGE],
            "![A cat](cat.jpg) and words.\n\nWords and ![A cat](cat.jpg)",
        );
        assert_eq!(
            html,
            "<p><img src=\"cat.jpg\"> and words.</p>\n<p>Words and <img src=\"cat.jpg\"></p>\n"
        );
    }

    #[test]
    fn without_an_image_hook_the_paragraph_stays() {
        let html = render_with(&[], "![A cat](cat.jpg)");
        assert_eq!(html, "<p><img src=\"cat.jpg\" alt=\"A cat\" /></p>\n");
    }
}
