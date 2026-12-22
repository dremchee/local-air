use device_paths::{check_layout, render, PATHS};
use std::{env, fs};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [cmd] if cmd == "show" => {
            for (k, v) in &PATHS[..5] {
                println!("{} = {v}", k.to_ascii_lowercase());
            }
        }
        [cmd, path] if cmd == "render" => print!("{}", render(&fs::read_to_string(path)?)),
        [cmd, path] if cmd == "check" => check_layout(&fs::read(path)?)?,
        [key] => println!(
            "{}",
            PATHS
                .iter()
                .find(|(k, _)| k == key)
                .ok_or("unknown path")?
                .1
        ),
        _ => return Err("usage: paths show | KEY | render TEMPLATE | check BINARY".into()),
    }
    Ok(())
}
