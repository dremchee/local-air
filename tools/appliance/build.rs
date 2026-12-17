use std::fmt::Write as _;
use std::path::Path;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(usb_images)");
    for key in ["CGS1_STATION", "CGS1_DISPLAY"] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    match (
        std::env::var_os("CGS1_STATION"),
        std::env::var_os("CGS1_DISPLAY"),
    ) {
        (Some(_), Some(_)) => println!("cargo:rustc-cfg=usb_images"),
        (None, None) => {}
        _ => panic!("set both CGS1_STATION and CGS1_DISPLAY, or neither"),
    }
    pins();
}

/// Turn pins.txt into the constants that releases.rs includes.
fn pins() {
    println!("cargo:rerun-if-changed=pins.txt");
    let text = std::fs::read_to_string("pins.txt").expect("read pins.txt");
    let (mut current, mut previous, mut archived) = (Vec::new(), Vec::new(), Vec::new());
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line_no = number + 1;
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [role, manifest, launcher] = fields[..] else {
            fail(line_no, "expected: role manifest launcher");
        };
        for digest in [manifest, launcher] {
            if digest.len() != 64
                || !digest
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            {
                fail(line_no, "a digest must be 64 lowercase hex characters");
            }
        }
        let pin = format!("Pin {{ manifest: {manifest:?}, launcher: {launcher:?} }}");
        match role {
            "current" => current.push(pin),
            "previous" => previous.push(pin),
            "archived" => archived.push(pin),
            _ => fail(line_no, "role must be current, previous or archived"),
        }
    }
    assert!(
        current.len() == 1,
        "pins.txt needs exactly one current line"
    );
    assert!(
        previous.len() == 1,
        "pins.txt needs exactly one previous line"
    );

    let mut out = String::new();
    writeln!(out, "const CURRENT_PIN: Pin = {};", current[0]).unwrap();
    writeln!(out, "const PREVIOUS_PIN: Pin = {};", previous[0]).unwrap();
    out.push_str("pub(super) const ARCHIVED_BASES: &[Base] = &[\n");
    for pin in &archived {
        writeln!(out, "    archived({pin}),").unwrap();
    }
    out.push_str("    PREVIOUS,\n];\n");
    let dir = std::env::var_os("OUT_DIR").expect("OUT_DIR");
    std::fs::write(Path::new(&dir).join("pins.rs"), out).expect("write pins.rs");
}

fn fail(line: usize, why: &str) -> ! {
    panic!("pins.txt:{line}: {why}")
}
