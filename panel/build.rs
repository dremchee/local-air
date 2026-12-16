// Keep authored HTML and CSS together, but serve only the page and its external stylesheet.
use std::{env, fs, path::PathBuf};

fn main() -> std::io::Result<()> {
    let web = PathBuf::from("src/web");
    for path in ["index.html", "style.css", "components"] {
        println!("cargo:rerun-if-changed=src/web/{path}");
    }

    let mut files = fs::read_dir(web.join("components"))?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?;
    files.sort();
    let mut templates = String::new();
    let mut css = fs::read_to_string(web.join("style.css"))?;
    for folder in files.iter().filter(|p| p.is_dir()) {
        let name = folder.file_name().unwrap().to_str().unwrap();
        let path = folder.join(format!("{name}.html"));
        assert!(
            name.bytes().all(|c| c.is_ascii_lowercase() || c == b'-'),
            "invalid component name: {name}"
        );
        let source =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let (html, style) = match source.split_once("<style>") {
            Some((html, css)) => (html, Some(css)),
            None => (&source[..], None),
        };
        let body = html
            .trim()
            .strip_prefix("<template>")
            .and_then(|s| s.strip_suffix("</template>"))
            .unwrap_or_else(|| {
                panic!("{name}.html must contain a <template> followed by optional <style>")
            });
        templates.push_str(&format!("<template id=\"cgs-{name}\">{body}</template>\n"));
        if let Some(style) = style {
            let rules = style
                .trim()
                .strip_suffix("</style>")
                .unwrap_or_else(|| panic!("missing </style> in {name}.html"));
            assert!(
                !rules.contains("</style>"),
                "only one <style> per component: {name}"
            );
            // Stop before any child component. Shared theme rules still cascade normally.
            css.push_str(&format!(
                "\n@scope (cgs-{name}) to ([data-cgs]) {{\n{rules}\n}}\n"
            ));
        }
    }

    let index = fs::read_to_string(web.join("index.html"))?;
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(
        out.join("index.html"),
        index.replace("<!-- components -->", &templates),
    )?;
    fs::write(out.join("style.css"), css)
}
