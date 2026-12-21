use crate::config::HighlightConfig;
use anyhow::{Context, bail};
use giallo::{HighlightOptions, HtmlRenderer, Registry, ThemeVariant, parse_markdown_fence};
use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd, html::push_html};

const CLASS_PREFIX: &str = "hl-";

#[derive(Debug, Default)]
pub struct Css {
    pub light: String,
    pub dark: String,
}

pub struct Highlighter {
    registry: Registry,
    light: String,
    dark: String,
}

impl Highlighter {
    pub fn load(config: &HighlightConfig) -> anyhow::Result<Option<Self>> {
        let (Some(light), Some(dark)) = (&config.light_theme, &config.dark_theme) else {
            return Ok(None);
        };
        let mut registry = Registry::builtin().context("loading the built-in grammars")?;
        for path in &config.themes {
            registry
                .add_theme_from_path(path)
                .with_context(|| format!("loading the theme {}", path.display()))?;
        }
        registry.link_grammars();
        for theme in [light, dark] {
            if !registry.contains_theme(theme) {
                bail!("unknown highlighting theme `{theme}`");
            }
        }
        Ok(Some(Self {
            registry,
            light: light.clone(),
            dark: dark.clone(),
        }))
    }

    pub fn css(&self) -> anyhow::Result<Css> {
        let (light, dark) = self
            .registry
            .generate_dual_css(&self.light, &self.dark, CLASS_PREFIX)
            .context("generating the highlighting stylesheets")?;
        Ok(Css { light, dark })
    }

    pub fn render(&self, code: &str, info: &str) -> anyhow::Result<String> {
        let fence = parse_markdown_fence(info);
        if !fence.lang.is_empty() && !self.registry.contains_grammar(&fence.lang) {
            bail!("unknown code block language `{}`", fence.lang);
        }
        let theme = ThemeVariant::Dual {
            light: self.light.as_str(),
            dark: self.dark.as_str(),
        };
        let options = HighlightOptions::new(&fence.lang, theme).fallback_to_plain(true);
        let highlighted = self
            .registry
            .highlight(code, &options)
            .with_context(|| format!("highlighting a `{}` code block", fence.lang))?;
        let renderer = HtmlRenderer {
            css_class_prefix: Some(CLASS_PREFIX.to_owned()),
            ..HtmlRenderer::default()
        };
        Ok(renderer.render(&highlighted, &fence.options))
    }
}

pub fn plain(code: &str, info: &str) -> String {
    let kind = if info.is_empty() {
        CodeBlockKind::Indented
    } else {
        CodeBlockKind::Fenced(info.into())
    };
    let events = [
        Event::Start(Tag::CodeBlock(kind)),
        Event::Text(code.into()),
        Event::End(TagEnd::CodeBlock),
    ];
    let mut html = String::new();
    push_html(&mut html, events.into_iter());
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_code_is_escaped_and_keeps_its_language() {
        assert_eq!(
            plain("a < b && c\n", ""),
            "<pre><code>a &lt; b &amp;&amp; c\n</code></pre>\n"
        );
        assert_eq!(
            plain("ls\n", "bash"),
            "<pre><code class=\"language-bash\">ls\n</code></pre>\n"
        );
    }

    #[test]
    fn without_themes_there_is_no_highlighter() {
        let highlighter = Highlighter::load(&HighlightConfig::default()).unwrap();
        assert!(highlighter.is_none());
    }
}
