//! Fonts, icons and the initial state of the LCD interface.
use super::*;

impl Egui {
    pub(super) fn with_resources([body, digits]: [FontData; 2]) -> Result<Self> {
        macro_rules! artwork {
            ($name:literal) => {
                include_bytes!(concat!("../../assets/savers/", $name, ".svg")).as_slice()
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
        let mut cjk = false;
        if let Ok(data) = std::fs::read(han) {
            fonts
                .font_data
                .insert("han".into(), FontData::from_owned(data).into());
            fonts
                .families
                .get_mut(&FontFamily::Proportional)
                .unwrap()
                .push("han".into());
            cjk = true;
        }
        let text = air_ui::text::Measure::new(ctx.clone(), fonts.clone());
        ctx.set_fonts(fonts);
        let icons = icons::Icons::new(&ctx);
        let engine = EguiSoftwareRender::new(ColorFieldOrder::Bgra).with_caching(false);
        Ok(Self {
            gpu: None,
            addon_tile: None,
            addon_images: Default::default(),
            addon_effects: Default::default(),
            shaders: None,
            missed_textures: Default::default(),
            layer: None,
            spare: Vec::new(),
            previous_layer: None,
            segment_strips: None,
            scroll_cache: None,
            forecast_strip: None,
            forecast_chrome: None,
            digits: [
                artwork!("0"),
                artwork!("1"),
                artwork!("2"),
                artwork!("3"),
                artwork!("4"),
                artwork!("5"),
                artwork!("6"),
                artwork!("7"),
                artwork!("8"),
                artwork!("9"),
            ]
            .into_iter()
            .map(layers::Bitmap::load)
            .collect::<Result<_>>()?,
            hands: [
                savers::Hand::new(&ctx, "hour", artwork!("hour_hand"))?,
                savers::Hand::new(&ctx, "minute", artwork!("minute_hand"))?,
                savers::Hand::new(&ctx, "second", artwork!("second_hand"))?,
            ],
            axis: layers::Bitmap::load(artwork!("axis"))?,
            ctx,
            icons,
            #[cfg(feature = "gpu-bench")]
            engine: Box::new(engine),
            #[cfg(not(feature = "gpu-bench"))]
            engine,
            cjk,
            text,
            home_revision: 0,
            saver_motion: Default::default(),
            transition: Default::default(),
        })
    }
}
