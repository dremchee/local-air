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
        #[cfg(not(feature = "device-assets"))]
        macro_rules! png_bytes {
            ($name:literal) => {
                include_bytes!(concat!("../../private/", $name, ".png")).as_slice()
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
        let mut nav = Navigation::co2();
        if let Ok(data) = std::fs::read(han) {
            fonts
                .font_data
                .insert("han".into(), FontData::from_owned(data).into());
            fonts
                .families
                .get_mut(&FontFamily::Proportional)
                .unwrap()
                .push("han".into());
            nav.cjk = true;
        }
        ctx.set_fonts(fonts);
        let mut icons = BTreeMap::new();
        macro_rules! load_icons {
            ($($name:literal),+) => {$(
                icons.insert($name,icon(&ctx,$name,png_bytes!($name))?);
            )+}
        }
        load_icons!(
            "background_table",
            "icon_area",
            "point",
            "background_content",
            "clock_dial",
            "small_axis",
            "small_background_content",
            "minus",
            "date_background",
            "lattice",
            "button_lightOff",
            "dropdown",
            "backlight_min",
            "backlight_max",
            "slider",
            "confirm",
            "checked",
            "enter",
            "wifi_signal1",
            "wifi_signal2",
            "wifi_signal3",
            "wifi_signal4",
            "wifi_unusable",
            "button_wifiAbnormal",
            "wifi_disconnected",
            "battery_background",
            "battery_charging",
            "loading",
            "poweroff",
            "delete",
            "key_delete",
            "button_history",
            "refresh",
            "tvoc_about",
            "back",
            "button_wifiNormal",
            "button_lightOn",
            "signal_lock_1",
            "signal_lock_2",
            "signal_lock_3",
            "signal_lock_4",
            "signal_unlock_1",
            "signal_unlock_2",
            "signal_unlock_3",
            "signal_unlock_4",
            "state_connected",
            "state_unusable",
            "loading_small",
            "state_connecting",
            "echomode_normal",
            "echomode_passwd",
            "key_upper",
            "key_lower",
            "enlarge_mid",
            "enlarge_left",
            "enlarge_right",
            "cancel_normal",
            "button_setting",
            "upgrade",
            "screen",
            "calibration",
            "offset",
            "standard",
            "unit",
            "battery",
            "datetime",
            "location",
            "sensor",
            "language",
            "reset",
            "about",
            "private"
        );
        // Our own icons, drawn in the firmware's style. The white reading icons
        // are tinted where they are drawn.
        for (name, bytes) in [
            (
                "navigation",
                include_bytes!("../../assets/navigation.png").as_slice(),
            ),
            (
                "temperature",
                include_bytes!("../../assets/temperature.png").as_slice(),
            ),
            (
                "humidity",
                include_bytes!("../../assets/humidity.png").as_slice(),
            ),
        ] {
            icons.insert(name, icon(&ctx, name, bytes)?);
        }
        Ok(Self {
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
            engine: EguiSoftwareRender::new(ColorFieldOrder::Bgra).with_caching(false),
            nav,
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
            pm25_run: None,
            pm25_paused: false,
            now_ms: 0,
            values: Default::default(),
            originals: [None; 5],
            offsets_applied: false,
        })
    }
}
