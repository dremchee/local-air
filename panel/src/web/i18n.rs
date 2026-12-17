//! Only public interface strings from the LCD catalogue belong here.
use crate::locale::{Key, Locale};
use serde_json::{json, Value};

macro_rules! web_keys {
    ($($key:ident),* $(,)?) => {
        const KEYS: &[(&str, Key)] = &[$((stringify!($key), Key::$key)),*];
    };
}

web_keys! {
    About, AirStandard, AirStandardNote, AnalogClock, AtNight,
    AutoBrightness, AutoScreenOff, Automation, Back, BaseDisplay, BatteryPercent,
    Brightness, Cancel, ChangePassword, CheckFiles, ChinaStandard,
    ClockWait, ClockWarning, CloudOff, CurrentPassword, DateTime,
    DiagnosticAge, DiagnosticErrors, DiagnosticMs, DiagnosticPolls, DiagnosticRaw,
    Diagnostics, Disabled, EnablePm25, FlipClock, FlipClockWithReadings,
    Forget, ForgetNetworkQuestion, HidePassword, Humidity, IncorrectPassword,
    Join, Language, LocalHistory, LocalMqtt, LocalReports,
    LocalRules, LocalUpdate, LocationPlace, LocationQuery, LocationUnset, Micrograms,
    MinuteShort, MqttAnonymousHint, MqttApply, MqttApplyError, MqttApplying,
    MqttAuth, MqttBroker, MqttChecking, MqttConfirm, MqttConnected,
    MqttDisconnected, MqttDiscoveryOff, MqttFormat, MqttId, MqttInvalidAuth,
    MqttKeepPassword, MqttLocal, MqttManaged, MqttNeedsUpdate, MqttPasswordRequired, MqttPlain,
    MqttPort, MqttPrivateIp, MqttPublish, MqttReport, MqttReservedId,
    SettingsSaved, MqttSuffix, MqttSyncPending, MqttUnavailable, MqttUnknown,
    MqttUsername, NetworkName, Never, NewPassword, Next, NightFrom,
    NightUntil, NoSecurity, OffsetHint, Offsets, Ok,
    OnBattery, OtherNetwork, Password, PasswordMismatch, PasswordSaved,
    PasswordUnchanged, PercentagePoints, PluggedIn, Pm25ControlUnavailable, Preview,
    QingpingIot, QingpingPlus, Region, RepeatPassword, Reset,
    ResetPreserved, ResetQuestion, ResetScope, ResetSensors, ResetSettings,
    RestoreClock, Retry, SaveError, Screen, ScreenSaver, Security,
    SensorResetUnsupported, Sensors, SetAutomatically, Settings, ShowPassword,
    StartAfter, System, SystemUpdate, Temperature, TimeFormat24,
    TimeZone, TrialDisplay, Units, UsStandard, WebAccess,
    WebAccessTab, WebApproveHint, WebBadLogin, WebBusy, WebCheckFields,
    WebConflict, WebDenied, WebDeviceConfirm, WebError, WebFirstHint,
    WebPasswordChanged, WebPasswordEffect, WebPasswordLength, WebPreview, WebPreviewLogin,
    WebDismiss, WebReload, WebReloadHint, WebRepeatedTime, WebSignIn, WebSignInAgain, WebSignOut,
    WebSignedOut, WebStart, WebStop, WebStopHint, WebStopped,
    WebWeatherActive, WebWeatherApply, WebWeatherFailed, WebWeatherHint,
    WebTimeServers, WebTimeServersDefault, WebTimeServersHint, WebWeatherKeep, WebWeatherKeepKey, WebWeatherKeyFailed, WebWeatherKeyHint,
    WebWeatherName, WebWeatherNoCity, WebWeatherSky, WebWeatherUrlFailed,
    WeatherApiKey, WeatherCurrentOnly, WeatherCustom, WeatherProvider, Location, ForecastError,
    WebTooMany, WifiConnected, WifiScan, WifiSwitchHint,
}

pub(super) fn dictionary(locale: Locale) -> Value {
    let words: serde_json::Map<_, _> = KEYS
        .iter()
        .map(|&(name, key)| (name.to_owned(), Value::from(locale.text(key))))
        .collect();
    let zones: Vec<_> = crate::datetime::ZONES
        .iter()
        .map(|(id, key, _)| json!([id, locale.text(*key)]))
        .collect();
    let cities: Vec<_> = crate::location::catalogue().collect();
    json!({"locale": locale, "words": words, "zones":zones, "cities":cities,
        "saverDelays":crate::screen::SAVER_DELAYS,"offDelays":crate::screen::OFF_DELAYS,
        "limits":air_offsets::MAX})
}

pub(super) fn page(locale: Locale) -> String {
    let data = dictionary(locale);
    // Escape the HTML raw-text terminator even inside a JSON string.
    include_str!(concat!(env!("OUT_DIR"), "/index.html"))
        .replace("__LANG__", data["locale"].as_str().unwrap())
        .replace(
            r#""__DICTIONARY__""#,
            &data.to_string().replace('<', r"\u003c"),
        )
}
