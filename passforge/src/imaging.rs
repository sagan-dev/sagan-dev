use std::io::Cursor;

use anyhow::{bail, Context, Result};
use image::{
    imageops::{self, FilterType},
    DynamicImage, ImageFormat, ImageReader, RgbaImage,
};
use resvg::{tiny_skia, usvg};
use serde::Serialize;
use xmltree::{Element, XMLNode};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Slot {
    Icon,
    Logo,
    Primary,
    Thumbnail,
    Background,
    Artwork,
    Strip,
    Footer,
}

impl std::str::FromStr for Slot {
    type Err = &'static str;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "icon" => Ok(Self::Icon),
            "logo" => Ok(Self::Logo),
            "primary" => Ok(Self::Primary),
            "thumbnail" => Ok(Self::Thumbnail),
            "background" => Ok(Self::Background),
            "artwork" => Ok(Self::Artwork),
            "strip" => Ok(Self::Strip),
            "footer" => Ok(Self::Footer),
            _ => Err("Invalid slot"),
        }
    }
}

impl Slot {
    pub fn dimensions(self, index: usize) -> (u32, u32) {
        let (w, h) = match self {
            Self::Icon => (38, 38),
            Self::Logo => (160, 50),
            Self::Primary => (126, 30),
            Self::Thumbnail => (90, 90),
            Self::Background => (345, 505),
            Self::Artwork => (358, 448),
            Self::Strip => (375, 123),
            Self::Footer => (286, 15),
        };
        let scale = index as u32 + 2;
        (w * scale, h * scale)
    }
    pub fn default_fit(self) -> Fit {
        match self {
            Self::Background | Self::Artwork | Self::Strip => Fit::Cover,
            _ => Fit::Contain,
        }
    }
    pub fn filename(self) -> &'static str {
        match self {
            Self::Icon => "icon",
            Self::Logo => "logo",
            Self::Primary => "primary",
            Self::Thumbnail => "thumbnail",
            Self::Background => "background",
            Self::Artwork => "backgroundArtwork",
            Self::Strip => "strip",
            Self::Footer => "footer",
        }
    }
}

#[derive(Clone, Copy)]
pub enum Fit {
    Contain,
    Cover,
}
#[derive(Clone, Copy)]
pub struct Options {
    pub fit: Fit,
    pub padding: u8,
    pub remove_bg: bool,
    pub tolerance: u8,
}

pub fn process(data: &[u8], slot: Slot, options: Options) -> Result<[Vec<u8>; 2]> {
    let is_raster = image::guess_format(data).is_ok();
    let image = if is_raster {
        let mut source = decode_raster(data)?;
        if options.remove_bg {
            remove_background(&mut source, options.tolerance);
        }
        Some(source)
    } else {
        None
    };
    let svg = if is_raster {
        None
    } else {
        Some(parse_svg(data)?)
    };
    let mut output = Vec::new();
    for i in 0..2 {
        let (width, height) = slot.dimensions(i);
        let result = if let Some(image) = &image {
            fit_raster(image, width, height, options)
        } else {
            let (tree, bounds) = svg.as_ref().context("Missing SVG")?;
            render_svg(tree, *bounds, width, height, options)?
        };
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(result).write_to(&mut bytes, ImageFormat::Png)?;
        output.push(bytes.into_inner());
    }
    output
        .try_into()
        .map_err(|_| anyhow::anyhow!("Failed to produce variants"))
}

fn decode_raster(data: &[u8]) -> Result<RgbaImage> {
    let format = image::guess_format(data).context("Unsupported image format")?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) {
        bail!("Only PNG, JPEG, WebP and SVG are supported");
    }
    let dimensions = ImageReader::with_format(Cursor::new(data), format)
        .into_dimensions()
        .context("Invalid image")?;
    if dimensions.0 == 0
        || dimensions.1 == 0
        || u64::from(dimensions.0) * u64::from(dimensions.1) > 40_000_000
    {
        bail!("Image exceeds 40 megapixels");
    }
    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    Ok(reader
        .decode()
        .context("Could not decode image")?
        .to_rgba8())
}

fn check_svg(element: &Element) -> Result<()> {
    if element.name == "image" || element.name == "foreignObject" {
        bail!(
            "SVG embedded or external images are not supported; upload a self-contained vector SVG"
        );
    }
    for child in &element.children {
        if let XMLNode::Element(child) = child {
            check_svg(child)?;
        }
    }
    Ok(())
}

fn parse_svg(data: &[u8]) -> Result<(usvg::Tree, (f32, f32, f32, f32))> {
    let mut depth = 0usize;
    let mut elements = 0usize;
    for event in xml::reader::EventReader::new(Cursor::new(data)) {
        match event.context("Invalid SVG XML")? {
            xml::reader::XmlEvent::StartElement { .. } => {
                depth += 1;
                elements += 1;
                if depth > 128 || elements > 100_000 {
                    bail!("SVG is too complex");
                }
            }
            xml::reader::XmlEvent::EndElement { .. } => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    let mut root = Element::parse(Cursor::new(data)).context("Unsupported image or invalid SVG")?;
    if root.name != "svg" {
        bail!("Expected an SVG document");
    }
    check_svg(&root)?;
    let has_viewbox = root.attributes.contains_key("viewBox");
    if has_viewbox {
        let parts: Vec<f32> = root.attributes["viewBox"]
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .map(str::parse)
            .collect::<std::result::Result<_, _>>()
            .context("Invalid SVG viewBox")?;
        if parts.len() != 4
            || parts.iter().any(|n| !n.is_finite())
            || parts[2] <= 0.0
            || parts[3] <= 0.0
        {
            bail!("Invalid SVG viewBox");
        }
        root.attributes.insert("width".into(), parts[2].to_string());
        root.attributes
            .insert("height".into(), parts[3].to_string());
    } else {
        // A generous viewport permits usvg to calculate geometry even when the SVG declares 1×1.
        root.attributes.insert("width".into(), "16384".into());
        root.attributes.insert("height".into(), "16384".into());
    }
    let mut xml = Vec::new();
    root.write(&mut xml)?;
    let mut opts = usvg::Options {
        font_family: "Open Sans".into(),
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    opts.fontdb_mut()
        .load_font_data(include_bytes!("../assets/OpenSans.ttf").to_vec());
    let tree = usvg::Tree::from_data(&xml, &opts).context("Could not parse SVG")?;
    let bounds = if has_viewbox {
        (0.0, 0.0, tree.size().width(), tree.size().height())
    } else {
        let b = tree.root().abs_stroke_bounding_box();
        (b.x(), b.y(), b.width(), b.height())
    };
    if bounds.2 <= 0.0 || bounds.3 <= 0.0 || !bounds.2.is_finite() || !bounds.3.is_finite() {
        bail!("SVG has no visible geometry");
    }
    Ok((tree, bounds))
}

fn fit_raster(source: &RgbaImage, width: u32, height: u32, options: Options) -> RgbaImage {
    let mut canvas = RgbaImage::new(width, height);
    match options.fit {
        Fit::Contain => {
            let available = 1.0 - 2.0 * f64::from(options.padding) / 100.0;
            let scale = (f64::from(width) * available / f64::from(source.width()))
                .min(f64::from(height) * available / f64::from(source.height()));
            let w = (f64::from(source.width()) * scale).round().max(1.0) as u32;
            let h = (f64::from(source.height()) * scale).round().max(1.0) as u32;
            let resized = imageops::resize(source, w, h, FilterType::Lanczos3);
            imageops::replace(
                &mut canvas,
                &resized,
                i64::from((width - w) / 2),
                i64::from((height - h) / 2),
            );
        }
        Fit::Cover => {
            let ratio = f64::from(width) / f64::from(height);
            let (w, h) = if f64::from(source.width()) / f64::from(source.height()) > ratio {
                (
                    (f64::from(source.height()) * ratio).round().max(1.0) as u32,
                    source.height(),
                )
            } else {
                (
                    source.width(),
                    (f64::from(source.width()) / ratio).round().max(1.0) as u32,
                )
            };
            let crop = imageops::crop_imm(
                source,
                (source.width() - w) / 2,
                (source.height() - h) / 2,
                w,
                h,
            );
            canvas = imageops::resize(&crop.to_image(), width, height, FilterType::Lanczos3);
        }
    }
    canvas
}

fn render_svg(
    tree: &usvg::Tree,
    bounds: (f32, f32, f32, f32),
    width: u32,
    height: u32,
    options: Options,
) -> Result<RgbaImage> {
    let (x, y, w, h) = bounds;
    let factor = match options.fit {
        Fit::Contain => 1.0 - 2.0 * f32::from(options.padding) / 100.0,
        Fit::Cover => 1.0,
    };
    let sx = width as f32 * factor / w;
    let sy = height as f32 * factor / h;
    let scale = match options.fit {
        Fit::Contain => sx.min(sy),
        Fit::Cover => sx.max(sy),
    };
    if !scale.is_finite() || scale <= 0.0 {
        bail!("Invalid SVG geometry");
    }
    let left = (width as f32 - w * scale) / 2.0;
    let top = (height as f32 - h * scale) / 2.0;
    let transform =
        tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, left - x * scale, top - y * scale);
    let mut pixmap =
        tiny_skia::Pixmap::new(width, height).context("Could not allocate SVG canvas")?;
    resvg::render(tree, transform, &mut pixmap.as_mut());
    let mut data = pixmap.take();
    for px in data.chunks_exact_mut(4) {
        let alpha = u32::from(px[3]);
        if alpha > 0 && alpha < 255 {
            for value in &mut px[..3] {
                *value = ((u32::from(*value) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    let mut result = RgbaImage::from_raw(width, height, data).context("Invalid SVG pixels")?;
    if options.remove_bg {
        if matches!(options.fit, Fit::Contain) {
            let px = left.max(0.0).ceil() as u32;
            let py = top.max(0.0).ceil() as u32;
            let pw = ((left + w * scale).floor() as u32)
                .min(width)
                .saturating_sub(px);
            let ph = ((top + h * scale).floor() as u32)
                .min(height)
                .saturating_sub(py);
            if pw > 0 && ph > 0 {
                let mut region = imageops::crop_imm(&result, px, py, pw, ph).to_image();
                remove_background(&mut region, options.tolerance);
                imageops::replace(&mut result, &region, i64::from(px), i64::from(py));
            }
        } else {
            remove_background(&mut result, options.tolerance);
        }
    }
    Ok(result)
}

fn remove_background(image: &mut RgbaImage, tolerance: u8) {
    let (w, h) = image.dimensions();
    let corners =
        [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].map(|(x, y)| *image.get_pixel(x, y));
    let threshold = f32::from(tolerance) * 4.4167;
    for pixel in image.pixels_mut() {
        let distance = corners
            .iter()
            .filter(|corner| corner[3] > 0)
            .map(|corner| {
                (0..3)
                    .map(|i| (f32::from(pixel[i]) - f32::from(corner[i])).powi(2))
                    .sum::<f32>()
                    .sqrt()
            })
            .fold(f32::INFINITY, f32::min);
        let opacity = ((distance - threshold * 0.6) / (threshold * 0.4)).clamp(0.0, 1.0);
        pixel[3] = (f32::from(pixel[3]) * opacity).round() as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(fit: Fit) -> Options {
        Options {
            fit,
            padding: 0,
            remove_bg: false,
            tolerance: 20,
        }
    }

    #[test]
    fn svg_ignores_tiny_size_and_renders_viewbox_at_both_scales() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1" viewBox="0 0 100 50"><rect width="100" height="50" fill="#ff0000"/></svg>"##;
        let images = process(svg, Slot::Logo, options(Fit::Contain)).unwrap();
        for (i, png) in images.iter().enumerate() {
            let image = image::load_from_memory(png).unwrap().to_rgba8();
            assert_eq!(image.dimensions(), Slot::Logo.dimensions(i));
            assert!(image.get_pixel(image.width() / 2, image.height() / 2)[3] > 0);
            assert_eq!(image.get_pixel(0, 0)[3], 0);
        }
    }

    #[test]
    fn svg_without_viewbox_uses_geometry() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><rect x="200" y="100" width="400" height="200" fill="#ff0000"/></svg>"##;
        let images = process(svg, Slot::Icon, options(Fit::Contain)).unwrap();
        let image = image::load_from_memory(&images[0]).unwrap().to_rgba8();
        assert_eq!(image.get_pixel(38, 38)[0], 255);
        assert_eq!(image.get_pixel(0, 0)[3], 0);
    }

    #[test]
    fn background_removal_feathers_and_preserves_existing_alpha() {
        let mut image = RgbaImage::from_pixel(3, 3, image::Rgba([255, 255, 255, 255]));
        image.put_pixel(1, 1, image::Rgba([0, 0, 0, 100]));
        image.put_pixel(1, 0, image::Rgba([185, 255, 255, 255]));
        remove_background(&mut image, 20);
        assert_eq!(image.get_pixel(0, 0)[3], 0);
        assert_eq!(image.get_pixel(1, 1)[3], 100);
        assert!((1..255).contains(&image.get_pixel(1, 0)[3]));
    }

    #[test]
    fn raster_formats_support_contain_padding_and_cover() {
        let source = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            8,
            4,
            image::Rgb([20, 100, 200]),
        ));
        for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
            let mut input = Cursor::new(Vec::new());
            source.write_to(&mut input, format).unwrap();
            let mut padded = options(Fit::Contain);
            padded.padding = 20;
            let output = process(input.get_ref(), Slot::Icon, padded).unwrap();
            let image = image::load_from_memory(&output[0]).unwrap().to_rgba8();
            assert_eq!(image.get_pixel(0, 0)[3], 0);
            assert_eq!(image.get_pixel(38, 38)[3], 255);
            let output = process(input.get_ref(), Slot::Icon, options(Fit::Cover)).unwrap();
            let image = image::load_from_memory(&output[0]).unwrap().to_rgba8();
            assert_eq!(image.get_pixel(0, 0)[3], 255);
            assert_eq!(image.get_pixel(75, 75)[3], 255);
        }
    }

    #[test]
    fn svg_text_uses_embedded_font() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1" viewBox="0 0 120 40"><text x="0" y="30" font-size="30">Hello</text></svg>"#;
        let output = process(svg, Slot::Logo, options(Fit::Contain)).unwrap();
        let image = image::load_from_memory(&output[0]).unwrap().to_rgba8();
        assert!(image.pixels().any(|pixel| pixel[3] > 0));
    }
}
