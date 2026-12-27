//! What the Android app calls. One flight at a time; the app paints and asks, the core flies.
//!
//! The sticks of the screen go in as the core's keyboard: if the app stops refreshing them
//! (a call, a frozen screen), the core centres them after 250 ms and takes no more until
//! they have been released.

mod recorder;
mod video;

use cometa_core::ble::{self, BleOptions};
use cometa_core::driver::DriverSession;
use cometa_core::drivers::neo::SignalLost;
use cometa_core::homeward::Rules;
use cometa_core::session::{LogSink, Session, SessionConfig, Snapshot};
use cometa_core::settings::{InputSource, Settings};
use cometa_core::sticks::{GamepadProvider, GamepadReading};
use jni::objects::{JByteArray, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jfloat, jint, jstring};
use jni::JNIEnv;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct Flight {
    session: Session,
    pictures: Arc<video::Queue>,
    recording_ends: Arc<AtomicBool>,
}

static FLIGHT: Mutex<Option<Flight>> = Mutex::new(None);
static NOTIFY: Mutex<Option<tokio::sync::mpsc::Sender<Vec<u8>>>> = Mutex::new(None);
static CANCEL: AtomicBool = AtomicBool::new(false);

struct NoGamepad;

impl GamepadProvider for NoGamepad {
    fn read_full(&self) -> Option<GamepadReading> {
        None
    }
    fn rumble(&self, _: f64, _: u32) {}
}

fn with_flight<T>(f: impl FnOnce(&Flight) -> T) -> Option<T> {
    cometa_core::sync::lock(&FLIGHT).as_ref().map(f)
}

fn text(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(Into::into).unwrap_or_default()
}

fn java_text(env: &mut JNIEnv, s: &str) -> jstring {
    env.new_string(s)
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}

/// First of all: where the app may write.
#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_home(
    mut env: JNIEnv,
    _: JClass,
    dir: JString,
) {
    let dir = text(&mut env, &dir);
    std::env::set_var("COMETA_HOME", &dir);
    std::env::set_var("HOME", dir);
}

/// Every flight starts in Safe mode.
#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_start(
    mut env: JNIEnv,
    _: JClass,
    ip: JString,
    port: jint,
    flights: JString,
) {
    stop();
    let log = Arc::new(LogSink::new(&cometa_core::cred::config_dir()));
    let pictures = Arc::new(video::Queue::default());
    let queue = pictures.clone();
    let mut session = Session::new(SessionConfig {
        ip: text(&mut env, &ip),
        port: port as u16,
        dry: true,
        method: "wifi".into(),
        settings: Settings {
            input_source: InputSource::Keyboard,
            ..Settings::default()
        },
        decoder: Some(Arc::new(move |stats| {
            Box::new(video::Forward::new(queue.clone(), stats))
        })),
        ..SessionConfig::new(log, Arc::new(NoGamepad))
    });
    session.start();
    let recording_ends = Arc::new(AtomicBool::new(false));
    let flights = text(&mut env, &flights);
    if !flights.is_empty() {
        recorder::start(session.shared(), flights.into(), recording_ends.clone());
    }
    *cometa_core::sync::lock(&FLIGHT) = Some(Flight {
        session,
        pictures,
        recording_ends,
    });
}

fn stop() {
    let flight = cometa_core::sync::lock(&FLIGHT).take();
    if let Some(mut flight) = flight {
        flight.recording_ends.store(true, Ordering::Relaxed);
        flight.session.stop();
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_stop(_: JNIEnv, _: JClass) {
    stop();
}

/// Left stick (turn, height), right stick (sideways, forward), from -1 to 1.
#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_sticks(
    _: JNIEnv,
    _: JClass,
    lx: jfloat,
    ly: jfloat,
    rx: jfloat,
    ry: jfloat,
    held: jboolean,
) {
    let axes = [lx, ly, rx, ry, 0.].map(|v| f64::from(v).clamp(-1., 1.));
    with_flight(|f| f.session.shared().keyboard.set_input(axes, held != 0));
}

#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_safe(_: JNIEnv, _: JClass, on: jboolean) {
    with_flight(|f| f.session.set_dry(on != 0));
}

/// A dialog is open or the app is not in front: no order to take off survives it.
#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_away(_: JNIEnv, _: JClass, on: jboolean) {
    with_flight(|f| {
        if on != 0 {
            f.session.shared().keyboard.arm_release();
        }
        f.session.set_ui_modal(on != 0);
    });
}

#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_takeoff(_: JNIEnv, _: JClass) {
    with_flight(|f| f.session.request_confirmed_neo_takeoff(true, false));
}

#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_land(_: JNIEnv, _: JClass) {
    with_flight(|f| f.session.request_land());
}

#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_goHome(_: JNIEnv, _: JClass) {
    with_flight(|f| f.session.request_go_home());
}

#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_stopHome(_: JNIEnv, _: JClass) {
    with_flight(|f| f.session.request_stop_home());
}

/// One request that only reads: what the Neo does by itself when the signal is lost.
#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_askSignalLost(_: JNIEnv, _: JClass) {
    with_flight(|f| f.session.request_signal_lost());
}

/// When it turns back by itself. Numbers out of range are brought into it.
#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_homeRules(
    _: JNIEnv,
    _: JClass,
    auto: jboolean,
    reserve_pct: jfloat,
    factor: jfloat,
    metres: jfloat,
) {
    let within = |key, value: jfloat| cometa_core::settings::within(key, value.into());
    let rules = Rules {
        auto: auto != 0,
        reserve_pct: within("home_reserve_pct", reserve_pct),
        factor: within("home_factor", factor),
        max_distance_m: within("home_dist_m", metres),
    };
    with_flight(|f| f.session.set_home_rules(rules));
}

#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_weakSignal(
    _: JNIEnv,
    _: JClass,
    weak: jboolean,
) {
    with_flight(|f| f.session.set_weak_signal(weak != 0));
}

/// The next picture as HEVC, or null after 100 ms.
#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_picture<'a>(
    env: JNIEnv<'a>,
    _: JClass<'a>,
) -> JByteArray<'a> {
    let pictures = with_flight(|f| f.pictures.clone());
    let next = match pictures {
        Some(p) => p.next(Duration::from_millis(100)),
        None => {
            std::thread::sleep(Duration::from_millis(100));
            None
        }
    };
    next.and_then(|p| env.byte_array_from_slice(&p).ok())
        .unwrap_or_else(|| JObject::null().into())
}

/// The screen has a new decoder, which knows nothing of the pictures before.
#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_restartVideo(_: JNIEnv, _: JClass) {
    with_flight(|f| f.pictures.restart());
}

/// The phone has painted one.
#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_painted(_: JNIEnv, _: JClass) {
    with_flight(|f| {
        let shared = f.session.shared();
        shared
            .worker
            .stats
            .frames_decoded
            .fetch_add(1, Ordering::Relaxed)
    });
}

#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_state(env: JNIEnv, _: JClass) -> jstring {
    let mut env = env;
    let state = with_flight(|f| state(&f.session.snapshot())).unwrap_or_default();
    java_text(&mut env, &state)
}

fn state(s: &Snapshot) -> String {
    let osd = s.osd.as_ref();
    serde_json::json!({
        "stage": s.stage.as_str(),
        "status": s.status_text,
        "error": s.error,
        "refusal": s.takeoff_refusal,
        "safe": s.dry,
        "ready": s.control_ready(),
        "waiting_release": s.awaiting_neutral,
        "landing": s.landing_active,
        "motors": s.motors_running(),
        "battery": s.battery_percent(),
        "height": osd.map(|o| o.height_m),
        "sats": osd.map(|o| o.sats),
        "distance": s.dist_home_m,
        "speed": s.speed_ms,
        "signal_lost": match &s.signal_lost {
            SignalLost::NotAsked => None,
            SignalLost::Asked => Some("asked".to_string()),
            SignalLost::NoAnswer => Some("none".to_string()),
            SignalLost::Answer(b) => Some(format!("answer {b:02X?}")),
        },
        "going_home": s.way_home.going,
        "home_countdown": s.way_home.countdown_s,
        "home_warning": s.way_home.warning,
        "turn_at": s.way_home.plan.map(|p| p.turn_at_pct),
        "reach": s.way_home.plan.map(|p| p.reach_m),
        "turn_in": s.way_home.plan.map(|p| p.left_s),
        "home": s.home.is_some_and(|h| h.homepoint_set),
        "pictures": s.video_decoded,
        "silence": s.link_age_s,
        "sticks": s.last_sticks,
    })
    .to_string()
}

/// Something came from fff4.
#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_notified(
    env: JNIEnv,
    _: JClass,
    data: JByteArray,
) {
    if let (Ok(data), Some(tx)) = (
        env.convert_byte_array(&data),
        cometa_core::sync::lock(&NOTIFY).as_ref(),
    ) {
        let _ = tx.try_send(data);
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_cancelPairing(_: JNIEnv, _: JClass) {
    CANCEL.store(true, Ordering::SeqCst);
}

/// Pairs over the link that `link` holds open: `boolean write(byte[])` and `void stage(String)`.
/// Returns the drone's Wi-Fi, or `{"error": …}`.
#[no_mangle]
pub extern "system" fn Java_io_github_topcu01_cometa_Core_pair(
    mut env: JNIEnv,
    _: JClass,
    link: JObject,
    max: jint,
) -> jstring {
    CANCEL.store(false, Ordering::SeqCst);
    let (tx, rx) = tokio::sync::mpsc::channel(256);
    *cometa_core::sync::lock(&NOTIFY) = Some(tx);
    let result = (|| {
        let vm = Arc::new(env.get_java_vm().map_err(|e| e.to_string())?);
        let link = env.new_global_ref(link).map_err(|e| e.to_string())?;
        let write = {
            let (vm, link) = (vm.clone(), link.clone());
            move |data: &[u8]| {
                let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
                let data = env.byte_array_from_slice(data).map_err(|e| e.to_string())?;
                let sent = env
                    .call_method(&link, "write", "([B)Z", &[JValue::Object(&data)])
                    .and_then(|v| v.z())
                    .map_err(|e| e.to_string())?;
                let _ = env.delete_local_ref(data);
                sent.then_some(()).ok_or("fff5 write failed".to_string())
            }
        };
        let status: ble::StatusFn = Arc::new(move |stage: &str, _: &str| {
            if let Ok(mut env) = vm.attach_current_thread() {
                if let Ok(stage) = env.new_string(stage) {
                    let _ = env.call_method(
                        &link,
                        "stage",
                        "(Ljava/lang/String;)V",
                        &[JValue::Object(&stage)],
                    );
                }
            }
        });
        let opts = BleOptions::default();
        ble::pair_over_link(
            write,
            max.max(20) as usize,
            rx,
            &opts,
            Some(status),
            &CANCEL,
        )
    })();
    *cometa_core::sync::lock(&NOTIFY) = None;
    let answer = match result {
        Ok(c) => serde_json::json!({"ssid": c.ssid, "passphrase": c.passphrase, "mac": c.mac}),
        Err(e) => serde_json::json!({ "error": e }),
    };
    java_text(&mut env, &answer.to_string())
}

#[cfg(test)]
mod tests {
    /// The string literals of a source, as they are written.
    fn literals(source: &str) -> Vec<&str> {
        source
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .flat_map(|line| line.split('"').skip(1).step_by(2))
            .collect()
    }

    /// The pilot reads Turkish: a Spanish line at the worst moment would say nothing.
    #[test]
    fn the_phone_has_words_for_all_the_core_says() {
        let rows = include_str!("../../cometa/assets/i18n/ui.tsv");
        let known: Vec<&str> = rows.lines().filter_map(|l| l.split('\t').next()).collect();
        let phone = literals(include_str!(
            "../../../android/src/io/github/topcu01/cometa/Messages.java"
        ));
        let core = include_str!("../../core/src/drivers/neo.rs");
        let core = core.split("\nmod tests").next().unwrap();
        // The reasons inside a refusal, and what this app has no button for.
        let elsewhere = |text: &str| {
            ["No tiene GPS", "No se ha dejado", "No dice por qué"]
                .iter()
                .any(|start| text.starts_with(start))
                // Begins with another reason.
                || text.starts_with('{')
                || text.contains("lista de medios")
                || text.contains("consulta de medios")
        };
        let mut seen = 0;
        for text in literals(core) {
            let key: String = text
                .split('{')
                .enumerate()
                .map(|(i, part)| match part.split_once('}') {
                    Some((_, rest)) if i > 0 => format!("~{rest}"),
                    _ => part.to_string(),
                })
                .collect();
            // A sentence for the pilot: whole or in pieces, the catalogue has it.
            let spoken = text.contains(' ')
                && (known.contains(&key.as_str())
                    || key.split(" · ").any(|part| known.contains(&part)));
            if !spoken || elsewhere(text) {
                continue;
            }
            seen += 1;
            assert!(
                phone
                    .iter()
                    .any(|start| start.len() > 5 && text.starts_with(start))
                    || text.starts_with("Batería al {"),
                "Messages.java has no Turkish for: {text}"
            );
        }
        assert!(seen > 25, "only {seen} texts found");
    }
}
