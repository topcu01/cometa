//! The drone's Wi-Fi on Linux, through NetworkManager on the system bus.
//!
//! The network is added as a *volatile* profile bound to this D-Bus client: it is
//! never written to disk, and NetworkManager takes it down by itself when Cometa
//! exits or crashes. The key travels in the D-Bus message, never in an argv.
//!
//! The profile can only reach the drone: no default route, no DNS, no routes from
//! its DHCP server and no IPv6. The wired link, a VPN and the default route stay
//! as they were, unless the only way to the Internet is the adapter that joins.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use dbus::arg::{PropMap, RefArg, Variant};
use dbus::blocking::{stdintf::org_freedesktop_dbus::Properties, Connection};
use dbus::Path;

use crate::wifi::{normalize_mac, verify_association, Association, WlanLink};

const SERVICE: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const ACCESS_POINT: &str = "org.freedesktop.NetworkManager.AccessPoint";
const IP4: &str = "org.freedesktop.NetworkManager.IP4Config";
const CALL_TIMEOUT: Duration = Duration::from_secs(5);

/// Picks the adapter by name when the computer has several.
pub const DEVICE_ENV: &str = "COMETA_WIFI_DEVICE";
pub const PROFILE_NAME: &str = "Cometa (dron)";

const DEVICE_TYPE_WIFI: u32 = 2;
/// NMDeviceState: below this one the adapter is unmanaged or switched off.
const DEVICE_DISCONNECTED: u32 = 30;
const ACTIVE_ACTIVATED: u32 = 2;
const REJOIN_EVERY: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct WifiDevice {
    pub path: String,
    pub name: String,
    pub state: u32,
    /// Profile to go back to on close (settings path), if it was on a network.
    pub previous: Option<String>,
    /// The computer reaches the Internet through this adapter.
    pub primary: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Profile {
    pub ssid: String,
    pub passphrase: String,
    pub bssid: [u8; 6],
}

/// What the join needs from NetworkManager; the tests put a fake behind it.
pub(crate) trait Manager: Send {
    fn wifi_devices(&self) -> Result<Vec<WifiDevice>, String>;
    /// Starts joining and returns the active connection.
    fn join(&self, device: &WifiDevice, profile: &Profile) -> Result<String, String>;
    /// NMActiveConnectionState, or None once NetworkManager dropped it.
    fn active_state(&self, active: &str) -> Option<u32>;
    fn association(&self, device: &WifiDevice) -> (Association, Option<u8>);
    fn addresses(&self, device: &WifiDevice) -> Vec<String>;
    fn restore(&self, device: &WifiDevice, active: &str) -> Result<(), String>;
}

/// An idle adapter first, then one the Internet does not depend on.
pub(crate) fn choose_device<'a>(
    devices: &'a [WifiDevice],
    wanted: Option<&str>,
) -> Option<&'a WifiDevice> {
    devices
        .iter()
        .filter(|d| d.state >= DEVICE_DISCONNECTED)
        .filter(|d| wanted.is_none_or(|name| d.name == name))
        .min_by_key(|d| (d.primary, d.previous.is_some(), d.name.clone()))
}

fn mac_bytes(mac: &str) -> Option<[u8; 6]> {
    let clean = normalize_mac(mac)?;
    let hex: String = clean.chars().filter(char::is_ascii_hexdigit).collect();
    let mut out = [0u8; 6];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

pub(crate) struct Link {
    manager: Box<dyn Manager>,
    device: WifiDevice,
    profile: Profile,
    active: String,
    closed: bool,
    next_rejoin: Option<Instant>,
}

impl Link {
    /// Joins the paired drone and returns once its access point is verified and
    /// this adapter has an address from it. Any failure puts the network back.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn connect(
        manager: Box<dyn Manager>,
        wanted: Option<&str>,
        ssid: &str,
        passphrase: &str,
        expected_mac: &str,
        timeout: Duration,
        route_ip: &dyn Fn() -> Option<String>,
        cancel: &AtomicBool,
    ) -> Result<(Self, String), String> {
        let bssid = mac_bytes(expected_mac)
            .ok_or_else(|| "Faltan datos del emparejamiento · Empareja de nuevo".to_string())?;
        let devices = manager.wifi_devices()?;
        let device = choose_device(&devices, wanted)
            .cloned()
            .ok_or("Este ordenador no tiene Wi-Fi o está apagado")?;
        let profile = Profile {
            ssid: ssid.into(),
            passphrase: passphrase.into(),
            bssid,
        };
        let active = manager.join(&device, &profile)?;
        // From here on every way out goes through Drop, which restores the network.
        let link = Self {
            manager,
            device,
            profile,
            active,
            closed: false,
            next_rejoin: None,
        };
        let deadline = Instant::now() + timeout;
        let mut why = String::new();
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err("Conexión Wi-Fi cancelada".into());
            }
            match link.manager.active_state(&link.active) {
                Some(ACTIVE_ACTIVATED) => match link.verified_ip(expected_mac, route_ip) {
                    Ok(ip) => return Ok((link, ip)),
                    Err(reason) => why = reason,
                },
                Some(_) => {}
                None => {
                    return Err(
                        "No se pudo entrar en su Wi-Fi · Acércate al dron y vuelve a intentarlo"
                            .into(),
                    )
                }
            }
            if Instant::now() >= deadline {
                return Err(if why.is_empty() {
                    "El dron no da dirección de red · Comprueba que está encendido y con la app de DJI cerrada".into()
                } else {
                    format!("No se pudo entrar en su Wi-Fi · {why}")
                });
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// The route to the drone must leave through the address this adapter got:
    /// another network with the same range would otherwise receive the orders.
    fn verified_ip(
        &self,
        expected_mac: &str,
        route_ip: &dyn Fn() -> Option<String>,
    ) -> Result<String, String> {
        let (association, _) = self.manager.association(&self.device);
        verify_association(&self.profile.ssid, expected_mac, Some(&association))?;
        let ip = route_ip().ok_or("El dron no da dirección de red")?;
        if self.manager.addresses(&self.device).contains(&ip) {
            Ok(ip)
        } else {
            Err("Otra red de este ordenador usa las mismas direcciones que el dron".into())
        }
    }

    /// NetworkManager drops the profile if the drone goes out of range. While a
    /// session is open, ask for it again without waiting for the result.
    pub(crate) fn rejoin_if_needed(&mut self, session_active: bool) {
        if self.closed || !session_active || self.manager.active_state(&self.active).is_some() {
            return;
        }
        let now = Instant::now();
        if self.next_rejoin.is_some_and(|at| now < at) {
            return;
        }
        self.next_rejoin = Some(now + REJOIN_EVERY);
        match self.manager.join(&self.device, &self.profile) {
            Ok(active) => {
                self.active = active;
                crate::logbuf::info("wifi", "networkmanager_rejoin_started");
            }
            Err(e) => crate::logbuf::warn("wifi", &format!("networkmanager_rejoin_failed {e}")),
        }
    }

    /// Signal of the drone's access point, for the link readings.
    pub(crate) fn reading(&self) -> WlanLink {
        let (association, strength) = self.manager.association(&self.device);
        let ours = association.ssid.as_deref() == Some(self.profile.ssid.as_str());
        WlanLink {
            signal: strength.filter(|_| ours),
            ..Default::default()
        }
    }

    pub(crate) fn close(&mut self) {
        if std::mem::replace(&mut self.closed, true) {
            return;
        }
        if let Err(e) = self.manager.restore(&self.device, &self.active) {
            crate::logbuf::warn("wifi", &format!("networkmanager_restore_failed {e}"));
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.close();
    }
}

fn boxed<T: RefArg + 'static>(value: T) -> Variant<Box<dyn RefArg>> {
    Variant(Box::new(value))
}

fn section<const N: usize>(entries: [(&str, Variant<Box<dyn RefArg>>); N]) -> PropMap {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect()
}

pub(crate) type SettingsMap = std::collections::HashMap<&'static str, PropMap>;

pub(crate) fn profile_settings(device: &str, profile: &Profile) -> SettingsMap {
    let text = |s: &str| boxed(s.to_string());
    SettingsMap::from([
        (
            "connection",
            section([
                ("id", text(PROFILE_NAME)),
                ("type", text("802-11-wireless")),
                ("interface-name", text(device)),
                ("autoconnect", boxed(false)),
            ]),
        ),
        (
            "802-11-wireless",
            section([
                ("ssid", boxed(profile.ssid.as_bytes().to_vec())),
                ("mode", text("infrastructure")),
                // The Neo does not always announce its name.
                ("hidden", boxed(true)),
                // Never another drone that happens to use the same name.
                ("bssid", boxed(profile.bssid.to_vec())),
                // 2 = off: power saving adds latency to video and sticks.
                ("powersave", boxed(2u32)),
            ]),
        ),
        (
            "802-11-wireless-security",
            section([
                ("key-mgmt", text("wpa-psk")),
                ("psk", text(&profile.passphrase)),
            ]),
        ),
        (
            "ipv4",
            section([
                ("method", text("auto")),
                ("never-default", boxed(true)),
                ("ignore-auto-dns", boxed(true)),
                ("ignore-auto-routes", boxed(true)),
            ]),
        ),
        ("ipv6", section([("method", text("disabled"))])),
    ])
}

/// NetworkManager on the system bus. The connection is private on purpose: the
/// profile lives exactly as long as it does.
pub(crate) struct SystemManager {
    bus: Connection,
}

impl SystemManager {
    pub(crate) fn open() -> Result<Self, String> {
        let bus = dbus::channel::Channel::get_private(dbus::channel::BusType::System)
            .map_err(|e| format!("NetworkManager no responde: {e}"))?;
        Ok(Self { bus: bus.into() })
    }

    fn get<T: for<'a> dbus::arg::Get<'a> + 'static>(
        &self,
        path: &str,
        interface: &str,
        name: &str,
    ) -> Option<T> {
        self.bus
            .with_proxy(SERVICE, path, CALL_TIMEOUT)
            .get(interface, name)
            .ok()
    }

    fn path(&self, path: &str, interface: &str, name: &str) -> Option<String> {
        self.get::<Path<'static>>(path, interface, name)
            .map(|p| p.to_string())
            .filter(|p| p != "/")
    }
}

impl Manager for SystemManager {
    fn wifi_devices(&self) -> Result<Vec<WifiDevice>, String> {
        let (paths,): (Vec<Path<'static>>,) = self
            .bus
            .with_proxy(SERVICE, ROOT, CALL_TIMEOUT)
            .method_call(SERVICE, "GetDevices", ())
            .map_err(|e| format!("NetworkManager no responde: {e}"))?;
        let primary = self.path(ROOT, SERVICE, "PrimaryConnection");
        Ok(paths
            .iter()
            .filter(|p| self.get::<u32>(p, DEVICE, "DeviceType") == Some(DEVICE_TYPE_WIFI))
            .map(|p| {
                let active = self.path(p, DEVICE, "ActiveConnection");
                WifiDevice {
                    path: p.to_string(),
                    name: self.get(p, DEVICE, "Interface").unwrap_or_default(),
                    state: self.get(p, DEVICE, "State").unwrap_or(0),
                    previous: active
                        .as_deref()
                        .and_then(|a| self.path(a, ACTIVE, "Connection")),
                    primary: active.is_some() && active == primary,
                }
            })
            .collect())
    }

    fn join(&self, device: &WifiDevice, profile: &Profile) -> Result<String, String> {
        let options = section([
            ("persist", boxed("volatile".to_string())),
            ("bind-activation", boxed("dbus-client".to_string())),
        ]);
        let (_, active, _): (Path<'static>, Path<'static>, PropMap) = self
            .bus
            .with_proxy(SERVICE, ROOT, Duration::from_secs(10))
            .method_call(
                SERVICE,
                "AddAndActivateConnection2",
                (
                    profile_settings(&device.name, profile),
                    Path::from(device.path.clone()),
                    Path::from("/"),
                    options,
                ),
            )
            .map_err(|e| {
                format!(
                    "NetworkManager no deja entrar en su Wi-Fi: {}",
                    e.name().unwrap_or("?")
                )
            })?;
        Ok(active.to_string())
    }

    fn active_state(&self, active: &str) -> Option<u32> {
        // 4 = deactivated: the object lives on for a moment.
        self.get(active, ACTIVE, "State").filter(|s| *s < 4)
    }

    fn association(&self, device: &WifiDevice) -> (Association, Option<u8>) {
        let Some(ap) = self.path(&device.path, WIRELESS, "ActiveAccessPoint") else {
            return Default::default();
        };
        let association = Association {
            ssid: self
                .get::<Vec<u8>>(&ap, ACCESS_POINT, "Ssid")
                .map(|raw| String::from_utf8_lossy(&raw).into_owned()),
            bssid: self.get(&ap, ACCESS_POINT, "HwAddress"),
        };
        (association, self.get(&ap, ACCESS_POINT, "Strength"))
    }

    fn addresses(&self, device: &WifiDevice) -> Vec<String> {
        let Some(config) = self.path(&device.path, DEVICE, "Ip4Config") else {
            return Vec::new();
        };
        self.get::<Vec<PropMap>>(&config, IP4, "AddressData")
            .unwrap_or_default()
            .iter()
            .filter_map(|entry| Some(entry.get("address")?.0.as_str()?.to_string()))
            .collect()
    }

    fn restore(&self, device: &WifiDevice, active: &str) -> Result<(), String> {
        let root = self.bus.with_proxy(SERVICE, ROOT, CALL_TIMEOUT);
        if let Some(previous) = &device.previous {
            // Taking the adapter for the previous network drops the volatile one.
            let back: Result<(Path<'static>,), _> = root.method_call(
                SERVICE,
                "ActivateConnection",
                (
                    Path::from(previous.clone()),
                    Path::from(device.path.clone()),
                    Path::from("/"),
                ),
            );
            if back.is_ok() {
                return Ok(());
            }
        }
        if self.active_state(active).is_none() {
            return Ok(());
        }
        root.method_call(
            SERVICE,
            "DeactivateConnection",
            (Path::from(active.to_string()),),
        )
        .map_err(|e| e.name().unwrap_or("?").to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    const MAC: &str = "02:00:00:00:00:01";

    #[derive(Default)]
    struct State {
        devices: Vec<WifiDevice>,
        joined: Vec<String>,
        restored: Vec<(String, Option<String>)>,
        active: Option<u32>,
        bssid: String,
        addresses: Vec<String>,
    }

    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<State>>);

    impl Manager for Fake {
        fn wifi_devices(&self) -> Result<Vec<WifiDevice>, String> {
            Ok(self.0.lock().unwrap().devices.clone())
        }
        fn join(&self, device: &WifiDevice, _: &Profile) -> Result<String, String> {
            let mut s = self.0.lock().unwrap();
            s.joined.push(device.name.clone());
            Ok(format!("/active/{}", s.joined.len()))
        }
        fn active_state(&self, _: &str) -> Option<u32> {
            self.0.lock().unwrap().active
        }
        fn association(&self, _: &WifiDevice) -> (Association, Option<u8>) {
            let s = self.0.lock().unwrap();
            let association = Association {
                ssid: Some("NEO-TEST".into()),
                bssid: Some(s.bssid.clone()),
            };
            (association, Some(70))
        }
        fn addresses(&self, _: &WifiDevice) -> Vec<String> {
            self.0.lock().unwrap().addresses.clone()
        }
        fn restore(&self, device: &WifiDevice, _: &str) -> Result<(), String> {
            let entry = (device.name.clone(), device.previous.clone());
            self.0.lock().unwrap().restored.push(entry);
            Ok(())
        }
    }

    fn device(name: &str, previous: Option<&str>, primary: bool) -> WifiDevice {
        WifiDevice {
            path: format!("/device/{name}"),
            name: name.into(),
            state: if previous.is_some() { 100 } else { 30 },
            previous: previous.map(Into::into),
            primary,
        }
    }

    fn ready() -> Fake {
        let fake = Fake::default();
        *fake.0.lock().unwrap() = State {
            devices: vec![device("wlan0", Some("/settings/home"), false)],
            active: Some(ACTIVE_ACTIVATED),
            bssid: MAC.into(),
            addresses: vec!["192.168.2.20".into()],
            ..Default::default()
        };
        fake
    }

    fn connect(fake: &Fake, route: Option<&str>) -> Result<(Link, String), String> {
        let route = route.map(str::to_string);
        Link::connect(
            Box::new(fake.clone()),
            None,
            "NEO-TEST",
            "not-a-real-key",
            MAC,
            Duration::from_millis(250),
            &|| route.clone(),
            &AtomicBool::new(false),
        )
    }

    #[test]
    fn the_adapter_that_carries_the_internet_is_the_last_choice() {
        let mut devices = vec![
            device("wlan0", Some("/s/1"), true),
            device("wlan1", Some("/s/2"), false),
        ];
        assert_eq!(choose_device(&devices, None).unwrap().name, "wlan1");
        devices.push(device("wlan2", None, false));
        assert_eq!(choose_device(&devices, None).unwrap().name, "wlan2");
        assert_eq!(
            choose_device(&devices, Some("wlan0")).unwrap().name,
            "wlan0"
        );
        assert!(choose_device(&devices, Some("eth0")).is_none());
        devices.iter_mut().for_each(|d| d.state = 20);
        assert!(choose_device(&devices, None).is_none());
    }

    #[test]
    fn the_profile_reaches_the_drone_and_nothing_else() {
        let profile = Profile {
            ssid: "NEO-TEST".into(),
            passphrase: "not-a-real-key".into(),
            bssid: mac_bytes(MAC).unwrap(),
        };
        let settings = profile_settings("wlan1", &profile);
        let flag = |group: &str, key: &str| settings[group][key].0.as_i64().unwrap();
        assert_eq!(flag("ipv4", "never-default"), 1);
        assert_eq!(flag("ipv4", "ignore-auto-dns"), 1);
        assert_eq!(flag("ipv4", "ignore-auto-routes"), 1);
        assert_eq!(flag("connection", "autoconnect"), 0);
        assert_eq!(settings["ipv6"]["method"].0.as_str(), Some("disabled"));
        assert_eq!(
            settings["connection"]["interface-name"].0.as_str(),
            Some("wlan1")
        );
        let bssid = dbus::arg::cast::<Vec<u8>>(&settings["802-11-wireless"]["bssid"].0);
        assert_eq!(bssid, Some(&vec![2, 0, 0, 0, 0, 1]));
    }

    #[test]
    fn joining_and_closing_gives_the_previous_network_back_once() {
        let fake = ready();
        let (mut link, ip) = connect(&fake, Some("192.168.2.20")).unwrap();
        assert_eq!(ip, "192.168.2.20");
        assert!(link.reading().signal.is_some());
        link.close();
        drop(link);
        let restored = fake.0.lock().unwrap().restored.clone();
        assert_eq!(
            restored,
            [("wlan0".to_string(), Some("/settings/home".to_string()))]
        );
    }

    #[test]
    fn every_failure_gives_the_previous_network_back() {
        let refused = ready();
        refused.0.lock().unwrap().active = None;
        let other_drone = ready();
        other_drone.0.lock().unwrap().bssid = "02:00:00:00:00:99".into();
        let same_range_elsewhere = ready();
        same_range_elsewhere.0.lock().unwrap().addresses.clear();
        for fake in [refused, other_drone, same_range_elsewhere] {
            assert!(connect(&fake, Some("192.168.2.20")).is_err());
            assert_eq!(fake.0.lock().unwrap().restored.len(), 1);
        }
    }

    #[test]
    fn without_a_paired_address_nothing_is_joined() {
        let fake = ready();
        let result = Link::connect(
            Box::new(fake.clone()),
            None,
            "NEO-TEST",
            "not-a-real-key",
            "",
            Duration::ZERO,
            &|| None,
            &AtomicBool::new(false),
        );
        assert!(result.is_err());
        assert!(fake.0.lock().unwrap().joined.is_empty());
    }

    #[test]
    fn a_dropped_link_is_asked_for_again_only_during_a_session_and_not_in_a_loop() {
        let fake = ready();
        let (mut link, _) = connect(&fake, Some("192.168.2.20")).unwrap();
        link.rejoin_if_needed(true);
        assert_eq!(fake.0.lock().unwrap().joined.len(), 1, "still joined");
        fake.0.lock().unwrap().active = None;
        link.rejoin_if_needed(false);
        assert_eq!(fake.0.lock().unwrap().joined.len(), 1, "no session");
        link.rejoin_if_needed(true);
        link.rejoin_if_needed(true);
        assert_eq!(fake.0.lock().unwrap().joined.len(), 2);
        link.close();
        link.rejoin_if_needed(true);
        assert_eq!(fake.0.lock().unwrap().joined.len(), 2, "closed");
    }

    /// Against a real NetworkManager and an access point that plays the drone:
    /// COMETA_TEST_AP="ssid,passphrase,bssid", COMETA_TEST_HOLD_S=<seconds joined>.
    #[test]
    #[ignore = "needs NetworkManager and a test access point"]
    fn join_and_leave_a_test_access_point() {
        let ap = std::env::var("COMETA_TEST_AP").expect("COMETA_TEST_AP");
        let ap: Vec<&str> = ap.split(',').collect();
        let hold = std::env::var("COMETA_TEST_HOLD_S").map_or(0, |v| v.parse().unwrap());
        let (mut link, ip) = Link::connect(
            Box::new(SystemManager::open().unwrap()),
            None,
            ap[0],
            ap[1],
            ap[2],
            Duration::from_secs(20),
            &|| crate::wifi::local_drone_subnet_ip(crate::swudp::DRONE_IP),
            &AtomicBool::new(false),
        )
        .unwrap();
        println!("joined {ip} on {} {:?}", link.device.name, link.reading());
        std::thread::sleep(Duration::from_secs(hold));
        link.close();
    }
}
