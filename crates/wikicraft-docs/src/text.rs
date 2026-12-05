//! Text of a document: a PDF's own text layer when it has one, otherwise OCR
//! (Tesseract, German and English, feature `ocr`). Runs in memory only.

use crate::error::DocsError;
use std::path::PathBuf;

/// Where a document's text came from (stored as `text_source`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextSource {
    /// The PDF's text layer.
    Layer,
    /// Tesseract OCR.
    Ocr,
    /// Typed or corrected by the user.
    Manual,
    /// No text could be read (or OCR is not built in).
    Nothing,
}

impl TextSource {
    pub fn as_str(self) -> &'static str {
        match self {
            TextSource::Layer => "layer",
            TextSource::Ocr => "ocr:tesseract",
            TextSource::Manual => "manual",
            TextSource::Nothing => "none",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extracted {
    pub text: String,
    pub source: TextSource,
    pub pages: u32,
}

/// Fewer letters and digits per page than this means the PDF is a scan.
const MIN_LAYER_CHARS_PER_PAGE: usize = 20;
/// PDF points are 1/72 inch; scans are rendered at 300 dpi for OCR.
const OCR_SCALE: f32 = 300.0 / 72.0;

/// True when this build can run OCR.
pub fn ocr_available() -> bool {
    cfg!(feature = "ocr") && tessdata_dir().is_some()
}

/// Extract the text of a document from its bytes and MIME type.
pub fn extract(bytes: &[u8], mime: &str) -> Result<Extracted, DocsError> {
    match mime {
        "application/pdf" => extract_pdf(bytes),
        "text/plain" => Ok(Extracted {
            text: String::from_utf8_lossy(bytes).into_owned(),
            source: TextSource::Layer,
            pages: 1,
        }),
        m if m.starts_with("image/") => {
            let img = image::load_from_memory(bytes)
                .map_err(|e| DocsError::Config(format!("image: {e}")))?;
            let (text, source) = ocr_or_nothing(&img.into_luma8())?;
            Ok(Extracted {
                text,
                source,
                pages: 1,
            })
        }
        _ => Ok(Extracted {
            text: String::new(),
            source: TextSource::Nothing,
            pages: 1,
        }),
    }
}

fn extract_pdf(bytes: &[u8]) -> Result<Extracted, DocsError> {
    let doc =
        lopdf::Document::load_mem(bytes).map_err(|e| DocsError::Config(format!("PDF: {e}")))?;
    let numbers: Vec<u32> = doc.get_pages().keys().copied().collect();
    let pages = numbers.len().max(1) as u32;
    let layer = doc.extract_text(&numbers).unwrap_or_default();
    let meaningful = layer.chars().filter(|c| c.is_alphanumeric()).count();
    if meaningful >= MIN_LAYER_CHARS_PER_PAGE * pages as usize {
        return Ok(Extracted {
            text: layer.trim().to_string(),
            source: TextSource::Layer,
            pages,
        });
    }
    // A scan inside a PDF: render each page and read it.
    if !ocr_available() {
        return Ok(Extracted {
            text: layer.trim().to_string(),
            source: TextSource::Nothing,
            pages,
        });
    }
    let images = render_pdf_pages(bytes)?;
    let mut out = Vec::with_capacity(images.len());
    for img in &images {
        out.push(ocr_or_nothing(img)?.0);
    }
    Ok(Extracted {
        text: out.join("\n\u{c}\n"),
        source: TextSource::Ocr,
        pages,
    })
}

/// Render every page of a PDF to a grey image for OCR (pure Rust, `hayro`).
/// A page holding a scanned image is rendered at that image's own resolution
/// (enlarging a 200 dpi scan to 300 dpi magnifies its noise and costs OCR
/// accuracy, seen in D2); other pages at 300 dpi.
pub fn render_pdf_pages(bytes: &[u8]) -> Result<Vec<image::GrayImage>, DocsError> {
    let widths = image_widths(bytes);
    render_with(bytes, |i, page_w_pt| {
        widths
            .get(i)
            .copied()
            .flatten()
            .filter(|_| page_w_pt > 1.0)
            .map(|px| (px as f32 / page_w_pt).clamp(MIN_OCR_SCALE, MAX_OCR_SCALE))
            .unwrap_or(OCR_SCALE)
    })
}

/// 150 dpi floor and 600 dpi ceiling for native-resolution rendering.
const MIN_OCR_SCALE: f32 = 150.0 / 72.0;
const MAX_OCR_SCALE: f32 = 600.0 / 72.0;

/// Pixel width of the widest image on each page, in page order.
fn image_widths(bytes: &[u8]) -> Vec<Option<i64>> {
    let Ok(doc) = lopdf::Document::load_mem(bytes) else {
        return Vec::new();
    };
    doc.get_pages()
        .values()
        .map(|id| {
            doc.get_page_images(*id)
                .ok()
                .and_then(|imgs| imgs.iter().map(|i| i.width).max())
        })
        .collect()
}

/// Render every page at `scale` (1.0 = 72 dpi).
pub fn render_pdf_pages_at(bytes: &[u8], scale: f32) -> Result<Vec<image::GrayImage>, DocsError> {
    render_with(bytes, |_, _| scale)
}

fn render_with(
    bytes: &[u8],
    scale_for: impl Fn(usize, f32) -> f32,
) -> Result<Vec<image::GrayImage>, DocsError> {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::Pdf;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{render, PixmapSettings, RenderCache, RenderSettings};

    let pdf = Pdf::new(bytes.to_vec()).map_err(|e| DocsError::Config(format!("PDF: {e:?}")))?;
    let cache = RenderCache::new();
    let settings = InterpreterSettings::default();
    let mut out = Vec::new();
    for (i, page) in pdf.pages().iter().enumerate() {
        let scale = scale_for(i, page.render_dimensions().0);
        let pix = render(
            page,
            &cache,
            &settings,
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: WHITE,
            },
        );
        let png = pix
            .into_png()
            .map_err(|e| DocsError::Config(format!("PDF render: {e:?}")))?;
        let img = image::load_from_memory(&png)
            .map_err(|e| DocsError::Config(format!("PDF render: {e}")))?;
        out.push(img.into_luma8());
    }
    Ok(out)
}

fn ocr_or_nothing(img: &image::GrayImage) -> Result<(String, TextSource), DocsError> {
    if !ocr_available() {
        return Ok((String::new(), TextSource::Nothing));
    }
    Ok((ocr_image(img)?.trim().to_string(), TextSource::Ocr))
}

/// Where the Tesseract models (`deu.traineddata`, `eng.traineddata`) are:
/// `WIKICRAFT_TESSDATA`, then `TESSDATA_PREFIX`, then `tessdata` next to the
/// program, then the folder the `tesseract-rs` build downloaded them into.
pub fn tessdata_dir() -> Option<PathBuf> {
    let has_models = |p: &PathBuf| p.join("deu.traineddata").is_file();
    for var in ["WIKICRAFT_TESSDATA", "TESSDATA_PREFIX"] {
        if let Some(p) = std::env::var_os(var).map(PathBuf::from) {
            if has_models(&p) {
                return Some(p);
            }
        }
    }
    if let Some(p) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("tessdata")))
    {
        if has_models(&p) {
            return Some(p);
        }
    }
    #[cfg(feature = "ocr")]
    {
        if let Some(p) = tesseract_rs::default_tessdata_dir() {
            if has_models(&p) {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(feature = "ocr")]
fn ocr_image(img: &image::GrayImage) -> Result<String, DocsError> {
    let dir =
        tessdata_dir().ok_or_else(|| DocsError::Config("Tesseract models not found".into()))?;
    let dir = dir
        .to_str()
        .ok_or_else(|| DocsError::Config("Tesseract model path is not UTF-8".into()))?;
    let api = tesseract_rs::TesseractAPI::new();
    api.init(dir, "deu+eng")
        .map_err(|e| DocsError::Config(format!("OCR init: {e}")))?;
    let (w, h) = img.dimensions();
    let (wi, hi) = (
        i32::try_from(w).map_err(|_| DocsError::Config("image too wide".into()))?,
        i32::try_from(h).map_err(|_| DocsError::Config("image too tall".into()))?,
    );
    api.set_image(img.as_raw(), wi, hi, 1, wi)
        .map_err(|e| DocsError::Config(format!("OCR image: {e}")))?;
    api.get_utf8_text()
        .map_err(|e| DocsError::Config(format!("OCR: {e}")))
}

#[cfg(not(feature = "ocr"))]
fn ocr_image(_img: &image::GrayImage) -> Result<String, DocsError> {
    Ok(String::new())
}
