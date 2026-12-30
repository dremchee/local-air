//! Only public interface strings from the LCD catalogue belong here.
use crate::locale::{Key, Locale};
use crate::screen::options::{Clock, FullClockDelay, GridSize, Sleep};
use crate::weather_provider::{source, Kind, BUILTIN};
use serde_json::{json, Value};

macro_rules! web_keys {
    ($($key:ident),* $(,)?) => {
        const KEYS: &[(&str, Key)] = &[$((stringify!($key), Key::$key)),*];
    };
}

web_keys! {
    Cpu, CpuLoad, MinuteAgo, RamAvailable, RamFree, DataFree, MibTotal, Processes, ProcessName, RamMib,
    ForecastWeather, ForecastLoading, ForecastUv, Today, WebDay, WebLoading,
    About, AddOns, AirStandard, AirStandardNote, AnalogClock, AtNight,
    AutoBrightness, AutoScreenOff, Back, BaseDisplay, BatteryPercent,
    Brightness, Cancel, ChangePassword, CheckFiles, ChinaStandard,
    ClockWait, ClockWarning, CurrentPassword, Date, DateTime,
    DiagnosticAge, DiagnosticErrors, DiagnosticMs, DiagnosticPolls, DiagnosticRaw,
    Diagnostics, Disabled, EnablePm25, Eyes, FlipClock, FlipClockWithReadings,
    FirmwareAuthor, Repository, Forget, ForgetNetworkQuestion, HidePassword, IncorrectPassword,
    History, HistoryLoading, HistoryUnavailable, DayRange, MonthRange, MetricHelp,
    NoMeasurements, NoData, TempRhNow, WebMin, WebMax, WebAverage, WebHourChange, WebMainMetric,
    Join, Language, LocalMqtt,
    LocationPlace, LocationQuery, LocationUnset,
    MinuteShort, MqttAnonymousHint, MqttApply, MqttApplyError, MqttApplying,
    MqttAuth, MqttBroker, MqttChecking, MqttConfirm, MqttConnected,
    MqttDisconnected, MqttDiscoveryOff, MqttFormat, MqttId, MqttInvalidAuth,
    MqttKeepPassword, MqttLocal, MqttManaged, MqttPasswordRequired, MqttPlain,
    MqttPort, MqttPrivateIp, MqttPublish, MqttReport, MqttReservedId,
    SettingsSaved, MqttSuffix, MqttSyncPending, MqttUnavailable, MqttUnknown,
    MqttUsername, NetworkName, Never, NewPassword, Next, NightFrom,
    NightUntil, NoSecurity, OffsetHint, Offsets, Ok,
    NetworkOutOfRange, OnBattery, OtherNetwork, Password, PasswordMismatch, PasswordSaved,
    PasswordUnchanged, PluggedIn, Pm25ControlUnavailable, Preview,
    HomeSensors, Pm25Sensor, Pm25MeasureAtNight, Pm25NightInterval, Pm25ScreenNight, Pm25ScreenNightOff,
    Navigation, WrapAround, TurnEffect,
    Co2Abc, Co2AbcHint, Co2Calibration, ResetTvoc,
    RepeatPassword, Reset,
    ResetPreserved, ResetQuestion, ResetScope, ResetSensors, ResetSettings,
    RestoreClock, Retry, SaveError, SavedNetworks, Screen, ScreenSaver, Security,
    SaverClock, SaverWeather, SaverReading, SaverChanges, SaverShadow,
    SaverGrid, SaverSleep, SaverFullClock, SaverAfterSleep, SaverSmallClock,
    SensorResetUnsupported, Sensors, SetAutomatically, Settings, ShowPassword,
    StartAfter, System, SystemUpdate, Temperature, TimeFormat24,
    TimeZone, TrialDisplay, Units, UsStandard, WebAccess,
    WebAccessTab, WebApproveHint, WebBadLogin, WebBusy, WebCheckFields,
    WebConflict, WebDenied, WebDeviceConfirm, WebError, WebFirstHint,
    WebOnDevice, WebOnline, WebOffline, WebUpdated, WebDisplay,
    WebRegional, WebSavers, WebApply, WebSensorHint, WebDisplayHint,
    WebWifiHint, WebMqttHint, WebRegionalHint, WebLocationHint,
    WebSystemHint, WebAccountHint, WebEdit, WebReactions,
    WebOnDisplay, WebMetric,
    WebOverview, WebIndoorAir, WebDemoValues, WebPasswordChanged, WebPasswordEffect, WebPasswordLength, WebPreview,
    WebCharging, WebNotCharging, WebBackupRejected, WebFirmwarePower, WebFirmwareBattery,
    WebFirmwareFile, WebFirmwareUpload, WebFirmwareInstall, WebFirmwareReview,
    WebFirmwareReady, WebFirmwarePending, WebFirmwareTrial, WebFirmwareInstalled,
    WebFirmwareRollback, WebFirmwareIdle, WebFirmwareProgress, WebFirmwareRejected,
    OtaReady, OtaDownload, OtaDownloading, OtaDownloadFailed, OtaChecking,
    WebOnlineDaily, WebOnlineHint, WebOnlineCheck, WebOnlineCurrent,
    WebOnlineDownloaded, WebOnlineFailed, WebOnlineInvalid, WebOnlineStorage,
    DebugJournal, WebJournalDownload,
    WebBackup, WebBackupDownload, WebBackupRestore, WebBackupReview,
    WebBackupFile, WebBackupRestored, WebMaintenanceUnavailable, WebUptime,
    WebFreeStorage, WebMemory, WebCharge, WebBattery,
    WebRenderer, WebDisplayHeld, WebCycles, WebBackupScope, WebBackupPartial,
    WebClose, WebUpdateUnavailable, WebDismiss, WebReload, WebReloadHint, WebRepeatedTime, WebSignIn, WebSignInAgain, WebSignOut,
    WebSignedOut, WebStart, WebStop, WebStopHint, WebStopped,
    WebWeatherActive, WebWeatherApply, WebWeatherFailed, WebWeatherHint,
    WebTimeServers, WebTimeServersDefault, WebTimeServersHint, WebWeatherKeep, WebWeatherKeepKey, WebWeatherKeyFailed, WebWeatherKeyHint,
    WebWeatherName, WebWeatherNoCity, WebWeatherSky, WebWeatherUrlFailed,
    WeatherApiKey, WeatherCurrentOnly, WeatherProvider, Location, ForecastError,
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
    let mut providers: Vec<_> = BUILTIN
        .into_iter()
        .map(|kind| {
            json!({
                "kind":kind, "label":source(kind, locale), "keyed":kind.keyed(),
                "city":kind != Kind::Off, "currentOnly":kind.current_only()
            })
        })
        .collect();
    providers.push(json!({"kind":"custom","label":locale.text(Key::WeatherCustom)}));
    // The sensors of the cards in order, so the web panel keeps no copy.
    let sensors: Vec<_> = crate::SENSORS
        .into_iter()
        .map(|s| {
            json!({
                "key":s.key(), "name":crate::sensor::text_name(s, locale),
                "unit":crate::sensor::stored_unit(s, locale),
                "offsetUnit":crate::sensor::offset_unit(s, locale),
                "offsetLimit":s.max_offset(), "percentOffset":s.percent_offset()
            })
        })
        .collect();
    json!({"locale": locale, "words": words, "zones":zones, "cities":cities,"weatherProviders":providers,
        "effects":crate::screen::EFFECTS.map(|e|locale.text(crate::screen::pages::effect_name(e))),
        "pm25Intervals":crate::settings::pm25::CHOICES.map(|(night,m)|crate::settings::pm25::name(night,m,locale)),
        "saverClocks":Clock::ALL.map(|c| (c, locale.text(c.label()))),
        "saverGrids":GridSize::ALL.map(|s| (s, s.label(locale))),
        "defaultGrid":GridSize::default(),
        "clockGlyphs":crate::screen::options::CLOCK_GLYPHS.map(crate::hex),
        "sleepSeconds":Sleep::ALL.map(|s| (s,s.seconds())),
        "delaySeconds":FullClockDelay::ALL.map(|s| (s,s.seconds())),
        "saverSleep":Sleep::ALL.map(|s| (s, s.label(locale))),
        "fullClockDelays":FullClockDelay::ALL.map(|d| (d, d.label(locale))),
        "defaultFullClock":FullClockDelay::default(),
        "saverDelays":crate::screen::SAVER_DELAYS,"offDelays":crate::screen::OFF_DELAYS,
        "limits":air_offsets::MAX, "sensors":sensors})
}
