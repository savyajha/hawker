use std::path::Path;

use anyhow::anyhow;
use lightningcss::bundler::{Bundler, FileProvider};
use lightningcss::stylesheet::{MinifyOptions, ParserFlags, ParserOptions, PrinterOptions};
use lightningcss::targets::{Features, Targets};

use crate::{assets, files};

pub fn build(entry: &Path, output_dir: &Path) -> anyhow::Result<String> {
    let provider = FileProvider::new();
    let options = ParserOptions {
        flags: ParserFlags::CUSTOM_MEDIA,
        ..ParserOptions::default()
    };
    let mut bundler = Bundler::new(&provider, None, options);
    let mut stylesheet = bundler
        .bundle(entry)
        .map_err(|error| anyhow!("bundling {}: {error}", entry.display()))?;
    let targets = Targets {
        include: Features::CustomMediaQueries,
        ..Targets::default()
    };
    stylesheet
        .minify(MinifyOptions {
            targets,
            ..MinifyOptions::default()
        })
        .map_err(|error| anyhow!("minifying {}: {error}", entry.display()))?;
    let css = stylesheet
        .to_css(PrinterOptions {
            targets,
            ..PrinterOptions::default()
        })
        .map_err(|error| anyhow!("printing {}: {error}", entry.display()))?
        .code;
    let name = assets::hashed_name(entry, &[css.as_bytes()], "css")?;
    files::write(&output_dir.join("css").join(&name), css.as_bytes())?;
    Ok(format!("/css/{name}"))
}
