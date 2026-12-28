use super::*;

fn log() -> Log {
    let file = tempfile::tempfile().unwrap();
    Log { file, path: "/journal/x.log".into(), written: 0, cut: false }
}

#[test]
fn a_short_output_is_given_as_it_is_without_colours() {
    let mut digest = Digest::default();
    digest.push(b"\x1b[32mvert\x1b[0m\nsans fin de ligne \x1b]0;titre\x07ok");
    assert_eq!(digest.render(3, 1, &log()), "vert\nsans fin de ligne ok");
}

#[test]
fn a_long_output_is_summed_up_under_the_limit() {
    let mut digest = Digest::default();
    for number in 0..3_000 {
        digest.push(format!("ligne {number} {}\n", "x".repeat(300)).as_bytes());
        if number % 20 == 0 {
            digest.push(format!("\x1b[31merror\x1b[0m numéro {number}\n").as_bytes());
        }
    }
    digest.push(b"10%\r100% fini");
    let shown = digest.render(2, 7, &log());
    assert!(shown.chars().count() <= 4_000, "{}", shown.chars().count());
    assert!(shown.starts_with("[merja] code 2, 7 s, 3151 lignes\nErreurs :\nerror numéro 0\n"));
    assert!(shown.contains("Fin :\n") && shown.contains("ligne 2999"), "{shown}");
    assert!(shown.ends_with("100% fini\nJournal : /journal/x.log\n"), "{shown}");
    assert!(!shown.contains('\x1b') && !shown.contains("10%\r"));
}

#[test]
fn a_whole_command_in_quotes_goes_through_a_shell() {
    let words = |words: &[&str]| words.iter().map(OsString::from).collect::<Vec<_>>();
    assert_eq!(quoted(&words(&["npm test"])).unwrap().to_vec(), words(&["sh", "-c", "npm test"]));
    for kept in [&["npm", "run test"][..], &["make"], &["make "], &[]] {
        assert_eq!(quoted(&words(kept)), None, "{kept:?}");
    }
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("mes essais");
    std::fs::write(&program, "").unwrap();
    assert_eq!(quoted(&[program.into_os_string()]), None, "un programme au nom espacé");
}
