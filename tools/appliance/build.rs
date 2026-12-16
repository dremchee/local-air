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
}
