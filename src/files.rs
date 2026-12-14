use anyhow::Context;
use std::path::Path;

pub fn create_parent(path: &Path) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    Ok(())
}

pub fn write(path: &Path, contents: &[u8]) -> anyhow::Result<()> {
    create_parent(path)?;
    std::fs::write(path, contents).with_context(|| format!("writing {}", path.display()))
}

pub fn copy(src: &Path, dest: &Path) -> anyhow::Result<()> {
    create_parent(dest)?;
    std::fs::copy(src, dest)
        .with_context(|| format!("copying {} to {}", src.display(), dest.display()))?;
    Ok(())
}

pub fn write_atomically(path: &Path, contents: &[u8]) -> anyhow::Result<()> {
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    write(&temporary, contents)?;
    std::fs::rename(&temporary, path).with_context(|| format!("renaming to {}", path.display()))
}
