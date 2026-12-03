//! Guided DNS configuration. Never edits the phone, TV, router or Pi-hole.
use serde_json::{json, Value};
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

const ADGUARD_GUIDE: &str = "https://adguard-dns.io/es/public-dns.html";
const PIHOLE_GUIDE: &str = "https://docs.pi-hole.net/main/post-install/";
const SAMSUNG_GUIDE: &str = "https://www.samsung.com/co/support/tv-audio-video/how-to-troubleshoot-internet-connectivity-for-samsung-tv/";
const ADGUARD_DOH: &str = "https://dns.adguard-dns.com/dns-query";
const FAMILY_DOH: &str = "https://family.adguard-dns.com/dns-query";

fn hostname(s:&str)->bool {
    s.len()<=253 && s.contains('.') && s.rsplit_once('.').is_some_and(|(_,t)|t.bytes().any(|b|b.is_ascii_alphabetic()))
        && s.split('.').all(|l| !l.is_empty() && l.len()<=63 && !l.starts_with('-') && !l.ends_with('-')
          && l.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'))
}

pub fn config(provider:&str,ip:&str,dot:&str)->Result<Value,String>{
    let (name,primary,secondary,private_dns,guide)=match provider{
        "adguard"=>("AdGuard DNS","94.140.14.14".to_owned(),Some("94.140.15.15"),Some("dns.adguard-dns.com"),ADGUARD_GUIDE),
        "adguard_family"=>("AdGuard DNS familiar","94.140.14.15".to_owned(),Some("94.140.15.16"),Some("family.adguard-dns.com"),ADGUARD_GUIDE),
        "custom"|"pihole"=>{
            let ip:Ipv4Addr=ip.trim().parse().map_err(|_|"Introduce la IPv4 local de tu Pi-hole, no su página web.")?;
            if !ip.is_private(){return Err("Para Pi-hole usa la IPv4 privada de tu LAN; no publiques el puerto DNS.".into());}
            let dot=dot.trim();
            if !dot.is_empty()&&!hostname(dot){return Err("El nombre de DNS privado debe ser un hostname, no una URL.".into());}
            ("Mi Pi-hole",ip.to_string(),None,(!dot.is_empty()).then_some(dot),PIHOLE_GUIDE)
        }
        _=>return Err("Proveedor DNS desconocido.".into()),
    };
    Ok(json!({
        "name":name,"primary":primary,"secondary":secondary,"private_dns":private_dns,
        "note":"Configuración manual. El DNS filtra dominios, no bloquea de forma fiable los anuncios dentro de YouTube. Un nombre en Android solo sirve si el servidor admite DNS sobre TLS con certificado válido; HTTPS en el panel no basta.",
        "samsung_steps":"En la TV: Configuración → General → Red → Estado de red → Configuración IP → DNS → Introducir manualmente. Usa la IP primaria. No cambies la dirección IP del televisor ni la puerta de enlace.",
        "rollback":"Anota el valor anterior. Si falla una app o la conexión, vuelve a DNS automático o restaura el valor previo.",
        "sources":[guide,SAMSUNG_GUIDE]
    }))
}

// RFC 8484 POST body, one A IN query for example.com. No device metadata.
const QUERY:&[u8]=&[0,0,1,0,0,1,0,0,0,0,0,0,7,b'e',b'x',b'a',b'm',b'p',b'l',b'e',3,b'c',b'o',b'm',0,0,1,0,1];
fn name_end(b:&[u8], mut p:usize)->Option<usize> {
    for _ in 0..128 {
        let n=usize::from(*b.get(p)?);
        if n==0 { return Some(p+1); }
        if n&0xc0==0xc0 {
            let at=((n&0x3f)<<8)|usize::from(*b.get(p+1)?);
            return (at>=12 && at<p).then_some(p+2);
        }
        if n>63 {return None;}
        p+=1+n;
    }
    None
}
fn answer_a(b:&[u8])->Option<bool> {
    let count=u16::from_be_bytes([*b.get(6)?,*b.get(7)?]);
    if count==0 || count>64 {return Some(false);}
    let mut p=QUERY.len();
    let mut got_a=false;
    for _ in 0..count {
        p=name_end(b,p)?;
        let h=b.get(p..p+10)?;
        let len=usize::from(u16::from_be_bytes([h[8],h[9]]));
        b.get(p+10..p+10+len)?;
        if h[..4]==[0,1,0,1] && len==4 {got_a=true;}
        p+=10+len;
    }
    Some(got_a)
}
fn valid_response(b:&[u8])->bool {
    b.len()>12 && b[0..2]==[0,0] && (b[2]&0x82)==0x80 && b[3]&0x0f==0
        && b[4..6]==[0,1] && b.get(12..QUERY.len())==Some(&QUERY[12..]) && answer_a(b)==Some(true)
}
pub async fn test(provider:&str)->Result<Value,String>{
    let ep=match provider{"adguard"=>ADGUARD_DOH,"adguard_family"=>FAMILY_DOH,_=>return Err("La prueba HTTPS solo se ofrece para AdGuard público; no consulta tu Pi-hole.".into())};
    let client=reqwest::Client::builder().https_only(true).redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8)).build().map_err(|e|e.to_string())?;
    let start=Instant::now();
    let mut res=client.post(ep).header("Accept","application/dns-message").header("Content-Type","application/dns-message")
        .body(QUERY.to_vec()).send().await.map_err(|e|e.to_string())?.error_for_status().map_err(|e|e.to_string())?;
    if res.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v|v.to_str().ok()).and_then(|v|v.split(';').next())!=Some("application/dns-message") {
        return Err("El servidor no devolvió un mensaje DNS.".into());
    }
    let mut b=Vec::new();
    while let Some(c)=res.chunk().await.map_err(|e|e.to_string())? {
        if b.len()+c.len()>4096 { return Err("Respuesta DNS inesperadamente grande.".into()); }
        b.extend_from_slice(&c);
    }
    if !valid_response(&b){return Err("La respuesta no confirmó la consulta de prueba.".into());}
    Ok(json!({"elapsed_ms":start.elapsed().as_millis() as u64,
        "note":"La prueba consultó example.com desde el móvil. No comprueba qué DNS está usando la TV."}))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn only_private_custom_and_hostname_syntax(){
        assert!(config("custom","192.168.1.23","dns.home.example").is_ok());
        assert!(config("pihole","8.8.8.8","").is_err());
        assert!(config("custom","192.168.1.23","https://dns.example/a").is_err());
        assert_eq!(config("adguard","","").unwrap()["primary"],"94.140.14.14");
    }
    #[test] fn distinguishes_dns_error_or_truncated(){
        let mut sample=QUERY.to_vec();
        sample[2]=0x81;sample[7]=1;
        assert!(!valid_response(&sample));
        sample.extend_from_slice(&[0xc0,12,0,1,0,1,0,0,0,60,0,4,192,0,2,1]);
        assert!(valid_response(&sample));
        sample[3]=3;
        assert!(!valid_response(&sample));
        assert!(!valid_response(&[0,0]));
    }
}
