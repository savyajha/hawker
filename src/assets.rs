use crate::config::ImageConfig;
use crate::files;
use crate::hash;
use crate::highlight;
use crate::images;
use crate::styles;
use anyhow::{Context, bail};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

const CACHE_VERSION: u32 = 2;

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
        crop: bool,
        encoding: Encoding,
    },
}

impl Recipe {
    pub fn source(&self) -> &Path {
        match self {
            Self::Copy { source, .. } | Self::Resize { source, .. } => source,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Copy { name, .. } | Self::Resize { name, .. } => name,
        }
    }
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
    stylesheets: BTreeMap<PathBuf, Stylesheet>,
}

#[derive(Debug)]
struct Stylesheet {
    name: String,
    css: String,
}

fn remove_unwanted(dir: &Path, wanted: &BTreeSet<&str>) -> anyhow::Result<()> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry?;
        let wanted = entry
            .file_name()
            .to_str()
            .is_some_and(|name| wanted.contains(name));
        if !wanted {
            std::fs::remove_file(entry.path())
                .with_context(|| format!("removing {}", entry.path().display()))?;
        }
    }
    Ok(())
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

fn cropped_size(source_width: u32, source_height: u32, width: u32, height: u32) -> (u32, u32) {
    if width <= source_width && height <= source_height {
        (width, height)
    } else if u64::from(source_width) * u64::from(height)
        <= u64::from(source_height) * u64::from(width)
    {
        (source_width, scaled_height(width, height, source_width))
    } else {
        (scaled_height(height, width, source_height), source_height)
    }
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
    let (width, height) =
        images::size(&bytes).with_context(|| format!("reading the size of {}", path.display()))?;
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
        height: Option<u32>,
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
                let width = width.unwrap_or(*source_width);
                let crop = height.is_some();
                let (width, height, size) = if let Some(height) = height {
                    let (width, height) =
                        cropped_size(*source_width, *source_height, width, height);
                    (width, height, format!("{width}x{height}"))
                } else {
                    let width = width.min(*source_width);
                    let height = scaled_height(*source_width, *source_height, width);
                    (width, height, width.to_string())
                };
                let key = format!("v{CACHE_VERSION}:{size}:{}", encoding.key());
                let name = format!(
                    "{stem}-{size}.{}.{}",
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
                    crop,
                    encoding,
                };
                (variant, recipe)
            }
        };

        table.recipes.insert(recipe);
        Ok(variant)
    }

    pub fn stylesheet(&self, entry: &Path, highlight: &highlight::Css) -> anyhow::Result<String> {
        let mut table = self.table.lock().expect("the asset table lock is poisoned");
        if !table.stylesheets.contains_key(entry) {
            let css = styles::bundle(entry, highlight)?;
            let name = hash::hashed_name(entry, &[css.as_bytes()], "css")?;
            table
                .stylesheets
                .insert(entry.to_owned(), Stylesheet { name, css });
        }
        Ok(format!("/css/{}", table.stylesheets[entry].name))
    }

    pub fn build(&self, output_dir: &Path, cache_dir: &Path, prune: bool) -> anyhow::Result<()> {
        self.write_stylesheets(output_dir)?;
        let recipes = self.recipes();
        let mut names = BTreeSet::new();
        let mut by_source: BTreeMap<&Path, Vec<&Recipe>> = BTreeMap::new();
        for recipe in &recipes {
            if names.insert(recipe.name()) {
                by_source.entry(recipe.source()).or_default().push(recipe);
            }
        }
        by_source.par_iter().try_for_each(|(source, recipes)| {
            images::build(source, recipes, output_dir, cache_dir)
        })?;
        if prune {
            remove_unwanted(&cache_dir.join("images"), &names)?;
        }
        Ok(())
    }

    fn write_stylesheets(&self, output_dir: &Path) -> anyhow::Result<()> {
        let table = self.table.lock().expect("the asset table lock is poisoned");
        for stylesheet in table.stylesheets.values() {
            let path = output_dir.join("css").join(&stylesheet.name);
            files::write(&path, stylesheet.css.as_bytes())?;
        }
        Ok(())
    }

    fn recipes(&self) -> Vec<Recipe> {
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
            .image(&fixture(name), width, None, format, &ImageConfig::default())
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
                None,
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
                .image(&fixture(name), None, None, None, &settings)
                .unwrap_err();
            assert!(format!("{error:#}").contains(name));
        }
    }

    #[test]
    fn a_stylesheet_is_bundled_once_and_written_under_its_hash() {
        let scratch = std::env::temp_dir().join(format!("hawker-css-{}", std::process::id()));
        let entry = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/css/main.css");
        let assets = Assets::default();
        let url = assets
            .stylesheet(&entry, &highlight::Css::default())
            .unwrap();
        assert!(url.starts_with("/css/main.") && url.len() == "/css/main.".len() + 12 + 4);
        assert_eq!(
            assets
                .stylesheet(&entry, &highlight::Css::default())
                .unwrap(),
            url
        );

        assets
            .build(&scratch, &scratch.join("cache"), false)
            .unwrap();
        let written = std::fs::read_to_string(scratch.join(url.trim_start_matches('/'))).unwrap();
        assert!(written.contains(".part"));
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[test]
    fn a_height_crops_to_that_shape_without_enlarging() {
        let assets = Assets::default();
        let settings = ImageConfig::default();
        let crop = |width, height| {
            assets
                .image(
                    &fixture("wide.png"),
                    Some(width),
                    Some(height),
                    None,
                    &settings,
                )
                .unwrap()
        };

        let card = crop(120, 63);
        assert_eq!((card.width, card.height), (Some(120), Some(63)));
        assert!(card.url.starts_with("/images/wide-120x63."));
        assert_ne!(card.url, image(&assets, "wide.png", Some(120), None).url);

        let tall = crop(200, 400);
        assert_eq!((tall.width, tall.height), (Some(50), Some(100)));

        let scratch = std::env::temp_dir().join(format!("hawker-crop-{}", std::process::id()));
        assets
            .build(&scratch, &scratch.join("cache"), false)
            .unwrap();
        let written = scratch.join(card.url.trim_start_matches('/'));
        assert_eq!(image::image_dimensions(written).unwrap(), (120, 63));
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[test]
    fn a_rotated_photo_is_measured_as_it_is_shown() {
        let assets = Assets::default();
        let variant = image(&assets, "sideways.jpg", None, None);
        assert_eq!((variant.width, variant.height), (Some(20), Some(40)));
    }

    #[test]
    fn building_writes_each_file_and_reuses_the_cache() {
        let scratch = std::env::temp_dir().join(format!("hawker-test-{}", std::process::id()));
        let (output, cache) = (scratch.join("public"), scratch.join("cache"));
        let assets = Assets::default();
        let small = image(&assets, "wide.png", Some(100), None);
        let modern = image(&assets, "wide.png", Some(100), Some(Format::Avif));
        let vector = image(&assets, "mark.svg", None, None);
        let written = |variant: &Variant| output.join(variant.url.trim_start_matches('/'));

        assets.build(&output, &cache, false).unwrap();
        assert_eq!(image::image_dimensions(written(&small)).unwrap(), (100, 50));
        assert!(written(&modern).is_file());
        assert_eq!(
            std::fs::read(written(&vector)).unwrap(),
            std::fs::read(fixture("mark.svg")).unwrap()
        );

        std::fs::remove_dir_all(&output).unwrap();
        let cached = cache.join(small.url.trim_start_matches('/'));
        std::fs::write(&cached, b"from the cache").unwrap();
        assets.build(&output, &cache, false).unwrap();
        assert_eq!(std::fs::read(written(&small)).unwrap(), b"from the cache");

        let stale = cache.join("images/old-100.000000000000.jpg");
        std::fs::write(&stale, b"left over").unwrap();
        assets.build(&output, &cache, false).unwrap();
        assert!(stale.is_file());
        assets.build(&output, &cache, true).unwrap();
        assert!(!stale.is_file() && cached.is_file());

        std::fs::remove_dir_all(&scratch).unwrap();
    }
}
