use crate::assets::{Encoding, Recipe};
use crate::files;
use anyhow::{Context, bail};
use image::codecs::avif::AvifEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader};
use moxcms::{ColorProfile, Layout, TransformOptions};
use rayon::prelude::*;
use std::io::Cursor;
use std::path::Path;

pub fn size(bytes: &[u8]) -> anyhow::Result<(u32, u32)> {
    let mut decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()?
        .into_decoder()?;
    let (width, height) = decoder.dimensions();
    Ok(match decoder.orientation()? {
        Orientation::Rotate90
        | Orientation::Rotate270
        | Orientation::Rotate90FlipH
        | Orientation::Rotate270FlipH => (height, width),
        _ => (width, height),
    })
}

fn to_srgb(image: &mut DynamicImage, profile: &[u8]) -> anyhow::Result<()> {
    let (layout, pixels): (Layout, &mut [u8]) = match image {
        DynamicImage::ImageRgb8(buffer) => (Layout::Rgb, buffer),
        DynamicImage::ImageRgba8(buffer) => (Layout::Rgba, buffer),
        _ => bail!("only 8-bit colour images can be converted"),
    };
    let transform = ColorProfile::new_from_slice(profile)?.create_transform_8bit(
        layout,
        &ColorProfile::new_srgb(),
        layout,
        TransformOptions::default(),
    )?;
    let original = pixels.to_vec();
    transform.transform(&original, pixels)?;
    Ok(())
}

fn open(source: &Path) -> anyhow::Result<DynamicImage> {
    let mut decoder = ImageReader::open(source)?
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = decoder.orientation()?;
    let profile = decoder.icc_profile()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);

    let coloured = image.color().has_color();
    let mut image = if image.color().has_alpha() {
        DynamicImage::ImageRgba8(image.into_rgba8())
    } else {
        DynamicImage::ImageRgb8(image.into_rgb8())
    };
    if let Some(profile) = profile.filter(|_| coloured) {
        to_srgb(&mut image, &profile).context("converting its colours to sRGB")?;
    }
    Ok(image)
}

fn encode(image: &DynamicImage, encoding: Encoding) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    match encoding {
        Encoding::Jpeg { quality } => {
            if image.color().has_alpha() {
                bail!("a JPEG cannot hold transparency; ask for PNG or AVIF");
            }
            image.write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, quality))?;
        }
        Encoding::Png => {
            let encoder = PngEncoder::new_with_quality(
                &mut bytes,
                CompressionType::Best,
                PngFilter::Adaptive,
            );
            image.write_with_encoder(encoder)?;
        }
        Encoding::Avif { quality, speed } => {
            let encoder = AvifEncoder::new_with_speed_quality(&mut bytes, speed, quality);
            image.write_with_encoder(encoder)?;
        }
    }
    Ok(bytes)
}

pub fn build(
    source: &Path,
    recipes: &[&Recipe],
    output_dir: &Path,
    cache_dir: &Path,
) -> anyhow::Result<()> {
    let output = |name: &str| output_dir.join("images").join(name);
    let cached = |name: &str| cache_dir.join("images").join(name);

    let mut to_encode = Vec::new();
    for recipe in recipes {
        match recipe {
            Recipe::Copy { name, .. } => files::copy(source, &output(name))?,
            Recipe::Resize { name, .. } if cached(name).is_file() => {
                files::copy(&cached(name), &output(name))?;
            }
            Recipe::Resize {
                name,
                width,
                height,
                crop,
                encoding,
                ..
            } => to_encode.push((name, *width, *height, *crop, *encoding)),
        }
    }
    if to_encode.is_empty() {
        return Ok(());
    }

    let image = open(source).with_context(|| format!("decoding {}", source.display()))?;
    to_encode
        .par_iter()
        .try_for_each(|&(name, width, height, crop, encoding)| {
            let resized = if crop {
                image.resize_to_fill(width, height, FilterType::Lanczos3)
            } else {
                image.resize_exact(width, height, FilterType::Lanczos3)
            };
            let bytes = encode(&resized, encoding)
                .with_context(|| format!("encoding {name} from {}", source.display()))?;
            files::write_atomically(&cached(name), &bytes)?;
            files::copy(&cached(name), &output(name))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/post")
            .join(name)
    }

    #[test]
    fn a_photo_stored_sideways_is_opened_upright() {
        let path = fixture("sideways.jpg");
        assert_eq!(image::image_dimensions(&path).unwrap(), (40, 20));
        assert_eq!(size(&std::fs::read(&path).unwrap()).unwrap(), (20, 40));

        let image = open(&path).unwrap();
        assert_eq!((image.width(), image.height()), (20, 40));
    }

    #[test]
    fn colours_in_another_space_are_converted_to_srgb() {
        let path = fixture("vivid.png");
        let stored = image::open(&path).unwrap().into_rgb8();
        assert_eq!(stored.get_pixel(0, 0).0, [200, 100, 50]);

        let shown = open(&path).unwrap().into_rgb8();
        let [red, green, blue] = shown.get_pixel(0, 0).0;
        assert!(
            red > 200 && green < 100 && blue < 50,
            "{red} {green} {blue}"
        );
    }
}
