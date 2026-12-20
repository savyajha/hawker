use crate::filters;
use anyhow::Context;
use std::path::Path;

pub fn load(dir: &Path) -> anyhow::Result<tera::Tera> {
    let mut tera = tera::Tera::new();
    tera.register_filter("date", filters::date);
    tera.register_filter("json_encode", filters::json_encode);
    tera.add_raw_template("hooks/image.html", include_str!("hooks/image.html"))
        .context("loading built-in templates")?;

    let pattern = dir.join("**/*");
    let pattern = pattern
        .to_str()
        .with_context(|| format!("{} is not valid UTF-8", dir.display()))?;
    tera.load_from_glob(pattern)
        .with_context(|| format!("loading templates from {}", dir.display()))?;
    Ok(tera)
}
