use super::*;
use std::fs;

// Tests run in parallel, so each one gets its own folder.
fn temp(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lair-{test}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn args(line: &str) -> impl Iterator<Item = String> + '_ {
    line.split_whitespace().map(str::to_owned)
}

#[test]
fn every_template_makes_a_project_that_passes_the_check() {
    for template in new::TEMPLATES {
        let dir = temp(&format!("template-{}", template.name));
        new::write(template, &dir, "home.test_air", "Test \"air\"").unwrap();
        let package = check::check(&dir).unwrap_or_else(|p| panic!("{}: {p:?}", template.name));
        assert_eq!(package.manifest.id, "home.test_air");
        assert!(!package.screens.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn the_basic_template_takes_the_name() {
    let dir = temp("name");
    new::write(
        new::template("basic").unwrap(),
        &dir,
        "home.a",
        "Air \"one\"",
    )
    .unwrap();
    let package = check::check(&dir).unwrap();
    assert_eq!(package.manifest.name.en, "Air \"one\"");
    assert_eq!(package.screens[0].title.ru, "Air \"one\"");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_rooms_template_has_every_file_of_the_example() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../packages/rooms");
    let mut found = Vec::new();
    let mut dirs = vec![root.clone()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                found.push(
                    path.strip_prefix(&root)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    found.sort();
    let dir = temp("rooms-files");
    new::write(new::template("rooms").unwrap(), &dir, "home.rooms", "").unwrap();
    for file in &found {
        let written = fs::read(dir.join(file)).unwrap();
        assert_eq!(written, fs::read(root.join(file)).unwrap(), "{file}");
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_project_never_overwrites_files() {
    let dir = temp("occupied");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("notes.txt"), "mine").unwrap();
    let error = new::write(new::template("basic").unwrap(), &dir, "home.a", "A").unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
    assert!(!dir.join("manifest.json").exists());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_default_id_comes_from_the_folder() {
    assert_eq!(new::default_id(Path::new("/tmp/My-Air 2")), "home.my_air_2");
    assert_eq!(new::default_id(Path::new("42")), "home.addon_42");
    assert_eq!(new::default_id(Path::new("кухня")), "home.addon______");
}

#[test]
fn check_answers_like_the_web_panel() {
    let dir = temp("report");
    new::write(new::template("basic").unwrap(), &dir, "home.a", "A").unwrap();
    let report = check::report(&check::check(&dir));
    assert_eq!(report["ok"], true);
    assert_eq!(report["version"], "0.1.0");
    assert_eq!(report["quick"], 1);
    fs::write(dir.join("settings.json"), "{").unwrap();
    let report = check::report(&check::check(&dir));
    assert_eq!(report["ok"], false);
    assert_eq!(report["errors"][0]["code"], "bad_json");
    assert_eq!(report["errors"][0]["file"], "settings.json");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn commands_report_their_result_in_the_exit_code() {
    let dir = temp("commands");
    let path = dir.display();
    assert_eq!(
        run(args(&format!("new {path} --template rooms"))),
        Ok(ExitCode::SUCCESS)
    );
    assert_eq!(
        run(args(&format!("check {path} --json"))),
        Ok(ExitCode::SUCCESS)
    );
    fs::write(dir.join("manifest.json"), "{}").unwrap();
    assert_eq!(run(args(&format!("check {path}"))), Ok(ExitCode::FAILURE));
    // A second new into the same folder leaves it alone.
    assert!(run(args(&format!("new {path}"))).is_err());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn bad_arguments_are_refused() {
    for (line, error) in [
        ("deploy", "unknown command deploy"),
        ("new", "lair new needs a folder"),
        ("new x --template nope", "no template nope"),
        ("new x --id", "--id needs a value"),
        ("check --fast", "unknown option --fast"),
        ("check a b", "unexpected argument b"),
    ] {
        assert_eq!(run(args(line)).err().as_deref(), Some(error), "{line}");
    }
}

#[test]
fn the_preview_serves_only_the_add_on() {
    let dir = temp("serve");
    new::write(new::template("basic").unwrap(), &dir, "home.a", "A").unwrap();
    fs::write(dir.join(".secret"), "no").unwrap();
    let listed = dev::respond(&dir, "/files");
    let paths: Vec<String> = serde_json::from_slice(&listed.body).unwrap();
    assert_eq!(
        paths,
        [
            "assets/icon.svg",
            "manifest.json",
            "screens/main.json",
            "settings.json"
        ]
    );
    let file = dev::respond(&dir, "/file/screens%2Fmain.json");
    assert_eq!(file.status, 200);
    assert_eq!(file.body, fs::read(dir.join("screens/main.json")).unwrap());
    for path in [
        "/file/.secret",
        "/file/../Cargo.toml",
        "/file/%2e%2e/x",
        "/file/",
        "/nope",
    ] {
        assert_eq!(dev::respond(&dir, path).status, 404, "{path}");
    }
    assert_eq!(dev::respond(&dir, "/").status, 200);
    assert_eq!(dev::respond(&dir, "/font/body.ttf").status, 200);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_version_changes_with_the_files() {
    let dir = temp("version");
    new::write(new::template("basic").unwrap(), &dir, "home.a", "A").unwrap();
    let before = dev::respond(&dir, "/version").body;
    assert_eq!(dev::respond(&dir, "/version?t=1").body, before);
    fs::write(dir.join("notes.txt"), "new").unwrap();
    assert_ne!(dev::respond(&dir, "/version").body, before);
    fs::remove_dir_all(&dir).unwrap();
}
