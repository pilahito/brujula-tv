//! Direct ADB, only for an explicitly selected and authorized local TV.
use libadb::{auth::Authenticator, keys::{KeyName, zeroize::Zeroizing}, pairing, shell::v2,
    tls::{rustls, TlsClientConfig, TlsIdentity}, transport::tls::MaybeTls,
    AdbKey, Connection, ConnectionConfig, Feature, HostBanner, TokioTcp};
use libadb::keys::rsa::rand_core::OsRng;
use rustls::{client::{danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier}, Resumption},
    crypto::{self, CryptoProvider}, pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
    ClientConfig, DigitallySignedStruct, Error as TlsError, SignatureScheme};
use sha2::{Digest, Sha256};
use std::{fs::{self, File, OpenOptions}, io::{Read, Write}, net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    path::{Path, PathBuf}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, time::Duration};
use tokio::{net::TcpStream, time::timeout};

const FEATURES: &[Feature] = &[Feature::ShellV2];
const SHELL_MAX: usize = 2 * 1024 * 1024;
const APK_MAX: u64 = 512 * 1024 * 1024;
type Wire = MaybeTls<TokioTcp>;
type Conn = Connection<Wire>;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Mode {
    /// Strictly manual: this app authenticates to the TV, not vice versa.
    Legacy,
    /// TLS required. No downgrade after successful pairing.
    Wireless,
}

pub struct Session {
    conn: Option<Conn>,
    fingerprint: Option<String>,
}

fn endpoint(addr: SocketAddr) -> Result<Ipv4Addr, String> {
    let SocketAddr::V4(addr) = addr else { return Err("Indica la IPv4 privada de la TV.".into()); };
    let ip = *addr.ip();
    if !ip.is_private() || matches!(ip.octets()[3], 0 | 255) || addr.port() < 1024 {
        return Err("Dirección de TV o puerto ADB no permitido.".into());
    }
    // UDP connect selects a route without transmitting data. Conservative
    // same-/24 policy avoids sending ADB to routed RFC1918 addresses.
    let socket = UdpSocket::bind("0.0.0.0:0").map_err(|_| "No se pudo identificar la interfaz local.")?;
    socket.connect(addr).map_err(|_| "No se pudo resolver la ruta local a la TV.")?;
    let IpAddr::V4(local) = socket.local_addr().map_err(|_| "No se pudo comprobar la interfaz local.")?.ip() else {
        return Err("No se encontró una interfaz IPv4 local.".into());
    };
    if !local.is_private() || local == ip || local.octets()[..3] != ip.octets()[..3] {
        return Err("Conecta el teléfono a la misma subred local que la TV.".into());
    }
    Ok(ip)
}

fn private_perms(meta: &fs::Metadata) -> bool {
    #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; meta.permissions().mode() & 0o077 == 0 }
    #[cfg(not(unix))] { let _ = meta; false }
}

fn private_dir(dir: &Path) -> Result<(), String> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)] { use std::os::unix::fs::DirBuilderExt; builder.mode(0o700); }
    match builder.create(dir) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err("No se pudo crear el almacén privado de ADB.".into()),
    }
    let m = fs::symlink_metadata(dir).map_err(|_| "No se pudo abrir el almacén privado de ADB.")?;
    if !m.is_dir() || m.file_type().is_symlink() || !private_perms(&m) {
        return Err("El almacén ADB no es privado o contiene un enlace.".into());
    }
    Ok(())
}

fn profile(root: &Path, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || id.len() > 96
        || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err("Identificador de TV inválido.".into());
    }
    let m = fs::symlink_metadata(root).map_err(|_| "El almacenamiento privado no está disponible.")?;
    if !root.is_absolute() || !m.is_dir() || m.file_type().is_symlink() {
        return Err("Indica el directorio privado de la aplicación.".into());
    }
    let dir = root.join("adb-profiles");
    private_dir(&dir)?;
    let dir = dir.join(id);
    private_dir(&dir)?;
    Ok(dir)
}

fn read_private(path: &Path, max: usize) -> Result<Option<Vec<u8>>, String> {
    let m = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("No se pudo inspeccionar el almacén ADB.".into()),
    };
    if !m.is_file() || m.file_type().is_symlink() || !private_perms(&m) || m.len() > max as u64 {
        return Err("Archivo de autorización inválido o sin permisos privados.".into());
    }
    let file = File::open(path).map_err(|_| "No se pudo abrir el archivo de autorización.")?;
    let mut bytes = Vec::new();
    file.take(max as u64 + 1).read_to_end(&mut bytes).map_err(|_| "No se pudo leer el archivo de autorización.")?;
    if bytes.len() > max { return Err("Archivo de autorización demasiado grande.".into()); }
    Ok(Some(bytes))
}

fn save_new(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; opts.mode(0o600); }
    let mut file = opts.open(path).map_err(|_| "No se pudo crear el archivo de autorización; no se sobrescribió ninguno.")?;
    if file.write_all(data).and_then(|_| file.sync_all()).is_err() {
        drop(file);
        let _ = fs::remove_file(path);
        return Err("No se pudo guardar la autorización ADB.".into());
    }
    #[cfg(unix)]
    File::open(path.parent().ok_or("Ruta inválida.")?).and_then(|dir| dir.sync_all())
        .map_err(|_| "No se pudo confirmar la persistencia de la autorización ADB.".to_owned())?;
    Ok(())
}

async fn load_key(dir: &Path, generate: bool) -> Result<AdbKey, String> {
    let path = dir.join("adb-host.pk8");
    tokio::task::spawn_blocking(move || {
        let name = KeyName::new("Nexos-TV@android").map_err(|_| "Nombre de clave ADB inválido.")?;
        if let Some(data) = read_private(&path, 8192)? {
            let data = Zeroizing::new(data);
            return AdbKey::from_pkcs8_der(data.as_slice(), &mut OsRng, name)
                .map_err(|_| "La identidad ADB local no se puede leer. No se sustituyó.".into());
        }
        if !generate { return Err("Empareja esta TV primero desde su pantalla.".into()); }
        let key = AdbKey::generate(&mut OsRng, name).map_err(|_| "No se pudo generar la identidad ADB.")?;
        let der = key.to_pkcs8_der().map_err(|_| "No se pudo guardar la identidad ADB.")?;
        save_new(&path, der.as_bytes())?;
        Ok(key)
    }).await.map_err(|_| "No se pudo cargar la identidad ADB.".to_owned())?
}

async fn tcp(addr: SocketAddr, ip: Ipv4Addr) -> Result<Wire, String> {
    let stream = timeout(Duration::from_secs(8), TcpStream::connect(addr)).await
        .map_err(|_| "La TV no respondió a tiempo.")?
        .map_err(|_| "No se pudo conectar a la IP y el puerto seleccionados.")?;
    let local = stream.local_addr().map_err(|_| "No se pudo confirmar la ruta local.")?;
    if !matches!(local.ip(), IpAddr::V4(l) if l.is_private() && l.octets()[..3] == ip.octets()[..3])
        || stream.peer_addr().ok() != Some(addr)
    {
        return Err("La ruta de red cambió; no se enviaron datos ADB.".into());
    }
    stream.set_nodelay(true).map_err(|_| "No se pudo preparar la conexión ADB.")?;
    Ok(MaybeTls::plain(TokioTcp::new(stream)))
}

/// One explicit attempt, with a six-digit code provided by the TV. No code
/// is saved and the temporary pairing endpoint is not used for commands.
pub async fn pair(root: &Path, id: &str, address: SocketAddr, code: &str) -> Result<(), String> {
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err("El código debe tener seis dígitos.".into());
    }
    let ip = endpoint(address)?;
    let dir = profile(root, id)?;
    let paired = dir.join("wireless-paired-ip");
    let octets = ip.octets();
    let previous = read_private(&paired, 4)?;
    if previous.as_deref().is_some_and(|p| p != octets.as_slice()) {
        return Err("El perfil ya pertenece a otra IP. Crea un perfil nuevo.".into());
    }
    let key = load_key(&dir, true).await?;
    let mut rng = OsRng;
    let id = TlsIdentity::from_key(&key, &mut rng).map_err(|_| "No se pudo generar el certificado del cliente.")?;
    // The ephemeral pairing cert is authenticated by SPAKE2 bound to TLS.
    let tls = TlsClientConfig::adb(&id).map_err(|_| "No se pudo iniciar TLS de emparejamiento.")?;
    let mut wire = tcp(address, ip).await?;
    timeout(Duration::from_secs(30), pairing::pair(&mut wire, &tls, &key, code, &mut rng)).await
        .map_err(|_| "El emparejamiento caducó. Abre otra vez el diálogo de la TV.")?
        .map_err(|_| "No se pudo emparejar. Comprueba el código, puerto y pantalla de la TV.")?;
    if previous.is_none() { save_new(&paired, &octets)?; }
    Ok(())
}

#[derive(Debug)]
struct VerifyPin {
    expected: Option<[u8; 32]>,
    seen: Arc<Mutex<Option<[u8; 32]>>>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for VerifyPin {
    fn verify_server_cert(&self, end: &CertificateDer<'_>, _: &[CertificateDer<'_>],
        _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, TlsError> {
        let got: [u8; 32] = Sha256::digest(end.as_ref()).into();
        if self.expected.is_some_and(|pin| pin != got) {
            return Err(TlsError::General("Cambió el certificado de la TV.".into()));
        }
        *self.seen.lock().map_err(|_| TlsError::General("No se pudo verificar el certificado.".into()))? = Some(got);
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>,
        _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, TlsError> {
        Err(TlsError::General("ADB inalámbrico requiere TLS 1.3.".into()))
    }
    fn verify_tls13_signature(&self, msg: &[u8], cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, TlsError> {
        crypto::verify_tls13_signature(msg, cert, sig, &self.provider.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

fn pinned_config(key: &AdbKey, verifier: VerifyPin, ip: Ipv4Addr) -> Result<TlsClientConfig, String> {
    let cert = TlsIdentity::from_key(key, &mut OsRng).map_err(|_| "No se pudo crear el certificado del cliente.")?;
    let private = key.to_pkcs8_der().map_err(|_| "No se pudo abrir la clave del cliente.")?;
    let mut config = ClientConfig::builder_with_provider(verifier.provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13]).map_err(|_| "TLS 1.3 no está disponible.")?
        .dangerous().with_custom_certificate_verifier(Arc::new(verifier))
        .with_client_auth_cert(vec![CertificateDer::from(cert.certificate_der().to_vec())],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(private.as_bytes().to_vec())))
        .map_err(|_| "TLS no aceptó la identidad del cliente.")?;
    config.resumption = Resumption::disabled();
    config.enable_sni = false;
    Ok(TlsClientConfig::from_rustls(Arc::new(config), ServerName::IpAddress(ip.into())))
}

struct RejectCleartext;
impl Authenticator for RejectCleartext {
    type Error = &'static str;
    async fn sign(&mut self, _: &[u8]) -> Result<Vec<u8>, Self::Error> {
        Err("El endpoint pidió autenticación sin TLS.")
    }
    fn public_key(&self) -> &[u8] { &[] }
    fn offer_public_key(&self) -> bool { false }
}

struct LegacyKey<'a> { key: &'a mut AdbKey, signed: Arc<AtomicBool> }
impl Authenticator for LegacyKey<'_> {
    type Error = String;
    async fn sign(&mut self, token: &[u8]) -> Result<Vec<u8>, Self::Error> {
        let r = self.key.sign(token).await.map_err(|_| "No se pudo responder al reto ADB.".to_owned())?;
        self.signed.store(true, Ordering::Relaxed);
        Ok(r)
    }
    fn public_key(&self) -> &[u8] { self.key.public_key_wire() }
}

/// approve_first_cert must be true only after explicit user approval on the
/// trusted LAN. Legacy requires this each session. Never enable it in jobs.
pub async fn connect(root: &Path, id: &str, address: SocketAddr, mode: Mode,
    approve_first_cert: bool) -> Result<Session, String> {
    let ip = endpoint(address)?;
    if mode == Mode::Legacy && !approve_first_cert {
        return Err("ADB clásico requiere confirmación manual para cada sesión.".into());
    }
    let dir = profile(root, id)?;
    let paired = read_private(&dir.join("wireless-paired-ip"), 4)?;
    let mut key = load_key(&dir, mode == Mode::Legacy).await?;
    let pin = dir.join("wireless-peer.sha256");
    let (conn, fingerprint) = match mode {
        Mode::Legacy => {
            if paired.is_some() {
                return Err("El perfil se emparejó para TLS, no se permite pasar al modo clásico.".into());
            }
            let wire = tcp(address, ip).await?;
            let signed = Arc::new(AtomicBool::new(false));
            let auth = LegacyKey { key: &mut key, signed: signed.clone() };
            let conn = timeout(Duration::from_secs(35), Connection::connect(
                wire, auth, HostBanner::Features(FEATURES), ConnectionConfig::embedded(),
            )).await.map_err(|_| "La autorización caducó. Acepta el permiso en la TV.")?
                .map_err(|_| "La TV no autorizó el modo clásico. Revisa el puerto y acepta la clave en su pantalla.")?;
            if !signed.load(Ordering::Relaxed) {
                return Err("El daemon no exigió autorización RSA; no se usó el endpoint.".into());
            }
            (conn, None)
        }
        Mode::Wireless => {
            if paired.as_deref() != Some(ip.octets().as_slice()) {
                return Err("La IP no coincide con la TV emparejada.".into());
            }
            let old = read_private(&pin, 32)?.map(|p| <[u8; 32]>::try_from(p)
                .map_err(|_| "Huella TLS guardada inválida. No se sustituyó.")).transpose()?;
            if old.is_none() && !approve_first_cert {
                return Err("Confirma la primera conexión TLS a la TV para guardar su huella.".into());
            }
            let seen = Arc::new(Mutex::new(None));
            let verifier = VerifyPin { expected: old, seen: seen.clone(), provider: Arc::new(crypto::ring::default_provider()) };
            let tls = pinned_config(&key, verifier, ip)?;
            let wire = tcp(address, ip).await?;
            let conn = timeout(Duration::from_secs(35), Connection::connect_tls(
                wire, RejectCleartext, HostBanner::Features(FEATURES), ConnectionConfig::embedded(), &tls,
            )).await.map_err(|_| "No hubo respuesta TLS de la TV.")?
                .map_err(|_| "No se pudo autenticar la TV por TLS. Revisa el puerto o si cambió el certificado.")?;
            if !conn.transport().is_tls() { return Err("La TV no inició TLS; no se permiten comandos sin cifrar.".into()); }
            let got = seen.lock().map_err(|_| "No se pudo verificar el certificado TLS.")?
                .ok_or("La TV no presentó un certificado comprobable.")?;
            if old.is_none() { save_new(&pin, &got)?; }
            let hex = got.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join("");
            (conn, Some(hex))
        }
    };
    conn.require_feature(Feature::ShellV2)
        .map_err(|_| "La TV no ofrece Shell v2 con códigos de salida.")?;
    Ok(Session { conn: Some(conn), fingerprint })
}

async fn shell_impl(conn: &mut Conn, command: &str, apk: Option<&[u8]>) -> Result<String, String> {
    let mut rx = vec![0; 16 * 1024];
    let mut shell = v2::open(conn, command, &mut rx).await.map_err(|e| format!("Shell v2: {e}"))?;
    if let Some(apk) = apk {
        for piece in apk.chunks(32 * 1024) {
            shell.write_stdin(piece).await.map_err(|e| format!("La TV interrumpió el envío del APK: {e}"))?;
        }
    }
    shell.close_stdin().await.map_err(|e| format!("No se pudo cerrar el envío ADB: {e}"))?;
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = loop {
        let frame = shell.read_frame().await.map_err(|e| format!("La TV no confirmó el resultado: {e}"))?;
        let (target, bytes) = match frame {
            v2::Frame::Stdout(bytes) => (&mut stdout, bytes),
            v2::Frame::Stderr(bytes) => (&mut stderr, bytes),
            v2::Frame::Exit(code) => break code,
            _ => continue,
        };
        if target.len() + bytes.len() > SHELL_MAX { return Err("Respuesta de la TV demasiado grande.".into()); }
        target.extend(bytes);
    };
    shell.close().await.map_err(|e| format!("Error al cerrar la operación ADB: {e}"))?;
    if code != 0 {
        let msg = if stderr.is_empty() { stdout } else { stderr };
        let msg = String::from_utf8_lossy(&msg).trim().chars().take(500).collect::<String>();
        return Err(format!("La TV devolvió el código {code}: {msg}"));
    }
    String::from_utf8(stdout).map_err(|_| "La TV no devolvió texto UTF-8 válido.".into())
}

impl Session {
    pub fn fingerprint(&self) -> Option<&str> { self.fingerprint.as_deref() }

    /// Only call with application-generated package management commands.
    pub async fn shell(&mut self, cmd: &str) -> Result<String, String> {
        if cmd.is_empty() || cmd.len() > 4096 || cmd.chars().any(|c| c.is_control()) {
            return Err("Comando ADB no válido.".into());
        }
        self.run(cmd, None, Duration::from_secs(30)).await
    }

    /// Stream the same bytes whose digest was checked by the importer. No
    /// filename or path is accepted here, to avoid reopening a replaced APK.
    pub async fn install_bytes(&mut self, apk: &[u8]) -> Result<(), String> {
        let bytes = apk.len() as u64;
        if !(4..=APK_MAX).contains(&bytes) {
            return Err("Selecciona un APK local de hasta 512 MiB.".into());
        }
        if !apk.starts_with(b"PK\x03\x04") { return Err("El archivo no tiene una cabecera APK/ZIP válida.".into()); }
        let output = self.run(&format!("pm install -S {bytes}"), Some(apk), Duration::from_secs(600)).await?;
        if !output.lines().any(|l| l.trim() == "Success") {
            return Err("El gestor de paquetes no confirmó la instalación del APK.".into());
        }
        Ok(())
    }

    async fn run(&mut self, command: &str, apk: Option<&[u8]>, limit: Duration) -> Result<String, String> {
        let mut conn = self.conn.take().ok_or("La sesión ADB se cerró. Conéctate de nuevo.")?;
        let result = timeout(limit, shell_impl(&mut conn, command, apk)).await
            .map_err(|_| "La operación ADB caducó. Revisa el resultado en la TV.")?;
        if result.is_ok() { self.conn = Some(conn); }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_invalid_endpoints_before_routing() {
        for s in ["1.1.1.1:5555", "127.0.0.1:5555", "[::1]:5555", "192.168.10.255:5555", "192.168.10.10:80"] {
            assert!(endpoint(s.parse().unwrap()).is_err(), "{s}");
        }
    }

    #[test]
    fn reject_profile_path_traversal() {
        for id in ["../other", ".", "a/b", "a\\b", "", "a@b"] {
            assert_eq!(profile(Path::new("/no-such-root"), id).unwrap_err(), "Identificador de TV inválido.");
        }
    }

    #[test]
    fn reject_wrong_pin_before_recording_peer() {
        let seen = Arc::new(Mutex::new(None));
        let verifier = VerifyPin { expected: Some([0; 32]), seen: seen.clone(), provider: Arc::new(crypto::ring::default_provider()) };
        let cert = CertificateDer::from(vec![1, 2, 3]);
        let server = ServerName::IpAddress(Ipv4Addr::new(192, 168, 1, 2).into());
        assert!(verifier.verify_server_cert(&cert, &[], &server, &[], UnixTime::since_unix_epoch(Duration::ZERO)).is_err());
        assert!(seen.lock().unwrap().is_none());
    }
}
