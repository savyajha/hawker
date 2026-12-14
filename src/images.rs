use crate::config::ImageConfig;
use crate::files;
use anyhow::Context;
use image::DynamicImage;
use image::codecs::{avif::AvifEncoder, jpeg::JpegEncoder};
use image::imageops::FilterType;
use std::io::Cursor;
use std::path::Path;

const CACHE_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Jpeg,
    Avif,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Jpeg => "jpg",
            Format::Avif => "avif",
        }
    }

    pub fn mimetype(self) -> &'static str {
        match self {
            Format::Jpeg => "image/jpeg",
            Format::Avif => "image/avif",
        }
    }
}

#[derive(Debug, serde::Serialize)]
pub struct Variant {
    pub url: String,
    pub width: u32,
    pub height: u32,
    pub format: Format,
    pub mimetype: &'static str,
}

pub struct Images<'a> {
    pub config: &'a ImageConfig,
    pub output_dir: &'a Path,
    pub cache_dir: &'a Path,
}

fn scaled_height(source_width: u32, source_height: u32, width: u32) -> u32 {
    let height = (u64::from(source_height) * u64::from(width) + u64::from(source_width) / 2)
        / u64::from(source_width);
    u32::try_from(height).unwrap_or(u32::MAX).max(1)
}

fn encode_jpeg(image: DynamicImage, quality: u8) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let encoder = JpegEncoder::new_with_quality(&mut bytes, quality);
    image.into_rgb8().write_with_encoder(encoder)?;
    Ok(bytes)
}

fn encode_avif(image: DynamicImage, quality: u8, speed: u8) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let encoder = AvifEncoder::new_with_speed_quality(&mut bytes, speed, quality);
    image.into_rgb8().write_with_encoder(encoder)?;
    Ok(bytes)
}

impl Images<'_> {
    pub fn request(&self, source: &Path, width: u32, format: Format) -> anyhow::Result<Variant> {
        let bytes =
            std::fs::read(source).with_context(|| format!("reading {}", source.display()))?;
        let (source_width, source_height) = image::ImageReader::new(Cursor::new(&bytes))
            .with_guessed_format()?
            .into_dimensions()
            .with_context(|| format!("reading the size of {}", source.display()))?;
        let width = width.min(source_width);
        let height = scaled_height(source_width, source_height, width);
        let quality = match format {
            Format::Jpeg => self.config.jpeg_quality,
            Format::Avif => self.config.avif_quality,
        };

        let settings = match format {
            Format::Jpeg => format!("q{}", self.config.jpeg_quality),
            Format::Avif => format!("q{}s{}", self.config.avif_quality, self.config.avif_speed),
        };

        let mut hasher = blake3::Hasher::new();
        hasher.update(&bytes);
        hasher.update(
            format!(
                "v{CACHE_VERSION}:{}:{width}:{quality}:{settings}",
                format.extension()
            )
            .as_bytes(),
        );
        let hash = hasher.finalize().to_hex();

        let stem = source
            .file_stem()
            .and_then(|stem| stem.to_str())
            .with_context(|| format!("{} has no usable file name", source.display()))?;
        let name = format!("{stem}-{width}.{}.{}", &hash[..12], format.extension());

        let output = self.output_dir.join("images").join(&name);
        let cached = self.cache_dir.join(&name);
        if !output.is_file() {
            if !cached.is_file() {
                let image = image::load_from_memory(&bytes)
                    .with_context(|| format!("decoding {}", source.display()))?;
                let resized = image.resize_exact(width, height, FilterType::Lanczos3);
                let encoded = match format {
                    Format::Jpeg => encode_jpeg(resized, quality),
                    Format::Avif => encode_avif(resized, quality, self.config.avif_speed),
                }
                .with_context(|| format!("encoding {}", source.display()))?;
                files::write_atomically(&cached, &encoded)?;
            }
            files::copy(&cached, &output)?;
        }

        Ok(Variant {
            url: format!("/images/{name}"),
            width,
            height,
            format,
            mimetype: format.mimetype(),
        })
    }
}
