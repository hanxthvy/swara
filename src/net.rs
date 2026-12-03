//! Penjaga lalu lintas keluar untuk media.
//!
//! URL audio/gambar berasal dari respons jaringan, jadi tidak boleh langsung
//! dipakai untuk request berikutnya. Hanya HTTPS ke host resmi yang dilayani,
//! dan setiap body dibaca dengan anggaran ukuran yang jelas.

use std::io::Read;

/// Cukup untuk audio berdurasi normal tanpa memberi respons rusak akses ke
/// seluruh RAM.
pub const MAX_AUDIO_BYTES: u64 = 64 * 1024 * 1024;
/// Sampul 544 px seharusnya puluhan KB; 8 MiB masih longgar untuk format aneh.
pub const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
/// JSON respons API tidak mungkin sebesar ini; batas ini melindungi RAM.
pub const MAX_JSON_BYTES: u64 = 16 * 1024 * 1024;
/// HTML beranda bisa besar, tetapi tetap harus dibatasi.
pub const MAX_HTML_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrlKind {
    Audio,
    Image,
}

fn host_or_subdomain(host: &str, parent: &str) -> bool {
    host == parent || host.strip_suffix(parent).is_some_and(|p| p.ends_with('.'))
}

/// Validasi URL media sebelum request dan pada setiap redirect.
pub fn validate_url(url: &str, kind: UrlKind) -> anyhow::Result<()> {
    let u = reqwest::Url::parse(url)?;
    if u.scheme() != "https" {
        anyhow::bail!("URL media wajib HTTPS");
    }
    if !u.username().is_empty() || u.password().is_some() {
        anyhow::bail!("URL media tidak boleh membawa kredensial");
    }
    if let Some(port) = u.port() {
        if port != 443 {
            anyhow::bail!("port media tidak diizinkan: {port}");
        }
    }
    let host = u
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("URL media tanpa host"))?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host == "localhost" || host.parse::<std::net::IpAddr>().is_ok() {
        anyhow::bail!("host lokal tidak diizinkan untuk media");
    }
    let official = match kind {
        UrlKind::Audio => host_or_subdomain(&host, "googlevideo.com"),
        UrlKind::Image => [
            "ytimg.com",
            "ggpht.com",
            "googleusercontent.com",
            "gstatic.com",
        ]
        .iter()
        .any(|parent| host_or_subdomain(&host, parent)),
    };
    if !official {
        anyhow::bail!("host media tidak diizinkan: {host}");
    }
    Ok(())
}

/// Validasi tujuan redirect untuk klien bersama. Gabungan host media dan
/// endpoint API; request awal tetap divalidasi sesuai jenisnya masing-masing.
pub fn is_allowed_redirect(url: &reqwest::Url) -> bool {
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some_and(|p| p != 443)
    {
        return false;
    }
    let Some(host) = url.host_str().map(|h| h.trim_end_matches('.').to_ascii_lowercase()) else {
        return false;
    };
    if host.parse::<std::net::IpAddr>().is_ok() || host == "localhost" {
        return false;
    }
    [
        "googlevideo.com",
        "ytimg.com",
        "ggpht.com",
        "googleusercontent.com",
        "gstatic.com",
        "youtube.com",
        "youtube-nocookie.com",
        "lrclib.net",
    ]
    .iter()
    .any(|parent| host_or_subdomain(&host, parent))
}

pub fn check_length(length: Option<u64>, limit: u64) -> anyhow::Result<()> {
    if let Some(n) = length {
        if n > limit {
            anyhow::bail!("respons {n} byte melewati batas {limit} byte");
        }
    }
    Ok(())
}

/// Baca sampai EOF, tetapi berhenti dengan error begitu anggaran terlampaui.
/// Sengaja tidak mempercayai `Content-Length`: header boleh kosong atau bohong.
pub fn read_limited(mut rd: impl Read, limit: u64) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = rd.read(&mut buf)?;
        if n == 0 {
            return Ok(out);
        }
        let new_len = out.len() as u64 + n as u64;
        if new_len > limit {
            anyhow::bail!("respons melewati batas {limit} byte");
        }
        out.extend_from_slice(&buf[..n]);
    }
}

/// Bungkus `Read` agar respons streaming tidak bisa tumbuh tanpa batas di RAM
/// atau disk. Berbeda dari `take`, pembaca ini menolak kelebihan, bukan diam-
/// diam memotongnya menjadi sukses.
pub struct LimitedReader<R> {
    inner: R,
    remaining: u64,
    limit: u64,
}

impl<R> LimitedReader<R> {
    pub fn new(inner: R, limit: u64) -> Self {
        Self {
            inner,
            remaining: limit,
            limit,
        }
    }
}

impl<R: Read> Read for LimitedReader<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(out)?;
        if n as u64 > self.remaining {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("respons melewati batas {} byte", self.limit),
            ));
        }
        self.remaining -= n as u64;
        Ok(n)
    }
}

/// Decode gambar dengan batas dimensi dan alokasi. `image::load_from_memory`
/// memberi decoder keleluasaan sampai ratusan MB, tidak cocok untuk respons
/// yang asalnya dari internet.
pub fn decode_image(bytes: &[u8]) -> Option<image::DynamicImage> {
    use std::io::Cursor;
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limit = image::Limits::default();
    limit.max_image_width = Some(4096);
    limit.max_image_height = Some(4096);
    limit.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limit);
    reader.decode().ok()
}

pub fn parse_json(bytes: &[u8], limit: u64) -> anyhow::Result<serde_json::Value> {
    check_length(Some(bytes.len() as u64), limit)?;
    Ok(serde_json::from_slice(bytes)?)
}