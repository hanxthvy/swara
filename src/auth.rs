//! Sesi akun dari Chromium.
//!
//! Swara tidak pernah meminta kata sandi Google. Yang dipakai adalah cookie
//! YouTube yang sudah ada di profil Chromium di mesin ini: nilai `v10`
//! didekripsi dengan AES-128-CBC (kunci PBKDF2-SHA1 dari "peanuts", 1 iterasi,
//! IV 16 spasi), lalu 32 byte hash host dibuang dari depan. Setelah itu
//! `Authorization: SAPISIDHASH` dihitung dari SAPISID seperti yang dilakukan
//! web YouTube sendiri.

#[cfg(target_os = "linux")]
use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(target_os = "linux")]
type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;

static AUTH_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

/// Berkas sementara yang selalu dibersihkan, termasuk saat fungsi keluar
/// lewat `?`. Cookie dan sesi adalah kredensial, jangan sampai tertinggal.
struct TempFileGuard(Option<PathBuf>);

impl TempFileGuard {
    fn new(p: PathBuf) -> Self {
        Self(Some(p))
    }

    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(p) = self.0.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Buat berkas baru mode 0600 tanpa mengikuti symlink. Nama unik per proses
/// supaya dua impor/penyimpanan bersamaan tidak saling menimpa.
fn create_private_file(
    dir: &Path,
    prefix: &str,
) -> Result<(File, PathBuf, TempFileGuard)> {
    std::fs::create_dir_all(dir)?;
    for _ in 0..64 {
        let n = AUTH_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let p = dir.join(format!(".{prefix}-{}-{n}.tmp", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).read(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&p) {
            Ok(f) => return Ok((f, p.clone(), TempFileGuard::new(p))),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    bail!("tidak bisa membuat berkas sementara di {}", dir.display())
}

/// Cookie yang benar-benar dipakai sesi YouTube. Jangan menyalin seluruh jar
/// Google hanya untuk menghitung SAPISIDHASH.
const SESSION_COOKIES: &[&str] = &[
    "APISID",
    "HSID",
    "SSID",
    "SAPISID",
    "SID",
    "SIDCC",
    "LOGIN_INFO",
    "__Secure-1PAPISID",
    "__Secure-1PSID",
    "__Secure-1PSIDTS",
    "__Secure-1PSIDCC",
    "__Secure-3PAPISID",
    "__Secure-3PSID",
    "__Secure-3PSIDTS",
    "__Secure-3PSIDCC",
    "__Secure-ROLLOUT_TOKEN",
];

pub fn is_session_cookie(name: &str) -> bool {
    SESSION_COOKIES.contains(&name)
}

/// Domain cookie diizinkan hanya kalau persis induknya atau subdomain resminya.
pub fn is_allowed_cookie_host(host: &str) -> bool {
    let host = host.trim().trim_start_matches('.').to_ascii_lowercase();
    ["youtube.com", "google.com"]
        .iter()
        .any(|parent| host == *parent || host.ends_with(&format!(".{parent}")))
}

pub fn filter_session(mut s: Session) -> Session {
    s.cookies.retain(|k, _| is_session_cookie(k));
    s
}

/// Ubah header `Cookie` menjadi jar minimum. Nama terakhir menang, nilai kosong
/// dibuang, dan nilai yang mengandung `=` tetap utuh.
pub fn parse_cookie_header(header: &str) -> BTreeMap<String, String> {
    let mut jar = BTreeMap::new();
    for kv in header.split(';') {
        let Some((k, v)) = kv.trim().split_once('=') else {
            continue;
        };
        let k = k.trim();
        let v = v.trim();
        if is_session_cookie(k) && !v.is_empty() {
            jar.insert(k.to_string(), v.to_string());
        }
    }
    jar
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Session {
    pub profile: String,
    /// user: nama yang ditampilkan di UI
    pub label: String,
    pub cookies: BTreeMap<String, String>,
    pub saved_at: u64,
}

fn cache_path() -> PathBuf {
    crate::paths::cache_dir().join("auth.json")
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn candidates() -> Vec<PathBuf> {
    // Profil bawaan Chromium, Chrome, Brave, Edge, dan Vivaldi di tiap sistem.
    let mut roots: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        if let Ok(la) = std::env::var("LOCALAPPDATA") {
            let la = PathBuf::from(la);
            for rel in [
                "Chromium\\User Data",
                "Google\\Chrome\\User Data",
                "BraveSoftware\\Brave-Browser\\User Data",
                "Microsoft\\Edge\\User Data",
                "Vivaldi\\User Data",
            ] {
                roots.push(la.join(rel));
            }
        }
    } else if cfg!(target_os = "macos") {
        if let Ok(h) = std::env::var("HOME") {
            let base = PathBuf::from(h).join("Library").join("Application Support");
            for rel in [
                "Chromium",
                "Google/Chrome",
                "BraveSoftware/Brave-Browser",
                "Microsoft Edge",
                "Vivaldi",
            ] {
                roots.push(base.join(rel));
            }
        }
    } else if let Ok(h) = std::env::var("HOME") {
        let base = PathBuf::from(h);
        for rel in [
            ".config/chromium",
            ".config/google-chrome",
            ".config/chromium-browser",
            ".config/BraveSoftware/Brave-Browser",
            ".config/microsoft-edge",
            ".config/vivaldi",
        ] {
            roots.push(base.join(rel));
        }
    }

    let mut out = Vec::new();
    for dir in roots {
        if dir.is_dir() {
            let def = dir.join("Default");
            out.push(if def.is_dir() { def } else { dir });
        }
    }
    out
}

pub fn load() -> Option<Session> {
    let b = std::fs::read(cache_path()).ok()?;
    let s: Session = serde_json::from_slice(&b).ok()?;
    let s = filter_session(s);
    if s.cookies.is_empty() {
        return None;
    }
    Some(s)
}

pub fn save(s: &Session) -> Result<()> {
    let p = cache_path();
    let dir = p
        .parent()
        .ok_or_else(|| anyhow!("cache auth tidak punya direktori"))?;
    std::fs::create_dir_all(dir)?;
    let body = serde_json::to_vec(&filter_session(s.clone()))?;
    let (mut file, tmp, guard) = create_private_file(dir, "auth")?;
    file.write_all(&body)?;
    file.sync_all()?;
    drop(file);
    // Sebelum mengganti sesi, pastikan direktori induknya bukan symlink.
    let metadata = std::fs::symlink_metadata(dir)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        bail!("direktori auth tidak aman: {}", dir.display());
    }
    std::fs::rename(&tmp, &p)?;
    guard.keep();
    Ok(())
}

pub fn clear() {
    let _ = std::fs::remove_file(cache_path());
}

fn key_peanuts() -> [u8; 16] {
    let mut out = [0u8; 16];
    pbkdf2::pbkdf2::<hmac::Hmac<Sha1>>(b"peanuts", b"saltysalt", 1, &mut out)
        .expect("pbkdf2");
    out
}

#[cfg(target_os = "linux")]
fn decrypt_v10(blob: &[u8], key: &[u8; 16]) -> Option<String> {
    if blob.len() <= 3 {
        return None;
    }
    let mut buf = blob[3..].to_vec();
    let iv = [b' '; 16];
    let dec = Aes128CbcDec::new(key.into(), &iv.into());
    let plain = dec.decrypt_padded_mut::<Pkcs7>(&mut buf).ok()?;
    // Chromium >= v24 menempelkan sha256(host_key) 32 byte di depan.
    let body = if plain.len() > 32 { &plain[32..] } else { plain };
    let s = String::from_utf8_lossy(body).trim_end_matches('\0').to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Ambil cookie youtube.com/google.com dari profil Chromium di `dir`.
/// Hanya Linux: di Windows/macOS cookie dienkripsi lewat DPAPI/Keychain.
#[cfg(target_os = "linux")]
pub fn read_profile(dir: &Path) -> Result<BTreeMap<String, String>> {
    let db = [dir.join("Cookies"), dir.join("Network").join("Cookies")]
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| anyhow!("Cookies tidak ada di {}", dir.display()))?;
    // Chromium memegang lock; salin ke berkas sementara. TMPDIR bisa menunjuk
    // ke direktori milik pengguna lain (mis. sesi root), jadi salinan dibuat
    // di cache milik pengguna sendiri, mode 0600. Guard membersihkan berkas
    // bahkan kalau sqlite/parser gagal di tengah jalan.
    let Some(cache_dir) = cache_path().parent().map(|p| p.to_path_buf()) else {
        bail!("cache swara tidak diketahui");
    };
    let (mut destination, tmp, guard) = create_private_file(&cache_dir, "cookies")?;
    let mut source = File::open(&db).map_err(|e| anyhow!("buka {}: {e}", db.display()))?;
    std::io::copy(&mut source, &mut destination)
        .map_err(|e| anyhow!("salin {}: {e}", db.display()))?;
    drop(destination);
    let connection = rusqlite::Connection::open_with_flags(
        &tmp,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let mut statement = connection.prepare(
        "select host_key, name, encrypted_value, value from cookies",
    )?;
    let rows = statement.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Vec<u8>>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    let key = key_peanuts();
    let mut jar: BTreeMap<String, (String, String)> = BTreeMap::new();
    for row in rows.flatten() {
        let (host, name, enc, plain) = row;
        // Jangan simpan cookie pelacakan/preferensi atau host yang hanya
        // kebetulan mengandung kata google/youtube.
        if !is_allowed_cookie_host(&host) || !is_session_cookie(&name) {
            continue;
        }
        let value = if !plain.is_empty() {
            plain
        } else if enc.starts_with(b"v10") {
            match decrypt_v10(&enc, &key) {
                Some(v) => v,
                None => continue,
            }
        } else {
            String::new()
        };
        if value.is_empty() {
            continue;
        }
        // Domain yang lebih spesifik menang; cukup satu nilai per nama.
        let mut keep = true;
        if let Some((old_host, _)) = jar.get(&name) {
            keep = host.len() > old_host.len();
        }
        if keep {
            jar.insert(name, (host, value));
        }
    }
    drop(statement);
    drop(connection);
    drop(guard);
    Ok(jar.into_iter().map(|(k, (_, v))| (k, v)).collect())
}

/// Di luar Linux tidak ada kode Chromium sama sekali: AES dan SQLite tidak
/// ikut dibangun, jadi binari Windows/macOS lebih kecil.
#[cfg(not(target_os = "linux"))]
fn import_chromium() -> Result<Session> {
    bail!(
        "impor sesi Chromium baru didukung di Linux. Di sistem ini Swara tetap \
         bisa mencari dan memutar, hanya fitur akun yang belum aktif"
    );
}

/// Impor sesi. Di Android diambil dari WebView, di Linux dari profil Chromium.
pub fn import_any() -> Result<Session> {
    #[cfg(target_os = "android")]
    {
        return import_webview();
    }
    #[cfg(not(target_os = "android"))]
    {
        import_chromium()
    }
}

/// Android: cookie sudah ditulis `Login.java` setelah pengguna login di WebView.
/// Kalau belum ada, halaman login dibuka sendiri dan fungsi ini gagal dengan
/// pesan yang jelas, bukan diam-diam tanpa akun.
#[cfg(target_os = "android")]
fn import_webview() -> Result<Session> {
    let header = crate::android_bridge::baca_cookie().unwrap_or_default();
    let jar = parse_cookie_header(&header);
    if !(jar.contains_key("SAPISID") || jar.contains_key("__Secure-3PAPISID")) {
        crate::android_bridge::buka_login();
        if jar.is_empty() {
            bail!("halaman login dibuka: masuk lewat Google, lalu kembali ke Swara");
        }
        bail!("login belum selesai: selesaikan di halaman Google lalu kembali");
    }
    let s = Session {
        profile: "webview".into(),
        label: String::new(),
        cookies: jar,
        saved_at: now(),
    };
    save(&s)?;
    Ok(s)
}

/// Muat sesi dari profil Chromium pertama yang punya cookie login.
#[cfg(target_os = "linux")]
fn import_chromium() -> Result<Session> {
    let mut last = None;
    for dir in candidates() {
        match read_profile(&dir) {
            Ok(jar) => {
                if jar.contains_key("SAPISID") || jar.contains_key("__Secure-3PAPISID") {
                    let s = Session {
                        profile: dir.display().to_string(),
                        label: String::new(),
                        cookies: jar,
                        saved_at: now(),
                    };
                    save(&s)?;
                    return Ok(s);
                }
                last = Some(format!("{}: tanpa sesi YouTube", dir.display()));
            }
            Err(e) => last = Some(format!("{e}")),
        }
    }
    Err(anyhow!(
        "{}",
        last.unwrap_or_else(|| "tidak ada profil Chromium ditemukan".into())
    ))
}

pub fn cookie_header(s: &Session) -> String {
    s.cookies
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Header `Authorization` gaya web YouTube.
pub fn auth_headers(s: &Session) -> Vec<(String, String)> {
    let sapisid = s
        .cookies
        .get("SAPISID")
        .or_else(|| s.cookies.get("__Secure-3PAPISID"))
        .cloned()
        .unwrap_or_default();
    if sapisid.is_empty() {
        return Vec::new();
    }
    let ts = now();
    let mut h = Sha1::new();
    h.update(format!("{ts} {sapisid} https://music.youtube.com").as_bytes());
    let digest: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    vec![
        ("Cookie".into(), cookie_header(s)),
        ("Authorization".into(), format!("SAPISIDHASH {ts}_{digest}")),
        ("X-Goog-AuthUser".into(), "0".into()),
        ("X-Origin".into(), "https://music.youtube.com".into()),
    ]
}
