use super::*;
use serde_json::json;

#[test]
fn only_live_readings_and_both_history_windows_pass() {
    assert_eq!(
        parse("1 2 3\ncycle=23 displayed=22\n").unwrap(),
        ("1 2 3".into(), 23, 22)
    );
    assert!(parse("1 2\ncycle=24 displayed=22").is_err());
    for bad in ["", "clock", "simulated", "co2", "day", "month", "stale"] {
        let r = reports(
            |path| {
                Ok(match path {
                    "health" => {
                        json!({"simulated":bad=="simulated","polls":if bad=="stale"{38}else{31}})
                    }
                    "v1/state" => {
                        json!({"version":1,"now_ms":1,"source":"direct","simulated":false,"clock_available":bad!="clock","sensors":{"co2":{"status":"collecting","value":if bad=="co2"{None}else{Some(420)}}}})
                    }
                    "v1/history/24h" => {
                        json!({"simulated":false,"window":"24h","sensors":{"co2":vec![0; if bad=="day"{95}else{96}]}})
                    }
                    "v1/history/30d" => {
                        json!({"simulated":false,"window":"30d","sensors":{"co2":vec![0; if bad=="month"{29}else{30}]}})
                    }
                    _ => unreachable!(),
                })
            },
            30,
        );
        assert_eq!(r.is_ok(), bad.is_empty(), "{bad}");
    }
}
