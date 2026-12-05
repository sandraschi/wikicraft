//! Scanner workflow (design section 12): list scanners, 75 dpi prescan, scan
//! area in millimetres, final scan cropped in software, pages turned into one
//! PNG or PDF in memory for `DocSpace::import_bytes`. Uses `pagescan` (WIA on
//! Windows). The area helpers and document building work without a scanner.

use crate::error::DocsError;
use image::{DynamicImage, GenericImageView};

/// A scan area in millimetres from the top-left corner of the glass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AreaMm {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl AreaMm {
    pub const A4: AreaMm = AreaMm {
        x: 0.0,
        y: 0.0,
        w: 210.0,
        h: 297.0,
    };
    pub const A5: AreaMm = AreaMm {
        x: 0.0,
        y: 0.0,
        w: 148.0,
        h: 210.0,
    };
    pub const LETTER: AreaMm = AreaMm {
        x: 0.0,
        y: 0.0,
        w: 215.9,
        h: 279.4,
    };
    /// ID-1: e-card, ID card, bank card.
    pub const ID_CARD: AreaMm = AreaMm {
        x: 0.0,
        y: 0.0,
        w: 85.6,
        h: 54.0,
    };
    /// Till receipt (80 mm paper), up to 297 mm long.
    pub const RECEIPT: AreaMm = AreaMm {
        x: 0.0,
        y: 0.0,
        w: 80.0,
        h: 297.0,
    };

    /// Preset by name, or `x,y,w,h` in millimetres.
    pub fn parse(s: &str) -> Option<AreaMm> {
        match s.trim().to_lowercase().as_str() {
            "a4" => Some(Self::A4),
            "a5" => Some(Self::A5),
            "letter" => Some(Self::LETTER),
            "id" | "id-card" | "idcard" => Some(Self::ID_CARD),
            "receipt" => Some(Self::RECEIPT),
            other => {
                let v: Vec<f32> = other
                    .split(',')
                    .map(|p| p.trim().parse::<f32>())
                    .collect::<Result<_, _>>()
                    .ok()?;
                match v.as_slice() {
                    [x, y, w, h] if *w > 0.0 && *h > 0.0 && *x >= 0.0 && *y >= 0.0 => {
                        Some(AreaMm {
                            x: *x,
                            y: *y,
                            w: *w,
                            h: *h,
                        })
                    }
                    _ => None,
                }
            }
        }
    }
}

/// The area of a prescan that holds the paper's content: rows and columns
/// with more than 0.5% dark pixels (scanner speckle ignored), plus a 3 mm
/// margin. The outer 3 mm of the bed are ignored: lid and bed edges scan
/// dark on some flatbeds. `None` when the bed looks empty.
pub fn content_area(prescan: &image::GrayImage, dpi: u32) -> Option<AreaMm> {
    let (w, h) = prescan.dimensions();
    if w == 0 || h == 0 || dpi == 0 {
        return None;
    }
    let edge = ((3.0 / 25.4) * dpi as f32).round() as u32;
    let inside = |x: u32, y: u32| x >= edge && y >= edge && x + edge < w && y + edge < h;
    let dark = |x: u32, y: u32| inside(x, y) && prescan.get_pixel(x, y).0[0] < 160;
    let row_min = (w / 200).max(2);
    let col_min = (h / 200).max(2);
    let rows: Vec<u32> = (0..h)
        .filter(|&y| (0..w).filter(|&x| dark(x, y)).count() as u32 > row_min)
        .collect();
    let cols: Vec<u32> = (0..w)
        .filter(|&x| (0..h).filter(|&y| dark(x, y)).count() as u32 > col_min)
        .collect();
    let (top, bottom) = (*rows.first()?, *rows.last()?);
    let (left, right) = (*cols.first()?, *cols.last()?);
    let mm = |px: u32| px as f32 / dpi as f32 * 25.4;
    let margin = 3.0;
    let x = (mm(left) - margin).max(0.0);
    let y = (mm(top) - margin).max(0.0);
    Some(AreaMm {
        x,
        y,
        w: (mm(right + 1) + margin).min(mm(w)) - x,
        h: (mm(bottom + 1) + margin).min(mm(h)) - y,
    })
}

/// Crop a scan made at `dpi` to `area`, clamped to the image.
pub fn crop_mm(img: &DynamicImage, dpi: u32, area: AreaMm) -> DynamicImage {
    let px = |mm: f32| ((mm / 25.4) * dpi as f32).round().max(0.0) as u32;
    let (iw, ih) = img.dimensions();
    if iw == 0 || ih == 0 {
        return img.clone();
    }
    let x = px(area.x).min(iw.saturating_sub(1));
    let y = px(area.y).min(ih.saturating_sub(1));
    let w = px(area.w).clamp(1, iw - x);
    let h = px(area.h).clamp(1, ih - y);
    img.crop_imm(x, y, w, h)
}

/// One page becomes a PNG; several become one PDF (JPEG pages). In memory.
pub fn to_document(
    pages: &[DynamicImage],
    dpi: u32,
    stem: &str,
) -> Result<(String, Vec<u8>), DocsError> {
    match pages {
        [] => Err(DocsError::NotFound("no scanned pages".into())),
        [one] => {
            let mut buf = std::io::Cursor::new(Vec::new());
            one.write_to(&mut buf, image::ImageFormat::Png)
                .map_err(|e| DocsError::Config(format!("PNG: {e}")))?;
            Ok((format!("{stem}.png"), buf.into_inner()))
        }
        many => {
            let jpegs = many
                .iter()
                .map(|p| pagescan::output::jpeg(p, dpi))
                .collect::<Result<Vec<_>, _>>()?;
            Ok((
                format!("{stem}.pdf"),
                pagescan::pdf::from_jpegs(&jpegs, dpi)?,
            ))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannerInfo {
    pub id: String,
    pub name: String,
    pub flatbed: bool,
    pub feeder: bool,
    pub duplex: bool,
}

/// Scanners Windows knows about (WIA 2.0 and 1.0). Can block for seconds:
/// call it off the UI thread.
pub fn list() -> Result<Vec<ScannerInfo>, DocsError> {
    let devices =
        pagescan::list_scanners().map_err(|e| DocsError::Config(format!("scanner: {e}")))?;
    Ok(devices
        .into_iter()
        .map(|d| {
            let flatbed = d
                .sources
                .iter()
                .any(|s| matches!(s.kind, pagescan::SourceKind::Flatbed));
            let feeder = d
                .sources
                .iter()
                .any(|s| matches!(s.kind, pagescan::SourceKind::Feeder));
            ScannerInfo {
                id: d.id,
                name: d.name,
                flatbed,
                feeder,
                duplex: d.sources.iter().any(|s| s.duplex),
            }
        })
        .collect())
}

#[derive(Debug, Clone)]
pub struct ScanRequest {
    pub device: String,
    pub dpi: u32,
    pub color: bool,
    pub feeder: bool,
    pub duplex: bool,
    pub area: Option<AreaMm>,
}

impl ScanRequest {
    pub fn new(device: &str) -> Self {
        Self {
            device: device.to_string(),
            dpi: 300,
            color: false,
            feeder: false,
            duplex: false,
            area: None,
        }
    }
}

/// Pages from a scan, plus the driver's error if it stopped early (pages
/// already scanned are kept, as the design asks).
pub struct ScanResult {
    pub pages: Vec<DynamicImage>,
    pub error: Option<String>,
}

/// A 75 dpi grey scan of the whole flatbed, for choosing the area.
pub fn prescan(device: &str) -> Result<DynamicImage, DocsError> {
    let mut req = ScanRequest::new(device);
    req.dpi = PRESCAN_DPI;
    let mut r = scan(&req)?;
    if r.pages.is_empty() {
        return Err(DocsError::Config(
            r.error.unwrap_or_else(|| "prescan returned no page".into()),
        ));
    }
    Ok(r.pages.swap_remove(0))
}

/// Resolution of [`prescan`].
pub const PRESCAN_DPI: u32 = 75;

pub fn scan(req: &ScanRequest) -> Result<ScanResult, DocsError> {
    let mut opts = pagescan::ScanOptions::new(req.device.clone());
    opts.dpi = req.dpi;
    opts.color = if req.color {
        pagescan::ColorMode::Color
    } else {
        pagescan::ColorMode::Gray
    };
    opts.source = if req.feeder {
        pagescan::SourceChoice::Feeder
    } else {
        pagescan::SourceChoice::Auto
    };
    opts.duplex = req.feeder && req.duplex;
    let outcome = pagescan::scan(&opts, |_| {});
    let pages = outcome
        .pages
        .into_iter()
        .map(|p| match req.area {
            Some(a) => crop_mm(&p, req.dpi, a),
            None => p,
        })
        .collect::<Vec<_>>();
    let error = outcome.error.map(|e| e.message);
    if pages.is_empty() {
        if let Some(e) = error {
            return Err(DocsError::Config(format!("scan: {e}")));
        }
    }
    Ok(ScanResult { pages, error })
}

/// Stop a running scan (any thread).
pub fn cancel() {
    pagescan::cancel();
}
