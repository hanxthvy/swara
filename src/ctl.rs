//! Kendali dari luar jendela: satu soket Unix kecil + berkas state "suka".
//!
//! MPRIS tidak punya konsep suka/tidak suka, dan `mpris-server` memegang
//! antarmuka D-Bus-nya sendiri. Jalan termurah: soket baris-perintah di
//! `$XDG_RUNTIME_DIR/swara-ctl.sock` untuk perintah, dan berkas
//! `$XDG_RUNTIME_DIR/swara-suka.json` untuk state yang dibaca islet lewat
//! `FileView` (jadi tidak perlu polling).
//!
//! Perintah: `state` | `suka` | `tidak` | `toggle`. Balasannya satu baris JSON.
//! Semua ini hidup di thread sendiri, bukan di `App::update`.

use crate::worker::Pintu;
use serde::Serialize;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Lagu yang sedang main dan status sukanya. Ditulis UI maupun soket, dibaca
/// keduanya, supaya ikon di jendela dan di pill tidak pernah berbeda.
#[derive(Default, Clone, Serialize)]
pub struct Keadaan {
    pub id: String,
    pub suka: bool,
    /// Ada sesi akun atau tidak. Tanpa ini tombol di islet bisa mengaku
    /// sudah menyukai lagu padahal permintaannya tidak pernah terkirim.
    pub masuk: bool,
}

pub type Bersama = Arc<Mutex<Keadaan>>;

pub fn bersama() -> Bersama {
    Arc::new(Mutex::new(Keadaan::default()))
}

fn dir_runtime() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

extern "C" {
    fn geteuid() -> u32;
}

/// Pastikan direktori runtime benar-benar direktori privat milik pengguna,
/// bukan symlink atau direktori bersama seperti `/tmp`. `XDG_RUNTIME_DIR` bisa
/// saja salah diatur, jadi jangan percaya isinya begitu saja.
fn runtime_path(name: &str) -> Option<PathBuf> {
    let dir = dir_runtime()?;
    std::fs::create_dir_all(&dir).ok()?;
    let metadata = std::fs::symlink_metadata(&dir).ok()?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return None;
    }
    // Satu pengguna sering kali bukan satu-satunya penghuni /tmp; soket dan
    // berkas state tidak boleh bisa disentuh pengguna lain.
    if metadata.uid() != unsafe { geteuid() } || metadata.mode() & 0o077 != 0 {
        return None;
    }
    Some(dir.join(name))
}

pub fn socket() -> PathBuf {
    runtime_path("swara-ctl.sock").unwrap_or_else(|| PathBuf::from("/dev/null"))
}

pub fn file() -> PathBuf {
    runtime_path("swara-suka.json").unwrap_or_else(|| PathBuf::from("/dev/null"))
}

pub fn state_json(state: &Keadaan) -> String {
    serde_json::to_string(state).unwrap_or_else(|_| "{}".into())
}

/// Tulis state untuk pembaca luar. Lewat berkas sementara lalu `rename`,
/// supaya pembaca tidak pernah menangkap JSON separuh.
pub fn write(k: &Bersama) {
    let body = match k.lock() {
        Ok(g) => state_json(&g),
        Err(_) => return,
    };
    let Some(destination) = runtime_path("swara-suka.json") else {
        return;
    };
    write_atomic(&destination, body.as_bytes());
}

/// Tulis tanpa mengikuti symlink dan tanpa membuka file lama yang terlalu
/// longgar. `rename` setelahnya membuat pembaca selalu melihat JSON utuh.
fn write_atomic(destination: &Path, body: &[u8]) {
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = destination.with_extension(format!("tmp.{}", std::process::id()));
    let result = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .and_then(|mut f| f.write_all(body))
        .and_then(|_| std::fs::rename(&tmp, destination));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

fn owned_by_current_user(path: &Path) -> bool {
    let Some(dir) = dir_runtime() else {
        return false;
    };
    let Ok(dir_meta) = std::fs::symlink_metadata(dir) else {
        return false;
    };
    std::fs::symlink_metadata(path)
        .map(|m| {
            !m.file_type().is_symlink()
                && m.uid() == dir_meta.uid()
                && m.uid() == unsafe { geteuid() }
        })
        .unwrap_or(false)
}

pub fn spawn(pintu: Pintu, k: Bersama) {
    let _ = std::thread::Builder::new()
        .name("kendali-luar".into())
        .spawn(move || {
            let Some(path) = runtime_path("swara-ctl.sock") else {
                eprintln!("[swara] soket kendali nonaktif: XDG_RUNTIME_DIR tidak valid");
                return;
            };
            if std::fs::symlink_metadata(&path).is_ok() && !owned_by_current_user(&path) {
                eprintln!("[swara] soket kendali ditolak: pemilik/symlink berbeda");
                return;
            }
            if path.exists() {
                let _ = std::fs::remove_file(&path);
            }
            let l = match UnixListener::bind(&path) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("[swara] soket kendali gagal: {e}");
                    return;
                }
            };
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            write(&k);
            for s in l.incoming() {
                match s {
                    Ok(s) => {
                        let _ = layani(s, &pintu, &k);
                    }
                    Err(_) => break,
                }
            }
        });
}

fn layani(mut s: UnixStream, pintu: &Pintu, k: &Bersama) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut baris = String::new();
    BufReader::new(s.try_clone()?).read_line(&mut baris)?;
    let response = execute(baris.trim(), pintu, k);
    s.write_all(format!("{response}\n").as_bytes())?;
    s.flush()
}

fn execute(cmd: &str, pintu: &Pintu, k: &Bersama) -> String {
    let cmd = if cmd.is_empty() { "state" } else { cmd };
    let (id, previous, logged_in) = match k.lock() {
        Ok(g) => (g.id.clone(), g.suka, g.masuk),
        Err(_) => return "{\"error\":\"state terkunci\"}".into(),
    };
    let updated = match cmd {
        "state" | "keadaan" => None,
        "suka" | "like" => Some(true),
        "tidak" | "unlike" | "batal" => Some(false),
        "toggle" | "balik" => Some(!previous),
        other => {
            let safe: String = other.chars().take(40).collect();
            return serde_json::json!({
                "error": format!("perintah tidak dikenal: {safe}")
            })
            .to_string();
        }
    };
    if let Some(updated) = updated {
        if id.is_empty() {
            return "{\"error\":\"belum ada lagu\"}".into();
        }
        if !logged_in {
            return "{\"error\":\"belum masuk akun\"}".into();
        }
        pintu.send(crate::worker::Job::Rate(id.clone(), updated));
        if let Ok(mut g) = k.lock() {
            g.id = id.clone();
            g.suka = updated;
        }
        write(k);
    }
    match k.lock() {
        Ok(g) => state_json(&g),
        Err(_) => "{\"error\":\"state terkunci\"}".into(),
    }
}

/// Sisi klien untuk `swara --ctl <perintah>`.
pub fn send(cmd: &str) -> anyhow::Result<String> {
    let path = runtime_path("swara-ctl.sock")
        .ok_or_else(|| anyhow::anyhow!("XDG_RUNTIME_DIR tidak valid"))?;
    let mut s = UnixStream::connect(path)
        .map_err(|e| anyhow::anyhow!("swara tidak berjalan ({e})"))?;
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    s.write_all(format!("{cmd}\n").as_bytes())?;
    s.flush()?;
    let mut response = String::new();
    BufReader::new(s).read_line(&mut response)?;
    Ok(response.trim().to_string())
}
