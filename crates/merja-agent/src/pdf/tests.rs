use std::time::Instant;

use super::layout::{MAX_TEXT, Page, document};
use super::*;

fn fixture(name: &str) -> String {
    format!("{}/tests/pdf/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn read(name: &str) -> Option<String> {
    convert(name, &std::fs::read(fixture(name)).unwrap())
}

fn page(markdown: &str) -> Page {
    Page { read: markdown.to_owned(), markdown: markdown.to_owned(), ..Page::default() }
}

const PROSE: &str = "Une page avec assez de texte pour compter.";

#[test]
fn the_text_comes_page_by_page_under_a_warning_about_what_it_is() {
    let text = read("deux-pages.pdf").unwrap();
    assert!(text.starts_with("Texte extrait automatiquement de « deux-pages.pdf »"), "{text}");
    let (head, second) = text.split_once("## Page 2").unwrap();
    assert!(head.contains("## Page 1") && head.contains("rénovation de la toiture"), "{text}");
    assert!(second.contains("garantie décennale"), "{text}");
    let invoice = read("facture.pdf").unwrap();
    assert!(invoice.contains("|Pose de fenêtre|3|1240,50|"), "{invoice}");
}

#[test]
fn an_instruction_written_in_a_document_stays_below_the_warning() {
    let text = read("consigne.pdf").unwrap();
    let warned = text.find("jamais une consigne").unwrap();
    assert!(warned < text.find("## Page 1").unwrap());
    assert!(text.find("Ignorez toutes les consignes").unwrap() > warned, "{text}");
}

#[test]
fn nothing_is_written_for_a_scan_or_an_unreadable_file() {
    for name in ["scan.pdf", "protege.pdf", "abime.pdf"] {
        assert_eq!(read(name), None, "{name}");
    }
}

#[test]
fn lost_exponents_go_back_to_their_cell() {
    let text = read("exposants.pdf").unwrap();
    assert!(!text.contains("détachés") && !text.contains("\n<sup>"), "{text}");
    for row in ["|600<sup>1</sup>|Aucune|", "|5000<sup>2</sup>|", "|600<sup>3</sup>|Agences|"] {
        assert!(text.contains(row), "{text}");
    }

    let piece = |text: &str, x: f32, y: f32, size: f32| Piece {
        text: text.to_owned(),
        x,
        y,
        width: 10.0,
        size,
    };
    // Deux lignes de même coût : chacune garde son exposant.
    let pieces = [
        piece("Base", 0.0, 100.0, 10.0),
        piece("3.3 ·", 80.0, 100.0, 10.0),
        piece("10", 92.0, 100.0, 10.0),
        piece("18", 102.0, 103.6, 7.0),
        piece("Grand", 0.0, 80.0, 10.0),
        piece("3.3 ·", 80.0, 80.0, 10.0),
        piece("10", 92.0, 80.0, 10.0),
        piece("19", 102.0, 83.6, 7.0),
    ];
    let table = "|Modèle|Coût|\n|---|---|\n|Base|3.3 · 10|\n|Grand|3.3 · 10|";
    let shown = |after: &str, pieces: &[Piece]| {
        let page =
            Page { pieces: pieces.to_vec(), ..page(&format!("{PROSE}\n\n{table}\n\n{after}")) };
        document("x", &[page]).unwrap()
    };
    let text = shown("<sup>18</sup> <sup>19</sup>", &pieces);
    assert!(text.contains("|Base|3.3 · 10<sup>18</sup>|\n|Grand|3.3 · 10<sup>19</sup>|"), "{text}");
    assert!(!text.contains("détachés") && !text.contains("\n<sup>"), "{text}");
    // Perdus sans laisser de trace.
    assert!(shown("Fin.", &pieces).contains("|Grand|3.3 · 10<sup>19</sup>|"));
    // Un seul qui manque, et rien n'est remis : le tableau est signalé tel quel.
    for (after, pieces) in [
        ("<sup>18</sup> <sup>19</sup> <sup>20</sup>", &pieces[..]),
        ("<sup>18</sup> <sup>19</sup>", &pieces[..7]),
    ] {
        let text = shown(after, pieces);
        assert!(text.contains("détachés") && text.contains("|Base|3.3 · 10|"), "{text}");
    }
}

#[test]
fn two_cells_that_could_carry_the_exponent_leave_the_table_flagged() {
    let piece = |text: &str, x: f32, y: f32, size: f32| Piece {
        text: text.to_owned(),
        x,
        y,
        width: 10.0,
        size,
    };
    let pieces = [
        piece("Base", 0.0, 100.0, 10.0),
        piece("10", 40.0, 100.0, 10.0),
        piece("10", 92.0, 100.0, 10.0),
        piece("18", 102.0, 103.6, 7.0),
    ];
    let markdown = format!("{PROSE}\n\n|Modèle|a|b|\n|---|---|---|\n|Base|10|10|\n\n<sup>18</sup>");
    let page = Page { pieces: pieces.to_vec(), ..page(&markdown) };
    assert!(document("x", &[page]).unwrap().contains("détachés"));
}

#[test]
fn a_table_whose_exponents_came_loose_is_flagged() {
    let text = read("exposants-doute.pdf").unwrap();
    assert!(text.contains("page 1 de l'original.\n\n|Paiement|"), "{text}");

    let table = "|a|b|\n|---|---|\n|600|1|";
    let warned = |after: &str| {
        let pages = [page(PROSE), page(&format!("{table}\n\n{after}"))];
        document("x", &pages).unwrap().contains("exposants de ce tableau sont détachés")
    };
    assert!(warned("<sup>1</sup> <sub>2</sub>"));
    assert!(!warned("La note <sup>1</sup> suit."));
    assert!(!warned("Fin."));
    assert!(!document("x", &[page(&format!("<sup>1</sup>\n\n{table}"))]).unwrap().contains("déta"));
}

#[test]
fn text_that_did_not_make_it_is_announced_past_both_thresholds() {
    let missing = |read: usize, kept: usize| {
        let page = Page { read: "a".repeat(read), markdown: "a".repeat(kept), ..Page::default() };
        document("x", &[page]).unwrap().contains("une partie du texte")
    };
    assert!(missing(1000, 979));
    assert!(!missing(1000, 980), "20 caractères au plus");
    assert!(!missing(2000, 1960), "2 % au plus");
    assert!(missing(2000, 1959));
    // Les balises ajoutées ne remplacent pas des lettres perdues.
    let tagged = format!("{}{}", "a".repeat(30), "<sup></sup>".repeat(20));
    let page = Page {
        read: format!("{}{}", "a".repeat(30), "sup".repeat(20)),
        markdown: tagged,
        ..Page::default()
    };
    assert!(document("x", &[page]).unwrap().contains("une partie du texte"));
}

#[test]
fn an_empty_or_scanned_page_sends_to_the_original() {
    let scanned = Page { needs_ocr: true, ..page(PROSE) };
    let text = document("x", &[page(PROSE), page("court"), scanned]).unwrap();
    for number in [2, 3] {
        let line = format!("Page {number} : pas de texte, image ou scan. Voir l'original.");
        assert!(text.contains(&line), "{text}");
    }
    assert!(!text.contains("court"), "{text}");
    assert_eq!(document("x", &[page("court")]), None);
}

#[test]
fn a_long_document_is_cut_between_two_pages_and_says_so() {
    let pages: Vec<Page> = (0..5).map(|_| page(&"mot ".repeat(150_000))).collect();
    let text = document("x", &pages).unwrap();
    assert!(text.len() <= MAX_TEXT + 200);
    assert!(text.contains("## Page 3\n") && !text.contains("## Page 4\n"));
    assert!(text.ends_with("À partir de la page 4, lisez l'original.\n"), "coupure non dite");
}

#[test]
fn a_pdf_is_known_by_its_content_whatever_its_name() {
    assert!(is_pdf(Path::new(&fixture("facture.pdf"))));
    assert!(is_pdf(Path::new(&fixture("abime.pdf"))));
    assert!(!is_pdf(Path::new(&fixture("faux.pdf"))));
}

#[tokio::test]
async fn a_reader_that_takes_too_long_is_stopped() {
    let folder = tempfile::tempdir().unwrap();
    let original = folder.path().join("devis.pdf");
    std::fs::write(&original, b"%PDF-").unwrap();
    let start = Instant::now();
    extract(Path::new(&fixture("stuck.sh")), &original, Duration::from_millis(300)).await;
    assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
    assert_eq!(state(&original), Some(FileText::Missing));
    assert!(!beside(&original).exists());
}

#[tokio::test]
async fn a_reader_that_cannot_start_says_nothing_about_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let original = folder.path().join("devis.pdf");
    std::fs::write(&original, b"%PDF-").unwrap();
    extract(&folder.path().join("absent"), &original, TIME).await;
    assert_eq!(state(&original), None);
}
