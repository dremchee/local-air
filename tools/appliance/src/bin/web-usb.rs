#![forbid(unsafe_code)]
fn main() -> anyhow::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let dir = args.next().expect("usage: web-usb OUT [release.pub]");
    let key = args.next().map(std::fs::read).transpose()?;
    anyhow::ensure!(args.next().is_none(), "usage: web-usb OUT [release.pub]");
    cgs1_appliance::usb::prepare_web(std::path::Path::new(&dir), key.as_deref())
}
