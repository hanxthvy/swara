//! Lagu yang disimpan untuk diputar tanpa jaringan.
//!
//! Sengaja di direktori data privat aplikasi, bukan folder Unduhan: di Android
//! itu `files/offline`, jadi begitu aplikasi di-uninstall berkasnya ikut hilang
//! (tidak ada sisa lagu yang tertinggal di penyimpanan bersama). Nama berkas
//! memakai id video supaya tidak perlu basis data.

use std::path::PathBuf;

/// `<data>/offline`. Dibuat saat menyimpan, bukan saat dibaca.
pub fn dir() -> PathBuf {
    crate::paths::data_dir().join("offline")
}

/// Keterangan satu lagu tersimpan. Disimpan di `index.json` supaya daftarnya
/// bisa ditampilkan tanpa jaringan sama sekali.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Simpanan {
    pub id: String,
    pub judul: String,
    pub artis: String,
    pub detik: f64,
    pub sampul: String,
}

impl Simpanan {
    pub fn track(&self) -> crate::api::Track {
        crate::api::Track {
            id: self.id.clone(),
            title: self.judul.clone(),
            artist: self.artis.clone(),
            album: String::new(),
            thumb: self.sampul.clone(),
            dur: String::new(),
            secs: self.detik,
        }
    }
}

fn indeks() -> PathBuf {
    dir().join("index.json")
}

pub fn meta() -> Vec<Simpanan> {
    let Ok(teks) = std::fs::read_to_string(indeks()) else {
        return Vec::new();
    };
    let mut v: Vec<Simpanan> = serde_json::from_str(&teks).unwrap_or_default();
    // Buang entri yang berkasnya sudah tidak ada (mis. dihapus dari luar).
    v.retain(|m| ada(&m.id));
    v
}

fn tulis_meta(v: &[Simpanan]) {
    let d = dir();
    if std::fs::create_dir_all(&d).is_err() {
        return;
    }
    let tmp = d.join("index.json.part");
    if let Ok(teks) = serde_json::to_string(v) {
        if std::fs::write(&tmp, teks).is_ok() {
            let _ = std::fs::rename(&tmp, indeks());
        }
    }
}

fn catat(m: Simpanan) {
    let mut v = meta();
    v.retain(|x| x.id != m.id);
    v.insert(0, m);
    tulis_meta(&v);
}

fn lupakan(id: &str) {
    let mut v = meta();
    v.retain(|x| x.id != id);
    tulis_meta(&v);
}

pub fn berkas(id: &str) -> PathBuf {
    dir().join(format!("{}.m4a", safe_name(id)))
}

/// Id video hanya berisi huruf/angka/-/_, tapi tetap disaring: nama berkas ini
/// datang dari respons jaringan.
pub fn safe_file_name(id: &str) -> String {
    let clean: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() || clean.chars().all(|c| c == '.') {
        "tanpa-id".into()
    } else {
        clean
    }
}

fn safe_name(id: &str) -> String {
    safe_file_name(id)
}

pub fn ada(id: &str) -> bool {
    berkas(id).is_file()
}

pub fn baca(id: &str) -> Option<Vec<u8>> {
    std::fs::read(berkas(id)).ok()
}

pub fn ukuran(id: &str) -> u64 {
    std::fs::metadata(berkas(id)).map(|m| m.len()).unwrap_or(0)
}

/// Tulis ke berkas sementara lalu ganti nama: lagu setengah jadi tidak pernah
/// terlihat sebagai "sudah tersimpan".
pub fn simpan(id: &str, bytes: &[u8]) -> anyhow::Result<()> {
    crate::net::check_length(Some(bytes.len() as u64), crate::net::MAX_AUDIO_BYTES)?;
    let d = dir();
    std::fs::create_dir_all(&d)?;
    let tmp = d.join(format!(".{}.{}.tmp", safe_name(id), std::process::id()));
    std::fs::write(&tmp, bytes)?;
    if let Err(e) = std::fs::rename(&tmp, berkas(id)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

pub fn hapus(id: &str) -> anyhow::Result<()> {
    let p = berkas(id);
    if p.is_file() {
        std::fs::remove_file(p)?;
    }
    let s = sampul_berkas(id);
    if s.is_file() {
        let _ = std::fs::remove_file(s);
    }
    lupakan(id);
    Ok(())
}

// ------------------------------------------------------------ progres unduh

use std::collections::HashMap;
use std::sync::Mutex;

/// Kemajuan unduhan per id lagu, 0..1. Ditulis dari thread pekerja dan dibaca
/// tiap bingkai oleh antarmuka, jadi cukup satu peta bersama — tidak perlu
/// pesan tambahan di saluran `Out`.
static PROGRES: Mutex<Option<HashMap<String, f32>>> = Mutex::new(None);

fn kunci() -> std::sync::MutexGuard<'static, Option<HashMap<String, f32>>> {
    PROGRES.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_progres(id: &str, f: f32) {
    let mut g = kunci();
    g.get_or_insert_with(HashMap::new)
        .insert(id.to_string(), f.clamp(0.0, 1.0));
}

pub fn progres(id: &str) -> Option<f32> {
    kunci().as_ref().and_then(|m| m.get(id).copied())
}

pub fn hapus_progres(id: &str) {
    if let Some(m) = kunci().as_mut() {
        m.remove(id);
    }
}

// ------------------------------------------------------------ sampul

pub fn sampul_berkas(id: &str) -> PathBuf {
    dir().join(format!("{}.jpg", safe_name(id)))
}

/// Sampul ikut disimpan: tanpa ini daftar lagu offline tampil sebagai kotak
/// kosong, dan saat diputar tanpa jaringan tidak ada gambar sama sekali.
pub fn simpan_sampul(id: &str, bytes: &[u8]) -> bool {
    if bytes.is_empty() || bytes.len() as u64 > crate::net::MAX_IMAGE_BYTES {
        return false;
    }
    if std::fs::create_dir_all(dir()).is_err() {
        return false;
    }
    std::fs::write(sampul_berkas(id), bytes).is_ok()
}

pub fn baca_sampul(id: &str) -> Option<Vec<u8>> {
    std::fs::read(sampul_berkas(id)).ok()
}

/// Awalan `thumb` untuk sampul lokal: `lokal:<id>`. Antarmuka memakainya untuk
/// membedakan berkas di data aplikasi dari URL jaringan.
pub const AWALAN_LOKAL: &str = "lokal:";

/// Unduh aliran ke berkas sementara sambil melaporkan kemajuan, lalu ganti nama
/// dan catat metadatanya. `total` 0 berarti server tidak memberi panjang isi;
/// progresnya lalu hanya bisa ditaksir dari jumlah byte.
pub fn simpan_aliran(
    track: &crate::api::Track,
    seconds: f64,
    total: u64,
    reader: &mut dyn std::io::Read,
    cover: Option<&[u8]>,
    mut report: impl FnMut(f32),
) -> anyhow::Result<u64> {
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SEQUENCE: AtomicUsize = AtomicUsize::new(0);

    let base_dir = dir();
    std::fs::create_dir_all(&base_dir)?;
    if total > crate::net::MAX_AUDIO_BYTES {
        anyhow::bail!(
            "ukuran unduhan {total} byte melewati batas {} byte",
            crate::net::MAX_AUDIO_BYTES
        );
    }
    let destination = berkas(&track.id);
    let mut tmp = None;
    let mut f = None;
    for _ in 0..64 {
        let n = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let candidate = base_dir.join(format!(
            ".{}.{}.{}.part",
            safe_name(&track.id),
            std::process::id(),
            n
        ));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&candidate) {
            Ok(file) => {
                tmp = Some(candidate);
                f = Some(std::io::BufWriter::new(file));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    let tmp = tmp.ok_or_else(|| anyhow::anyhow!("tidak bisa membuat berkas unduhan"))?;
    let mut writer =
        f.ok_or_else(|| anyhow::anyhow!("tidak bisa membuka berkas unduhan"))?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut written: u64 = 0;
    let result = (|| -> anyhow::Result<()> {
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            written = written.saturating_add(n as u64);
            if written > crate::net::MAX_AUDIO_BYTES {
                anyhow::bail!(
                    "unduhan melewati batas {} byte",
                    crate::net::MAX_AUDIO_BYTES
                );
            }
            writer.write_all(&buf[..n])?;
            if total > 0 {
                report((written as f32 / total as f32).min(0.999));
            }
        }
        writer.flush()?;
        writer.get_ref().sync_all()?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    drop(writer);
    if written == 0 {
        let _ = std::fs::remove_file(&tmp);
        anyhow::bail!("aliran kosong");
    }
    std::fs::rename(&tmp, destination)?;
    let mut url = track.thumb.clone();
    if let Some(b) = cover {
        if simpan_sampul(&track.id, b) {
            url = format!("{AWALAN_LOKAL}{}", track.id);
        }
    }
    catat(Simpanan {
        id: track.id.clone(),
        judul: track.title.clone(),
        artis: track.artist.clone(),
        detik: if seconds > 0.0 { seconds } else { track.secs },
        sampul: url,
    });
    Ok(written)
}

/// Simpan audio + keterangannya sekaligus. `detik` diambil dari info stream
/// (bukan dari teks durasi di kartu) karena itulah durasi yang dipakai pemutar.
pub fn simpan_lagu(
    track: &crate::api::Track,
    seconds: f64,
    bytes: &[u8],
    cover: Option<&[u8]>,
) -> anyhow::Result<()> {
    simpan(&track.id, bytes)?;
    let mut url = track.thumb.clone();
    if let Some(b) = cover {
        if simpan_sampul(&track.id, b) {
            url = format!("{AWALAN_LOKAL}{}", track.id);
        }
    }
    catat(Simpanan {
        id: track.id.clone(),
        judul: track.title.clone(),
        artis: track.artist.clone(),
        detik: if seconds > 0.0 { seconds } else { track.secs },
        sampul: url,
    });
    Ok(())
}

/// Id lagu yang sudah tersimpan, dibaca sekali saat aplikasi mulai.
pub fn daftar() -> Vec<String> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir()) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|s| s.to_str()) != Some("m4a") {
            continue;
        }
        if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
            out.push(stem.to_string());
        }
    }
    out
}

/// Total ukuran semua lagu tersimpan, untuk ditampilkan di pengaturan.
pub fn total_ukuran() -> u64 {
    daftar().iter().map(|id| ukuran(id)).sum()
}
