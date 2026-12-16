//! Read-only recorded input. No UART, sysfs or network handles.
use super::{frames, Scenario};
use crate::lifecycle::{Display, ScreenTimers};
use crate::sensors::{pm25, s8, trh, tvoc};
use std::time::Duration;

const DEVICE: trh::DeviceState = trh::DeviceState {
    wifi: true,
    screen_on: true,
    brightness: 116,
    cpu_load: 0,
    charging: true,
    current_ma: 4190,
};

// Synthetic screen, adapter and radio transitions for a day without WAN.
// These inputs feed the heat correction at the time of each acquisition.
pub(super) fn device(scenario: Scenario, at: u64) -> trh::DeviceState {
    if scenario != Scenario::Day {
        return DEVICE;
    }
    const HOUR: u64 = 3_600_000;
    let seconds = at / 1000;
    let charging = at >= 12 * HOUR;
    let idle = if charging {
        seconds - 12 * 3600
    } else {
        seconds
    };
    let screen = ScreenTimers {
        on_adapter: Some(Duration::from_secs(60)),
        on_battery: Some(Duration::from_secs(30)),
        saver: Some(Duration::from_secs(15)),
    };
    let display = screen.idle(Duration::from_secs(idle), charging, false);
    trh::DeviceState {
        wifi: matches!(at / HOUR, 1..=5 | 8..),
        screen_on: display != Display::Off,
        brightness: match display {
            Display::Active => 400,
            Display::Saver => 40,
            Display::Off => 0,
        },
        charging,
        current_ma: if charging { DEVICE.current_ma } else { 0 },
        ..DEVICE
    }
}

// Start at the last completed sample before the 13:15 database entry,
// then loop through other complete sysfs reads from that capture.
const TRH: [&str; 8] = [
    "24910,28807\n",
    "24942,28889\n",
    "24956,28808\n",
    "24942,28857\n",
    "24942,28840\n",
    "24924,28840\n",
    "24942,28776\n",
    "24942,28889\n",
];
const VOC: [u16; 8] = [531, 536, 539, 529, 527, 542, 539, 521];

#[derive(Clone, Copy)]
pub(super) struct Sample {
    pub raw: f32,
    pub value: f32,
}

pub(super) fn co2(fault: bool) -> Result<Sample, &'static str> {
    let mut frame = frames::CO2;
    if fault {
        frame[10] ^= 1;
    }
    let r = s8::Correction::default()
        .reading(&frame)
        .map_err(|e| match e {
            s8::Error::Checksum => "crc",
            _ => "invalid_co2",
        })?;
    Ok(Sample {
        raw: r.raw_ppm.into(),
        value: r.ppm,
    })
}

pub(super) fn pm25(fault: bool) -> Result<Sample, &'static str> {
    let mut frame = frames::PM;
    if fault {
        frame[16] ^= 1;
    }
    let r = pm25::decode(&frame).map_err(|e| match e {
        pm25::Error::Checksum => "checksum",
        _ => "invalid_pm25",
    })?;
    Ok(Sample {
        raw: r.raw_ug_m3,
        value: r.corrected_ug_m3,
    })
}

pub(super) fn voc(index: u64, fault: bool) -> Result<Sample, &'static str> {
    let raw = VOC[index as usize % VOC.len()];
    let mut text = format!("tvoc {raw}.0000000\nco2_eq 400.0000000\n");
    if fault {
        text.truncate(4);
    }
    let r = tvoc::Correction::default()
        .decode(&text)
        .map_err(|_| "invalid_iaq")?;
    Ok(Sample {
        raw: r.raw_ppb,
        value: r.ppb,
    })
}

pub(super) fn filter(cold: bool) -> trh::Filter {
    if cold {
        return trh::Filter::default();
    }
    // Same pre-roll as replay_snow_db_quarter_hour, from 13:12:34 MSK.
    let mut filter = trh::Filter::new(trh::Heat {
        basic: 1.5000000000004,
        wifi: 0.07569835512635344,
        brightness: 0.11865713466758854,
        battery: -0.07342638279549571,
        charging: 0.7000059650494479,
        ..Default::default()
    });
    for i in 0..71 {
        filter.update(
            trh::Sample {
                milli_celsius: if matches!(i, 62 | 65) { 25000 } else { 24900 },
                milli_percent: 0,
            },
            DEVICE,
        );
    }
    filter
}

pub(super) fn climate(
    index: u64,
    fault: bool,
    device: trh::DeviceState,
    filter: &mut trh::Filter,
) -> Result<(Sample, Sample), &'static str> {
    let text = if fault {
        "24942,"
    } else {
        TRH[index as usize % TRH.len()]
    };
    let raw = trh::decode(text).map_err(|_| "invalid_sht3x")?;
    let r = filter.update(raw, device);
    Ok((
        Sample {
            raw: raw.milli_celsius as f32 / 1000.0,
            value: r.celsius,
        },
        Sample {
            raw: raw.milli_percent as f32 / 1000.0,
            value: r.relative_percent,
        },
    ))
}
