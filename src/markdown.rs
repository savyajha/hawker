use anyhow::Context;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd, html::push_html};
use std::collections::{BTreeMap, BTreeSet};
use std::iter::Peekable;
use std::path::Path;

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

pub struct Document<'a> {
    pub hooks: &'a Hooks<'a>,
    pub page: &'a tera::Value,
    pub directory: &'a str,
    pub urls: &'a BTreeMap<String, String>,
    pub body_line: usize,
}

#[derive(Default)]
struct State<'a> {
    ids: BTreeSet<String>,
    referenced: Vec<(String, usize)>,
    definitions: BTreeMap<String, Vec<Event<'a>>>,
}

impl State<'_> {
    fn reference(&mut self, label: &str) -> (usize, usize) {
        let position = self.referenced.iter().position(|(known, _)| known == label);
        let index = position.unwrap_or_else(|| {
            self.referenced.push((label.to_owned(), 0));
            self.referenced.len() - 1
        });
        self.referenced[index].1 += 1;
        (index + 1, self.referenced[index].1)
    }
}

fn render_hook(
    kind: &str,
    mut context: tera::Context,
    document: &Document,
) -> anyhow::Result<String> {
    context.insert_value("page", document.page.clone());
    context.insert_value("config", document.hooks.config.clone());
    let template = format!("hooks/{kind}.html");
    document
        .hooks
        .tera
        .render(&template, &context)
        .with_context(|| format!("rendering {template}"))
}

fn footnotes<'a>(state: &mut State<'a>, document: &Document) -> anyhow::Result<Option<Event<'a>>> {
    let mut notes = Vec::new();
    for (index, (label, mentions)) in state.referenced.iter().enumerate() {
        let Some(mut definition) = state.definitions.remove(label) else {
            continue;
        };
        let mut returns = String::new();
        for nth in 1..=*mentions {
            let mut context = tera::Context::new();
            context.insert("label", label);
            context.insert("nth", &nth);
            returns.push(' ');
            returns.push_str(render_hook("footnote_return", context, document)?.trim());
        }
        let end = match definition.last() {
            Some(Event::End(TagEnd::Paragraph)) => definition.pop(),
            _ => None,
        };
        definition.push(Event::InlineHtml(returns.into()));
        definition.extend(end);

        let mut text = String::new();
        push_html(&mut text, definition.into_iter());
        notes.push(serde_json::json!({ "label": label, "number": index + 1, "text": text }));
    }
    if notes.is_empty() {
        return Ok(None);
    }
    let mut context = tera::Context::new();
    context.insert("notes", &notes);
    let html = render_hook("footnotes", context, document)?;
    Ok(Some(Event::Html(html.into())))
}

struct Rewritten<'a> {
    events: Vec<Event<'a>>,
    plain_text: String,
}

fn slug(text: &str) -> String {
    let mut slug = String::new();
    for character in text.trim().chars() {
        if character.is_alphanumeric() {
            slug.extend(character.to_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_owned()
}

fn heading_id(written: Option<&str>, plain_text: &str, taken: &mut BTreeSet<String>) -> String {
    let base = match written {
        Some(id) => id.to_owned(),
        None => slug(plain_text),
    };
    let base = if base.is_empty() {
        "section".to_owned()
    } else {
        base
    };
    let mut id = base.clone();
    let mut copy = 1;
    while !taken.insert(id.clone()) {
        id = format!("{base}-{copy}");
        copy += 1;
    }
    id
}

fn page_url(destination: &str, document: &Document) -> Option<Result<String, String>> {
    let (file, fragment) = match destination.split_once('#') {
        Some((file, fragment)) => (file, Some(fragment)),
        None => (destination, None),
    };
    let markdown = Path::new(file)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"));
    if !markdown || file.contains("://") || file.starts_with('/') {
        return None;
    }

    let mut parts: Vec<&str> = document
        .directory
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    for part in file.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Some(Err(format!(
                        "`{destination}` points outside the content directory"
                    )));
                }
            }
            part => parts.push(part),
        }
    }
    if !matches!(parts.pop(), Some("index.md" | "_index.md")) {
        return Some(Err(format!(
            "`{destination}` is not an index.md or _index.md file"
        )));
    }

    Some(match (document.urls.get(&parts.join("/")), fragment) {
        (Some(url), Some(fragment)) => Ok(format!("{url}#{fragment}")),
        (Some(url), None) => Ok(url.clone()),
        (None, _) => Err(format!("`{destination}` does not lead to a page")),
    })
}

fn line_of(markdown: &str, destination: &str, body_line: usize) -> usize {
    let offset = markdown.find(destination).unwrap_or(0);
    body_line + markdown[..offset].matches('\n').count()
}

fn with_page_url<'a>(tag: Tag<'a>, markdown: &str, document: &Document) -> anyhow::Result<Tag<'a>> {
    let Tag::Link {
        link_type,
        dest_url,
        title,
        id,
    } = tag
    else {
        return Ok(tag);
    };
    let dest_url = match page_url(&dest_url, document) {
        Some(Ok(url)) => url.into(),
        Some(Err(problem)) => {
            let line = line_of(markdown, &dest_url, document.body_line);
            anyhow::bail!("line {line}: the link {problem}");
        }
        None => dest_url,
    };
    Ok(Tag::Link {
        link_type,
        dest_url,
        title,
        id,
    })
}

fn with_id<'a>(tag: Tag<'a>, plain_text: &str, taken: &mut BTreeSet<String>) -> Tag<'a> {
    let Tag::Heading {
        level,
        id,
        classes,
        attrs,
    } = tag
    else {
        return tag;
    };
    let id = heading_id(id.as_deref(), plain_text, taken);
    Tag::Heading {
        level,
        id: Some(id.into()),
        classes,
        attrs,
    }
}

fn describe(tag: &Tag) -> Option<(&'static str, tera::Context)> {
    let mut context = tera::Context::new();
    let kind = match tag {
        Tag::Heading { level, id, .. } => {
            context.insert("level", &(*level as u8));
            context.insert("id", &id.as_deref());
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
    markdown: &str,
    document: &Document,
    state: &mut State<'a>,
) -> anyhow::Result<Rewritten<'a>> {
    let hooks = document.hooks;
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
            Event::Start(Tag::FootnoteDefinition(label)) => {
                let inner = rewrite(parser, markdown, document, state)?;
                state.definitions.insert(label.to_string(), inner.events);
            }
            Event::FootnoteReference(label) => {
                let (number, nth) = state.reference(&label);
                let mut context = tera::Context::new();
                context.insert("label", label.as_ref());
                context.insert("number", &number);
                context.insert("nth", &nth);
                let html = render_hook("footnote_reference", context, document)?;
                events.push(Event::InlineHtml(html.trim().to_owned().into()));
            }
            Event::Start(tag) => {
                let tag = with_page_url(tag, markdown, document)?;

                let heading = matches!(tag, Tag::Heading { .. });
                let hooked = describe(&tag).is_some_and(|(kind, _)| hooks.kinds.contains(kind));
                if !heading && !hooked {
                    depth += 1;
                    events.push(Event::Start(tag));
                    continue;
                }

                let inner = rewrite(parser, markdown, document, state)?;

                let tag = with_id(tag, &inner.plain_text, &mut state.ids);
                plain_text.push_str(&inner.plain_text);
                let Some((kind, mut context)) = describe(&tag).filter(|_| hooked) else {
                    let end = tag.to_end();
                    events.push(Event::Start(tag));
                    events.extend(inner.events);
                    events.push(Event::End(end));
                    continue;
                };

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
                let html = render_hook(kind, context, document)?;
                events.push(Event::Html(html.into()));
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

pub fn render(markdown: &str, document: &Document) -> anyhow::Result<String> {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_FOOTNOTES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_HEADING_ATTRIBUTES);

    let mut parser = Parser::new_ext(markdown, options).peekable();
    let mut state = State::default();
    let mut events = rewrite(&mut parser, markdown, document, &mut state)?.events;
    events.extend(footnotes(&mut state, document)?);
    let mut html = String::new();
    push_html(&mut html, events.into_iter());
    Ok(html)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn try_render(templates: &[(&str, &str)], markdown: &str) -> anyhow::Result<String> {
        let mut tera = tera::Tera::new();
        tera.add_raw_templates(crate::templates::FOOTNOTE_HOOKS)
            .unwrap();
        tera.add_raw_templates(templates.iter().copied()).unwrap();
        let page = tera::Value::from_serializable(
            &serde_json::json!({ "title": "A page", "url": "/posts/this/" }),
        );
        let urls = BTreeMap::from([
            (String::new(), "/".to_owned()),
            ("posts".to_owned(), "/posts/".to_owned()),
            ("posts/other".to_owned(), "/writing/other/".to_owned()),
        ]);
        let document = Document {
            hooks: &Hooks::new(&tera, tera::Value::none()),
            page: &page,
            directory: "posts/this",
            urls: &urls,
            body_line: 5,
        };
        render(markdown, &document)
    }

    fn render_with(templates: &[(&str, &str)], markdown: &str) -> String {
        try_render(templates, markdown).unwrap()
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

    #[test]
    fn headings_get_ids_from_their_text() {
        let html = render_with(
            &[],
            "## Why `odhcpd`, exactly?\n\n## Why odhcpd exactly\n\n## Named {#mine}",
        );
        assert_eq!(
            html,
            "<h2 id=\"why-odhcpd-exactly\">Why <code>odhcpd</code>, exactly?</h2>\n\
             <h2 id=\"why-odhcpd-exactly-1\">Why odhcpd exactly</h2>\n\
             <h2 id=\"mine\">Named</h2>\n"
        );
    }

    #[test]
    fn a_heading_hook_is_given_the_id() {
        let hook =
            "<h{{ level }} id=\"{{ id }}\"><a href=\"#{{ id }}\">{{ text }}</a></h{{ level }}>";
        let html = render_with(&[("hooks/heading.html", hook)], "# Über uns");
        assert_eq!(
            html,
            "<h1 id=\"über-uns\"><a href=\"#über-uns\">Über uns</a></h1>"
        );
    }

    #[test]
    fn links_to_markdown_files_become_page_urls() {
        let html = render_with(
            &[],
            "[a](../other/index.md), [b](../other/index.md#part), [c](../_index.md), [d](../../_index.md), [e](https://x.test/a.md), [f](notes.txt)",
        );
        for href in [
            "/writing/other/",
            "/writing/other/#part",
            "/posts/",
            "/",
            "https://x.test/a.md",
            "notes.txt",
        ] {
            assert!(
                html.contains(&format!("href=\"{href}\"")),
                "{href} in {html}"
            );
        }
    }

    #[test]
    fn a_link_to_a_missing_page_names_the_line() {
        let error = try_render(&[], "One.\n\nTwo [x](../gone/index.md).").unwrap_err();
        assert_eq!(
            error.to_string(),
            "line 7: the link `../gone/index.md` does not lead to a page"
        );
        let error = try_render(&[], "[x](../../../index.md)").unwrap_err();
        assert!(error.to_string().contains("outside the content directory"));
        let error = try_render(&[], "[x](../other/notes.md)").unwrap_err();
        assert!(error.to_string().contains("is not an index.md"));
    }

    #[test]
    fn footnotes_move_to_the_end_with_links_back() {
        let html = render_with(
            &[],
            "One[^b] and two[^a], and one again[^b].\n\n[^a]: Second.\n\n[^b]: First, with `code`.\n\nAfter.",
        );
        assert_eq!(
            html,
            "<p>One<sup class=\"footnote-reference\" id=\"fr-b-1\"><a href=\"/posts/this/#fn-b\">[1]</a></sup> \
             and two<sup class=\"footnote-reference\" id=\"fr-a-1\"><a href=\"/posts/this/#fn-a\">[2]</a></sup>, \
             and one again<sup class=\"footnote-reference\" id=\"fr-b-2\"><a href=\"/posts/this/#fn-b\">[1]</a></sup>.</p>\n\
             <p>After.</p>\n\
             <section class=\"footnotes\">\n<ol class=\"footnotes-list\">\n\
             <li id=\"fn-b\">\n<p>First, with <code>code</code>. \
             <a href=\"/posts/this/#fr-b-1\">↩</a> <a href=\"/posts/this/#fr-b-2\">↩</a></p>\n</li>\n\
             <li id=\"fn-a\">\n<p>Second. <a href=\"/posts/this/#fr-a-1\">↩</a></p>\n</li>\n\
             </ol>\n</section>\n"
        );
    }

    #[test]
    fn footnotes_nobody_uses_or_defines_leave_no_list() {
        let html = render_with(&[], "Plain[^missing] text.\n\n[^unused]: Never referenced.");
        assert_eq!(html, "<p>Plain[^missing] text.</p>\n");
    }

    #[test]
    fn a_theme_can_restyle_footnotes() {
        let html = render_with(
            &[
                (
                    "hooks/footnote_reference.html",
                    "<a href=\"#n{{ number }}\">*</a>",
                ),
                ("hooks/footnote_return.html", "<a href=\"#back\">up</a>"),
                (
                    "hooks/footnotes.html",
                    "<aside>{% for note in notes %}{{ note.number }}: {{ note.text | safe }}{% endfor %}</aside>",
                ),
            ],
            "Text[^x].\n\n[^x]: Note.",
        );
        assert_eq!(
            html,
            "<p>Text<a href=\"#n1\">*</a>.</p>\n<aside>1: <p>Note. <a href=\"#back\">up</a></p>\n</aside>"
        );
    }
}
