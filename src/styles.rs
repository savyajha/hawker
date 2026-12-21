use crate::highlight;
use anyhow::anyhow;
use lightningcss::bundler::{Bundler, FileProvider, ResolveResult, SourceProvider};
use lightningcss::stylesheet::{MinifyOptions, ParserFlags, ParserOptions, PrinterOptions};
use lightningcss::targets::{Features, Targets};
use std::path::{Path, PathBuf};

const HIGHLIGHT_LIGHT: &str = "hawker:highlight-light.css";
const HIGHLIGHT_DARK: &str = "hawker:highlight-dark.css";

struct Provider<'a> {
    files: FileProvider,
    highlight: &'a highlight::Css,
}

impl Provider<'_> {
    fn generated(&self, name: &str) -> Option<&str> {
        match name {
            HIGHLIGHT_LIGHT => Some(&self.highlight.light),
            HIGHLIGHT_DARK => Some(&self.highlight.dark),
            _ => None,
        }
    }
}

impl SourceProvider for Provider<'_> {
    type Error = std::io::Error;

    fn read<'a>(&'a self, file: &Path) -> Result<&'a str, Self::Error> {
        match file.to_str().and_then(|name| self.generated(name)) {
            Some(css) => Ok(css),
            None => self.files.read(file),
        }
    }

    fn resolve(
        &self,
        specifier: &str,
        originating_file: &Path,
    ) -> Result<ResolveResult, Self::Error> {
        if self.generated(specifier).is_some() {
            Ok(ResolveResult::File(PathBuf::from(specifier)))
        } else {
            self.files.resolve(specifier, originating_file)
        }
    }
}

pub fn bundle(entry: &Path, highlight: &highlight::Css) -> anyhow::Result<String> {
    let provider = Provider {
        files: FileProvider::new(),
        highlight,
    };
    let options = ParserOptions {
        flags: ParserFlags::CUSTOM_MEDIA,
        ..ParserOptions::default()
    };
    let targets = Targets {
        include: Features::CustomMediaQueries,
        ..Targets::default()
    };
    let mut bundler = Bundler::new(&provider, None, options);
    let mut stylesheet = bundler
        .bundle(entry)
        .map_err(|error| anyhow!("bundling {}: {error}", entry.display()))?;
    stylesheet
        .minify(MinifyOptions {
            targets,
            ..MinifyOptions::default()
        })
        .map_err(|error| anyhow!("transforming {}: {error}", entry.display()))?;
    let printed = stylesheet
        .to_css(PrinterOptions {
            targets,
            ..PrinterOptions::default()
        })
        .map_err(|error| anyhow!("printing {}: {error}", entry.display()))?;
    Ok(printed.code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/css/main.css")
    }

    #[test]
    fn imports_are_inlined_and_custom_media_resolved() {
        let css = bundle(&entry(), &highlight::Css::default()).unwrap();
        assert!(css.contains(".part"));
        assert!(css.contains("60rem"));
        assert!(!css.contains("@import") && !css.contains("--wide"));
    }

    #[test]
    fn highlighting_styles_arrive_through_an_import() {
        let highlight = highlight::Css {
            light: ".hl-l-a { color: #111; }".to_owned(),
            dark: ".hl-d-a { color: #eee; }".to_owned(),
        };
        let css = bundle(&entry(), &highlight).unwrap();
        let (light, dark) = (css.find(".hl-l-a").unwrap(), css.find(".hl-d-a").unwrap());
        let media = css.find("prefers-color-scheme").unwrap();
        assert!(light < media && media < dark);
    }
}
