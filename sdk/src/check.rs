//! `lair check`: the same schema check the panel runs before it installs
//! an add-on. An add-on with Lua code also runs once with sample readings.
use air_package::{Package, Problem};
use serde_json::{json, Value};
use std::path::Path;

pub fn check(dir: &Path) -> Result<Package, Vec<Problem>> {
    if air_lua::runs(dir) {
        air_lua::check(dir)
    } else {
        Package::load(dir)
    }
}

/// The result as JSON, in the shape the web panel answers with.
pub fn report(result: &Result<Package, Vec<Problem>>) -> Value {
    match result {
        Ok(package) => json!({
            "ok": true,
            "id": package.manifest.id,
            "version": package.manifest.version.to_string(),
            "screens": package.screens.len(),
            "settings": package.settings.items.len(),
            "quick": package.manifest.quick.len(),
        }),
        Err(problems) => {
            let errors: Vec<_> = problems
                .iter()
                .map(|p| json!({"code": p.code, "file": p.file, "path": p.path, "message": p.message}))
                .collect();
            json!({"ok": false, "errors": errors})
        }
    }
}

/// The result as lines for a person.
pub fn text(result: &Result<Package, Vec<Problem>>) -> String {
    match result {
        Ok(package) => {
            let manifest = &package.manifest;
            format!(
                "{} {} is ready: {}, {}, {}.\n\
                 The panel also checks that its fonts draw every text and \
                 that every icon draws when it installs the add-on.\n",
                manifest.id,
                manifest.version,
                count(package.screens.len(), "screen"),
                count(package.settings.items.len(), "setting"),
                count(manifest.quick.len(), "quick panel tile"),
            )
        }
        Err(problems) => problems.iter().map(|p| format!("{p}\n")).collect(),
    }
}

fn count(n: usize, what: &str) -> String {
    if n == 1 {
        format!("1 {what}")
    } else {
        format!("{n} {what}s")
    }
}
