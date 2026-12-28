use std::path::Path;
use std::time::{Duration, SystemTime};

use image::{Rgb, RgbImage};

use super::*;

struct Desk {
    home: tempfile::TempDir,
    paths: Paths,
}

impl Desk {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let paths = Paths::at(home.path());
        Self { home, paths }
    }

    /// Un écran rayé, prêt à être lu. `shade` : son contenu.
    fn shot(&self, name: &str, size: (u32, u32), shade: u8) -> PathBuf {
        let image = RgbImage::from_fn(size.0, size.1, |x, _| Rgb([shade, (x % 7) as u8, 9]));
        let path = self.home.path().join(name);
        image.save(&path).unwrap();
        path
    }

    fn see(&self, path: &Path) -> Option<Answer> {
        self.see_as("", path, Some(CLAUDE))
    }

    fn see_as(&self, reader: &str, path: &Path, sizes: Option<Sizes>) -> Option<Answer> {
        let bytes = std::fs::read(path).unwrap();
        look(&self.paths, "r-1", &Look { reader, path, bytes: &bytes, sizes })
    }
}

fn reduced(answer: Option<Answer>) -> (u32, u32) {
    let Some(Answer::Smaller { png, size, note }) = answer else { panic!("{answer:?}") };
    let read = decode(&png).unwrap();
    assert_eq!((read.width(), read.height()), size);
    assert!(note.contains("pleine taille"), "{note}");
    size
}

fn same(answer: Option<Answer>) -> String {
    let Some(Answer::Same(text)) = answer else { panic!("{answer:?}") };
    text
}

#[test]
fn each_reading_of_a_file_gives_one_step_more() {
    let desk = Desk::new();
    let shot = desk.shot("a.png", (1280, 800), 1);
    assert_eq!(reduced(desk.see(&shot)), (768, 480));
    assert_eq!(desk.see(&shot), None, "relire donne la pleine taille");
    assert_eq!(desk.see(&shot), None);
}

#[test]
fn an_unchanged_screen_is_said_rather_than_shown() {
    let desk = Desk::new();
    let (before, after) =
        (desk.shot("avant.png", (1280, 800), 1), desk.shot("apres.png", (1280, 800), 1));
    reduced(desk.see(&before));
    let text = same(desk.see(&after));
    assert!(text.contains("avant.png"), "{text}");
    // Elle ne l'a plus sous les yeux : l'image, puis la pleine taille.
    assert_eq!(reduced(desk.see(&after)), (768, 480));
    assert_eq!(desk.see(&after), None);
    // Un seul pixel de différence, et l'écran n'est plus le même.
    let mut other = image::open(&before).unwrap().to_rgb8();
    other.put_pixel(640, 400, Rgb([255, 255, 255]));
    let changed = desk.home.path().join("change.png");
    other.save(&changed).unwrap();
    reduced(desk.see(&changed));
}

#[test]
fn the_same_file_taken_again_is_not_a_second_look() {
    let desk = Desk::new();
    let shot = desk.shot("a.png", (1280, 800), 1);
    reduced(desk.see(&shot));
    let later = SystemTime::now() + Duration::from_secs(60);
    std::fs::File::open(&shot).unwrap().set_modified(later).unwrap();
    same(desk.see(&shot));
    desk.shot("a.png", (1280, 800), 2);
    reduced(desk.see(&shot));
}

#[test]
fn another_conversation_has_seen_nothing() {
    let desk = Desk::new();
    let (one, two) = (desk.shot("a.png", (1280, 800), 1), desk.shot("b.png", (1280, 800), 1));
    reduced(desk.see(&one));
    reduced(desk.see_as("sous-agent", &two, Some(CLAUDE)));
    // Ni une conversation résumée.
    started(&desk.paths, "r-1", &json!({ "source": "resume" }));
    same(desk.see(&two));
    started(&desk.paths, "r-1", &json!({ "source": "compact" }));
    reduced(desk.see(&two));
}

#[test]
fn only_measured_shapes_are_reduced() {
    assert_eq!(CLAUDE.of((1280, 800)), Some((768, 480)));
    assert_eq!(CLAUDE.of((1170, 2532)), Some((468, 1013)));
    assert_eq!(CLAUDE.of((390, 844)), None, "déjà à la taille de l'écran");
    assert_eq!(CLAUDE.of((1280, 5000)), None, "une page entière");
    assert_eq!(CODEX.of((1280, 800)), None, "il redemande la pleine taille");
    assert_eq!(CODEX.of((1170, 2532)), Some((780, 1688)));
    assert_eq!(CODEX.of((860, 1800)), None, "le gain ne vaut pas la perte");
}

#[test]
fn only_measured_models_get_a_smaller_image() {
    for model in ["claude-opus-5-6", "claude-sonnet-5-6[1m]"] {
        assert_eq!(Sizes::for_model(model), Some(CLAUDE), "{model}");
    }
    assert_eq!(Sizes::for_model("gpt-6-astra"), Some(CODEX));
    for model in ["claude-haiku-5-5", "claude-fable-5-2", "gpt-6-sol", "gemini-3-pro", ""] {
        assert_eq!(Sizes::for_model(model), None, "{model}");
    }
}

#[test]
fn what_must_not_be_touched_is_left_alone() {
    let desk = Desk::new();
    assert_eq!(desk.see(&desk.shot("icone.png", (64, 64), 1)), None);
    let text = desk.home.path().join("faux.png");
    std::fs::write(&text, b"\x89PNG\r\n\x1a\nrien").unwrap();
    assert_eq!(desk.see(&text), None);
    // L'image que l'utilisateur a jointe.
    let folder = desk.paths.state().join("images/r-1");
    std::fs::create_dir_all(&folder).unwrap();
    let mine = folder.join("photo.png");
    std::fs::copy(desk.shot("b.png", (1280, 800), 1), &mine).unwrap();
    assert_eq!(desk.see(&mine), None);
    // Un outil qui juge mal une image réduite : seul « identique » reste.
    let (one, two) = (desk.shot("c.png", (1280, 800), 3), desk.shot("d.png", (1280, 800), 3));
    assert_eq!(desk.see_as("", &one, None), None);
    same(desk.see_as("", &two, None));
    // Réglage coupé.
    std::fs::create_dir_all(desk.paths.config()).unwrap();
    std::fs::write(desk.paths.config().join("config.json"), r#"{"light_captures":false}"#).unwrap();
    assert_eq!(desk.see(&desk.shot("e.png", (1280, 800), 4)), None);
}

#[test]
fn a_claude_code_reading_keeps_its_form() {
    let desk = Desk::new();
    let shot = desk.shot("a.png", (1280, 800), 1);
    let answer = |path: &Path, model: &str| {
        let data = STANDARD.encode(std::fs::read(path).unwrap());
        let input = json!({ "tool_name": "Read", "model": model,
            "tool_input": { "file_path": path }, "tool_response": { "type": "image", "file": { "base64": data, "type": "image/png",
                "originalSize": 9, "dimensions": { "originalWidth": 1280, "originalHeight": 800,
                    "displayWidth": 1280, "displayHeight": 800 } } } });
        after_read(&desk.paths, "r-1", &input)
    };
    let said = answer(&shot, "claude-opus-5-6").unwrap();
    let said = &said["hookSpecificOutput"];
    assert!(said["permissionDecision"].is_null(), "l'accord ne vient jamais de Merja");
    let file = &said["updatedToolOutput"]["file"];
    assert_eq!(
        (file["originalSize"].as_u64(), file["type"].as_str()),
        (Some(9), Some("image/png"))
    );
    assert_eq!(file["dimensions"]["displayWidth"], 768);
    assert_eq!(file["dimensions"]["originalWidth"], 1280);
    let twin = answer(&desk.shot("b.png", (1280, 800), 1), "claude-haiku-5-5").unwrap();
    assert_eq!(twin["hookSpecificOutput"]["updatedToolOutput"]["type"], "text");
    assert_eq!(answer(&desk.shot("c.png", (1280, 800), 2), "claude-haiku-5-5"), None);
    // Un fichier de texte passe sans être regardé.
    let text = json!({ "tool_name": "Read", "tool_response": { "type": "text" } });
    assert_eq!(after_read(&desk.paths, "r-1", &text), None);
}

#[test]
fn the_mcp_tool_reads_images_only() {
    let desk = Desk::new();
    let ask_as = |path: &Path, model: &str| {
        let turn = json!({ "thread_id": "fil", "model": model });
        let params = json!({ "name": TOOL, "arguments": { "path": path },
            "_meta": { "x-codex-turn-metadata": turn } });
        call(&desk.paths, "r-2", &params)
    };
    let ask = |path: &Path| ask_as(path, "gpt-6-astra");
    let shot = desk.shot("a.png", (1170, 2532), 1);
    let first = ask(&shot).unwrap();
    assert_eq!((first.len(), first[0]["type"].as_str()), (2, Some("image")));
    assert_eq!(ask(&shot).unwrap().len(), 1, "la pleine taille, sans phrase");
    assert_eq!(ask(&desk.shot("b.png", (1170, 2532), 1)).unwrap()[0]["type"], "text");
    let other = ask_as(&desk.shot("c.png", (1170, 2532), 2), "un-autre-modele").unwrap();
    assert_eq!(other.len(), 1, "jamais mesuré : pleine taille");
    let secret = desk.home.path().join("secret.png");
    std::fs::write(&secret, "mot de passe").unwrap();
    let refused = ask(&secret).unwrap_err();
    assert!(!refused.contains("mot de passe"));
    ask(Path::new("a.png")).unwrap_err();
    ask(desk.home.path()).unwrap_err();
}
