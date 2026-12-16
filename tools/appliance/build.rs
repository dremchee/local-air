fn main() {
    println!("cargo:rustc-check-cfg=cfg(usb_images)");
    for key in ["CGS1_STATION", "CGS1_DISPLAY"] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    if std::env::var_os("CGS1_STATION").is_some() || std::env::var_os("CGS1_DISPLAY").is_some() {
        println!("cargo:rustc-cfg=usb_images");
    }
}
