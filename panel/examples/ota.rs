//! Offline release signing. Never copy the PKCS#8 file onto a CGS1.
use air_display::{web::package::*, Result};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{
    env,
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
};

fn write(path: &str, data: &[u8]) -> Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}

fn image(file: &str, role: &str) -> Result<(Image, Vec<u8>)> {
    if fs::metadata(file)?.len() > LIMIT as u64 {
        return Err(invalid().into());
    }
    let data = fs::read(file)?;
    device_paths::check_layout(&data)?;
    let contains = |key: &str| data.windows(key.len()).any(|s| s == key.as_bytes());
    if !data.starts_with(b"\x7fELF\x01\x01")
        || data.get(18..20) != Some(b"\x28\0")
        || ![
            role,
            device_paths::LAYOUT,
            mqtt_profile::SCHEMA,
            "wifi.lock",
            "clock_available",
        ]
        .into_iter()
        .all(contains)
    {
        return Err(format!("incompatible ARMv7 image: {file}").into());
    }
    Ok((
        Image {
            bytes: data.len(),
            sha256: sha(&data),
        },
        data,
    ))
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice(){
        [cmd,private,public] if cmd=="keygen"=>{
            let key=Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_|"key generation failed")?;
            let pair=Ed25519KeyPair::from_pkcs8(key.as_ref()).map_err(|_|"invalid key")?;
            write(private,key.as_ref())?;
            write(public,pair.public_key().as_ref())
        }
        [cmd,private,seq,version,notes,station,panel,out] if cmd=="pack"=>{
            let meta=fs::symlink_metadata(private)?;
            if !meta.is_file() || meta.mode()&0o077!=0 {return Err("private key requires mode 0600".into());}
            let key=Ed25519KeyPair::from_pkcs8(&fs::read(private)?).map_err(|_|"invalid key")?;
            let (station,a)=image(station,"--appliance")?;
            let (panel,b)=image(panel,"--station-panel")?;
            let release=Release{target:TARGET.into(),layout:device_paths::LAYOUT.into(),sequence:seq.parse()?,version:version.clone(),notes:notes.clone(),station,panel};
            release.check()?;
            let json=serde_json::to_vec(&release)?;
            if json.len()>HEADER{return Err(invalid().into());}
            let mut data=MAGIC.to_vec();
            data.extend((json.len() as u32).to_be_bytes());
            data.extend(json);
            let signature=key.sign(&data);
            data.extend(signature.as_ref());
            data.extend(a);
            data.extend(b);
            write(out,&data)
        }
        [cmd,private,public] if cmd=="public"=>{
            let key=Ed25519KeyPair::from_pkcs8(&fs::read(private)?).map_err(|_|"invalid key")?;
            write(public,key.public_key().as_ref())
        }
        // The browser USB plan, domain-separated from package headers.
        [cmd,private,file,out] if cmd=="sign"=>{
            let meta=fs::symlink_metadata(private)?;
            if !meta.is_file() || meta.mode()&0o077!=0 {return Err("private key requires mode 0600".into());}
            let key=Ed25519KeyPair::from_pkcs8(&fs::read(private)?).map_err(|_|"invalid key")?;
            let mut data=b"LAIRUSB1".to_vec();
            data.extend(fs::read(file)?);
            write(out,key.sign(&data).as_ref())
        }
        _=>Err("ota keygen PRIVATE PUBLIC | ota public PRIVATE PUBLIC | ota sign PRIVATE FILE OUT.sig | ota pack PRIVATE SEQUENCE VERSION NOTES STATION DISPLAY OUT.lair".into()),
    }
}
