pub mod optimizer;
pub mod mdns;
pub mod adb;
pub mod github;
pub mod dns;
pub mod samsung;

use adb::{Mode, Session};
use github::{ArchiveIdentity, DownloadedApk, GitHubDownloader, PublisherApp, SignerPin};
use jni::{objects::{JClass, JString}, sys::jstring, JNIEnv};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest,Sha256};
use std::{collections::BTreeMap, net::{IpAddr, SocketAddr}, path::{Path, PathBuf}, sync::{Mutex,OnceLock}, time::{Duration,Instant}};
use tokio::sync::mpsc;

type Output=Result<Value,String>;
const PLAN_AGE:Duration=Duration::from_secs(180);
static RT:OnceLock<Result<tokio::runtime::Runtime,String>>=OnceLock::new();
static ENGINE:OnceLock<tokio::sync::Mutex<Engine>>=OnceLock::new();
static PROGRESS:Mutex<Option<Value>>=Mutex::new(None);

#[derive(Default)]
struct Engine {
    plan:Option<PendingPlan>,
    apks:BTreeMap<String,PendingApk>,
}
struct PendingPlan { id:String, target:String, identity:String, added:Instant, plan:optimizer::Plan }
struct PendingApk { added:Instant, target:String, identity:String, apk:DownloadedApk }

#[derive(Default,Deserialize)]
#[serde(default)]
struct Request {
    op:String, data_dir:String, host:String, connect_port:u16, pairing_port:u16,
    code:String, device_id:String, legacy:bool, approve_first_cert:bool,
    profile:Option<optimizer::Brand>, packages:Vec<String>, fluid:bool, allow_launcher:bool,
    plan_id:String, app:String, download_id:String, package_name:String,
    signer_sha256:String, archive_path:String, approved_signer_sha256:String,
    network_id:String, consent:bool, key:String, provider:String, dns_ip:String, dns_host:String,
}
fn approved_pin(q:&Request)->&str { q.approved_signer_sha256.trim() }
#[derive(Clone,Serialize,Deserialize)]
struct Identity { digest:String, manufacturer:String, model:String }
#[derive(Serialize,Deserialize)]
struct Schedule { network:String, identity:String, host:String, port:u16 }

impl optimizer::Shell for Session {
    async fn shell(&mut self,c:&str)->Result<String,String> { Session::shell(self,c).await }
}
fn digest(data:impl AsRef<[u8]>)->String { format!("{:x}",Sha256::digest(data.as_ref())) }
fn safe_id(id:&str)->bool {
    !id.is_empty() && id.len()<=64 && id.bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_'))
}
fn is_digest(s:&str)->bool { s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit()) }
fn address(host:&str,port:u16)->Result<SocketAddr,String>{
    let a:IpAddr=host.trim().parse().map_err(|_|"Introduce una IPv4 privada del televisor.")?;
    match a { IpAddr::V4(v) if v.is_private() && port>0=>Ok(SocketAddr::new(a,port)),
        _=>Err("Solo IPv4 privada (LAN) y un puerto válido.".into()) }
}
fn root(q:&Request)->Result<PathBuf,String> {
    let p=PathBuf::from(&q.data_dir);
    if !p.is_absolute() || q.data_dir.len()>512 { return Err("Carpeta privada inválida.".into()); }
    std::fs::create_dir_all(&p).map_err(|e|e.to_string())?;
    Ok(p)
}
fn target(root:&Path,id:&str)->Result<PathBuf,String>{
    if !safe_id(id) { return Err("Elige un identificador de televisor de 1–64 letras, números, guiones o guiones bajos.".into()); }
    let p=root.join("televisions").join(id);
    std::fs::create_dir_all(&p).map_err(|e|e.to_string())?;
    Ok(p)
}
fn read_json<T:for<'de>Deserialize<'de>>(path:&Path)->Result<T,String>{
    let b=std::fs::read(path).map_err(|e|e.to_string())?;
    if b.len()>65536 { return Err("Registro demasiado grande.".into()); }
    serde_json::from_slice(&b).map_err(|e|e.to_string())
}
fn write_json<T:Serialize>(path:&Path,v:&T)->Result<(),String>{
    use std::io::Write;
    let parent=path.parent().ok_or("Ruta inválida")?;
    let mut f=tempfile::NamedTempFile::new_in(parent).map_err(|e|e.to_string())?;
    f.write_all(&serde_json::to_vec(v).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
    f.as_file().sync_all().map_err(|e|e.to_string())?;
    f.persist(path).map_err(|e|e.error.to_string())?;
    std::fs::File::open(parent).and_then(|d|d.sync_all()).map_err(|e|e.to_string())
}
fn value_trim(t:&str)->String { t.trim().chars().filter(|c|!c.is_control()).take(120).collect() }
async fn identify(s:&mut Session)->Result<Identity,String>{
    let features=s.shell("pm list features").await?;
    if !features.lines().map(str::trim).any(|l|matches!(l,"feature:android.software.leanback"|"feature:android.hardware.type.television")) {
        return Err("No se confirmó Android TV o Google TV. No se realizará ningún cambio.".into());
    }
    let manufacturer=value_trim(&s.shell("getprop ro.product.manufacturer").await?);
    let model=value_trim(&s.shell("getprop ro.product.model").await?);
    let build=value_trim(&s.shell("getprop ro.build.fingerprint").await?);
    let mut serial=value_trim(&s.shell("getprop ro.serialno").await?);
    if serial.is_empty() || serial.eq_ignore_ascii_case("unknown") {
        serial=value_trim(&s.shell("settings get secure android_id").await?);
    }
    if serial.is_empty() || serial.eq_ignore_ascii_case("null") || serial.eq_ignore_ascii_case("unknown") || build.is_empty(){
        return Err("Android no informó una identidad persistente; no se puede guardar este televisor.".into());
    }
    Ok(Identity {digest:digest(format!("{manufacturer}\n{model}\n{serial}")),manufacturer,model})
}
async fn connected(q:&Request,root:&Path,record:bool)->Result<(Session,Identity,PathBuf),String>{
    let dir=target(root,&q.device_id)?;
    let socket=address(&q.host,q.connect_port)?;
    let mut s=adb::connect(root,&q.device_id,socket,if q.legacy{Mode::Legacy}else{Mode::Wireless},q.legacy || (record&&q.approve_first_cert)).await?;
    let now=identify(&mut s).await?;
    let file=dir.join("identity.json");
    if file.exists() {
        let saved:Identity=read_json(&file)?;
        if now.digest!=saved.digest { return Err("La identidad ha cambiado. Selecciona de nuevo el televisor.".into()); }
    } else if record { write_json(&file,&now)?; }
    else { return Err("Conecta y confirma este televisor antes de ejecutar acciones.".into()); }
    Ok((s,now,dir))
}
fn status_result(identity:&Identity, installed:&std::collections::BTreeSet<String>, auto:bool)->Value{
    json!({"manufacturer":identity.manufacturer,"model":identity.model,
        "profile":optimizer::Brand::from_manufacturer(&identity.manufacturer),
        "flauncher_installed":installed.contains(optimizer::FLAUNCHER),
        "smart_tube_installed":optimizer::SMARTTUBE.iter().any(|p|installed.contains(*p)),
        "auto_enabled":auto})
}

impl Engine {
    async fn call(&mut self,mut q:Request)->Output {
        if q.op=="discover" {
            return Ok(json!({"devices":mdns::discover(Duration::from_secs(4)).await?}));
        }
        if q.op=="dns_config" { return dns::config(&q.provider,&q.dns_ip,&q.dns_host); }
        if q.op=="dns_test" { return dns::test(&q.provider).await; }
        let root=root(&q)?;
        match q.op.as_str() {
            "samsung_connect"|"samsung_key"=>{
                let addr=address(&q.host,8002)?;
                let IpAddr::V4(host)=addr.ip() else { return Err("Usa la IPv4 privada de la Samsung.".into()); };
                if !safe_id(&q.device_id) { return Err("Identificador de Samsung inválido.".into()); }
                if q.op=="samsung_connect" {
                    let r=samsung::connect(&root,&q.device_id,host,q.approve_first_cert).await?;
                    return Ok(json!({"connected":true,"fingerprint":r.fingerprint()}));
                }
                let key=match q.key.as_str() {
                    "up"=>samsung::Key::Up,"down"=>samsung::Key::Down,"left"=>samsung::Key::Left,"right"=>samsung::Key::Right,
                    "select"=>samsung::Key::Select,"back"=>samsung::Key::Back,"home"=>samsung::Key::Home,
                    "volume_up"=>samsung::Key::VolumeUp,"volume_down"=>samsung::Key::VolumeDown,"mute"=>samsung::Key::Mute,
                    _=>return Err("La tecla no está autorizada.".into())
                };
                let mut r=samsung::connect(&root,&q.device_id,host,false).await?;
                r.send(key).await?;
                Ok(json!({"sent":true,"note":"Se envió la tecla. Verifica el resultado en pantalla."}))
            }

            "pair"=>{
                let pair=address(&q.host,q.pairing_port)?;
                if q.pairing_port==q.connect_port {return Err("El puerto de emparejamiento no es el de conexión.".into());}
                target(&root,&q.device_id)?;
                adb::pair(&root,&q.device_id,pair,&q.code).await?;
                Ok(json!({"paired":true,"message":"Emparejado. Confirma la conexión usando el puerto principal que muestra la TV."}))
            }
            "connect"|"status"=>{
                let (mut s,id,dir)=connected(&q,&root,q.op=="connect").await?;
                let apps=optimizer::inspect(&mut s).await.map_err(|e|e.to_string())?;
                Ok(status_result(&id,&apps,dir.join("auto.json").exists()))
            }
            "disable_auto"=>{
                let dir=target(&root,&q.device_id)?;
                match std::fs::remove_file(dir.join("auto.json")){
                    Ok(())=>(),
                    Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),
                    Err(e)=>return Err(e.to_string()),
                }
                Ok(json!({"auto_enabled":false}))
            }
            "enable_auto"=>{
                if q.legacy || !q.consent || !is_digest(&q.network_id) { return Err("La automatización requiere consentimiento, Wi-Fi guardada y ADB con TLS.".into()); }
                let (_,id,dir)=connected(&q,&root,false).await?;
                write_json(&dir.join("auto.json"),&Schedule{network:q.network_id,identity:id.digest,host:q.host,port:q.connect_port})?;
                Ok(json!({"auto_enabled":true,"scope":"animation_only"}))
            }
            "auto"=>{
                if q.legacy || !is_digest(&q.network_id) { return Err("La red o el transporte no están autorizados.".into()); }
                let dir=target(&root,&q.device_id)?;
                let saved:Schedule=read_json(&dir.join("auto.json"))?;
                if saved.network!=q.network_id || saved.host.trim()!=q.host.trim() { return Err("No coincide la red guardada o la IP del equipo autorizado.".into()); }
                let (mut s,id,_)=match connected(&q,&root,false).await {
                    Ok(value)=>value,
                    Err(first)=>{
                        let nearby=mdns::discover(Duration::from_secs(3)).await.unwrap_or_default();
                        let mut matched=None;
                        let old_port=q.connect_port;
                        for d in nearby.iter().filter(|d| d.host==saved.host &&
                            d.kind==mdns::DiscoveryKind::AdbTlsConnect && d.port.is_some_and(|p|p!=old_port)).take(4) {
                            q.connect_port=d.port.unwrap_or(0);
                            if let Ok(value)=connected(&q,&root,false).await { matched=Some(value); break; }
                        }
                        matched.ok_or(first)?
                    }
                };
                if saved.identity!=id.digest { return Err("El televisor no coincide con la autorización de automatización.".into()); }
                let plan=optimizer::preview(&mut s,optimizer::Brand::GoogleBase,&[],true,false).await.map_err(|e|e.to_string())?;
                let n=optimizer::apply(&mut s,&dir.join("undo.json"),&id.digest,&plan).await.map_err(|e|e.to_string())?;
                Ok(json!({"applied":n,"scope":"animation_only"}))
            }
            "plan"=>{
                let (mut s,id,_)=connected(&q,&root,false).await?;
                let brand=q.profile.unwrap_or_else(||optimizer::Brand::from_manufacturer(&id.manufacturer));
                if brand!=optimizer::Brand::GoogleBase && brand!=optimizer::Brand::from_manufacturer(&id.manufacturer) {
                    return Err("El perfil no coincide con el fabricante informado por el televisor.".into());
                }
                let p=optimizer::preview(&mut s,brand,&q.packages,q.fluid,q.allow_launcher).await.map_err(|e|e.to_string())?;
                let token=digest(format!("{:?}:{}",Instant::now(),id.digest));
                let out=json!({"plan_id":token,"changes":p.changes,"available":p.available,"blocked":p.blocked});
                self.plan=Some(PendingPlan{id:token,target:q.device_id,identity:id.digest,added:Instant::now(),plan:p});
                Ok(out)
            }
            "apply"=>{
                let p=self.plan.take().ok_or("Genera y revisa una vista previa.")?;
                if q.plan_id!=p.id || q.device_id!=p.target || p.added.elapsed()>PLAN_AGE { return Err("La vista previa venció o pertenece a otro televisor.".into()); }
                let (mut s,id,dir)=connected(&q,&root,false).await?;
                if p.identity!=id.digest { return Err("El televisor cambió tras la vista previa.".into()); }
                let n=optimizer::apply(&mut s,&dir.join("undo.json"),&id.digest,&p.plan).await.map_err(|e|e.to_string())?;
                Ok(json!({"applied":n}))
            }
            "restore"=>{
                let (mut s,id,dir)=connected(&q,&root,false).await?;
                let (n,errs)=optimizer::restore(&mut s,&dir.join("undo.json"),&id.digest).await.map_err(|e|e.to_string())?;
                Ok(json!({"restored":n,"errors":errs}))
            }
            "install_prepare"=>{
                let app=match q.app.as_str(){"flauncher"=>PublisherApp::FLauncher,"smart_tube"|"smarttube"=>PublisherApp::SmartTube,_=>return Err("App no autorizada.".into())};
                let (mut s,id,_)=connected(&q,&root,false).await?;
                let installed=optimizer::inspect(&mut s).await.map_err(|e|e.to_string())?;
                if installed.contains(app.package()) || (app==PublisherApp::SmartTube && optimizer::SMARTTUBE.iter().any(|p|installed.contains(*p))) {
                    return Err("Ya hay una edición instalada. Brújula TV no la reemplaza automáticamente.".into());
                }
                let all=s.shell("getprop ro.product.cpu.abilist").await?;
                let abis:Vec<_>=all.trim().split(',').map(str::trim).filter(|x|matches!(*x,"arm64-v8a"|"armeabi-v7a"|"x86"|"x86_64")).map(str::to_owned).collect();
                if abis.is_empty() { return Err("No se pudo identificar una ABI compatible del televisor.".into()); }
                drop(s);
                let d=GitHubDownloader::new()?;
                let a=d.latest(app,&abis).await?;
                let cache=root.join("downloads"); std::fs::create_dir_all(&cache).map_err(|e|e.to_string())?;
                let (tx,mut rx)=mpsc::channel(16);
                let result = {
                    let f=d.download(&a,&cache,Some(&tx));
                    tokio::pin!(f);
                    loop { tokio::select! {
                        r=&mut f=>break r,
                        Some(p)=rx.recv()=>{ if let Ok(mut state)=PROGRESS.lock(){*state=Some(json!(p));} },
                    }}
                };
                if let Ok(mut state)=PROGRESS.lock(){*state=None;}
                let apk=result?;
                let id_download=digest(format!("{:?}:{}",Instant::now(),apk.sha256()));
                let out=json!({"download_id":id_download,"path":apk.path(),"sha256":apk.sha256(),
                    "expected_package":apk.package(),"tag":apk.asset().tag(),"abi":apk.asset().abi()});
                self.apks.clear();
                self.apks.insert(id_download,PendingApk{added:Instant::now(),target:q.device_id,identity:id.digest,apk});
                Ok(out)
            }
            "install_confirm"=>{
                if !q.consent { return Err("Confirma explícitamente la instalación.".into()); }
                if !is_digest(approved_pin(&q)) { return Err("Se necesita una huella SHA-256 del firmante obtenida de una fuente de confianza independiente.".into()); }
                let p=self.apks.remove(&q.download_id).ok_or("La descarga no está disponible.")?;
                if p.target!=q.device_id || p.added.elapsed()>Duration::from_secs(600) { return Err("Descarga caducada o no destinada a esta TV.".into()); }
                let path=Path::new(&q.archive_path);
                let pin=SignerPin::new(p.apk.asset().app(),p.apk.asset().tag(),approved_pin(&q))?;
                let apk=p.apk.confirm_signer(ArchiveIdentity{path,package:&q.package_name,signer_sha256:&[q.signer_sha256.clone()]},&pin).await?;
                let bytes=apk.bytes_for_transfer().await?;
                let (mut s,id,_)=connected(&q,&root,false).await?;
                if id.digest!=p.identity { return Err("Ha cambiado el televisor para la instalación.".into()); }
                if optimizer::inspect(&mut s).await.map_err(|e|e.to_string())?.contains(apk.asset().package()) { return Err("La aplicación se instaló después de la descarga; no se sustituirá.".into()); }
                s.install_bytes(&bytes).await?;
                let installed=optimizer::inspect(&mut s).await.map_err(|e|e.to_string())?;
                if !installed.contains(apk.asset().package()) {return Err("No se confirmó el paquete instalado en el televisor.".into());}
                Ok(json!({"installed":apk.asset().package()}))
            }
            "disconnect"=>{ self.plan=None; self.apks.clear(); Ok(json!({"disconnected":true})) }
            _=>Err("Operación desconocida.".into()),
        }
    }
}

fn run(input:&str)->Output{
    if input.len()>65536 { return Err("Solicitud demasiado larga.".into()); }
    let request:Request=serde_json::from_str(input).map_err(|e|e.to_string())?;
    if request.op=="progress" {
        return Ok(PROGRESS.lock().map_err(|_|"Progreso no disponible.")?.clone().unwrap_or(Value::Null));
    }
    let runtime=RT.get_or_init(||tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().map_err(|e|e.to_string()))
        .as_ref().map_err(|e|e.clone())?;
    runtime.block_on(async move {
        ENGINE.get_or_init(||tokio::sync::Mutex::new(Engine::default())).lock().await.call(request).await
    })
}
#[cfg(feature = "uniffi-bindings")]
uniffi::setup_scaffolding!();

/// FFI for other mobile frontends. Run blocking calls outside the UI thread.
#[cfg_attr(feature = "uniffi-bindings", uniffi::export)]
pub fn request_json(input: String) -> String {
    match run(&input) {
        Ok(v) => json!({"ok":true,"result":v}),
        Err(e) => json!({"ok":false,"error":e}),
    }.to_string()
}

#[no_mangle]
pub extern "system" fn Java_app_pilahito_tvdebloater_engine_NativeEngine_nativeRequest(mut env:JNIEnv<'_>, _:JClass<'_>, req:JString<'_>)->jstring{
    let response=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
        let inp:String=match env.get_string(&req) { Ok(s)=>s.into(),Err(_)=>return json!({"ok":false,"error":"Solicitud JNI inválida."}) };
        match run(&inp) {Ok(v)=>json!({"ok":true,"result":v}),Err(e)=>json!({"ok":false,"error":e})}
    })).unwrap_or_else(|_|json!({"ok":false,"error":"Fallo inesperado del núcleo; no se completó la operación."}));
    env.new_string(response.to_string()).map(|s|s.into_raw()).unwrap_or(std::ptr::null_mut())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn rejects_public_and_loopback_targets(){
        for ip in ["8.8.8.8","127.0.0.1","169.254.1.1","example.com","::1"]{assert!(address(ip,5555).is_err());}
        assert!(address("192.168.0.2",5555).is_ok());
        assert!(!safe_id("../../x"));
    }
}
