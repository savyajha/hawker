use crate::assets::{self, Assets, Format};
use crate::config::ImageConfig;
use crate::filters;
use crate::highlight::{self, Highlighter};
use anyhow::Context;
use std::path::Path;
use std::sync::Arc;
use tera::{Kwargs, State, TeraResult, Value};

pub const FOOTNOTE_HOOKS: [(&str, &str); 3] = [
    (
        "hooks/footnote_reference.html",
        include_str!("hooks/footnote_reference.html"),
    ),
    (
        "hooks/footnote_return.html",
        include_str!("hooks/footnote_return.html"),
    ),
    ("hooks/footnotes.html", include_str!("hooks/footnotes.html")),
];

pub fn load(
    dir: &Path,
    content_dir: &Path,
    assets_dir: &Path,
    images: &ImageConfig,
    highlighter: Option<Highlighter>,
    assets: Arc<Assets>,
) -> anyhow::Result<tera::Tera> {
    let mut tera = tera::Tera::new();
    tera.register_filter("date", filters::date);
    tera.register_filter("json_encode", filters::json_encode);
    let highlight_css = match &highlighter {
        Some(highlighter) => highlighter.css()?,
        None => highlight::Css::default(),
    };
    tera.register_filter(
        "highlight",
        move |code: &str, kwargs: Kwargs, _: &State| -> TeraResult<Value> {
            let info = kwargs.get::<&str>("info")?.unwrap_or_default();
            let html = match &highlighter {
                Some(highlighter) => highlighter
                    .render(code, info)
                    .map_err(|error| tera::Error::message(format!("{error:#}")))?,
                None => highlight::plain(code, info),
            };
            Ok(Value::safe_string(&html))
        },
    );

    let assets_dir = assets_dir.to_owned();
    let stylesheets = Arc::clone(&assets);
    tera.register_function(
        "stylesheet",
        move |kwargs: Kwargs, _: &State| -> TeraResult<String> {
            let path = kwargs.must_get::<&str>("path")?;
            stylesheets
                .stylesheet(&assets_dir.join(path), &highlight_css)
                .map_err(|error| tera::Error::message(format!("{error:#}")))
        },
    );

    let content_dir = content_dir.to_owned();
    let settings = images.clone();
    tera.register_function(
        "image",
        move |kwargs: Kwargs, state: &State| -> TeraResult<Value> {
            let path = kwargs.must_get::<&str>("path")?;
            let width = kwargs.get::<u32>("width")?;
            let height = kwargs.get::<u32>("height")?;
            if height.is_some() && width.is_none() {
                return Err(tera::Error::message(
                    "image() needs a width when given a height",
                ));
            }
            let format = match kwargs.get::<&str>("format")? {
                Some(name) => Some(Format::parse(name).ok_or_else(|| {
                    tera::Error::message(format!("unknown image format `{name}`"))
                })?),
                None => None,
            };
            let page = state.get::<Value>("page")?;
            let page = page
                .as_ref()
                .and_then(|page| page.get_from_path("path"))
                .and_then(Value::as_str)
                .ok_or_else(|| tera::Error::message("image() is only available on a page"))?;

            let variant = assets::resolve(&content_dir, page, path)
                .and_then(|source| assets.image(&source, width, height, format, &settings))
                .map_err(|error| tera::Error::message(format!("{error:#}")))?;
            Ok(Value::from_serializable(&variant))
        },
    );

    tera.add_raw_templates([
        ("hooks/codeblock.html", include_str!("hooks/codeblock.html")),
        ("hooks/image.html", include_str!("hooks/image.html")),
    ])
    .context("loading the built-in templates")?;
    tera.add_raw_templates(FOOTNOTE_HOOKS)
        .context("loading the built-in templates")?;

    let pattern = dir.join("**/*");
    let pattern = pattern
        .to_str()
        .with_context(|| format!("{} is not valid UTF-8", dir.display()))?;
    tera.load_from_glob(pattern)
        .with_context(|| format!("loading templates from {}", dir.display()))?;
    Ok(tera)
}
