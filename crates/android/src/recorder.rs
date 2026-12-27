//! One line a second of every flight, kept on the phone: what the way home costs is worked
//! out from it. Metres from the take-off point, never a position.

use cometa_core::session::{Shared, Snapshot};
use cometa_core::telemetry::vertical_speed_ms;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const HEADER: &str = "t_s,charge_pct,remain_mah,full_mah,current_ma,voltage_mv,distance_m,\
height_m,speed_ms,climb_ms,sats,motors,flight_mode,landing,stick_roll,stick_pitch,\
stick_throttle,stick_yaw,telemetry_age_s,link_age_s,going_home,way_home_pct,way_home_s,turn_at_pct";

fn cell<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map(|v| v.to_string()).unwrap_or_default()
}

fn metres(v: Option<f64>) -> String {
    v.map(|v| format!("{v:.2}")).unwrap_or_default()
}

fn row(t: f64, s: &Snapshot) -> String {
    let osd = s.osd.as_ref();
    let batt = s.batt.as_ref();
    let [roll, pitch, throttle, yaw] = s.last_sticks;
    [
        format!("{t:.1}"),
        cell(batt.map(|b| b.soc)),
        cell(batt.map(|b| b.remain_mah)),
        cell(batt.map(|b| b.full_mah)),
        cell(batt.map(|b| b.current_ma)),
        cell(batt.map(|b| b.voltage_mv)),
        metres(s.dist_home_m),
        metres(osd.map(|o| o.height_m)),
        metres(s.speed_ms),
        metres(vertical_speed_ms(osd)),
        cell(osd.map(|o| o.sats)),
        u8::from(s.motors_running()).to_string(),
        cell(osd.map(|o| o.flyc_state)),
        u8::from(s.landing_active).to_string(),
        roll.to_string(),
        pitch.to_string(),
        throttle.to_string(),
        yaw.to_string(),
        metres(s.osd_age_s),
        metres(s.link_age_s),
        u8::from(s.way_home.going).to_string(),
        metres(s.way_home.plan.map(|p| p.way_pct)),
        metres(s.way_home.plan.map(|p| p.way_s)),
        metres(s.way_home.plan.map(|p| p.turn_at_pct)),
    ]
    .join(",")
}

/// The next free name: the phone's clock may be wrong, a number is not.
fn next_file(dir: &Path) -> PathBuf {
    (1..)
        .map(|n| dir.join(format!("ucus-{n:03}.csv")))
        .find(|p| !p.exists())
        .expect("a free number")
}

/// Runs until `stop`. The file begins when the motors do; a ground test leaves none.
pub fn start(shared: Arc<Shared>, dir: PathBuf, stop: Arc<AtomicBool>) {
    let run = move || {
        let mut file: Option<(std::fs::File, Instant)> = None;
        while !stop.load(Ordering::Relaxed) {
            let now = cometa_core::sync::lock(&shared.snapshot).clone();
            if file.is_none() && now.motors_running() {
                let _ = std::fs::create_dir_all(&dir);
                match std::fs::File::create(next_file(&dir)) {
                    Ok(mut f) => {
                        let _ = writeln!(f, "{HEADER}");
                        file = Some((f, Instant::now()));
                    }
                    Err(e) => {
                        shared
                            .log
                            .warn(&format!("[recorder] not_recording err=\"{e}\""));
                        return;
                    }
                }
            }
            if let Some((f, began)) = file.as_mut() {
                if writeln!(f, "{}", row(began.elapsed().as_secs_f64(), &now)).is_err() {
                    shared.log.warn("[recorder] stopped reason=write_failed");
                    return;
                }
            }
            for _ in 0..10 {
                std::thread::sleep(Duration::from_millis(100));
                if stop.load(Ordering::Relaxed) {
                    return;
                }
            }
        }
    };
    let _ = std::thread::Builder::new()
        .name("recorder".into())
        .spawn(run);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_has_every_column_and_no_position() {
        let mut payload = [0u8; 39];
        payload[0..8].copy_from_slice(&0.123_456_f64.to_le_bytes());
        payload[8..16].copy_from_slice(&0.654_321_f64.to_le_bytes());
        payload[32] = 0x0C;
        let osd = cometa_core::flight::decode_osd(&payload).unwrap();
        let (lat, lon) = (osd.lat, osd.lon);
        let s = Snapshot {
            osd: Some(osd),
            dist_home_m: Some(7.25),
            ..Snapshot::default()
        };
        let row = row(3.0, &s);
        assert_eq!(row.split(',').count(), HEADER.split(',').count());
        assert!(row.contains(",7.25,"));
        for secret in [lat, lon, lat.to_radians(), lon.to_radians()] {
            let digits = format!("{secret:.3}");
            assert!(!row.contains(&digits), "{digits} in {row}");
        }
        assert!(!HEADER.contains("lat,") && !HEADER.contains("lon,"));
    }

    #[test]
    fn a_new_flight_never_overwrites_an_old_one() {
        let dir = std::env::temp_dir().join(format!("cometa-ucus-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ucus-001.csv"), "old").unwrap();
        assert!(next_file(&dir).ends_with("ucus-002.csv"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
