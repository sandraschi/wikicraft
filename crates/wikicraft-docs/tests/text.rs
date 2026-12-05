//! D2 tests: text layer, OCR, background worker, Inbox, verify, scanner helpers.
//! Fixtures are MOCK documents (see tests/fixtures/README.md). OCR tests skip
//! with a SKIP line when the Tesseract models are not installed.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::time::Duration;
use wikicraft_docs::{
    extract, ocr_available, DocSpace, KdfCost, NewDocument, SecretString, TextSource, TextWorker,
};

const FAST: KdfCost = KdfCost(Some(10));

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(fixtures().join(name)).unwrap()
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

fn space(root: &Path) -> DocSpace {
    let (mut s, _) = DocSpace::create(
        root,
        "MOCK",
        "Joe Mocky",
        &SecretString::from("p".to_owned()),
        FAST,
    )
    .unwrap();
    s.confirm_recovery().unwrap();
    s
}

fn need_ocr() -> bool {
    if ocr_available() {
        true
    } else {
        eprintln!("SKIP: Tesseract models not installed");
        false
    }
}

#[test]
fn pdf_text_layer_is_used_without_ocr() {
    let ex = extract(&fixture("rechnung_text.pdf"), "application/pdf").unwrap();
    assert_eq!(ex.source, TextSource::Layer);
    assert_eq!(ex.pages, 1);
    assert!(ex.text.contains("Kündigungsfrist"), "{}", ex.text);
    assert!(ex.text.contains("741,60"));
}

#[test]
fn ocr_reads_a_png_scan_and_search_finds_it() {
    if !need_ocr() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut s = space(&dir.path().join("s"));
    let id = s
        .import_bytes(
            "polizze.png",
            &fixture("polizze.png"),
            &NewDocument::titled("Polizze"),
        )
        .unwrap()
        .id;
    assert_eq!(s.needs_text().unwrap(), vec![id.clone()]);
    let ex = s.extract_text_now(&id).unwrap();
    assert_eq!(ex.source, TextSource::Ocr);
    for word in ["Polizzennummer", "Kündigungsfrist", "312,48", "31.03.2027"] {
        assert!(ex.text.contains(word), "OCR missed {word}: {}", ex.text);
    }
    assert!(s.needs_text().unwrap().is_empty());
    // Search over OCR text, with and without the umlaut.
    assert_eq!(s.search("Kündigungsfrist").unwrap(), vec![id.clone()]);
    assert_eq!(s.search("Kundigungsfrist").unwrap(), vec![id.clone()]);
    // Still no plaintext on disk after the text went into the database.
    s.save().unwrap();
    for entry in walk(&dir.path().join("s")) {
        let bytes = std::fs::read(&entry).unwrap();
        assert!(
            !bytes.windows(14).any(|w| w == b"Polizzennummer"),
            "plaintext in {}",
            entry.display()
        );
    }
}

#[test]
fn ocr_reads_a_scan_inside_a_pdf() {
    if !need_ocr() {
        return;
    }
    let ex = extract(&fixture("polizze_scan.pdf"), "application/pdf").unwrap();
    assert_eq!(ex.source, TextSource::Ocr);
    assert!(ex.text.contains("Polizzennummer"), "{}", ex.text);
    assert!(ex.text.contains("HV-4471-0093-MOCK"));
}

#[test]
fn background_worker_returns_ocr_text() {
    if !need_ocr() {
        return;
    }
    let worker = TextWorker::start();
    assert!(worker.submit("doc-1", fixture("polizze.png"), "image/png"));
    let r = worker
        .wait(Duration::from_secs(60))
        .expect("no result in 60 s");
    assert_eq!(r.id, "doc-1");
    let ex = r.result.unwrap();
    assert_eq!(ex.source, TextSource::Ocr);
    assert!(ex.text.contains("Versicherungsnehmer"));
}

#[test]
fn manual_text_is_kept_and_inbox_and_verify_work() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = space(&dir.path().join("s"));
    let id = s
        .import_bytes(
            "r.pdf",
            &fixture("rechnung_text.pdf"),
            &NewDocument::titled("Rechnung"),
        )
        .unwrap()
        .id;
    s.set_text_manual(&id, "Korrigiert: Gesamtbetrag EUR 741,60")
        .unwrap();
    let ex = s.extract_text_now(&id).unwrap();
    assert_eq!(ex.source, TextSource::Manual);
    assert_eq!(s.text(&id).unwrap().1.as_deref(), Some("manual"));
    assert!(s.list().unwrap()[0].inbox);
    s.file(&id).unwrap();
    assert!(!s.list().unwrap()[0].inbox);
    assert_eq!(s.verify().unwrap(), 1);
    // A copy of the folder (a backup) verifies too.
    s.lock().unwrap();
    let copy = dir.path().join("backup");
    copy_dir(&dir.path().join("s"), &copy);
    let mut b = DocSpace::unlock(&copy, "joe-mocky", &SecretString::from("p".to_owned())).unwrap();
    assert_eq!(b.verify().unwrap(), 1);
}

#[cfg(feature = "scanner")]
mod scanner_helpers {
    use image::{DynamicImage, GenericImageView, GrayImage};
    use wikicraft_docs::scanner::{crop_mm, to_document, AreaMm};

    #[test]
    fn area_presets_and_custom_areas_parse() {
        assert_eq!(AreaMm::parse("A4"), Some(AreaMm::A4));
        assert_eq!(AreaMm::parse("id"), Some(AreaMm::ID_CARD));
        assert_eq!(
            AreaMm::parse("10, 20, 100, 50"),
            Some(AreaMm {
                x: 10.0,
                y: 20.0,
                w: 100.0,
                h: 50.0
            })
        );
        assert_eq!(AreaMm::parse("10,20,0,50"), None);
        assert_eq!(AreaMm::parse("banana"), None);
    }

    #[test]
    fn crop_uses_millimetres_at_the_scan_resolution_and_clamps() {
        // A whole A4 bed at 100 dpi: 827 x 1169 px.
        let bed = DynamicImage::ImageLuma8(GrayImage::new(827, 1169));
        let card = crop_mm(&bed, 100, AreaMm::ID_CARD);
        assert_eq!(card.dimensions(), (337, 213));
        let past_edge = crop_mm(
            &bed,
            100,
            AreaMm {
                x: 200.0,
                y: 280.0,
                w: 50.0,
                h: 50.0,
            },
        );
        assert!(past_edge.width() >= 1 && past_edge.width() <= 40);
        let empty = DynamicImage::ImageLuma8(GrayImage::new(0, 0));
        assert_eq!(crop_mm(&empty, 100, AreaMm::A4).dimensions(), (0, 0));
    }

    #[test]
    fn content_area_finds_the_paper_and_ignores_speckle() {
        use wikicraft_docs::scanner::content_area;
        // 75 dpi bed, 620 x 870 px, white, a few speckles, and a dark block
        // (the "paper content") from 100,200 to 300,350 px.
        let mut img = GrayImage::from_pixel(620, 870, image::Luma([245]));
        for (x, y) in [(5, 5), (600, 860), (400, 50)] {
            img.put_pixel(x, y, image::Luma([10]));
        }
        for y in 200..350 {
            for x in 100..300 {
                img.put_pixel(x, y, image::Luma([20]));
            }
        }
        let a = content_area(&img, 75).unwrap();
        let mm = |px: f32| px / 75.0 * 25.4;
        assert!((a.x - (mm(100.0) - 3.0)).abs() < 0.5, "{a:?}");
        assert!((a.y - (mm(200.0) - 3.0)).abs() < 0.5, "{a:?}");
        assert!((a.w - (mm(200.0) + 6.0)).abs() < 0.5, "{a:?}");
        assert!((a.h - (mm(150.0) + 6.0)).abs() < 0.5, "{a:?}");
        let blank = GrayImage::from_pixel(620, 870, image::Luma([245]));
        assert_eq!(content_area(&blank, 75), None);
        // Dark bed edges (a 6 px border at 75 dpi = 2 mm) are not content.
        let mut edged = GrayImage::from_pixel(620, 870, image::Luma([245]));
        for y in 0..870 {
            for x in 0..620 {
                if x < 6 || y < 6 || x >= 614 || y >= 864 {
                    edged.put_pixel(x, y, image::Luma([15]));
                }
            }
        }
        assert_eq!(content_area(&edged, 75), None);
    }

    #[test]
    fn one_page_becomes_png_and_several_become_one_pdf() {
        let page = DynamicImage::ImageLuma8(GrayImage::from_pixel(200, 280, image::Luma([255])));
        let (name, png) = to_document(std::slice::from_ref(&page), 100, "scan").unwrap();
        assert_eq!(name, "scan.png");
        assert!(png.starts_with(b"\x89PNG"));
        let (name, pdf) = to_document(&[page.clone(), page.clone(), page], 100, "scan").unwrap();
        assert_eq!(name, "scan.pdf");
        let doc = lopdf_pages(&pdf);
        assert_eq!(doc, 3);
        assert!(to_document(&[], 100, "scan").is_err());
    }

    fn lopdf_pages(pdf: &[u8]) -> usize {
        // Count pages through the crate's own PDF path (render), not a new dependency.
        wikicraft_docs::text::render_pdf_pages_at(pdf, 0.2)
            .unwrap()
            .len()
    }
}

fn walk(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p);
            }
        }
    }
    out
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let p = e.unwrap().path();
        let t = to.join(p.file_name().unwrap());
        if p.is_dir() {
            copy_dir(&p, &t);
        } else {
            std::fs::copy(&p, &t).unwrap();
        }
    }
}
