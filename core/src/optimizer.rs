//! Typed, reversible Android TV settings. No free-form shell reaches the UI.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")] Policy(String),
    #[error("ADB: {0}")] Adb(String),
    #[error("Diario: {0}")] Io(#[from] std::io::Error),
    #[error("Formato del diario: {0}")] Json(#[from] serde_json::Error),
}
pub type Result<T> = std::result::Result<T, Error>;
#[allow(async_fn_in_trait)]
pub trait Shell { async fn shell(&mut self, command: &str) -> std::result::Result<String, String>; }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Brand { #[default] GoogleBase, Sony, Xiaomi, TclPhilips }
const GOOGLE: &[&str] = &["com.google.android.tvrecommendations", "com.google.android.gms.analytics",
    "com.google.android.feedback", "com.google.android.partnersetup", "com.android.providers.partnerbookmarks",
    "com.google.android.apps.tv.launcherx", "com.google.android.tvlauncher"];
const SONY: &[&str] = &["com.sony.dtv.demomode", "com.sony.dtv.b2b.hotelmode", "com.sony.dtv.osat.video", "com.sony.dtv.scrcpy"];
const XIAOMI: &[&str] = &["com.mitv.tvhome", "com.xiaomi.mitv.updateservice", "com.xiaomi.statistic", "com.mitv.appstore"];
const TCL_PHILIPS: &[&str] = &["com.tcl.partner.ads", "com.tcl.initsetup", "org.droidtv.nettv"];
const HOME: &[&str] = &["com.google.android.apps.tv.launcherx", "com.google.android.tvlauncher", "com.mitv.tvhome"];
pub const FLAUNCHER: &str = "me.efesser.flauncher";
pub const SMARTTUBE: &[&str] = &["com.liskovsoft.smarttubetv.beta", "com.teamsmart.videomanager.tv", "org.smarttube.stable", "org.smarttube.beta"];

impl Brand {
    pub fn from_manufacturer(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "sony" => Self::Sony, "xiaomi" | "mitv" => Self::Xiaomi,
            "tcl" | "philips" | "tp vision" => Self::TclPhilips, _ => Self::GoogleBase,
        }
    }
    fn packages(self) -> impl Iterator<Item = &'static str> {
        GOOGLE.iter().copied().chain(match self {
            Self::Sony => SONY, Self::Xiaomi => XIAOMI, Self::TclPhilips => TCL_PHILIPS, _ => &[],
        }.iter().copied())
    }
}
const PROTECTED: &[&str] = &["com.google.android.partnersetup", "com.sony.dtv.b2b.hotelmode",
    "com.sony.dtv.osat.video", "com.sony.dtv.scrcpy", "com.xiaomi.mitv.updateservice", "com.tcl.initsetup", "org.droidtv.nettv"];
const ANIM: &[&str] = &["window_animation_scale", "transition_animation_scale", "animator_duration_scale"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Package { key: String, before: u8, after: u8 },
    Animation { key: String, before: Option<String>, after: String },
}
#[derive(Debug, Clone, Serialize)]
pub struct Item { pub package: String, pub allowed: bool, pub reason: Option<&'static str> }
#[derive(Debug, Clone, Serialize)]
pub struct Plan { pub changes: Vec<Change>, pub available: Vec<Item>, pub blocked: Vec<Item> }
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Journal { identity: String, changes: Vec<Change> }

fn policy(message: impl Into<String>) -> Error { Error::Policy(message.into()) }
async fn cmd(s: &mut impl Shell, text: &str) -> Result<String> { s.shell(text).await.map_err(Error::Adb) }

pub async fn inspect(s: &mut impl Shell) -> Result<BTreeSet<String>> {
    let output = cmd(s, "pm list packages --user 0").await?;
    let ids: BTreeSet<_> = output.lines().filter_map(|l| l.trim().strip_prefix("package:"))
        .filter(|id| id.len() <= 180 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._".contains(&b)))
        .map(str::to_owned).collect();
    if ids.is_empty() { return Err(policy("El televisor no devolvió inventario del usuario principal.")); }
    Ok(ids)
}
async fn home_ok(s: &mut impl Shell, installed: &BTreeSet<String>) -> Result<bool> {
    if !installed.contains(FLAUNCHER) { return Ok(false); }
    let output = cmd(s, "cmd package resolve-activity --brief --user 0 -a android.intent.action.MAIN -c android.intent.category.HOME").await?;
    Ok(output.lines().rev().map(str::trim).any(|line| line.split_once('/').is_some_and(|(pkg, act)| pkg == FLAUNCHER && !act.is_empty())))
}
fn known_pkg(pkg: &str) -> bool { [GOOGLE, SONY, XIAOMI, TCL_PHILIPS].iter().any(|ids| ids.contains(&pkg)) }
async fn pkg_state(s: &mut impl Shell, key: &str) -> Result<u8> {
    if !known_pkg(key) { return Err(policy("Paquete no reconocido.")); }
    let out = cmd(s, &format!("dumpsys package {key}")).await?;
    out.lines().filter_map(|l| l.trim().strip_prefix("User 0:")).flat_map(str::split_ascii_whitespace)
        .find_map(|p| p.strip_prefix("enabled=")).and_then(|v| v.parse::<u8>().ok()).filter(|v| *v <= 4)
        .ok_or_else(|| policy(format!("No se pudo leer el estado exacto de {key}.")))
}
async fn anim_state(s: &mut impl Shell, key: &str) -> Result<Option<String>> {
    if !ANIM.contains(&key) { return Err(policy("Ajuste de animación desconocido.")); }
    let out = cmd(s, &format!("settings get global {key}")).await?;
    let val = out.trim();
    if val == "null" { return Ok(None); }
    if !valid_scale(val) { return Err(policy(format!("Valor inesperado para {key}."))); }
    Ok(Some(val.to_owned()))
}
fn valid_scale(val: &str) -> bool {
    !val.is_empty() && val.len() <= 24 && val.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && val.parse::<f64>().is_ok_and(|v| (0.0..=100.0).contains(&v))
}
fn same_scale(current: Option<&str>, target: Option<&str>) -> bool {
    match (current, target) {
        (None, None) => true,
        (Some(a), Some(b)) => a.parse::<f64>().ok() == b.parse::<f64>().ok(),
        _ => false,
    }
}
pub async fn preview(s: &mut impl Shell, brand: Brand, selected: &[String], fluid: bool, allow_launcher: bool) -> Result<Plan> {
    if selected.len() > 25 { return Err(policy("Demasiados paquetes marcados.")); }
    let installed = inspect(s).await?;
    let home = if allow_launcher && selected.iter().any(|p| HOME.contains(&p.as_str())) { home_ok(s,&installed).await? } else { false };
    let allowed: BTreeSet<_> = brand.packages().collect();
    let mut plan = Plan { changes: vec![], available: vec![], blocked: vec![] };
    for key in allowed {
        if !installed.contains(key) { continue; }
        let reason = if PROTECTED.contains(&key) { Some("Protegido: puede afectar a funciones del fabricante o actualizaciones.") }
            else if HOME.contains(&key) && !home { Some("Requiere FLauncher instalado y seleccionado como Inicio, además de permiso explícito.") }
            else { None };
        let row=Item {package:key.to_owned(), allowed:reason.is_none(), reason};
        if selected.iter().any(|p|p==key) {
            if reason.is_some() { plan.blocked.push(row.clone()); }
            else {
                let before=pkg_state(s,key).await?;
                if before <= 1 { plan.changes.push(Change::Package { key:key.to_owned(), before, after:3 }); }
            }
        }
        plan.available.push(row);
    }
    for p in selected {
        if !plan.available.iter().any(|i|i.package==*p) {
            plan.blocked.push(Item { package:p.clone(),allowed:false,reason:Some("No instalado o no permitido para este perfil.") });
        }
    }
    if fluid {
        for key in ANIM {
            let before=anim_state(s,key).await?;
            if !same_scale(before.as_deref(),Some("0.5")) { plan.changes.push(Change::Animation { key:key.to_string(),before,after:"0.5".into() }); }
        }
    }
    Ok(plan)
}
fn get_journal(path: &Path, id: &str) -> Result<Journal> {
    match std::fs::read(path) {
        Ok(b) if b.len() < 200_000 => {
            let j:Journal=serde_json::from_slice(&b)?;
            if j.identity != id { Err(policy("El diario pertenece a otro televisor.")) } else { Ok(j) }
        }
        Ok(_) => Err(policy("Diario demasiado grande.")),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound => Ok(Journal { identity:id.into(), changes:vec![] }),
        Err(e) => Err(e.into())
    }
}
fn write_journal(path: &Path,j:&Journal) -> Result<()> {
    use std::io::Write;
    let parent=path.parent().ok_or_else(|| policy("Ubicación de diario inválida."))?;
    let mut f=tempfile::NamedTempFile::new_in(parent)?;
    f.write_all(&serde_json::to_vec(j)?)?;
    f.as_file().sync_all()?;
    f.persist(path).map_err(|e|e.error)?;
    std::fs::File::open(parent)?.sync_all()?;
    Ok(())
}
fn key(c:&Change) -> &str { match c { Change::Package{key,..}|Change::Animation{key,..}=>key } }
async fn change(s:&mut impl Shell,c:&Change,restore:bool)->Result<bool> {
    match c {
        Change::Package{key,before,after} if known_pkg(key) && !PROTECTED.contains(&key.as_str()) && *before<=1 && *after==3 => {
            let current=pkg_state(s,key).await?;
            let (origin,target)=if restore { (*after,*before) } else { (*before,*after) };
            if current==target { return Ok(false); }
            if current!=origin { return Err(policy(format!("{key} cambió desde la vista previa."))); }
            if !restore && HOME.contains(&key.as_str()) {
                let installed=inspect(s).await?;
                if !home_ok(s,&installed).await? { return Err(policy("FLauncher dejó de ser el Inicio activo. Launcher protegido.")); }
            }
            let verb=match target {0=>"default-state",1=>"enable",3=>"disable-user",_=>return Err(policy("Estado no admitido."))};
            cmd(s,&format!("pm {verb} --user 0 {key}")).await?;
            if pkg_state(s,key).await?!=target { return Err(policy(format!("Android no confirmó {key}."))); }
            Ok(true)
        }
        Change::Animation{key,before,after} if ANIM.contains(&key.as_str()) && before.as_deref().is_none_or(valid_scale) && after=="0.5" => {
            let current=anim_state(s,key).await?;
            let (origin,target)=if restore {(Some(after.as_str()),before.as_deref())} else {(before.as_deref(),Some(after.as_str()))};
            if same_scale(current.as_deref(),target) { return Ok(false); }
            if !same_scale(current.as_deref(),origin) { return Err(policy(format!("{key} cambió fuera de la aplicación."))); }
            if let Some(v)=target { cmd(s,&format!("settings put global {key} {v}")).await?; }
            else { cmd(s,&format!("settings delete global {key}")).await?; }
            if !same_scale(anim_state(s,key).await?.as_deref(),target) { return Err(policy(format!("Android no confirmó {key}."))); }
            Ok(true)
        }
        _=>Err(policy("Operación de restauración no reconocida.")),
    }
}
pub async fn apply(s:&mut impl Shell, path:&Path, id:&str, plan:&Plan)->Result<usize>{
    if !plan.blocked.is_empty() { return Err(policy("Desmarca los paquetes protegidos y vuelve a analizar.")); }
    let mut j=get_journal(path,id)?;
    let mut n=0;
    for c in &plan.changes {
        if j.changes.iter().any(|a| key(a)==key(c)) { return Err(policy(format!("Ya hay una copia de {}. Restaura antes de modificarlo otra vez.",key(c)))); }
        j.changes.push(c.clone()); write_journal(path,&j)?;
        match change(s,c,false).await {
            Ok(true)=>n+=1,
            Ok(false)=>{ j.changes.pop(); write_journal(path,&j)?; },
            Err(e)=>return Err(policy(format!("{e} · {n} cambios confirmados; Restaurar conserva el diario."))),
        }
    }
    Ok(n)
}
pub async fn restore(s:&mut impl Shell,path:&Path,id:&str)->Result<(usize,Vec<String>)>{
    let mut j=get_journal(path,id)?;
    let mut n=0;
    let mut errors=vec![];
    for idx in (0..j.changes.len()).rev() {
        match change(s,&j.changes[idx],true).await {
            Ok(applied)=>{ if applied {n+=1;} j.changes.remove(idx); write_journal(path,&j)?; }
            Err(e)=>errors.push(e.to_string()),
        }
    }
    Ok((n,errors))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn animation_accepts_only_numeric_shell_safe_values() {
        assert!(same_scale(Some("0.50"),Some("0.5")));
        assert!(valid_scale("0.5"));
        assert!(!valid_scale("0.5; reboot"));
        assert!(!valid_scale("NaN"));
    }
    #[test] fn brand_is_constrained() {
        assert_eq!(Brand::from_manufacturer("Sony"),Brand::Sony);
        assert!(Brand::Xiaomi.packages().any(|p|p=="com.mitv.tvhome"));
        assert!(!Brand::Sony.packages().any(|p|p=="com.mitv.tvhome"));
        assert!(PROTECTED.contains(&"com.xiaomi.mitv.updateservice"));
    }
    struct Mock { f:bool }
    impl Shell for Mock {
        async fn shell(&mut self,c:&str)->std::result::Result<String,String> {
            if c.starts_with("pm list") { return Ok(if self.f {format!("package:com.google.android.tvlauncher\npackage:{FLAUNCHER}")} else {"package:com.google.android.tvlauncher".into()}); }
            if c.starts_with("cmd package") { return Ok("com.google.android.tvlauncher/.Home".into()); }
            panic!("Unexpected write or read {c}")
        }
    }
    #[tokio::test] async fn launcher_needs_flauncher_installed_and_active() {
        for f in [false,true] {
            let p=preview(&mut Mock{f},Brand::GoogleBase,&["com.google.android.tvlauncher".into()],false,true).await.unwrap();
            assert!(p.changes.is_empty()); assert_eq!(p.blocked.len(),1);
        }
    }
}
