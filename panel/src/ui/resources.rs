//! Fonts, icons and the initial state of the LCD interface.
use super::*;

impl Egui {
    pub(super) fn with_resources(
        [body, digits]: [FontData; 2],
        #[cfg(feature = "device-assets")] assets: device_assets::Icons,
    ) -> Result<Self> {
        #[cfg(feature = "device-assets")]
        macro_rules! png_bytes {
            ($name:literal) => {
                assets
                    .get(concat!($name, ".png"))
                    .ok_or(concat!("missing icon ", $name))?
                    .as_slice()
            };
        }
        // Builds without the stock firmware draw open stand-ins of its PNGs.
        #[cfg(not(feature = "device-assets"))]
        macro_rules! png_bytes {
            ($name:literal) => {
                open_png(include_bytes!(concat!(
                    "../../assets/savers/",
                    $name,
                    ".svg"
                )))?
                .as_slice()
            };
        }
        let ctx = Context::default();
        let mut fonts = FontDefinitions::empty();
        for (name, family, data) in [
            ("body", FontFamily::Proportional, body),
            ("din", din(), digits),
        ] {
            fonts.font_data.insert(name.into(), data.into());
            fonts.families.insert(family, vec![name.into()]);
        }
        fonts
            .families
            .insert(FontFamily::Monospace, vec!["body".into()]);
        // Use the firmware font in place, never bundle it in the executable.
        #[cfg(target_os = "linux")]
        let han = "/usr/lib/fonts/SourceHanSansCN-Regular.otf";
        #[cfg(not(target_os = "linux"))]
        let han = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/private/SourceHanSansCN-Regular.otf"
        );
        let mut nav = App::co2();
        if let Ok(data) = std::fs::read(han) {
            fonts
                .font_data
                .insert("han".into(), FontData::from_owned(data).into());
            fonts
                .families
                .get_mut(&FontFamily::Proportional)
                .unwrap()
                .push("han".into());
            nav.editors.cjk = true;
        }
        ctx.set_fonts(fonts);
        let mut icons = icons::Icons::new(&ctx);
        macro_rules! load_icons {
            ($($name:literal),+) => {$(
                icons.add_png($name, png_bytes!($name))?;
            )+}
        }
        load_icons!(
            "background_table",
            "background_content",
            "clock_dial",
            "small_axis",
            "small_background_content",
            "minus",
            "date_background",
            "lattice"
        );
        let engine = EguiSoftwareRender::new(ColorFieldOrder::Bgra).with_caching(false);
        Ok(Self {
            gpu: None,
            layer: None,
            spare: Vec::new(),
            previous_layer: None,
            segment_strips: None,
            scroll_cache: None,
            forecast_strip: None,
            forecast_chrome: None,
            digits: [
                png_bytes!("0"),
                png_bytes!("1"),
                png_bytes!("2"),
                png_bytes!("3"),
                png_bytes!("4"),
                png_bytes!("5"),
                png_bytes!("6"),
                png_bytes!("7"),
                png_bytes!("8"),
                png_bytes!("9"),
            ]
            .into_iter()
            .map(layers::Bitmap::load)
            .collect::<Result<_>>()?,
            hands: [
                savers::Hand::new(&ctx, "hour", png_bytes!("hour_hand"))?,
                savers::Hand::new(&ctx, "minute", png_bytes!("minute_hand"))?,
                savers::Hand::new(&ctx, "second", png_bytes!("second_hand"))?,
            ],
            axis: layers::Bitmap::load(png_bytes!("axis"))?,
            ctx,
            icons,
            package_icons: Vec::new(),
            screen_icons: Default::default(),
            #[cfg(feature = "gpu-bench")]
            engine: Box::new(engine),
            #[cfg(not(feature = "gpu-bench"))]
            engine,
            app: nav,
            battery: None,
            supply: None,
            saver_motion: Default::default(),
            transition: Default::default(),
            link: Link::Online(Some(4)),
            wifi_icon: "wifi_signal4",

            series: [None, None],
            series_session: 0,
            history_loading: false,
            simulated: false,
            history_day_offset: false,
            history_day_starts: false,
            history_display: false,
            sensor_resets: [None; 2],
            tvoc_startup: None,
            now_ms: 0,
            values: Default::default(),
            originals: [None; 5],
        })
    }
}

/// A PNG of an SVG at its own size, for the places that load the stock
/// PNGs of the device.
#[cfg(not(feature = "device-assets"))]
fn open_png(svg: &[u8]) -> Result<Vec<u8>> {
    let tree = resvg::usvg::Tree::from_data(svg, &Default::default())?;
    let size = tree.size().to_int_size();
    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(size.width(), size.height()).ok_or("empty SVG")?;
    resvg::render(&tree, Default::default(), &mut pixmap.as_mut());
    // PNG stores straight alpha, the pixmap premultiplied.
    let pixels: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, size.width(), size.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&pixels)?;
    Ok(png)
}
