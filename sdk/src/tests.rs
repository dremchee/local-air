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
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/rooms");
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
    assert!(matches!(
        run(args(&format!("new {path}"))),
        Err(Failure::Error(_))
    ));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_simulator_is_found_in_the_sdk_folder_or_chosen() {
    let sdk = temp("simulator");
    let lair = sdk.join("bin/lair");
    assert!(dev::simulator(None, &lair).is_err());
    let program = sdk.join("Local Air Simulator.app/Contents/MacOS/local-air-preview");
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    fs::write(&program, "").unwrap();
    assert_eq!(dev::simulator(None, &lair), Ok(program));
    let other = sdk.join("other");
    assert!(dev::simulator(Some(other.clone().into()), &lair).is_err());
    fs::write(&other, "").unwrap();
    assert_eq!(dev::simulator(Some(other.clone().into()), &lair), Ok(other));
    fs::remove_dir_all(&sdk).unwrap();
}

#[cfg(unix)]
#[test]
fn dev_hands_the_project_folder_to_the_simulator() {
    use std::os::unix::fs::PermissionsExt;
    let root = temp("dev");
    let dir = root.join("my air");
    fs::create_dir_all(&dir).unwrap();
    let simulator = root.join("simulator");
    fs::write(
        &simulator,
        "#!/bin/sh\n[ \"$1\" = --addon ] && [ -d \"$2\" ] && touch \"$2/opened\"\n",
    )
    .unwrap();
    fs::set_permissions(&simulator, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(dev::run(&simulator, &dir), Ok(true));
    assert!(dir.join("opened").exists());
    assert!(dev::run(&simulator, &root.join("missing")).is_err());
    fs::remove_dir_all(&root).unwrap();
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
        ("dev a b", "unexpected argument b"),
    ] {
        assert_eq!(
            run(args(line)).err(),
            Some(Failure::Usage(error.into())),
            "{line}"
        );
    }
}

#[test]
fn install_sends_only_the_visible_files() {
    let dir = temp("upload");
    new::write(new::template("basic").unwrap(), &dir, "home.a", "A").unwrap();
    fs::write(dir.join(".secret"), "no").unwrap();
    fs::create_dir_all(dir.join(".git")).unwrap();
    fs::write(dir.join(".git/config"), "no").unwrap();
    assert_eq!(
        files::files(&dir),
        [
            "assets/icon.svg",
            "manifest.json",
            "screens/main.json",
            "settings.json"
        ]
    );
    fs::write(dir.join("assets/photo.png"), [0xff, 0xd8, 0x00]).unwrap();
    assert!(device::upload(&dir).unwrap_err().contains("not text"));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn addresses_follow_the_host_header_of_the_panel() {
    let device = device::Device::parse("http://192.168.1.20/").unwrap();
    assert_eq!(device.host, "192.168.1.20");
    assert_eq!(device.addr.port(), 80);
    assert_eq!(
        device::Device::parse("127.0.0.1:18080").unwrap().host,
        "127.0.0.1:18080"
    );
    assert!(device::Device::parse("8.8.8.8").is_err());
    assert!(device::Device::parse("cgs1.local").is_err());
}

/// A stand-in for the web panel that refuses what the panel refuses: a
/// wrong Host or Origin, a wrong content type or a missing session.
fn panel() -> (String, std::thread::JoinHandle<Vec<(String, String)>>) {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let host = listener.local_addr().unwrap().to_string();
    let expected = host.clone();
    let worker = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut headers = std::collections::HashMap::new();
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                let Some((name, value)) = header.trim_end().split_once(": ") else {
                    break;
                };
                headers.insert(name.to_ascii_lowercase(), value.to_owned());
            }
            let len = headers
                .get("content-length")
                .map_or(0, |l| l.parse().unwrap());
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            let route = line.split_whitespace().nth(1).unwrap().to_owned();
            let kind = if route == "/api/addons/install" {
                "application/octet-stream"
            } else {
                "application/json"
            };
            let signed = headers.get("cookie").map(String::as_str) == Some("cgs1=abc");
            let fair = headers["host"] == expected
                && headers.get("origin") == Some(&format!("http://{expected}"))
                && headers.get("content-type").map(String::as_str) == Some(kind);
            let (status, cookie, reply) = match route.as_str() {
                _ if !fair => (400, "", "{}".to_owned()),
                "/api/login" if body == br#"{"password":"pw","username":"root"}"# => (
                    200,
                    "Set-Cookie: cgs1=abc; HttpOnly; SameSite=Strict; Path=/\r\n",
                    r#"{"initial":false}"#.to_owned(),
                ),
                "/api/login" => (401, "", "{}".to_owned()),
                _ if !signed => (401, "", "{}".to_owned()),
                "/api/addons" => (
                    200,
                    "",
                    r#"{"installed":[{"name":"home.a","id":"home.a","version":"0.1.0","title":"A"}],"failed":[]}"#.to_owned(),
                ),
                "/api/addons/install" => (200, "", r#"{"ok":true}"#.to_owned()),
                "/api/addons/remove" => (200, "", r#"{"ok":true}"#.to_owned()),
                "/api/logout" => (200, "", "{}".to_owned()),
                _ => (404, "", "{}".to_owned()),
            };
            write!(
                stream,
                "HTTP/1.1 {status} X\r\n{cookie}Content-Length: {}\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
            seen.push((route.clone(), String::from_utf8(body).unwrap()));
            if route == "/api/logout" {
                break;
            }
        }
        seen
    });
    (host, worker)
}

#[test]
fn lair_signs_in_installs_lists_and_removes_over_the_web_panel() {
    let home = temp("home");
    let dir = temp("install");
    new::write(new::template("basic").unwrap(), &dir, "home.a", "A").unwrap();
    // The only test that touches these variables.
    std::env::set_var("LAIR_HOME", &home);
    std::env::remove_var("LAIR_HOST");
    let (host, worker) = panel();

    std::env::set_var("LAIR_PASSWORD", "wrong");
    assert!(matches!(
        run(args(&format!("login {host}"))),
        Err(Failure::Error(e)) if e.contains("password")
    ));
    assert!(matches!(
        run(args("list")),
        Err(Failure::Error(e)) if e.contains("lair login")
    ));
    std::env::set_var("LAIR_PASSWORD", "pw");
    assert_eq!(run(args(&format!("login {host}"))), Ok(ExitCode::SUCCESS));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(home.join("session.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    assert_eq!(device::signed_in().as_deref(), Ok(host.as_str()));
    assert_eq!(run(args("list")), Ok(ExitCode::SUCCESS));
    let list = device::list(None).unwrap();
    assert_eq!(device::list_text(&list), "home.a  home.a 0.1.0  A\n");
    assert_eq!(
        run(args(&format!("install {}", dir.display()))),
        Ok(ExitCode::SUCCESS)
    );
    // An archive sends the same files as its folder.
    let archive = home.join("a.lair");
    pack::write(&archive, &pack::pack(&dir).unwrap().bytes).unwrap();
    assert_eq!(
        run(args(&format!("install {}", archive.display()))),
        Ok(ExitCode::SUCCESS)
    );
    assert_eq!(run(args("remove home.a")), Ok(ExitCode::SUCCESS));
    // A broken add-on never reaches the panel.
    fs::write(dir.join("settings.json"), "{").unwrap();
    assert_eq!(
        run(args(&format!("install {}", dir.display()))),
        Ok(ExitCode::FAILURE)
    );
    assert_eq!(run(args("logout")), Ok(ExitCode::SUCCESS));
    assert!(!home.join("session.json").exists());
    assert!(device::signed_in().unwrap_err().contains("lair login"));

    let seen = worker.join().unwrap();
    let routes: Vec<_> = seen.iter().map(|(route, _)| route.as_str()).collect();
    assert_eq!(
        routes,
        [
            "/api/login",
            "/api/login",
            "/api/addons",
            "/api/addons",
            "/api/addons/install",
            "/api/addons/install",
            "/api/addons/remove",
            "/api/logout"
        ]
    );
    let upload: serde_json::Value = serde_json::from_str(&seen[4].1).unwrap();
    let files: Vec<_> = upload["files"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(
        files,
        [
            "assets/icon.svg",
            "manifest.json",
            "screens/main.json",
            "settings.json"
        ]
    );
    assert_eq!(
        upload["files"]["manifest.json"].as_str().unwrap(),
        fs::read_to_string(dir.join("manifest.json")).unwrap()
    );
    assert_eq!(seen[5].1, seen[4].1);
    assert_eq!(seen[6].1, r#"{"name":"home.a"}"#);
    fs::remove_dir_all(&dir).unwrap();
    fs::remove_dir_all(&home).unwrap();
}

#[test]
fn new_writes_next_to_hidden_files_only() {
    let dir = temp("hidden");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(".DS_Store"), "finder").unwrap();
    let basic = new::template("basic").unwrap();
    new::write(basic, &dir, "home.a", "A").unwrap();
    assert!(new::write(basic, &dir, "home.a", "A").is_err());
    fs::remove_dir_all(&dir).unwrap();
}

/// A project of `template` with files that do not belong in its archive.
fn project(test: &str, template: &str) -> PathBuf {
    let dir = temp(test);
    new::write(new::template(template).unwrap(), &dir, "home.a", "A").unwrap();
    fs::write(dir.join("notes.md"), "mine").unwrap();
    fs::write(dir.join(".env"), "secret").unwrap();
    dir
}

#[test]
fn every_template_packs_into_an_archive_that_passes_the_check() {
    for template in new::TEMPLATES {
        let dir = project(&format!("pack-{}", template.name), template.name);
        let packed = pack::pack(&dir).unwrap();
        assert_eq!(packed.left_out, ["notes.md"], "{}", template.name);
        let unpacked = pack::Unpacked::new(&packed.bytes).unwrap();
        let folder = unpacked.0.clone();
        assert_eq!(files::files(&folder), packed.files);
        for file in &packed.files {
            assert_eq!(
                fs::read(folder.join(file)).unwrap(),
                fs::read(dir.join(file)).unwrap()
            );
        }
        // The same files give the same bytes, whenever they were written.
        let manifest = fs::read(dir.join("manifest.json")).unwrap();
        fs::write(dir.join("manifest.json"), manifest).unwrap();
        assert_eq!(pack::pack(&dir).unwrap().bytes, packed.bytes);
        drop(unpacked);
        assert!(!folder.exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn an_archive_takes_the_place_of_a_folder() {
    let dir = project("archive", "rooms");
    let out = dir.join("rooms.lair");
    let (from, to) = (dir.display(), out.display());
    let pack = format!("pack {from} --output {to}");
    assert_eq!(run(args(&pack)), Ok(ExitCode::SUCCESS));
    assert_eq!(run(args(&format!("check {to}"))), Ok(ExitCode::SUCCESS));
    // An archive inside the project is not one of its files.
    assert!(!files::files(&dir).contains(&"rooms.lair".to_owned()));
    assert_eq!(run(args(&pack)), Ok(ExitCode::SUCCESS));
    // A project with problems leaves the earlier archive alone.
    let before = fs::read(&out).unwrap();
    fs::write(dir.join("settings.json"), "{").unwrap();
    assert_eq!(run(args(&pack)), Ok(ExitCode::FAILURE));
    assert_eq!(fs::read(&out).unwrap(), before);
    assert!(matches!(
        run(args(&format!("pack {from} --output {from}/manifest.json"))),
        Err(Failure::Usage(_))
    ));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_strange_archive_is_refused() {
    use std::io::Write;
    let archive = |name: &str, data: &[u8]| {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(name, options).unwrap();
        zip.write_all(data).unwrap();
        zip.finish().unwrap().into_inner()
    };
    let refused = |bytes: &[u8]| pack::Unpacked::new(bytes).unwrap_err();
    assert!(refused(b"LAIRPKG1....").contains("firmware"));
    assert!(refused(b"hello").contains("not an add-on"));
    for name in [
        "../out.json",
        "/etc/out.json",
        ".hidden",
        "a/../../out",
        "a\\b",
    ] {
        assert!(
            refused(&archive(name, b"x")).contains("unexpected"),
            "{name}"
        );
    }
    // Two megabytes of zeros are a few kilobytes in the archive.
    let bomb = archive("a.json", &vec![0; 2 << 20]);
    assert!(refused(&bomb).contains("1 MiB"));
    let mut damaged = pack::pack(&project("damaged", "basic")).unwrap().bytes;
    damaged[60] ^= 0xff;
    assert!(pack::Unpacked::new(&damaged).is_err());
    fs::remove_dir_all(temp("damaged")).ok();
}
