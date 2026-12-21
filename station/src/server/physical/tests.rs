use super::*;

fn calendar_query() -> String {
    let fields = (0_u64..31)
        .map(|day| (1_797_336_000 + day * 86400).to_string())
        .collect::<Vec<_>>();
    format!("/v1/history/30d?day_starts_s={}", fields.join(","))
}

#[test]
fn calendar_query_requires_exactly_31_unsigned_seconds_and_a_current_last_day() {
    let path = calendar_query();
    let now = (1_797_336_000 + 29 * 86400) * 1000;
    let Some((false, HistoryWindow::ByDays(starts))) = history_window(path.as_bytes(), Some(now))
    else {
        panic!("expected calendar query");
    };
    assert_eq!(starts[29], now / 1000);
    let display = path.replace("/30d", "/display/30d");
    assert!(
        matches!(history_window(display.as_bytes(),Some(now)),Some((true,HistoryWindow::ByDays(ref days))) if days == &starts)
    );
    assert!(matches!(
        history_window(b"/v1/history/display/24h", Some(now)),
        Some((true, HistoryWindow::Fixed(Window::Day, None)))
    ));
    assert!(matches!(
        history_window(b"/v1/history/display/30d?day_offset_s=4500", Some(now)),
        Some((true, HistoryWindow::Fixed(Window::Month, Some(4500))))
    ));
    assert!(history_window(b"/v1/history/display/display/24h", Some(now)).is_none());
    assert!(history_window(path.as_bytes(), Some(now - 1)).is_none());
    for bad in [
        path.replace("/30d", "/24h"),
        path.rsplit_once(',').unwrap().0.to_owned(),
        format!("{path},"),
        format!("{path},1800014400"),
        format!("{path}&day_offset_s=0"),
        path.replace("1797336000", ""),
        path.replace("1797336000", "+1797336000"),
        path.replace("1797336000", "-1797336000"),
        path.replace("1797336000", "1797336000.0"),
        path.replace("1797336000", "18446744073709551616"),
    ] {
        assert!(history_window(bad.as_bytes(), Some(now)).is_none(), "{bad}");
        assert!(
            history_window(
                bad.replace("/history/", "/history/display/").as_bytes(),
                Some(now)
            )
            .is_none(),
            "{bad}"
        );
    }
}

#[test]
fn cold_start_exposes_no_calendar_or_history_before_the_first_dated_poll() {
    use std::io::Read;
    let server = Physical {
        feed: Arc::new(Feed::default()),
        mqtt: Arc::new(Mutex::new(mqtt_settings::Status::initial(true, None))),
    };
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let get = |path: &str, status: &str| {
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        server
            .get(listener.accept().unwrap().0, Some(path.as_bytes()))
            .unwrap();
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.lines().next().unwrap().contains(status));
        serde_json::from_str::<serde_json::Value>(body).unwrap()
    };
    let state = get("/v1/state", "200 OK");
    assert_eq!(state["indices"], json!({"pmv":null,"poa":null}));
    assert_eq!(state["sensors"].as_object().unwrap().len(), 5);
    assert_eq!(state["clock_available"], false);
    assert_eq!(state["now_ms"], 0);
    let health = get("/health", "200 OK");
    assert_eq!(health.get("compensation"), Some(&serde_json::Value::Null));
    assert!(state.get("compensation").is_none());
    assert_eq!(health["clock_available"], false);
    assert_eq!(health["clock_trusted"], false);
    assert_eq!(health["status"], "starting");
    assert_eq!(health["mqtt_profile_pending"], true);
    assert_eq!(health["mqtt_profile_error"], false);
    for state in [
        mqtt_settings::ProfileState::Error,
        mqtt_settings::ProfileState::Ready,
    ] {
        server.mqtt.lock().unwrap().profile = state;
        let health = get("/health", "200 OK");
        assert!(health["mqtt"].is_null());
        assert_eq!(health["mqtt_profile_pending"], false);
        assert_eq!(
            health["mqtt_profile_error"],
            state == mqtt_settings::ProfileState::Error
        );
    }
    assert_eq!(state["history_day_offset"], true);
    assert_eq!(state["history_day_starts"], true);
    assert_eq!(state["history_display"], true);
    assert_eq!(
        get(&calendar_query(), "503 Service Unavailable")["error"],
        "clock_unavailable"
    );
    for path in [
        "/v1/history/24h?day_offset_s=0",
        "/v1/history/30d?day_offset_s=86400",
        "/v1/history/30d?day_offset_s=-86400",
        "/v1/history/30d?day_offset_s=0&other=1",
        "/v1/history/30d?day_offset_s=-2147483648",
        "/v1/history/30d?day_offset_s=",
    ] {
        assert_eq!(get(path, "404 Not Found")["error"], "not_found");
    }
    for path in [
        "/v1/history/24h",
        "/v1/history/30d",
        "/v1/history/30d?day_offset_s=-28800",
        "/v1/history/30d?day_offset_s=20700",
        "/v1/history/display/24h",
        "/v1/history/display/30d",
        "/v1/history/display/30d?day_offset_s=20700",
    ] {
        assert_eq!(
            get(path, "503 Service Unavailable")["error"],
            "clock_unavailable"
        );
    }
}

#[test]
fn appliance_http_requires_its_fixed_loopback_port() {
    assert!(http_address(Ipv4Addr::LOCALHOST, 0, true).is_err());
    assert!(http_address(Ipv4Addr::new(192, 168, 0, 1), 18787, true).is_err());
    assert!(http_address(Ipv4Addr::LOCALHOST, 0, false).is_ok());
    let occupied = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = occupied.local_addr().unwrap().port();
    let address = http_address(Ipv4Addr::LOCALHOST, port, true).unwrap();
    assert_eq!(
        bind_http(address, None).unwrap_err().kind(),
        io::ErrorKind::AddrInUse
    );
    drop(occupied);
    assert_eq!(
        bind_http(address, None).unwrap().local_addr().unwrap(),
        address.into()
    );
}

#[test]
fn mqtt_only_runs_in_station_and_dev_modes() {
    let parent = Some(["watchdog", "1", "app", "2"]);
    for explicit in [false, true] {
        assert!(mqtt_available(None, None, false, explicit));
        assert!(mqtt_available(parent, None, false, explicit));
        assert!(!mqtt_available(parent, Some(60), false, explicit));
        assert!(!mqtt_available(parent, Some(60), true, explicit));
    }
    assert!(!mqtt_available(None, Some(120), false, false));
    assert!(mqtt_available(None, Some(120), false, true));
}

#[test]
fn pm_setting_follows_requested_state_even_when_power_is_not_confirmed() {
    let mut sensors = Feed::default().snapshot().sensors;
    assert_eq!(health_status(&sensors, true), "starting");
    assert_eq!(health_status(&sensors, false), "starting");
    sensors.co2.polls = 1;
    assert_eq!(health_status(&sensors, false), "degraded");
    assert_eq!(settings(&sensors)["settings"]["pm25_enabled"], false);
    assert_eq!(health_status(&sensors, true), "ok");
    for (status, health) in [
        (Status::Preparing, "ok"),
        (Status::Collecting, "ok"),
        (Status::Abnormal, "degraded"),
        (Status::Stale, "degraded"),
    ] {
        sensors.pm25.status = status;
        sensors.pm25.powered = status == Status::Collecting;
        assert_eq!(settings(&sensors)["settings"]["pm25_enabled"], true);
        assert_eq!(health_status(&sensors, true), health);
    }
}
