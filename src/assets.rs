use crate::config::ImageConfig;
use crate::hash;
use anyhow::{Context, bail};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

const CACHE_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Format {
    Jpeg,
    Png,
    Avif,
}

impl Format {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "jpeg" => Some(Self::Jpeg),
            "png" => Some(Self::Png),
            "avif" => Some(Self::Avif),
            _ => None,
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Avif => "avif",
        }
    }

    fn mimetype(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Avif => "image/avif",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Encoding {
    Jpeg { quality: u8 },
    Png,
    Avif { quality: u8, speed: u8 },
}

impl Encoding {
    fn new(format: Format, settings: &ImageConfig) -> Self {
        match format {
            Format::Jpeg => Self::Jpeg {
                quality: settings.jpeg_quality,
            },
            Format::Png => Self::Png,
            Format::Avif => Self::Avif {
                quality: settings.avif_quality,
                speed: settings.avif_speed,
            },
        }
    }

    fn format(self) -> Format {
        match self {
            Self::Jpeg { .. } => Format::Jpeg,
            Self::Png => Format::Png,
            Self::Avif { .. } => Format::Avif,
        }
    }

    fn key(self) -> String {
        match self {
            Self::Jpeg { quality } => format!("jpeg:q{quality}"),
            Self::Png => "png".to_owned(),
            Self::Avif { quality, speed } => format!("avif:q{quality}s{speed}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Recipe {
    Copy {
        source: PathBuf,
        name: String,
    },
    Resize {
        source: PathBuf,
        name: String,
        width: u32,
        height: u32,
        encoding: Encoding,
    },
}

#[derive(Debug, PartialEq, serde::Serialize)]
pub struct Variant {
    pub url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub mimetype: &'static str,
    pub resized: bool,
}

#[derive(Debug)]
enum Source {
    Raster {
        hash: String,
        format: Format,
        width: u32,
        height: u32,
    },
    Other {
        hash: String,
        extension: String,
        mimetype: &'static str,
    },
}

#[derive(Debug, Default)]
struct Table {
    sources: BTreeMap<PathBuf, Source>,
    recipes: BTreeSet<Recipe>,
}

#[derive(Debug, Default)]
pub struct Assets {
    table: Mutex<Table>,
}

pub fn resolve(content_dir: &Path, page: &str, written: &str) -> anyhow::Result<PathBuf> {
    let relative = match written.strip_prefix('/') {
        Some(from_root) => PathBuf::from(from_root),
        None => Path::new(page).join(written),
    };

    let mut resolved = content_dir.to_owned();
    let mut depth = 0_usize;
    for component in relative.components() {
        match component {
            Component::Normal(part) => {
                resolved.push(part);
                depth += 1;
            }
            Component::ParentDir if depth > 0 => {
                resolved.pop();
                depth -= 1;
            }
            Component::ParentDir => bail!("{written} points outside the content directory"),
            Component::CurDir | Component::RootDir | Component::Prefix(_) => {}
        }
    }
    Ok(resolved)
}

fn scaled_height(source_width: u32, source_height: u32, width: u32) -> u32 {
    let height = (u64::from(source_height) * u64::from(width) + u64::from(source_width) / 2)
        / u64::from(source_width);
    u32::try_from(height).unwrap_or(u32::MAX).max(1)
}

fn read_source(path: &Path) -> anyhow::Result<Source> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let (format, mimetype) = match extension.as_str() {
        "jpg" | "jpeg" => (Some(Format::Jpeg), "image/jpeg"),
        "png" => (Some(Format::Png), "image/png"),
        "svg" => (None, "image/svg+xml"),
        "gif" => (None, "image/gif"),
        "webp" => (None, "image/webp"),
        "avif" => (None, "image/avif"),
        "heic" | "heif" => bail!(
            "{} is HEIC, which hawker cannot read and most browsers cannot show; convert it to JPEG",
            path.display()
        ),
        _ => bail!("{} is not an image format hawker handles", path.display()),
    };

    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let hash = hash::short_hash(&[&bytes]);
    let Some(format) = format else {
        return Ok(Source::Other {
            hash,
            extension,
            mimetype,
        });
    };
    let (width, height) = image::ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()?
        .into_dimensions()
        .with_context(|| format!("reading the size of {}", path.display()))?;
    Ok(Source::Raster {
        hash,
        format,
        width,
        height,
    })
}

impl Assets {
    pub fn image(
        &self,
        source: &Path,
        width: Option<u32>,
        format: Option<Format>,
        settings: &ImageConfig,
    ) -> anyhow::Result<Variant> {
        let mut table = self.table.lock().expect("the asset table lock is poisoned");
        if !table.sources.contains_key(source) {
            let facts = read_source(source)?;
            table.sources.insert(source.to_owned(), facts);
        }
        let stem = hash::stem(source)?;

        let (variant, recipe) = match &table.sources[source] {
            Source::Other {
                hash,
                extension,
                mimetype,
            } => {
                let name = format!("{stem}.{hash}.{extension}");
                let variant = Variant {
                    url: format!("/images/{name}"),
                    width: None,
                    height: None,
                    mimetype,
                    resized: false,
                };
                let recipe = Recipe::Copy {
                    source: source.to_owned(),
                    name,
                };
                (variant, recipe)
            }
            Source::Raster {
                hash,
                format: own,
                width: source_width,
                height: source_height,
            } => {
                let encoding = Encoding::new(format.unwrap_or(*own), settings);
                let width = width.unwrap_or(*source_width).min(*source_width);
                let height = scaled_height(*source_width, *source_height, width);
                let key = format!("v{CACHE_VERSION}:{width}:{}", encoding.key());
                let name = format!(
                    "{stem}-{width}.{}.{}",
                    hash::short_hash(&[hash.as_bytes(), key.as_bytes()]),
                    encoding.format().extension()
                );
                let variant = Variant {
                    url: format!("/images/{name}"),
                    width: Some(width),
                    height: Some(height),
                    mimetype: encoding.format().mimetype(),
                    resized: true,
                };
                let recipe = Recipe::Resize {
                    source: source.to_owned(),
                    name,
                    width,
                    height,
                    encoding,
                };
                (variant, recipe)
            }
        };

        table.recipes.insert(recipe);
        Ok(variant)
    }

    pub fn recipes(&self) -> Vec<Recipe> {
        let table = self.table.lock().expect("the asset table lock is poisoned");
        table.recipes.iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/post")
            .join(name)
    }

    fn image(assets: &Assets, name: &str, width: Option<u32>, format: Option<Format>) -> Variant {
        assets
            .image(&fixture(name), width, format, &ImageConfig::default())
            .unwrap()
    }

    #[test]
    fn paths_resolve_from_the_page_or_the_content_root() {
        let content = Path::new("content");
        let resolved = |written| resolve(content, "about", written).unwrap();
        assert_eq!(resolved("cover.jpg"), Path::new("content/about/cover.jpg"));
        assert_eq!(
            resolved("images/cover.jpg"),
            Path::new("content/about/images/cover.jpg")
        );
        assert_eq!(
            resolved("/images/cover.jpg"),
            Path::new("content/images/cover.jpg")
        );
        assert_eq!(
            resolved("../shared/./cover.jpg"),
            Path::new("content/shared/cover.jpg")
        );
    }

    #[test]
    fn paths_cannot_leave_the_content_directory() {
        let content = Path::new("content");
        assert!(resolve(content, "about", "../../secret.jpg").is_err());
        assert!(resolve(content, "about", "/../secret.jpg").is_err());
    }

    #[test]
    fn an_image_is_scaled_and_named_by_its_content() {
        let variant = image(
            &Assets::default(),
            "wide.png",
            Some(100),
            Some(Format::Jpeg),
        );
        assert_eq!((variant.width, variant.height), (Some(100), Some(50)));
        assert!(variant.url.starts_with("/images/wide-100."));
        assert_eq!(variant.mimetype, "image/jpeg");
        assert!(variant.resized);
    }

    #[test]
    fn an_image_is_never_made_wider_than_its_source() {
        let assets = Assets::default();
        let variant = image(&assets, "wide.png", Some(5000), Some(Format::Avif));
        assert_eq!((variant.width, variant.height), (Some(200), Some(100)));
        assert_eq!(
            variant,
            image(&assets, "wide.png", None, Some(Format::Avif))
        );
    }

    #[test]
    fn without_a_format_an_image_keeps_its_own() {
        let variant = image(&Assets::default(), "wide.png", Some(100), None);
        assert_eq!(variant.mimetype, "image/png");
    }

    #[test]
    fn asking_twice_records_one_recipe() {
        let assets = Assets::default();
        image(&assets, "wide.png", Some(100), Some(Format::Jpeg));
        image(&assets, "wide.png", Some(100), Some(Format::Jpeg));
        image(&assets, "wide.png", Some(100), Some(Format::Avif));
        assert_eq!(assets.recipes().len(), 2);
    }

    #[test]
    fn changing_the_quality_changes_the_name() {
        let assets = Assets::default();
        let sharper = ImageConfig {
            jpeg_quality: 95,
            ..ImageConfig::default()
        };
        let usual = image(&assets, "wide.png", Some(100), Some(Format::Jpeg));
        let other = assets
            .image(
                &fixture("wide.png"),
                Some(100),
                Some(Format::Jpeg),
                &sharper,
            )
            .unwrap();
        assert_ne!(usual.url, other.url);
    }

    #[test]
    fn a_vector_image_is_copied_as_it_is() {
        let assets = Assets::default();
        let variant = image(&assets, "mark.svg", Some(100), Some(Format::Avif));
        assert!(variant.url.starts_with("/images/mark."));
        assert_eq!(variant.mimetype, "image/svg+xml");
        assert_eq!((variant.width, variant.resized), (None, false));
        assert!(matches!(assets.recipes()[0], Recipe::Copy { .. }));
    }

    #[test]
    fn unreadable_images_are_errors() {
        let assets = Assets::default();
        let settings = ImageConfig::default();
        for name in ["photo.heic", "notes.pdf", "missing.png"] {
            let error = assets
                .image(&fixture(name), None, None, &settings)
                .unwrap_err();
            assert!(format!("{error:#}").contains(name));
        }
    }
}
