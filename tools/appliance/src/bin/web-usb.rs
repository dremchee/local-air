#![forbid(unsafe_code)]
fn main() -> anyhow::Result<()> {
    let dir = std::env::args_os()
        .nth(1)
        .expect("expected output directory");
    cgs1_appliance::usb::prepare_web(std::path::Path::new(&dir))
}
