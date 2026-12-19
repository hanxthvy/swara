//! InnerTube client: pencarian, beranda, halaman koleksi, stream audio, lirik.
//!
//! Cari dan metadata lewat klien WEB_REMIX (butuh kredensial + visitorData).
//! Stream lewat klien VISIONOS (client id 101) yang masih memberi URL langsung
//! tanpa signatureCipher dan tanpa transformasi `n`.

use crate::auth::{self, Session};
use anyhow::{anyhow, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const UA_WEB: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub const UA_VIS: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
const API: &str = "https://music.youtube.com/youtubei/v1/";

#[derive(Clone, Debug, Default)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub dur: String,
    pub secs: f64,
    pub thumb: String,
}

#[derive(Clone, Debug, Default)]
pub struct Card {
    pub kind: String,
    pub id: String,
    pub title: String,
    pub sub: String,
    pub thumb: String,
}

#[derive(Clone, Debug, Default)]
pub struct Row {
    pub title: String,
    pub items: Vec<Card>,
}

#[derive(Clone, Debug, Default)]
pub struct Collection {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub thumb: String,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, Default)]
pub struct LyricLine {
    pub t: f64,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Lyrics {
    pub synced: Vec<LyricLine>,
    pub text: String,
    pub footer: String,
}

#[derive(Clone, Debug, Default)]
pub struct Stream {
    pub url: String,
    pub itag: i64,
    pub mime: String,
    pub kbps: u64,
    pub title: String,
    pub artist: String,
    pub dur: f64,
    pub thumb: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct Creds {
    key: String,
    ver: String,
    vd: String,
    ts: u64,
}

pub struct Api {
    client: reqwest::blocking::Client,
    creds: Mutex<Option<Creds>>,
    session: Mutex<Option<Session>>,
    /// Lagu berikutnya yang URL-nya sudah disiapkan. Body audio sengaja belum
    /// diunduh: prefetch tidak boleh menghabiskan kuota/RAM untuk lagu yang
    /// mungkin dilewati.
    pre: Mutex<Option<(String, Stream)>>,
    /// Batalkan hasil prefetch lama yang datang terlambat.
    pre_gen: std::sync::atomic::AtomicU64,
}

fn cache_dir() -> PathBuf {
    crate::paths::cache_dir()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn collect<'a>(v: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(m) => {
            if let Some(x) = m.get(key) {
                out.push(x);
            }
            for val in m.values() {
                collect(val, key, out);
            }
        }
        Value::Array(a) => {
            for val in a {
                collect(val, key, out);
            }
        }
        _ => {}
    }
}

fn items<'a>(v: &'a Value, key: &str) -> Vec<&'a Value> {
    let mut out = Vec::new();
    collect(v, key, &mut out);
    out
}

/// teks dari `{ runs: [...] }` atau `{ simpleText }`.
fn runs_text(o: &Value) -> String {
    if let Some(s) = o.as_str() {
        return s.to_string();
    }
    let mut s = String::new();
    if let Some(rs) = o.get("runs").and_then(|r| r.as_array()) {
        for r in rs {
            s.push_str(r.get("text").and_then(|t| t.as_str()).unwrap_or(""));
        }
    }
    if s.is_empty() {
        if let Some(t) = o.get("simpleText").and_then(|t| t.as_str()) {
            s = t.to_string();
        }
    }
    s
}

/// teks dari flexColumn musicResponsiveListItemFlexColumnRenderer.
fn col_text(col: &Value) -> String {
    let t = col
        .get("musicResponsiveListItemFlexColumnRenderer")
        .and_then(|c| c.get("text"))
        .cloned()
        .unwrap_or(Value::Null);
    runs_text(&t)
}

fn best_thumb(thumbs: &Value) -> String {
    let arr = match thumbs.as_array() {
        Some(a) => a,
        None => return String::new(),
    };
    let re = Regex::new(r"=w(\d+)-h(\d+)").unwrap();
    let mut best = "";
    let mut best_w = -1i64;
    for t in arr {
        let u = t.get("url").and_then(|u| u.as_str()).unwrap_or("");
        let w = re
            .captures(u)
            .and_then(|c| c.get(1).and_then(|m| m.as_str().parse::<i64>().ok()))
            .unwrap_or(0);
        if w > best_w {
            best_w = w;
            best = u;
        }
    }
    let strip = Regex::new(r"=w\d+-h\d+.*$").unwrap();
    strip.replace(best, "=w544-h544-l90-rj").to_string()
}

/// "3:24" -> detik
fn parse_dur(s: &str) -> f64 {
    let mut total = 0f64;
    for part in s.split(':') {
        total = total * 60.0 + part.trim().parse::<f64>().unwrap_or(0.0);
    }
    total
}

impl Api {
    pub fn new() -> Self {
        let redirect = reqwest::redirect::Policy::custom(|attempt| {
            if crate::net::is_allowed_redirect(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("redirect ke host tidak diizinkan")
            }
        });
        // Jangan pernah fallback ke Client::new(): default-nya menerima
        // redirect ke host lain tanpa pemeriksaan.
        let client = reqwest::blocking::Client::builder()
            .user_agent(UA_WEB)
            .timeout(Duration::from_secs(40))
            .redirect(redirect)
            .build()
            .expect("membangun klien HTTP");
        let cached = fs::read(cache_dir().join("creds.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Creds>(&b).ok());
        // Sesi lama mungkin dibuat sebelum cookie disaring; bersihkan saat
        // dibaca supaya tidak membawa seluruh jar Google terus-menerus.
        let session = auth::load().map(|mut s| {
            s.cookies.retain(|k, _| auth::is_session_cookie(k));
            s
        });
        Api {
            client,
            creds: Mutex::new(cached),
            session: Mutex::new(session),
            pre: Mutex::new(None),
            pre_gen: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// Ambil metadata stream yang sudah disiapkan. Body audio baru diunduh
    /// setelah benar-benar dipakai.
    pub fn take_ready(&self, id: &str) -> Option<Stream> {
        let mut pre = self.pre.lock().unwrap();
        match pre.as_ref() {
            Some((pre_id, _)) if pre_id == id => pre.take().map(|(_, s)| s),
            _ => None,
        }
    }

    pub fn ready(&self, id: &str) -> bool {
        self.pre
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|(pre_id, _)| pre_id == id)
    }

    /// Siapkan URL lagu berikutnya tanpa mengunduh isi audionya.
    pub fn prefetch(self: &Arc<Self>, t: &Track) {
        if t.id.is_empty() || self.ready(&t.id) {
            return;
        }
        let generation = self
            .pre_gen
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        *self.pre.lock().unwrap() = None;
        let api = self.clone();
        let id = t.id.clone();
        let _ = std::thread::Builder::new()
            .name("siapkan".into())
            .spawn(move || {
                if let Ok(s) = api.stream(&id) {
                    if api.pre_gen.load(std::sync::atomic::Ordering::SeqCst) != generation {
                        return;
                    }
                    let mut pre = api.pre.lock().unwrap();
                    if pre.is_none() {
                        *pre = Some((id, s));
                    }
                }
            });
    }

    /// URL kosong hanya untuk pemutaran offline.
    pub fn fetch_audio_stream(&self, url: &str, tag: &str) -> Arc<crate::stream::Buf> {
        if let Err(e) = crate::net::validate_url(url, crate::net::UrlKind::Audio) {
            let b = crate::stream::Buf::new();
            b.fail(format!("URL audio ditolak: {e:#}"));
            return b;
        }
        crate::stream::download(
            self.client.clone(),
            url.to_string(),
            UA_VIS,
            tag.to_string(),
        )
    }

    fn creds(&self) -> Result<Creds> {
        let mut lock = self.creds.lock().unwrap();
        if let Some(c) = lock.as_ref() {
            if c.ts + 86_400 > now() && !c.key.is_empty() {
                return Ok(c.clone());
            }
        }
        let resp = self.client.get("https://music.youtube.com/").send()?;
        if !resp.status().is_success() {
            return Err(anyhow!("beranda http {}", resp.status()));
        }
        let b = crate::net::read_limited(resp, crate::net::MAX_HTML_BYTES)?;
        let html = String::from_utf8_lossy(&b);
        let grab = |pat: &str| -> Option<String> {
            Regex::new(pat)
                .unwrap()
                .captures(&html)
                .and_then(|c| c.get(1).map(|m| m.as_str().to_string()))
        };
        let c = Creds {
            key: grab(r#""INNERTUBE_API_KEY":"([^"]+)""#).unwrap_or_default(),
            ver: grab(r#""INNERTUBE_CONTEXT_CLIENT_VERSION":"([^"]+)""#).unwrap_or_default(),
            vd: grab(r#""VISITOR_DATA":"([^"]+)""#).unwrap_or_default(),
            ts: now(),
        };
        if c.key.is_empty() || c.ver.is_empty() || c.vd.is_empty() {
            return Err(anyhow!("kredensial InnerTube gagal diambil"));
        }
        let _ = fs::create_dir_all(cache_dir());
        let _ = fs::write(cache_dir().join("creds.json"), serde_json::to_vec(&c)?);
        *lock = Some(c.clone());
        Ok(c)
    }

    fn ctx_remix(c: &Creds) -> Value {
        json!({"client": {
            "clientName": "WEB_REMIX", "clientVersion": c.ver,
            "hl": "id", "gl": "ID", "visitorData": c.vd,
        }})
    }

    fn itube(&self, ep: &str, body: Value) -> Result<Value> {
        let c = self.creds()?;
        let url = format!("{API}{ep}?key={}&prettyPrint=false", c.key);
        let mut req = self
            .client
            .post(&url)
            .header("Content-Type", "application/json")
            .header("X-Youtube-Client-Name", "67")
            .header("X-Youtube-Client-Version", &c.ver)
            .header("X-Goog-Visitor-Id", &c.vd)
            .header("Origin", "https://music.youtube.com")
            .header("Referer", "https://music.youtube.com/");
        if let Some(s) = self.session.lock().unwrap().as_ref() {
            for (k, v) in auth::auth_headers(s) {
                req = req.header(k, v);
            }
        }
        let resp = req.json(&body).send()?;
        if !resp.status().is_success() {
            return Err(anyhow!("{} -> {}", ep, resp.status()));
        }
        let b = crate::net::read_limited(resp, crate::net::MAX_JSON_BYTES)?;
        crate::net::parse_json(&b, crate::net::MAX_JSON_BYTES)
    }

    pub fn search(&self, q: &str, limit: usize) -> Result<Vec<Track>> {
        let c = self.creds()?;
        let body = json!({
            "context": Self::ctx_remix(&c),
            "query": q,
            "params": "EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D",
        });
        let resp = self.itube("search", body)?;
        let mut out: Vec<Track> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for it in items(&resp, "musicResponsiveListItemRenderer") {
            let vid = match it
                .get("playlistItemData")
                .and_then(|p| p.get("videoId"))
                .and_then(|v| v.as_str())
            {
                Some(v) => v.to_string(),
                None => continue,
            };
            if !seen.insert(vid.clone()) {
                continue;
            }
            let fc = it.get("flexColumns").and_then(|f| f.as_array()).cloned().unwrap_or_default();
            let title = fc.first().map(|c| col_text(c)).unwrap_or_default();
            let byline = fc.get(1).map(|c| col_text(c)).unwrap_or_default();
            let mut parts: Vec<String> = byline.split('•').map(|p| p.trim().to_string()).collect();
            let dur_re = Regex::new(r"^\d{1,2}[.:]\d{2}$").unwrap();
            let mut dur = String::new();
            if let Some(last) = parts.last() {
                if dur_re.is_match(last) {
                    dur = parts.pop().unwrap().replace('.', ":");
                }
            }
            let artist = parts.first().cloned().unwrap_or_default();
            let album = parts.get(1).cloned().unwrap_or_default();
            let secs = parse_dur(&dur);
            out.push(Track {
                id: vid,
                title,
                artist,
                album,
                dur,
                secs,
                thumb: best_thumb(
                    it.get("thumbnail")
                        .and_then(|t| t.get("musicThumbnailRenderer"))
                        .and_then(|m| m.get("thumbnail"))
                        .and_then(|t| t.get("thumbnails"))
                        .unwrap_or(&Value::Null),
                ),
            });
            if out.len() >= limit {
                break;
            }
        }
        Ok(out)
    }

    pub fn suggest(&self, q: &str) -> Result<Vec<String>> {
        let c = self.creds()?;
        let resp = self.itube(
            "music/get_search_suggestions",
            json!({"context": Self::ctx_remix(&c), "input": q}),
        )?;
        let mut out: Vec<String> = Vec::new();
        for it in items(&resp, "searchSuggestionRenderer") {
            let t = it.get("suggestion").map(runs_text).unwrap_or_default();
            if !t.is_empty() && !out.contains(&t) {
                out.push(t);
            }
        }
        out.truncate(8);
        Ok(out)
    }

    /// Ambil kredensial baru, buang yang tersimpan. Dipakai kalau googlevideo
    /// menolak URL (403): visitorData lama kadang sudah tidak dianggap sah
    /// walau umurnya belum sehari.
    fn segarkan_creds(&self) -> Result<Creds> {
        *self.creds.lock().unwrap() = None;
        let _ = fs::remove_file(cache_dir().join("creds.json"));
        self.creds()
    }

    pub fn stream(&self, video_id: &str) -> Result<Stream> {
        let mut segar = false;
        loop {
            let c = if segar {
                self.segarkan_creds()?
            } else {
                self.creds()?
            };
            let s = self.stream_dengan(video_id, &c)?;
            // Permintaan seukuran asli (`bytes=0-`): visitorData yang ditandai
            // masih menjawab 206 untuk potongan kecil, tapi 403 untuk unduhan
            // penuh. Jadi yang dicek harus bentuk yang sama dengan unduhan.
            let url_ok = self
                .client
                .get(&s.url)
                .header("User-Agent", UA_VIS)
                .header("Range", "bytes=0-")
                .header("Accept-Encoding", "identity")
                .timeout(Duration::from_secs(20))
                .send()
                .map(|r| r.status().is_success() || r.status().as_u16() == 206)
                .unwrap_or(false);
            if url_ok {
                return Ok(s);
            }
            if segar {
                return Err(anyhow!("URL audio ditolak googlevideo"));
            }
            segar = true;
        }
    }

    fn stream_dengan(&self, video_id: &str, c: &Creds) -> Result<Stream> {
        let body = json!({
            "context": {"client": {
                "clientName": "VISIONOS", "clientVersion": "1.02",
                "deviceMake": "Apple", "deviceModel": "RealityDevice17,1",
                "osName": "visionOS", "osVersion": "26.5.23O471",
                "hl": "id", "gl": "ID", "visitorData": c.vd.clone(),
            }},
            "videoId": video_id,
            "contentCheckOk": true,
            "racyCheckOk": true,
        });
        let resp = self
            .client
            .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .header("Content-Type", "application/json")
            .header("User-Agent", UA_VIS)
            .header("X-Youtube-Client-Name", "101")
            .header("X-Youtube-Client-Version", "1.02")
            .header("X-Goog-Visitor-Id", &c.vd)
            .header("X-Goog-Api-Format-Version", "1")
            .header("Origin", "https://www.youtube.com")
            .json(&body)
            .send()?;
        if !resp.status().is_success() {
            return Err(anyhow!("player http {}", resp.status()));
        }
        let b = crate::net::read_limited(resp, crate::net::MAX_JSON_BYTES)?;
        let resp: Value = crate::net::parse_json(&b, crate::net::MAX_JSON_BYTES)?;

        let status = resp
            .pointer("/playabilityStatus/status")
            .and_then(|v| v.as_str())
            .unwrap_or("?");
        if status != "OK" {
            let reason = resp
                .pointer("/playabilityStatus/reason")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            return Err(anyhow!("{status}: {reason}"));
        }

        let mut formats: Vec<&Value> = resp
            .pointer("/streamingData/adaptiveFormats")
            .and_then(|f| f.as_array())
            .map(|a| a.iter().collect())
            .unwrap_or_default();
        formats.retain(|f| {
            f.get("mimeType").and_then(|m| m.as_str()).unwrap_or("").starts_with("audio")
                && f.get("url").is_some()
        });
        if formats.is_empty() {
            return Err(anyhow!("tidak ada format audio ber-url"));
        }
        // Prioritaskan AAC dalam mp4: rodio mendekodenya lewat symphonia tanpa
        // perlu container webm.
        formats.sort_by_key(|f| {
            let mime = f.get("mimeType").and_then(|m| m.as_str()).unwrap_or("");
            let is_mp4 = mime.contains("mp4");
            let br = f.get("bitrate").and_then(|b| b.as_u64()).unwrap_or(0);
            (is_mp4 as u64, br)
        });
        let f = formats.last().unwrap();
        let vd = resp.get("videoDetails").cloned().unwrap_or(Value::Null);
        let thumb = best_thumb(
            resp.pointer("/microformat/microformatDataRenderer/thumbnail/thumbnails")
                .or_else(|| vd.pointer("/thumbnail/thumbnails"))
                .unwrap_or(&Value::Null),
        );
        let author = vd.get("author").and_then(|a| a.as_str()).unwrap_or("");
        let artist = Regex::new(r"\s*-?\s*Topic$")
            .unwrap()
            .replace(author, "")
            .to_string();
        Ok(Stream {
            url: f.get("url").and_then(|u| u.as_str()).unwrap_or("").to_string(),
            itag: f.get("itag").and_then(|i| i.as_i64()).unwrap_or(0),
            mime: f.get("mimeType").and_then(|m| m.as_str()).unwrap_or("").to_string(),
            kbps: f.get("bitrate").and_then(|b| b.as_u64()).unwrap_or(0) / 1000,
            title: vd.get("title").and_then(|t| t.as_str()).unwrap_or("").to_string(),
            artist: artist.trim().to_string(),
            dur: vd
                .get("lengthSeconds")
                .and_then(|l| l.as_str())
                .and_then(|l| l.parse::<f64>().ok())
                .unwrap_or(0.0),
            thumb,
        })
    }

    /// Status suka satu lagu menurut akun: `LIKE` dihitung suka, selain itu
    /// tidak. Memakai `next` bergaya panel tonton (tanpa `params` radio) karena
    /// hanya bentuk itu yang membawa `likeStatus` per baris untuk akun login.
    pub fn like_status(&self, video_id: &str) -> Result<bool> {
        if !self.logged_in() {
            return Ok(false);
        }
        let c = self.creds()?;
        let resp = self.itube(
            "next",
            json!({
                "context": Self::ctx_remix(&c),
                "videoId": video_id,
                "isAudioOnly": true,
                "playlistId": format!("RDAMVM{video_id}"),
                "enablePersistentPlaylistPanel": true,
                "tunerSettingValue": "AUTOMIX_SETTING_NORMAL",
                "watchEndpointMusicSupportedConfigs": {
                    "watchEndpointMusicConfig": {
                        "hasPersistentPlaylistPanel": true,
                        "musicVideoType": "MUSIC_VIDEO_TYPE_ATV"
                    }
                }
            }),
        )?;
        for it in items(&resp, "playlistPanelVideoRenderer") {
            if it.get("videoId").and_then(|v| v.as_str()) != Some(video_id) {
                continue;
            }
            if let Some(s) = it.get("likeStatus").and_then(|v| v.as_str()) {
                return Ok(s.eq_ignore_ascii_case("LIKE"));
            }
        }
        // Panel radio tidak membawa `likeStatus` per baris; tombolnya ada di
        // playerOverlays (likeButtonRenderer) dan itu yang dipakai web YT Music.
        if let Some(acts) = resp
            .pointer("/playerOverlays/playerOverlayRenderer/actions")
            .and_then(|v| v.as_array())
        {
            for a in acts {
                let Some(lb) = a.get("likeButtonRenderer") else { continue };
                if let Some(s) = lb.get("likeStatus").and_then(|v| v.as_str()) {
                    return Ok(s.eq_ignore_ascii_case("LIKE"));
                }
            }
        }
        Ok(false)
    }

    pub fn radio(&self, video_id: &str, limit: usize) -> Result<Vec<Track>> {
        let c = self.creds()?;
        let resp = self.itube(
            "next",
            json!({
                "context": Self::ctx_remix(&c),
                "videoId": video_id,
                "isAudioOnly": true,
                "playlistId": format!("RDAMVM{video_id}"),
            }),
        )?;
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        seen.insert(video_id.to_string());
        for it in items(&resp, "playlistPanelVideoRenderer") {
            let vid = it
                .get("videoId")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| {
                    it.pointer("/navigationEndpoint/watchEndpoint/videoId")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                });
            let vid = match vid {
                Some(v) => v,
                None => continue,
            };
            if !seen.insert(vid.clone()) {
                continue;
            }
            let dur = it
                .get("lengthText")
                .map(|l| runs_text(l))
                .unwrap_or_default();
            let artist = it
                .get("longBylineText")
                .map(|l| runs_text(l))
                .unwrap_or_default()
                .split('•')
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            out.push(Track {
                id: vid,
                title: it.get("title").map(|t| runs_text(t)).unwrap_or_default(),
                artist,
                album: String::new(),
                secs: parse_dur(&dur),
                dur,
                thumb: best_thumb(
                    it.get("thumbnail")
                        .and_then(|t| t.get("thumbnails"))
                        .unwrap_or(&Value::Null),
                ),
            });
            if out.len() >= limit {
                break;
            }
        }
        Ok(out)
    }

    fn card(node: &Value) -> Option<Card> {
        if let Some(two) = node.get("musicTwoRowItemRenderer") {
            let nav = |n: &Value| -> (String, String) {
                if let Some(we) = n.pointer("/navigationEndpoint/watchEndpoint/videoId") {
                    return ("song".into(), we.as_str().unwrap_or("").to_string());
                }
                if let Some(be) = n.pointer("/navigationEndpoint/browseEndpoint/browseId") {
                    return ("browse".into(), be.as_str().unwrap_or("").to_string());
                }
                if let Some(v) = n.get("videoId").and_then(|v| v.as_str()) {
                    return ("song".into(), v.to_string());
                }
                (String::new(), String::new())
            };
            let (mut kind, mut id) = nav(two);
            if id.is_empty() {
                if let Some(ov) = two.pointer(
                    "/thumbnailOverlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint",
                ) {
                    let (k, i) = nav(ov);
                    kind = k;
                    id = i;
                }
            }
            let thumb = best_thumb(
                two.pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails")
                    .or_else(|| {
                        two.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
                    })
                    .unwrap_or(&Value::Null),
            );
            return Some(Card {
                kind,
                id,
                title: two.get("title").map(runs_text).unwrap_or_default(),
                sub: two.get("subtitle").map(runs_text).unwrap_or_default(),
                thumb,
            });
        }
        if let Some(resp) = node.get("musicResponsiveListItemRenderer") {
            let fc = resp
                .get("flexColumns")
                .and_then(|f| f.as_array())
                .cloned()
                .unwrap_or_default();
            let mut id = resp
                .pointer("/playlistItemData/videoId")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let mut kind = "song".to_string();
            if id.is_empty() {
                if let Some(we) = resp.pointer("/navigationEndpoint/watchEndpoint/videoId") {
                    id = we.as_str().unwrap_or("").to_string();
                    kind = "song".into();
                } else if let Some(be) = resp.pointer("/navigationEndpoint/browseEndpoint/browseId") {
                    id = be.as_str().unwrap_or("").to_string();
                    kind = "browse".into();
                }
            }
            let sub = fc
                .iter()
                .skip(1)
                .map(col_text)
                .collect::<Vec<_>>()
                .join(" • ");
            return Some(Card {
                kind,
                id,
                title: fc.first().map(|c| col_text(c)).unwrap_or_default(),
                sub,
                thumb: best_thumb(
                    resp.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
                        .unwrap_or(&Value::Null),
                ),
            });
        }
        None
    }

    pub fn home(&self) -> Result<Vec<Row>> {
        let c = self.creds()?;
        let resp = self.itube(
            "browse",
            json!({"context": Self::ctx_remix(&c), "browseId": "FEmusic_home"}),
        )?;
        let mut rows = Vec::new();
        for sh in items(&resp, "musicCarouselShelfRenderer") {
            let title = sh
                .pointer("/header/musicCarouselShelfBasicHeaderRenderer/title")
                .map(runs_text)
                .unwrap_or_default();
            let mut cards: Vec<Card> = Vec::new();
            for node in sh
                .get("contents")
                .and_then(|c| c.as_array())
                .cloned()
                .unwrap_or_default()
            {
                if let Some(card) = Self::card(&node) {
                    if !card.id.is_empty() {
                        cards.push(card);
                    }
                }
            }
            cards.truncate(20);
            if !cards.is_empty() {
                rows.push(Row { title, items: cards });
            }
        }
        // Kategori tambahan: YouTube Music asli punya banyak rak, bukan cuma
        // dua baris dari FEmusic_home. Ambil dari halaman browse lain.
        for bid in [
            "FEmusic_charts",
            "FEmusic_new_releases",
            "FEmusic_moods_and_genres",
        ] {
            match self.shelves(bid) {
                Ok(mut extra) => {
                    eprintln!("[swara] rak tambahan {}: {}", bid, extra.len());
                    rows.append(&mut extra);
                }
                Err(e) => eprintln!("[swara] rak tambahan {bid} gagal: {e:#}"),
            }
        }
        Ok(rows)
    }

    /// Rak (carousel) dan kisi (grid) dari halaman browse mana pun, dipakai
    /// beranda untuk menambah kategori seperti tangga lagu dan rilisan baru.
    pub fn shelves(&self, browse_id: &str) -> Result<Vec<Row>> {
        let c = self.creds()?;
        let resp = self.itube(
            "browse",
            json!({"context": Self::ctx_remix(&c), "browseId": browse_id}),
        )?;
        let mut rows = Vec::new();
        for sh in items(&resp, "musicCarouselShelfRenderer") {
            let title = sh
                .pointer("/header/musicCarouselShelfBasicHeaderRenderer/title")
                .map(runs_text)
                .unwrap_or_default();
            let mut cards: Vec<Card> = Vec::new();
            for node in sh
                .get("contents")
                .and_then(|c| c.as_array())
                .cloned()
                .unwrap_or_default()
            {
                if let Some(card) = Self::card(&node) {
                    if !card.id.is_empty() {
                        cards.push(card);
                    }
                }
            }
            cards.truncate(16);
            if !cards.is_empty() && !title.is_empty() {
                rows.push(Row { title, items: cards });
            }
        }
        for g in items(&resp, "musicGridRenderer") {
            let mut cards: Vec<Card> = Vec::new();
            for node in g
                .get("items")
                .and_then(|c| c.as_array())
                .cloned()
                .unwrap_or_default()
            {
                if let Some(card) = Self::card(&node) {
                    if !card.id.is_empty() {
                        cards.push(card);
                    }
                }
            }
            cards.truncate(18);
            if !cards.is_empty() {
                rows.push(Row {
                    title: match browse_id {
                        "FEmusic_moods_and_genres" => "Suasana & genre".to_string(),
                        _ => "Jelajahi".to_string(),
                    },
                    items: cards,
                });
            }
        }
        Ok(rows)
    }

    pub fn browse(&self, browse_id: &str) -> Result<Collection> {
        let c = self.creds()?;
        let resp = self.itube(
            "browse",
            json!({"context": Self::ctx_remix(&c), "browseId": browse_id}),
        )?;
        let mut head = Value::Null;
        for key in [
            "musicDetailHeaderRenderer",
            "musicResponsiveHeaderRenderer",
            "musicEditablePlaylistDetailHeaderRenderer",
        ] {
            if let Some(h) = items(&resp, key).first() {
                head = (*h).clone();
                break;
            }
        }
        let mut title = String::new();
        let mut thumb = String::new();
        let mut sub = String::new();
        if !head.is_null() {
            title = head.get("title").map(runs_text).unwrap_or_default();
            thumb = best_thumb(
                head.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
                    .or_else(|| {
                        head.pointer("/thumbnail/croppedSquareThumbnailRenderer/thumbnail/thumbnails")
                    })
                    .unwrap_or(&Value::Null),
            );
            sub = head.get("subtitle").map(runs_text).unwrap_or_default();
            if sub.is_empty() {
                sub = head.get("secondSubtitle").map(runs_text).unwrap_or_default();
            }
        }
        let mut tracks = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for node in items(&resp, "musicResponsiveListItemRenderer") {
            let n = json!({"musicResponsiveListItemRenderer": node});
            if let Some(card) = Self::card(&n) {
                if card.id.is_empty() || !seen.insert(card.id.clone()) {
                    continue;
                }
                let fc = node
                    .get("flexColumns")
                    .and_then(|f| f.as_array())
                    .cloned()
                    .unwrap_or_default();
                let mut artist = String::new();
                let mut dur = String::new();
                if let Some(second) = fc.get(1) {
                    let parts: Vec<String> = col_text(second)
                        .split('•')
                        .map(|p| p.trim().to_string())
                        .collect();
                    artist = parts.first().cloned().unwrap_or_default();
                    dur = parts.last().cloned().unwrap_or_default();
                    if !Regex::new(r"^\d{1,2}[.:]\d{2}$").unwrap().is_match(&dur) {
                        dur.clear();
                    }
                }
                // Baris daftar membawa sampulnya sendiri di `thumbnail`, bukan di
                // kartu dua baris. Dulu di sini cuma `card.thumb`, dan untuk halaman
                // album/singel itu kosong sehingga semua baris tampil tanpa gambar.
                let mut sampul = String::new();
                for jalur in [
                    "/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails",
                    "/thumbnail/croppedSquareThumbnailRenderer/thumbnail/thumbnails",
                ] {
                    let v = node.pointer(jalur).cloned().unwrap_or(Value::Null);
                    sampul = best_thumb(&v);
                    if !sampul.is_empty() {
                        break;
                    }
                }
                if sampul.is_empty() {
                    sampul = card.thumb;
                }
                tracks.push(Track {
                    id: card.id,
                    title: card.title,
                    artist,
                    album: String::new(),
                    secs: parse_dur(&dur),
                    dur,
                    thumb: sampul,
                });
            }
        }
        if title.is_empty() {
            title = browse_id.to_string();
        }
        Ok(Collection {
            id: browse_id.to_string(),
            title,
            sub,
            thumb,
            tracks,
        })
    }

    pub fn lyrics(&self, title: &str, artist: &str, secs: f64) -> Lyrics {
        let mut out = Lyrics::default();
        if let Some((synced, plain)) = self.lrclib(title, artist, secs) {
            out.synced = synced;
            out.text = plain;
        }
        out
    }

    fn lrclib(&self, title: &str, artist: &str, duration: f64) -> Option<(Vec<LyricLine>, String)> {
        if title.is_empty() {
            return None;
        }
        let q = format!("{} {}", artist, title);
        let url = reqwest::Url::parse_with_params("https://lrclib.net/api/search", &[("q", q.as_str())]).ok()?;
        let resp = self
            .client
            .get(url)
            .header("User-Agent", "swara/0.1 (local player)")
            .send()
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let b = crate::net::read_limited(resp, crate::net::MAX_JSON_BYTES).ok()?;
        let data: Value = crate::net::parse_json(&b, crate::net::MAX_JSON_BYTES).ok()?;
        let arr = data.as_array()?;
        let mut best: Option<(f64, &Value)> = None;
        for c in arr {
            let has_any = c
                .get("syncedLyrics")
                .and_then(|s| s.as_str())
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
                || c.get("plainLyrics")
                    .and_then(|s| s.as_str())
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false);
            if !has_any {
                continue;
            }
            let d = c.get("duration").and_then(|d| d.as_f64()).unwrap_or(0.0);
            let mut dist = (d - duration).abs();
            if !artist.is_empty() {
                let a: String = artist.to_lowercase().chars().take(6).collect();
                let name = c
                    .get("artistName")
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .to_lowercase();
                if !name.contains(&a) {
                    dist += 30.0;
                }
            }
            if best.map(|(bd, _)| dist < bd).unwrap_or(true) {
                best = Some((dist, c));
            }
        }
        let (dist, cand) = best?;
        if dist > 6.0 {
            return None;
        }
        let lines = parse_lrc(cand.get("syncedLyrics").and_then(|s| s.as_str()).unwrap_or(""));
        let plain = cand
            .get("plainLyrics")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if lines.is_empty() && plain.is_empty() {
            None
        } else {
            Some((lines, plain))
        }
    }

    /// Ambil audio utuh. Range `bytes=0-` wajib: tanpa Range googlevideo
    /// menahan laju ke ~40 KB/s dan koneksinya menggantung.
    pub fn fetch_audio(&self, url: &str) -> Result<Vec<u8>> {
        crate::net::validate_url(url, crate::net::UrlKind::Audio)?;
        let resp = self
            .client
            .get(url)
            .header("User-Agent", UA_VIS)
            .header("Range", "bytes=0-")
            .header("Accept-Encoding", "identity")
            .timeout(Duration::from_secs(120))
            .send()?;
        if !resp.status().is_success() && resp.status().as_u16() != 206 {
            return Err(anyhow!("stream http {}", resp.status()));
        }
        crate::net::check_length(resp.content_length(), crate::net::MAX_AUDIO_BYTES)?;
        let bytes = crate::net::read_limited(resp, crate::net::MAX_AUDIO_BYTES)?;
        if bytes.len() < 4096 {
            return Err(anyhow!("audio terlalu kecil ({} B)", bytes.len()));
        }
        Ok(bytes)
    }

    /// Audio sebagai aliran byte, untuk unduhan yang perlu progres. Pemanggil
    /// membaca per potong dan tahu panjang isinya (`total`), jadi bilah kemajuan
    /// bisa bergerak — bukan menunggu satu file utuh lalu melompat ke 100%.
    pub fn audio_aliran(
        &self,
        url: &str,
    ) -> Result<(Box<dyn std::io::Read + Send>, Option<u64>)> {
        crate::net::validate_url(url, crate::net::UrlKind::Audio)?;
        let resp = self
            .client
            .get(url)
            .header("User-Agent", UA_VIS)
            .header("Range", "bytes=0-")
            .header("Accept-Encoding", "identity")
            .timeout(Duration::from_secs(300))
            .send()?;
        if !resp.status().is_success() && resp.status().as_u16() != 206 {
            return Err(anyhow!("stream http {}", resp.status()));
        }
        let total = resp.content_length();
        crate::net::check_length(total, crate::net::MAX_AUDIO_BYTES)?;
        let rd = crate::net::LimitedReader::new(resp, crate::net::MAX_AUDIO_BYTES);
        Ok((Box::new(rd), total))
    }

    pub fn fetch_image(&self, url: &str) -> Result<Vec<u8>> {
        if url.is_empty() {
            return Err(anyhow!("url kosong"));
        }
        // Sampul lagu tersimpan: berkasnya ada di data aplikasi, jangan pernah
        // menyentuh jaringan (lagu offline harus tetap bergambar tanpa sinyal).
        if let Some(id) = url.strip_prefix(crate::offline::AWALAN_LOKAL) {
            return crate::offline::baca_sampul(id).ok_or_else(|| anyhow!("sampul lokal hilang"));
        }
        crate::net::validate_url(url, crate::net::UrlKind::Image)?;
        let resp = self.client.get(url).send()?;
        if !resp.status().is_success() {
            return Err(anyhow!("gambar http {}", resp.status()));
        }
        crate::net::check_length(resp.content_length(), crate::net::MAX_IMAGE_BYTES)?;
        crate::net::read_limited(resp, crate::net::MAX_IMAGE_BYTES)
    }
}


impl Api {
    pub fn logged_in(&self) -> bool {
        self.session
            .lock()
            .unwrap()
            .as_ref()
            .map(|s| !s.cookies.is_empty())
            .unwrap_or(false)
    }

    pub fn session_label(&self) -> Option<String> {
        self.session.lock().unwrap().as_ref().map(|s| {
            if s.label.is_empty() {
                "Sesi Chromium".to_string()
            } else {
                s.label.clone()
            }
        })
    }

    /// Impor cookie dari profil Chromium, lalu pastikan sesinya benar-benar hidup.
    pub fn login(&self) -> Result<String> {
        let mut s = auth::import_any()?;
        let label = self
            .account_label(&s)
            .unwrap_or_else(|| "Akun YouTube".to_string());
        s.label = label.clone();
        auth::save(&s)?;
        *self.session.lock().unwrap() = Some(s);
        Ok(label)
    }

    pub fn logout(&self) {
        auth::clear();
        #[cfg(target_os = "android")]
        crate::android_bridge::logout_account();
        *self.session.lock().unwrap() = None;
    }

    fn account_label(&self, s: &Session) -> Option<String> {
        let c = self.creds().ok()?;
        let mut req = self
            .client
            .post(format!(
                "{API}account/account_menu?key={}&prettyPrint=false",
                c.key
            ))
            .header("Content-Type", "application/json")
            .header("X-Youtube-Client-Name", "67")
            .header("X-Youtube-Client-Version", &c.ver)
            .header("X-Goog-Visitor-Id", &c.vd)
            .header("Origin", "https://music.youtube.com")
            .header("Referer", "https://music.youtube.com/");
        for (k, v) in auth::auth_headers(s) {
            req = req.header(k, v);
        }
        let resp = req
            .json(&json!({"context": Self::ctx_remix(&c)}))
            .send()
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let b = crate::net::read_limited(resp, crate::net::MAX_JSON_BYTES).ok()?;
        let resp: Value = crate::net::parse_json(&b, crate::net::MAX_JSON_BYTES).ok()?;
        // Aktifkan akun: nama tampilan ada di activeAccountHeaderRenderer.
        fn find_name(v: &Value) -> Option<String> {
            if let Value::Object(m) = v {
                if let Some(acc) = m.get("accountName") {
                    let t = runs_text(acc);
                    if !t.is_empty() {
                        return Some(t);
                    }
                }
                for x in m.values() {
                    if let Some(n) = find_name(x) {
                        return Some(n);
                    }
                }
            } else if let Value::Array(a) = v {
                for x in a {
                    if let Some(n) = find_name(x) {
                        return Some(n);
                    }
                }
            }
            None
        }
        find_name(&resp)
    }

    /// Playlist milik akun (butuh sesi).
    pub fn library(&self) -> Result<Vec<Card>> {
        let c = self.creds()?;
        let resp = self.itube(
            "browse",
            json!({"context": Self::ctx_remix(&c), "browseId": "FEmusic_liked_playlists"}),
        )?;
        let mut out: Vec<Card> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for node in items(&resp, "musicTwoRowItemRenderer") {
            if let Some(card) = Self::card(&json!({"musicTwoRowItemRenderer": node})) {
                if !card.id.is_empty() && seen.insert(card.id.clone()) {
                    out.push(card);
                }
            }
        }
        Ok(out)
    }

    /// Suka / batal suka sebuah lagu.
    pub fn rate(&self, video_id: &str, like: bool) -> Result<()> {
        let c = self.creds()?;
        let s = self.session.lock().unwrap().clone();
        let s = s.ok_or_else(|| anyhow!("belum masuk"))?;
        let url = format!("{API}like/like?key={}&prettyPrint=false", c.key);
        let mut req = self
            .client
            .post(&url)
            .header("Content-Type", "application/json")
            .header("X-Youtube-Client-Name", "67")
            .header("X-Youtube-Client-Version", &c.ver)
            .header("Origin", "https://music.youtube.com");
        for (k, v) in auth::auth_headers(&s) {
            req = req.header(k, v);
        }
        let body = json!({
            "context": Self::ctx_remix(&c),
            "target": {"videoId": video_id},
            "rating": if like { "like" } else { "none" },
        });
        let resp = req.json(&body).send()?;
        if !resp.status().is_success() {
            return Err(anyhow!("like http {}", resp.status()));
        }
        Ok(())
    }
}

pub fn thumb_or(u: &str) -> Option<String> {
    if u.is_empty() {
        None
    } else {
        Some(u.to_string())
    }
}

/// `visitorData` yang tersimpan (untuk alat uji).
pub fn visitor_data() -> String {
    Api::new().creds().map(|c| c.vd).unwrap_or_default()
}

fn parse_lrc(txt: &str) -> Vec<LyricLine> {
    let stamp = Regex::new(r"\[(\d{1,2}):(\d{2})(?:[.:](\d{1,3}))?\]").unwrap();
    let mut out: Vec<LyricLine> = Vec::new();
    for raw in txt.lines() {
        let caps: Vec<_> = stamp.captures_iter(raw).collect();
        if caps.is_empty() {
            continue;
        }
        let text = stamp.replace_all(raw, "").trim().to_string();
        if text.is_empty() {
            continue;
        }
        for c in caps {
            let m: f64 = c.get(1).unwrap().as_str().parse().unwrap_or(0.0);
            let s: f64 = c.get(2).unwrap().as_str().parse().unwrap_or(0.0);
            let frac = c
                .get(3)
                .map(|f| {
                    let d = f.as_str();
                    d.parse::<f64>().unwrap_or(0.0) / 10f64.powi(d.len() as i32)
                })
                .unwrap_or(0.0);
            out.push(LyricLine {
                t: m * 60.0 + s + frac,
                text: text.clone(),
            });
        }
    }
    out.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    out.dedup_by(|a, b| (a.t - b.t).abs() < 0.01 && a.text == b.text);
    out
}
