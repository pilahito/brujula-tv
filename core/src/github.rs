//! Upstream reviewed APK downloads. This module never executes or sends APKs.
use reqwest::{redirect::Policy, Client, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;
use tempfile::TempPath;
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, sync::mpsc::Sender};

const LIMIT_APK: u64 = 128 * 1024 * 1024;
const LIMIT_JSON: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PublisherApp { FLauncher, SmartTube }

impl PublisherApp {
    pub fn repository(self) -> &'static str {
        match self {
            Self::FLauncher => "osrosal/flauncher", // CocoCR300 repository redirect
            Self::SmartTube => "yuliskov/SmartTube",
        }
    }

    pub fn package(self) -> &'static str {
        match self {
            Self::FLauncher => "me.efesser.flauncher",
            Self::SmartTube => "org.smarttube.stable",
        }
    }

    pub fn reviewed_tag(self) -> &'static str {
        match self {
            Self::FLauncher => "v2025.07.001",
            // Deliberately exclude all legacy packages, beta/debug channels
            // and future hashes until they are explicitly reviewed.
            Self::SmartTube => "32.80s",
        }
    }

    fn reviewed_asset(self, abi: &str) -> Option<(&'static str, &'static str)> {
        Some(match (self, abi) {
            (Self::FLauncher, "arm64-v8a") => ("flauncher-arm64-v8a-release.apk", "6e366d960d1c42ff923bddf86a034a231800924c0d395aefa7c448b1c4e8896f"),
            (Self::FLauncher, "armeabi-v7a") => ("flauncher-armeabi-v7a-release.apk", "467fd0befe6daa3993a8a34a3981a631858ace28b38d9836d691478af8b71e40"),
            (Self::FLauncher, "x86_64") => ("flauncher-x86_64-release.apk", "23b00fb2da7710d5f54be475875458154788e778e429545d403fbaecfdfe8cba"),
            (Self::SmartTube, "arm64-v8a") => ("SmartTube_stable_32.80_arm64-v8a.apk", "c1e1dfdf51aeadf7dc90a27ee2e28bd885dad6a4991d4b8084045a4e3a8f7ad4"),
            (Self::SmartTube, "armeabi-v7a") => ("SmartTube_stable_32.80_armeabi-v7a.apk", "f90eea37b474f848ba37e8bfc37df5ab31517aa41e12d0d38e185e62378488b8"),
            (Self::SmartTube, "x86") => ("SmartTube_stable_32.80_x86.apk", "bc0457a71df784febebf74735c1e0b2db272da65a23d5708e0e50f09d6911282"),
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
pub struct DownloadAsset {
    app: PublisherApp,
    tag: String,
    name: String,
    abi: String,
    size: u64,
    sha256: String,
    url: Url,
}

impl DownloadAsset {
    pub fn app(&self) -> PublisherApp { self.app }
    pub fn package(&self) -> &'static str { self.app.package() }
    pub fn tag(&self) -> &str { &self.tag }
    pub fn name(&self) -> &str { &self.name }
    pub fn abi(&self) -> &str { &self.abi }
    pub fn size(&self) -> u64 { self.size }
    pub fn sha256(&self) -> &str { &self.sha256 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadStage { Downloading, CheckingDigest, Downloaded }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct DownloadProgress {
    pub stage: DownloadStage,
    pub received: u64,
    pub total: u64,
}

/// Integrity-checked, not installable. Android's PackageManager must inspect
/// this precise path and the app must compare its platform-verified signer with
/// a separately reviewed certificate (never trust-on-first-download).
pub struct DownloadedApk {
    file: TempPath,
    asset: DownloadAsset,
}

impl DownloadedApk {
    pub fn path(&self) -> &Path { self.file.as_ref() }
    pub fn asset(&self) -> &DownloadAsset { &self.asset }
    pub fn sha256(&self) -> &str { self.asset.sha256() }
    pub fn package(&self) -> &'static str { self.asset.package() }

    /// The caller is the native verifier in the same application, not the
    /// network or untrusted UI. It must use the current signer, not a legacy
    /// key from Android signingCertificateHistory.
    pub async fn confirm_signer(
        self,
        identity: ArchiveIdentity<'_>,
        trusted: &SignerPin,
    ) -> Result<VerifiedApk, String> {
        if identity.path != self.path() {
            return Err("Android verificó otro archivo distinto del que descargó Nexos.".into());
        }
        check_identity(&self.asset, identity, trusted)?;
        hash_file(self.path(), &self.asset).await?;
        Ok(VerifiedApk { apk: self })
    }
}

#[derive(Clone, Copy)]
pub struct ArchiveIdentity<'a> {
    pub path: &'a Path,
    /// Exact package returned by Android PackageManager.
    pub package: &'a str,
    /// SHA-256 hashes of PackageManager's current apkContentsSigners.
    pub signer_sha256: &'a [String],
}

/// Explicit pin maintained independently of the download. No pins are derived
/// from the APK in this module and absence of a pin never permits transmission.
#[derive(Clone, Debug)]
pub struct SignerPin {
    app: PublisherApp,
    tag: String,
    sha256: String,
}

impl SignerPin {
    pub fn new(app: PublisherApp, tag: &str, sha256: &str) -> Result<Self, String> {
        if tag != app.reviewed_tag() || !looks_like_sha256(sha256) {
            return Err("Falta una huella de firma Android de confianza para esta versión.".into());
        }
        Ok(Self { app, tag: tag.into(), sha256: sha256.to_ascii_lowercase() })
    }
}

fn looks_like_sha256(v: &str) -> bool {
    v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit())
}

fn check_identity(asset: &DownloadAsset, identity: ArchiveIdentity<'_>, pin: &SignerPin) -> Result<(), String> {
    if pin.app != asset.app || pin.tag != asset.tag || identity.package != asset.package() {
        return Err("La aplicación Android o la versión no coinciden con la revisión de confianza.".into());
    }
    if identity.signer_sha256.len() != 1 || !identity.signer_sha256[0].eq_ignore_ascii_case(&pin.sha256) {
        return Err("La firma del APK no coincide con la huella Android de confianza.".into());
    }
    Ok(())
}

pub struct VerifiedApk { apk: DownloadedApk }

impl VerifiedApk {
    pub fn asset(&self) -> &DownloadAsset { self.apk.asset() }

    /// After separate user approval, obtain exactly the bytes to send. This
    /// rehashes the same bounded buffer returned to the caller, so a path
    /// replacement after verification cannot change the transferred payload.
    pub async fn bytes_for_transfer(&self) -> Result<Vec<u8>, String> {
        let asset = self.asset();
        let file = tokio::fs::File::open(self.apk.path()).await.map_err(|e| e.to_string())?;
        let mut limited = file.take(asset.size + 1);
        let mut bytes = Vec::new();
        limited.read_to_end(&mut bytes).await.map_err(|e| e.to_string())?;
        if bytes.len() as u64 != asset.size || format!("{:x}", Sha256::digest(&bytes)) != asset.sha256 {
            return Err("El archivo cambió después de la verificación; no se enviará.".into());
        }
        Ok(bytes)
    }
}

async fn hash_file(path: &Path, asset: &DownloadAsset) -> Result<(), String> {
    let file = tokio::fs::File::open(path).await.map_err(|e| e.to_string())?;
    let mut limited = file.take(asset.size + 1);
    let mut buf = vec![0; 128 * 1024];
    let mut h = Sha256::new();
    let mut bytes = 0u64;
    loop {
        let n = limited.read(&mut buf).await.map_err(|e| e.to_string())?;
        if n == 0 { break; }
        h.update(&buf[..n]);
        bytes += n as u64;
    }
    if bytes != asset.size || format!("{:x}", h.finalize()) != asset.sha256 {
        return Err("El archivo cambió durante la comprobación de su firma.".into());
    }
    Ok(())
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<GitHubAsset>,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
    state: String,
}

pub struct GitHubDownloader { client: Client }

impl GitHubDownloader {
    pub fn new() -> Result<Self, String> {
        let client = Client::builder()
            .use_rustls_tls().https_only(true)
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(180))
            .user_agent("Nexos-TV-Tools/0.1 (GitHub Releases APK verifier)")
            .redirect(Policy::custom(|hop| {
                let url = hop.url();
                let trusted = matches!(url.host_str(),
                    Some("github.com" | "release-assets.githubusercontent.com" | "objects.githubusercontent.com"));
                if hop.previous().len() >= 4 || !trusted || url.scheme() != "https"
                    || !url.username().is_empty() || url.password().is_some()
                    || url.port_or_known_default() != Some(443)
                {
                    hop.error("Redirección HTTPS de descarga no permitida.")
                } else { hop.follow() }
            }))
            .build().map_err(|e| format!("No se pudo iniciar HTTPS de GitHub: {e}"))?;
        Ok(Self { client })
    }

    /// Supply the device's actual ordered ABI list, not the processor model.
    pub async fn latest(&self, app: PublisherApp, android_abis: &[String]) -> Result<DownloadAsset, String> {
        let url = format!("https://api.github.com/repos/{}/releases/latest", app.repository());
        let mut r = self.client.get(&url).header("Accept", "application/vnd.github+json")
            .send().await.map_err(|e| format!("No se pudo consultar la versión oficial: {e}"))?
            .error_for_status().map_err(|e| format!("GitHub rechazó la consulta: {e}"))?;
        if r.url().as_str() != url {
            return Err("La consulta salió de la dirección oficial.".into());
        }
        let mut json = Vec::new();
        while let Some(chunk) = r.chunk().await.map_err(|e| e.to_string())? {
            if chunk.len() > LIMIT_JSON.saturating_sub(json.len()) {
                return Err("La respuesta de versiones supera el límite.".into());
            }
            json.extend_from_slice(&chunk);
        }
        let release = serde_json::from_slice(&json).map_err(|_| "GitHub devolvió datos de versión inválidos.")?;
        select_asset(app, android_abis, release)
    }

    /// The caller must supply its local app-private directory. The temporary
    /// output vanishes on error/cancellation/drop. A bounded, slow UI progress
    /// listener cannot block download or verification.
    pub async fn download(
        &self, asset: &DownloadAsset, private_directory: &Path,
        progress: Option<&Sender<DownloadProgress>>,
    ) -> Result<DownloadedApk, String> {
        let out = tempfile::Builder::new().prefix("nexos-tv-").suffix(".apk")
            .tempfile_in(private_directory).map_err(|e| format!("No se pudo reservar el archivo APK temporal: {e}"))?;
        let mut file = tokio::fs::File::from_std(out.reopen().map_err(|e| e.to_string())?);
        let mut r = self.client.get(asset.url.clone()).send().await
            .map_err(|_| "No se pudo descargar desde GitHub.")?
            .error_for_status().map_err(|_| "GitHub rechazó la descarga.")?;
        if r.content_length().is_some_and(|n| n != asset.size) {
            return Err("El tamaño de descarga no coincide con el publicado.".into());
        }
        let send = |stage, received| {
            if let Some(tx) = progress {
                let _ = tx.try_send(DownloadProgress { stage, received, total: asset.size });
            }
        };
        let mut bytes = 0u64;
        let mut hash = Sha256::new();
        let mut next = 0;
        send(DownloadStage::Downloading, 0);
        while let Some(chunk) = r.chunk().await.map_err(|_| "La descarga HTTPS se interrumpió.")? {
            bytes = bytes.checked_add(chunk.len() as u64).ok_or("Tamaño APK inválido.")?;
            if bytes > asset.size || bytes > LIMIT_APK {
                return Err("La descarga excede el tamaño del APK oficial.".into());
            }
            hash.update(&chunk);
            file.write_all(&chunk).await.map_err(|e| format!("No se pudo guardar el APK: {e}"))?;
            if bytes >= next {
                send(DownloadStage::Downloading, bytes);
                next = bytes + 256 * 1024;
            }
        }
        file.flush().await.map_err(|e| format!("No se pudo finalizar el APK: {e}"))?;
        drop(file);
        send(DownloadStage::CheckingDigest, bytes);
        if bytes != asset.size || format!("{:x}", hash.finalize()) != asset.sha256 {
            return Err("El SHA‑256 del archivo no coincide con la descarga revisada; se descartó.".into());
        }

        send(DownloadStage::Downloaded, bytes);
        Ok(DownloadedApk { file: out.into_temp_path(), asset: asset.clone() })
    }
}

fn select_asset(app: PublisherApp, abis: &[String], release: GitHubRelease) -> Result<DownloadAsset, String> {
    if release.draft || release.prerelease || release.tag_name != app.reviewed_tag() {
        return Err("Hay una versión oficial sin huella revisada. No se descargará desde Nexos.".into());
    }
    for abi in abis.iter().map(|x| x.trim()) {
        let Some((name, digest)) = app.reviewed_asset(abi) else { continue };
        let mut matching = release.assets.iter().filter(|a| a.name == name);
        let Some(asset) = matching.next() else { continue };
        if matching.next().is_some() || asset.state != "uploaded" || asset.size == 0 || asset.size > LIMIT_APK {
            return Err("Los metadatos del APK de GitHub son ambiguos o inválidos.".into());
        }
        if asset.digest.as_deref().and_then(|x| x.strip_prefix("sha256:")) != Some(digest) {
            return Err("GitHub no informa el SHA‑256 revisado para este APK.".into());
        }
        let expected_url = format!("https://github.com/{}/releases/download/{}/{name}", app.repository(), app.reviewed_tag());
        if asset.browser_download_url != expected_url {
            return Err("El APK no coincide con la URL oficial revisada.".into());
        }
        return Ok(DownloadAsset {
            app, tag: release.tag_name, name: name.into(), abi: abi.into(), size: asset.size,
            sha256: digest.into(), url: Url::parse(&expected_url).map_err(|e| e.to_string())?,
        });
    }
    Err("No hay un APK estable revisado para las arquitecturas que admite este televisor.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn arm_release() -> GitHubRelease {
        let app = PublisherApp::FLauncher;
        let tag = app.reviewed_tag();
        let assets = ["armeabi-v7a", "arm64-v8a"].into_iter().map(|abi| {
            let (name, digest) = app.reviewed_asset(abi).unwrap();
            GitHubAsset {
                name: name.into(), size: 8, digest: Some(format!("sha256:{digest}")),
                browser_download_url: format!("https://github.com/{}/releases/download/{tag}/{name}", app.repository()),
                state: "uploaded".into(),
            }
        }).collect();
        GitHubRelease { tag_name: tag.into(), draft: false, prerelease: false, assets }
    }

    #[test]
    fn actual_android_abi_takes_priority() {
        let abis = ["armeabi-v7a".into(), "arm64-v8a".into()];
        let a = select_asset(PublisherApp::FLauncher, &abis, arm_release()).unwrap();
        assert_eq!(a.abi(), "armeabi-v7a");
        assert!(select_asset(PublisherApp::FLauncher, &["x86".into()], arm_release()).is_err());
    }

    #[test]
    fn rejects_unreviewed_tag_hash_and_url() {
        let arm = ["arm64-v8a".into()];
        let mut r = arm_release();
        r.assets[1].digest = None;
        assert!(select_asset(PublisherApp::FLauncher, &arm, r).is_err());
        let mut r = arm_release();
        r.assets[1].browser_download_url = "https://github.com.example.org/fake.apk".into();
        assert!(select_asset(PublisherApp::FLauncher, &arm, r).is_err());
        let mut r = arm_release();
        r.tag_name = "v2026.99".into();
        assert!(select_asset(PublisherApp::FLauncher, &arm, r).is_err());
    }

    #[test]
    fn rejects_wrong_package_wrong_project_wrong_signer_and_multiple_signers() {
        let app = PublisherApp::FLauncher;
        let asset = select_asset(app, &["arm64-v8a".into()], arm_release()).unwrap();
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let pin = SignerPin::new(app, asset.tag(), &a).unwrap();
        fn identity<'a>(package: &'a str, signer_sha256: &'a [String]) -> ArchiveIdentity<'a> {
            ArchiveIdentity { path: Path::new("x.apk"), package, signer_sha256 }
        }
        assert!(check_identity(&asset, identity(app.package(), &[a.clone()]), &pin).is_ok());
        assert!(check_identity(&asset, identity("com.teamsmart.videomanager.tv", &[a.clone()]), &pin).is_err());
        assert!(check_identity(&asset, identity(app.package(), &[b.clone()]), &pin).is_err());
        assert!(check_identity(&asset, identity(app.package(), &[a.clone(), b]), &pin).is_err());
        let other = PublisherApp::SmartTube;
        let pin = SignerPin::new(other, other.reviewed_tag(), &a).unwrap();
        assert!(check_identity(&asset, identity(app.package(), &[a]), &pin).is_err());
    }
}
