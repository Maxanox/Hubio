use hubio_documents::{Kind, kind, pdf, text};

fn read(name: &str) -> String {
    let bytes = std::fs::read(format!("tests/files/{name}")).unwrap();
    text(kind(name).unwrap(), bytes, 100_000).unwrap()
}

#[test]
fn the_words_of_word_and_libreoffice() {
    for name in ["trip.docx", "trip.odt"] {
        let t = read(name);
        assert!(
            t.contains("We leave on Friday & come back Monday. Été à Belém: 45 €."),
            "{t}"
        );
        assert!(
            t.contains("| Place | Cost |\n| --- | --- |\n| Alfama | 45 |\n"),
            "{t:?}"
        );
        assert!(t.ends_with("Last line."), "{t:?}");
    }
    assert!(read("trip.docx").starts_with("# Lisbon trip\n\n"));
}

#[test]
fn the_words_of_slides_in_order() {
    assert_eq!(
        read("talk.pptx"),
        "--- Slide 1 ---\n\n## First idea\n\n- Point one\n- Point two\n\n--- Slide 2 ---\n\n## Second idea\n\n- Point one\n- Point two"
    );
}

#[test]
fn the_words_of_a_pdf() {
    let t = read("invoice.pdf");
    assert!(t.starts_with("--- Page 1 ---\nInvoice 2026-118\n"), "{t:?}");
    assert!(
        t.contains("\nTotal to pay before January 15: 1,045 EUR\n"),
        "{t:?}"
    );
    assert!(t.ends_with("--- Page 2 ---\nPage two: thank you."), "{t:?}");
    let t = read("trip.pdf");
    assert!(
        t.contains("We leave on Friday & come back Monday. Été à Belém: 45 €."),
        "{t:?}"
    );
}

#[test]
fn what_is_broken_is_an_error_and_what_is_long_is_cut() {
    for k in [Kind::Pdf, Kind::Docx, Kind::Pptx, Kind::Odf] {
        assert!(text(k, b"not a document".to_vec(), 100).is_err());
        assert!(text(k, vec![], 100).is_err());
    }
    let mut bytes = std::fs::read("tests/files/invoice.pdf").unwrap();
    assert!(text(Kind::Pdf, bytes.clone(), 20).unwrap().len() <= 20);
    // Cut anywhere, it is read or refused: never a panic.
    while bytes.len() > 400 {
        bytes.truncate(bytes.len() - 311);
        let _ = text(Kind::Pdf, bytes.clone(), 10_000);
    }
}

#[test]
fn the_pages_of_a_pdf() {
    let bytes = std::fs::read("tests/files/invoice.pdf").unwrap();
    let pages = pdf::pages(bytes.clone()).unwrap();
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0].0.round(), 595.0);
    #[cfg(feature = "draw")]
    {
        let png = pdf::draw(bytes.clone(), 0, 600).unwrap();
        if let Ok(to) = std::env::var("DRAWN") {
            std::fs::write(to, &png).unwrap();
        }
        assert!(png.starts_with(b"\x89PNG"));
        assert!(pdf::draw(bytes, 9, 600).is_err());
    }
}
