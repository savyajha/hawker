use anyhow::Context;
use std::path::Path;

pub fn short_hash(parts: &[&[u8]]) -> String {
    let mut hasher = blake3::Hasher::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().to_hex()[..12].to_owned()
}

pub fn stem(path: &Path) -> anyhow::Result<&str> {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .with_context(|| format!("{} has no usabe file name", path.display()))
}

pub fn hashed_name(path: &Path, parts: &[&[u8]], extension: &str) -> anyhow::Result<String> {
    Ok(format!("{}.{}.{extension}", stem(path)?, short_hash(parts)))
}
