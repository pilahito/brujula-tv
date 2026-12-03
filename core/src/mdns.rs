//! Opt-in local discovery of devices already advertising ADB or media services.
//! Discovery does not pair, connect, execute commands, or follow SSDP URLs.

use mdns_sd::{Receiver, ServiceDaemon, ServiceEvent};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    net::{Ipv4Addr, SocketAddr},
    time::Duration,
};
use tokio::{net::UdpSocket, time::{timeout_at, Instant}};

const ADB: &str = "_adb._tcp.local.";
const ADB_CONNECT: &str = "_adb-tls-connect._tcp.local.";
const ADB_PAIRING: &str = "_adb-tls-pairing._tcp.local.";
const SSDP_ADDR: &str = "239.255.255.250:1900";
const MEDIA: &str = "urn:schemas-upnp-org:device:MediaRenderer:1";
const SAMSUNG: &str = "urn:samsung.com:device:RemoteControlReceiver:1";
const DIAL: &str = "urn:dial-multiscreen-org:service:dial:1";
const ROKU: &str = "roku:ecp";
const MAX_RESULTS: usize = 32;
const MAX_PACKETS: usize = 256;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscoveryKind {
    Adb,
    AdbTlsConnect,
    AdbTlsPairing,
    Tizen,
    Television,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DiscoveredDevice {
    pub kind: DiscoveryKind,
    pub name: String,
    /// Numeric LAN IPv4 address, never an advertised URL or hostname.
    pub host: String,
    /// None for inventory-only results. Pairing ports are never connect ports.
    pub port: Option<u16>,
}

/// Query only known discovery multicast groups, for 1–8 seconds.
/// A failed transport does not suppress working results from the other protocol.
pub async fn discover(timeout: Duration) -> Result<Vec<DiscoveredDevice>, String> {
    let deadline = Instant::now() + timeout.clamp(Duration::from_secs(1), Duration::from_secs(8));
    let (adb, tvs) = tokio::join!(browse_adb(deadline), browse_ssdp(deadline));
    match (adb, tvs) {
        (Ok(mut adb), Ok(tvs)) => {
            adb.extend(tvs);
            Ok(adb)
        }
        (Ok(devices), Err(_)) | (Err(_), Ok(devices)) => Ok(devices),
        (Err(adb), Err(tv)) => Err(format!("mDNS: {adb}; SSDP: {tv}")),
    }
}

struct Daemon(ServiceDaemon);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.shutdown();
    }
}

async fn browse_adb(deadline: Instant) -> Result<Vec<DiscoveredDevice>, String> {
    let daemon = Daemon(ServiceDaemon::new().map_err(|e| e.to_string())?);
    let adb = daemon.0.browse(ADB).map_err(|e| e.to_string())?;
    let connect = daemon.0.browse(ADB_CONNECT).map_err(|e| e.to_string())?;
    let pairing = daemon.0.browse(ADB_PAIRING).map_err(|e| e.to_string())?;
    let (mut adb, connect, pairing) = tokio::join!(
        collect_adb(adb, ADB, DiscoveryKind::Adb, deadline),
        collect_adb(connect, ADB_CONNECT, DiscoveryKind::AdbTlsConnect, deadline),
        collect_adb(pairing, ADB_PAIRING, DiscoveryKind::AdbTlsPairing, deadline),
    );
    adb.extend(connect);
    adb.extend(pairing);
    Ok(adb)
}

async fn collect_adb(
    rx: Receiver<ServiceEvent>,
    service: &str,
    kind: DiscoveryKind,
    deadline: Instant,
) -> Vec<DiscoveredDevice> {
    let mut keys = BTreeSet::new();
    let mut devices = Vec::new();
    for _ in 0..MAX_PACKETS {
        if Instant::now() >= deadline || devices.len() >= MAX_RESULTS {
            break;
        }
        let Ok(Ok(event)) = timeout_at(deadline, rx.recv_async()).await else {
            break;
        };
        let ServiceEvent::ServiceResolved(info) = event else {
            continue;
        };
        let suffix = format!(".{service}");
        let full = info.get_fullname();
        if !full.to_ascii_lowercase().ends_with(&suffix) || info.get_port() == 0 {
            continue;
        }
        let name = label(&full[..full.len() - suffix.len()], "Dispositivo ADB");
        for ip in info.get_addresses_v4().into_iter().filter(|ip| private_lan(*ip)) {
            let port = info.get_port();
            if keys.insert((ip, port)) {
                devices.push(DiscoveredDevice {
                    kind,
                    name: name.clone(),
                    host: ip.to_string(),
                    port: Some(port),
                });
                if devices.len() >= MAX_RESULTS {
                    break;
                }
            }
        }
    }
    devices.sort_unstable_by(|a, b| (&a.host, a.port).cmp(&(&b.host, b.port)));
    devices
}

fn private_lan(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local()
}

fn label(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-' | '(' | ')' | '/'))
        .take(64)
        .collect();
    if cleaned.trim().is_empty() {
        fallback.to_owned()
    } else {
        cleaned.trim().to_owned()
    }
}

async fn browse_ssdp(deadline: Instant) -> Result<Vec<DiscoveredDevice>, String> {
    let socket = timeout_at(deadline, UdpSocket::bind("0.0.0.0:0"))
        .await
        .map_err(|_| "Tiempo de espera al abrir SSDP".to_owned())?
        .map_err(|e| e.to_string())?;
    socket.set_multicast_ttl_v4(1).map_err(|e| e.to_string())?;
    let mut sent = false;
    for target in [SAMSUNG, MEDIA, DIAL, ROKU] {
        let msg = format!(
            "M-SEARCH * HTTP/1.1\r\nHOST: {SSDP_ADDR}\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: {target}\r\n\r\n"
        );
        match timeout_at(deadline, socket.send_to(msg.as_bytes(), SSDP_ADDR)).await {
            Ok(Ok(_)) => sent = true,
            Ok(Err(_)) => {}
            Err(_) => break,
        }
    }
    if !sent {
        return Err("No se pudo enviar el anuncio local".into());
    }
    let mut buf = [0; 4096];
    let mut devices = BTreeMap::<Ipv4Addr, DiscoveredDevice>::new();
    for _ in 0..MAX_PACKETS {
        if Instant::now() >= deadline {
            break;
        }
        let Ok(Ok((n, src))) = timeout_at(deadline, socket.recv_from(&mut buf)).await else {
            break;
        };
        let SocketAddr::V4(src) = src else {
            continue;
        };
        let ip = *src.ip();
        if n == buf.len() || !private_lan(ip) {
            continue;
        }
        let Some((kind, name)) = parse_ssdp(&buf[..n]) else {
            continue;
        };
        let old_kind = devices.get(&ip).map(|d| d.kind);
        if matches!(old_kind, Some(DiscoveryKind::Tizen))
            || (old_kind.is_none() && devices.len() >= MAX_RESULTS)
        {
            continue;
        }
        devices.insert(ip, DiscoveredDevice { kind, name, host: ip.to_string(), port: None });
    }
    Ok(devices.into_values().collect())
}

fn parse_ssdp(data: &[u8]) -> Option<(DiscoveryKind, String)> {
    let txt = std::str::from_utf8(data).ok()?;
    let mut lines = txt.lines();
    let mut status = lines.next()?.split_ascii_whitespace();
    if !matches!(status.next()?, "HTTP/1.1" | "HTTP/1.0") || status.next()? != "200" {
        return None;
    }
    let mut target = None;
    let mut server = "";
    let mut user_agent = "";
    for line in lines.take(32) {
        if line.trim().is_empty() {
            break;
        }
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let val = val.trim();
        if key.eq_ignore_ascii_case("st") {
            if target.replace(val).is_some() {
                return None;
            }
        } else if key.eq_ignore_ascii_case("server") {
            server = val;
        } else if key.eq_ignore_ascii_case("user-agent") {
            user_agent = val;
        }
        // Ignore LOCATION, USN, body, and all other unsolicited headers.
    }
    let target = target?.to_ascii_lowercase();
    let profile = format!("{server} {user_agent}").to_ascii_lowercase();
    if target.eq_ignore_ascii_case(SAMSUNG) || profile.contains("tizen") {
        return Some((DiscoveryKind::Tizen, "Samsung Smart TV (Tizen probable)".into()));
    }
    if target == ROKU {
        return Some((DiscoveryKind::Television, "Dispositivo Roku".into()));
    }
    if !target.eq_ignore_ascii_case(MEDIA) && !target.eq_ignore_ascii_case(DIAL) {
        return None;
    }
    let name = if profile.contains("webos") || profile.contains("lg smart tv") {
        "LG Smart TV (webOS probable)"
    } else if profile.contains("bravia") {
        "Sony BRAVIA"
    } else if profile.contains("samsung") && profile.contains("tv") {
        "Samsung TV"
    } else if profile.contains("tv") && profile.contains("hisense") {
        "Hisense TV"
    } else if profile.contains("tv") && profile.contains("tcl") {
        "TCL TV"
    } else if profile.contains("tv") && profile.contains("philips") {
        "Philips TV"
    } else if profile.contains("tv") || profile.contains("chromecast") {
        "TV o reproductor multimedia"
    } else {
        // A generic MediaRenderer might be a speaker or another non-TV device.
        return None;
    };
    Some((DiscoveryKind::Television, name.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssdp_device_is_inventory_only_and_urls_are_ignored() {
        let sample = b"HTTP/1.1 200 OK\r\nST: urn:samsung.com:device:RemoteControlReceiver:1\r\nLOCATION: https://example.invalid/never-fetch\r\n\r\n";
        let (kind, name) = parse_ssdp(sample).unwrap();
        assert_eq!(kind, DiscoveryKind::Tizen);
        assert!(name.contains("Samsung"));
        assert!(!name.contains("https"));
    }

    #[test]
    fn generic_devices_and_injected_headers_do_not_manufacture_tvs() {
        let unknown = b"HTTP/1.1 200 OK\r\nST: urn:schemas-upnp-org:device:MediaRenderer:1\r\nSERVER: UPnP speaker\r\n\r\nSERVER: Tizen";
        let duplicated = b"HTTP/1.1 200 OK\r\nST: roku:ecp\r\nST: urn:samsung.com:device:RemoteControlReceiver:1\r\n\r\n";
        assert!(parse_ssdp(unknown).is_none());
        assert!(parse_ssdp(duplicated).is_none());
        assert!(parse_ssdp(b"M-SEARCH * HTTP/1.1\r\nST: roku:ecp\r\n\r\n").is_none());
    }

    #[test]
    fn names_and_address_scope_are_bounded() {
        assert_eq!(label("\u{202e}<b>TV</b>\r\n", "fallback"), "bTV/b");
        assert_eq!(label("   ", "fallback"), "fallback");
        assert_eq!(label(&"z".repeat(100), "fallback").len(), 64);
        assert!(private_lan(Ipv4Addr::new(192, 168, 1, 21)));
        assert!(private_lan(Ipv4Addr::new(169, 254, 1, 21)));
        assert!(!private_lan(Ipv4Addr::new(8, 8, 8, 8)));
        assert!(!private_lan(Ipv4Addr::LOCALHOST));
    }
}

