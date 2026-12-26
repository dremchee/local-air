//! Fonts, icons and the initial state of the LCD interface.
use super::*;

/// Keep add-on measurements and the panel on the same typefaces.
pub(super) fn fonts() -> Result<FontDefinitions> {
    #[cfg(feature = "device-assets")]
    let (body, digits) = (
        FontData::from_owned(std::fs::read("/usr/lib/fonts/Roboto-Regular.ttf")?),
        device_digits(std::path::Path::new("/data/lib/DNC57.OTF")),
    );
    #[cfg(not(feature = "device-assets"))]
    let (body, digits) = (
        FontData::from_static(include_bytes!("../../assets/fonts/Roboto-Regular.ttf")),
        Some(FontData::from_static(include_bytes!(
            "../../assets/fonts/D-DINCondensed.ttf"
        ))),
    );
    Ok(definitions(body, digits))
}

pub(super) fn definitions(body: FontData, digits: Option<FontData>) -> FontDefinitions {
    let mut fonts = FontDefinitions::empty();
    fonts.font_data.insert("body".into(), body.into());
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts.families.insert(family, vec!["body".into()]);
    }
    let mut names = vec!["body".into()];
    if let Some(data) = digits {
        fonts.font_data.insert("din".into(), data.into());
        names.insert(0, "din".into());
    }
    fonts.families.insert(din(), names);
    fonts
}

#[cfg(any(feature = "device-assets", test))]
pub(super) fn device_digits(path: &std::path::Path) -> Option<FontData> {
    use ring::digest::{digest, SHA256};
    use rustix::fs::{open, Mode, OFlags};
    use std::{fs::File, io::Read};

    // The factory DIN file lives on writable /data. Only parse the known
    // CGS1 font. If absent or damaged, Roboto already covers the digits.
    const SIZE: u64 = 103_856;
    const DIN: [u8; 32] = [
        0xa9, 0x6f, 0x6b, 0xb4, 0x12, 0x3d, 0x11, 0x65, 0xd1, 0x84, 0xff, 0x36, 0xb7, 0x7a, 0x91,
        0x17, 0xec, 0x2e, 0xd1, 0x30, 0x51, 0x6c, 0x3f, 0x18, 0x24, 0x2e, 0x5d, 0x5c, 0xcb, 0xe4,
        0x8c, 0x4b,
    ];
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = File::from(open(path, flags, Mode::empty()).ok()?);
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() != SIZE {
        return None;
    }
    let mut data = Vec::with_capacity(SIZE as usize);
    file.take(SIZE + 1).read_to_end(&mut data).ok()?;
    (digest(&SHA256, &data).as_ref() == DIN).then(|| FontData::from_owned(data))
}

impl Egui {
    pub(super) fn with_resources(mut fonts: FontDefinitions) -> Result<Self> {
        macro_rules! artwork {
            ($name:literal) => {
                include_bytes!(concat!("../../assets/savers/", $name, ".svg")).as_slice()
            };
        }
        let ctx = Context::default();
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
