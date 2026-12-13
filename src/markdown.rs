use anyhow::Context;
use pulldown_cmark::{Event, Options, Parser, Tag, html::push_html};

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

pub fn render(markdown: &str, tera: &tera::Tera) -> anyhow::Result<String> {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_FOOTNOTES);
    options.insert(Options::ENABLE_STRIKETHROUGH);

    let mut parser = Parser::new_ext(markdown, options);
    let mut events = Vec::new();

    while let Some(event) = parser.next() {
        match event {
            Event::Start(Tag::Image {
                dest_url, title, ..
            }) => {
                let inner = collect_element(&mut parser);
                let mut context = tera::Context::new();
                context.insert("src", &*dest_url);
                context.insert("alt", &plain_text(&inner));
                context.insert("title", &*title);
                events.push(render_hook(tera, "hooks/image.html", &context)?);
            }
            other => events.push(other),
        }
    }

    let mut html_output = String::new();
    push_html(&mut html_output, events.into_iter());
    Ok(html_output)
}
