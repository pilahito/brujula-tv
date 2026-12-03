//! Opt-in local Samsung Tizen remote over WSS, not an installer or debloater.
//! Protocol facts independently implemented from the device observations in
//! https://github.com/Gathin23/cleanyourtv/blob/main/docs/devices/samsung-tizen.md
//! and community interoperability notes: https://github.com/xchwarze/samsung-tv-ws-api

use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{SinkExt, StreamExt};
use rustls::{
    client::{danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier}, Resumption},
    crypto::{self, CryptoProvider},
    pki_types::{CertificateDer, ServerName, UnixTime},
    ClientConfig, DigitallySignedStruct, Error as TlsError, SignatureScheme,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddrV4, UdpSocket},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::TcpStream, time::timeout};
use tokio_rustls::{client::TlsStream, TlsConnector};
use tokio_tungstenite::{
    client_async_with_config,
    tungstenite::{protocol::WebSocketConfig, Message},
    WebSocketStream,
};

const PORT: u16 = 8002;
const MAX_REPLY: usize = 32 * 1024;
const APPROVAL: Duration = Duration::from_secs(45);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key { Up, Down, Left, Right, Select, Back, Home, VolumeUp, VolumeDown, Mute }

impl Key {
    fn wire(self) -> &'static str {
        match self {
            Self::Up => "KEY_UP", Self::Down => "KEY_DOWN",
            Self::Left => "KEY_LEFT", Self::Right => "KEY_RIGHT",
            Self::Select => "KEY_ENTER", Self::Back => "KEY_RETURN", Self::Home => "KEY_HOME",
            Self::VolumeUp => "KEY_VOLUP", Self::VolumeDown => "KEY_VOLDOWN", Self::Mute => "KEY_MUTE",
        }
    }

    fn message(self) -> Value {
        json!({
            "method": "ms.remote.control",
            "params": {
                "Cmd": "Click", "DataOfCmd": self.wire(),
                "Option": "false", "TypeOfRemote": "SendRemoteKey"
            }
        })
    }
}

type Channel = WebSocketStream<TlsStream<TcpStream>>;

pub struct Remote {
    channel: Channel,
    pin: [u8; 32],
}

impl Remote {
    /// Hex SHA-256 of the certificate pinned for this profile, not a serial
    /// number. Some TV firmware may use a shared manufacturer certificate.
    pub fn fingerprint(&self) -> String {
        self.pin.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join("")
    }

    /// Sends exactly one click. The protocol usually has no acknowledgement
    /// of UI state, so success here means a frame was delivered to the socket.
    pub async fn send(&mut self, key: Key) -> Result<(), String> {
        timeout(Duration::from_secs(5), self.channel.send(Message::Text(key.message().to_string().into())))
            .await.map_err(|_| "La TV no recibió el comando a tiempo.".to_owned())?
            .map_err(|_| "El mando se desconectó de la TV.".to_owned())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Trust {
    host: Ipv4Addr,
    pin: [u8; 32],
    token: String,
}

fn valid_host(ip: Ipv4Addr) -> bool {
    ip.is_private() && !matches!(ip.octets()[3], 0 | 255)
}

fn same_lan(host: Ipv4Addr) -> Result<SocketAddrV4, String> {
    if !valid_host(host) { return Err("Indica la IPv4 privada de la TV Samsung.".into()); }
    let dest = SocketAddrV4::new(host, PORT);
    // UDP connect selects the route without sending a packet.
    let route = UdpSocket::bind("0.0.0.0:0").map_err(|_| "No se pudo identificar la interfaz local.")?;
    route.connect(dest).map_err(|_| "No se encontró una ruta a la TV.")?;
    let local = route.local_addr().map_err(|_| "No se pudo comprobar la interfaz local.")?;
    if !matches!(local.ip(), IpAddr::V4(ip)
        if valid_host(ip) && ip != host && ip.octets()[..3] == host.octets()[..3])
    {
        return Err("Conecta el teléfono a la misma subred local que la TV. No se admiten destinos enrutados.".into());
    }
    Ok(dest)
}

fn private_perms(m: &fs::Metadata) -> bool {
    #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; m.permissions().mode() & 0o077 == 0 }
    #[cfg(not(unix))] { let _ = m; false }
}

fn private_dir(dir: &Path) -> Result<(), String> {
    let mut b = fs::DirBuilder::new();
    #[cfg(unix)] { use std::os::unix::fs::DirBuilderExt; b.mode(0o700); }
    match b.create(dir) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err("No se pudo crear el almacén privado del mando.".into()),
    }
    let m = fs::symlink_metadata(dir).map_err(|_| "No se pudo abrir el almacén del mando.")?;
    if !m.is_dir() || m.file_type().is_symlink() || !private_perms(&m) {
        return Err("El almacén del mando no es un directorio privado.".into());
    }
    Ok(())
}

fn trust_path(root: &Path, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || id.len() > 96
        || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err("Identificador de TV inválido.".into());
    }
    let m = fs::symlink_metadata(root).map_err(|_| "El almacenamiento privado no está disponible.")?;
    if !root.is_absolute() || !m.is_dir() || m.file_type().is_symlink() {
        return Err("Indica el directorio privado de la aplicación.".into());
    }
    let dir = root.join("samsung-profiles");
    private_dir(&dir)?;
    let dir = dir.join(id);
    private_dir(&dir)?;
    Ok(dir.join("trust.json"))
}

fn valid_token(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && s.bytes().all(|c| c.is_ascii_digit())
}

fn load_trust(path: &Path, host: Ipv4Addr) -> Result<Option<Trust>, String> {
    let m = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("No se pudo comprobar la autorización de Samsung.".into()),
    };
    if !m.is_file() || m.file_type().is_symlink() || !private_perms(&m) || m.len() > 2048 {
        return Err("El registro de autorización no es privado o tiene formato inválido.".into());
    }
    let file = File::open(path).map_err(|_| "No se pudo abrir la autorización de Samsung.")?;
    let mut buf = Vec::new();
    file.take(2049).read_to_end(&mut buf).map_err(|_| "No se pudo leer la autorización de Samsung.")?;
    if buf.len() > 2048 { return Err("Registro de autorización demasiado grande.".into()); }
    let t: Trust = serde_json::from_slice(&buf).map_err(|_| "Registro de autorización dañado.")?;
    if !valid_token(&t.token) || t.host != host {
        return Err("El registro no corresponde a esta IP. Vuelve a confirmar la TV en un perfil nuevo.".into());
    }
    Ok(Some(t))
}

fn persist_trust(path: &Path, trust: &Trust) -> Result<(), String> {
    let dir = path.parent().ok_or("Ruta de autorización inválida.")?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| "No se pudo preparar la autorización de Samsung.")?;
    let payload = serde_json::to_vec(trust).map_err(|_| "No se pudo codificar la autorización de Samsung.")?;
    file.write_all(&payload).and_then(|_| file.as_file().sync_all())
        .map_err(|_| "No se pudo guardar la autorización de Samsung.")?;
    file.persist_noclobber(path).map_err(|_| "Ya existe una autorización o no se pudo guardarla. No se sobrescribió.")?;
    File::open(dir).and_then(|dir| dir.sync_all()).map_err(|_| "No se pudo confirmar la persistencia de la autorización.".into())
}

#[derive(Debug)]
struct PinnedPeer {
    expected: Option<[u8; 32]>,
    observed: Arc<Mutex<Option<[u8; 32]>>>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinnedPeer {
    fn verify_server_cert(
        &self, leaf: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        let pin: [u8; 32] = Sha256::digest(leaf.as_ref()).into();
        if self.expected.is_some_and(|expected| expected != pin) {
            return Err(TlsError::General("Cambió el certificado de la TV.".into()));
        }
        *self.observed.lock().map_err(|_| TlsError::General("Huella TLS no disponible.".into()))? = Some(pin);
        Ok(ServerCertVerified::assertion())
    }

    // No CA path exists for self-signed TV certificates. Pin checks replace
    // CA/name checks, never the CertificateVerify signature in either TLS version.
    fn verify_tls12_signature(&self, msg: &[u8], cert: &CertificateDer<'_>, sig: &DigitallySignedStruct)
        -> Result<HandshakeSignatureValid, TlsError> {
        crypto::verify_tls12_signature(msg, cert, sig, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, msg: &[u8], cert: &CertificateDer<'_>, sig: &DigitallySignedStruct)
        -> Result<HandshakeSignatureValid, TlsError> {
        crypto::verify_tls13_signature(msg, cert, sig, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

fn token_value(v: &Value) -> Result<String, String> {
    let token = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.as_u64().ok_or("Token fuera de rango.")?.to_string(),
        _ => return Err("Formato de token Samsung no reconocido.".into()),
    };
    if !valid_token(&token) { return Err("Formato de token Samsung no reconocido.".into()); }
    Ok(token)
}

fn auth_token(event: &Value) -> Result<Option<String>, String> {
    let Some(data) = event.get("data") else { return Ok(None); };
    let direct = data.get("token").map(token_value).transpose()?;
    let Some(id) = data.get("id").and_then(Value::as_str) else { return Ok(direct); };
    let Some(clients) = data.get("clients").and_then(Value::as_array) else { return Ok(direct); };
    let mut own = clients.iter().filter(|c| c.get("id").and_then(Value::as_str) == Some(id));
    let nested = own.next().and_then(|c| c.get("attributes")).and_then(|a| a.get("token"))
        .map(token_value).transpose()?;
    if own.next().is_some() || matches!((&direct, &nested), (Some(a), Some(b)) if a != b) {
        return Err("La TV devolvió una autorización ambigua.".into());
    }
    Ok(direct.or(nested))
}

async fn wait_approval(ws: &mut Channel) -> Result<Option<String>, String> {
    for _ in 0..64 {
        let frame = ws.next().await.ok_or("La TV cerró el permiso del mando.")?
            .map_err(|_| "Se interrumpió el permiso del mando.")?;
        let text = match frame {
            Message::Text(s) => s,
            Message::Ping(_) => { ws.flush().await.map_err(|_| "No responde la TV.")?; continue; }
            Message::Pong(_) => continue,
            Message::Close(_) => return Err("La TV cerró el permiso del mando.".into()),
            _ => return Err("La TV devolvió un mensaje no reconocido en el permiso.".into()),
        };
        let event: Value = serde_json::from_str(text.as_ref()).map_err(|_| "La TV devolvió un mensaje de permiso inválido.")?;
        match event.get("event").and_then(Value::as_str) {
            Some("ms.channel.connect") => return auth_token(&event),
            Some("ms.channel.unauthorized" | "ms.channel.timeOut" | "ms.channel.disconnect" | "ms.error") => {
                return Err("La TV no autorizó el mando. Revisa el aviso en su pantalla.".into());
            }
            _ => {}
        }
    }
    Err("No llegó un permiso de la TV válido.".into())
}

/// Open the exact selected TV. TOFU is an explicit action; first use also
/// requires the TV to issue a token after the on-TV authorization.
pub async fn connect(root: &Path, id: &str, host: Ipv4Addr, approve_first_cert: bool) -> Result<Remote, String> {
    let dest = same_lan(host)?;
    let path = trust_path(root, id)?;
    let previous = load_trust(&path, host)?;
    if previous.is_none() && !approve_first_cert {
        return Err("Confirma el emparejamiento local y acepta el mando en la pantalla de la TV.".into());
    }
    let stream = timeout(Duration::from_secs(6), TcpStream::connect(dest)).await
        .map_err(|_| "La TV no respondió en el puerto TLS 8002.")?
        .map_err(|_| "No se pudo conectar al puerto TLS 8002 de Samsung.")?;
    let local = stream.local_addr().map_err(|_| "No se pudo confirmar la interfaz local.")?;
    if !matches!(local.ip(), IpAddr::V4(ip) if valid_host(ip) && ip.octets()[..3] == host.octets()[..3])
        || stream.peer_addr().ok() != Some(dest.into()) {
        return Err("Cambió la ruta local. No se envió el permiso.".into());
    }
    stream.set_nodelay(true).map_err(|_| "No se pudo preparar el mando.")?;
    let provider = Arc::new(crypto::ring::default_provider());
    let observed = Arc::new(Mutex::new(None));
    let expected = previous.as_ref().map(|p| p.pin);
    let verifier = PinnedPeer { expected, observed: observed.clone(), provider: provider.clone() };
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions().map_err(|_| "No hay una versión TLS segura compatible.")?
        .dangerous().with_custom_certificate_verifier(Arc::new(verifier)).with_no_client_auth();
    config.resumption = Resumption::disabled();
    config.enable_sni = false;
    let tls = timeout(Duration::from_secs(6), TlsConnector::from(Arc::new(config))
        .connect(ServerName::IpAddress(host.into()), stream)).await
        .map_err(|_| "La TV no completó la sesión TLS.")?
        .map_err(|_| "No se pudo verificar TLS de la TV. Si cambió su certificado, usa un perfil nuevo.")?;
    let pin = observed.lock().map_err(|_| "No se pudo leer la huella TLS.")?
        .ok_or("La TV no presentó un certificado válido.")?;
    if expected.is_some_and(|p| p != pin) {
        return Err("La huella TLS cambió. No se envió el token ni comando alguno.".into());
    }
    let name = STANDARD.encode("Brújula TV").replace('+', "%2B").replace('/', "%2F").replace('=', "%3D");
    let mut url = format!("wss://{host}:{PORT}/api/v2/channels/samsung.remote.control?name={name}");
    if let Some(t) = &previous { url.push_str("&token="); url.push_str(&t.token); }
    let limits = WebSocketConfig::default().max_message_size(Some(MAX_REPLY)).max_frame_size(Some(MAX_REPLY));
    let (mut channel, _) = timeout(Duration::from_secs(6), client_async_with_config(url, tls, Some(limits))).await
        .map_err(|_| "El canal de mando Samsung no respondió.")?
        .map_err(|_| "La TV no abrió su canal de mando Samsung.")?;
    let reported = timeout(APPROVAL, wait_approval(&mut channel)).await
        .map_err(|_| "No llegó el permiso de la TV. Acepta el aviso en su pantalla.")??;
    if let Some(t) = &previous {
        if reported.is_some_and(|v| v != t.token) {
            return Err("La TV cambió su token. No se sobrescribió la autorización anterior.".into());
        }
    } else {
        let token = reported.ok_or("La TV no emitió un token para este mando. No se guardó ni se enviaron teclas.")?;
        persist_trust(&path, &Trust { host, pin, token })?;
    }
    Ok(Remote { channel, pin })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ordinary_remote_buttons() {
        let buttons = [Key::Up, Key::Down, Key::Left, Key::Right, Key::Select,
            Key::Back, Key::Home, Key::VolumeUp, Key::VolumeDown, Key::Mute];
        let keys = buttons.map(Key::wire);
        assert_eq!(keys, ["KEY_UP", "KEY_DOWN", "KEY_LEFT", "KEY_RIGHT", "KEY_ENTER",
            "KEY_RETURN", "KEY_HOME", "KEY_VOLUP", "KEY_VOLDOWN", "KEY_MUTE"]);
        assert_eq!(Key::Select.message()["params"]["Cmd"], "Click");
    }

    #[test]
    fn only_private_ipv4_hosts_and_numeric_tokens() {
        for ip in ["8.8.8.8", "127.0.0.1", "192.168.10.0", "192.168.10.255"] {
            assert!(!valid_host(ip.parse().unwrap()), "{ip}");
        }
        assert!(valid_host("192.168.10.102".parse().unwrap()));
        assert!(valid_token("01827150"));
        assert!(!valid_token("123&param=next"));
    }

    #[test]
    fn token_only_from_the_approved_client() {
        let event = json!({"data":{"id":"mine","clients":[
            {"id":"other","attributes":{"token":"2222"}},
            {"id":"mine","attributes":{"token":"1234"}} ]}});
        assert_eq!(auth_token(&event).unwrap().as_deref(), Some("1234"));
        let event = json!({"data":{"id":"mine","token":"7777","clients":[{"id":"mine","attributes":{"token":"1234"}}]}});
        assert!(auth_token(&event).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn trust_is_private_bound_to_ip_and_never_replaced() {
        let root = tempfile::tempdir().unwrap();
        let path = trust_path(root.path(), "selected_tv").unwrap();
        let host = "192.168.10.102".parse().unwrap();
        persist_trust(&path, &Trust { host, pin: [1; 32], token: "12345".into() }).unwrap();
        let active = load_trust(&path, host).unwrap().unwrap();
        assert_eq!(active.pin, [1; 32]);
        assert!(private_perms(&std::fs::metadata(&path).unwrap()));
        assert!(load_trust(&path, "192.168.10.103".parse().unwrap()).is_err());
        assert!(persist_trust(&path, &Trust { host, pin: [2; 32], token: "54321".into() }).is_err());
        assert_eq!(load_trust(&path, host).unwrap().unwrap().token, "12345");
    }

    #[test]
    fn pin_mismatch_is_rejected_before_credentials() {
        let observed = Arc::new(Mutex::new(None));
        let verify = PinnedPeer { expected: Some([0; 32]), observed: observed.clone(),
            provider: Arc::new(crypto::ring::default_provider()) };
        let leaf = CertificateDer::from(vec![1, 2, 3]);
        let name = ServerName::IpAddress(Ipv4Addr::new(192, 168, 1, 2).into());
        assert!(verify.verify_server_cert(&leaf, &[], &name, &[], UnixTime::since_unix_epoch(Duration::ZERO)).is_err());
        assert!(observed.lock().unwrap().is_none());
    }
}
