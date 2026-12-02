//! Pemutar yang berjalan di pod sendiri.
//!
//! `rodio` dan `symphonia` dipakai langsung, bukan lewat `rodio::Decoder`,
//! karena stream googlevideo (itag 140) datang sebagai AAC polos: rodio 0.19
//! memanggil `unreachable!` saat init mendapat `SeekError`, sehingga program
//! yang mengandalkannya mati tanpa pesan. Di sini AAC di-decode sendiri dan
//! dikirim ke output sebagai `Source<Item = f32>`.

use crate::stream::{Buf, Grow};
use anyhow::{anyhow, Result};
use rodio::{OutputStream, OutputStreamHandle, Sink, Source};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;
use symphonia::core::audio::{AudioBufferRef, Channels, Signal, SignalSpec};
use symphonia::core::codecs::{Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

enum Cmd {
    /// (audio mengalir, posisi mulai dalam detik, durasi dari metadata)
    Play(Arc<Buf>, f64, f64),
    Pause,
    Resume,
    Stop,
    Seek(f64),
    Volume(f32),
}

#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub playing: bool,
    pub pos: f64,
    pub dur: f64,
    pub volume: f32,
    pub ended: bool,
    pub error: Option<String>,
}

/// Pegangan untuk mengendalikan pemutar dari thread lain (konduktor).
#[derive(Clone)]
pub struct Remote {
    tx: Sender<Cmd>,
}

impl Remote {
    pub fn play(&self, buf: Arc<Buf>, start: f64, dur: f64) {
        let _ = self.tx.send(Cmd::Play(buf, start, dur));
    }
    pub fn pause(&self) {
        let _ = self.tx.send(Cmd::Pause);
    }
    pub fn resume(&self) {
        let _ = self.tx.send(Cmd::Resume);
    }
    pub fn stop(&self) {
        let _ = self.tx.send(Cmd::Stop);
    }
    /// Lompat ke `pos` detik. Sama dengan `Player::seek`, tapi bisa dipanggil
    /// dari thread lain (jembatan MPRIS) tanpa menunggu UI menggambar.
    pub fn seek(&self, pos: f64) {
        let _ = self.tx.send(Cmd::Seek(pos.max(0.0)));
    }
}

pub struct Player {
    _stream: OutputStream,
    tx: Sender<Cmd>,
    snap: Arc<std::sync::Mutex<Progress>>,
    ends: Arc<AtomicU64>,
    seen_end: u64,
    cur: Progress,
    played: Arc<AtomicU64>,
    rate: Arc<AtomicU64>,
}

impl Player {
    pub fn new() -> Result<Self> {
        let (stream, handle) =
            OutputStream::try_default().map_err(|e| anyhow!("output audio: {e}"))?;
        let (tx, cmd_rx) = channel::<Cmd>();
        // Status disimpan sebagai satu nilai terakhir, bukan kanal: kalau UI
        // berhenti menggambar (jendela di workspace lain), kanal akan menumpuk
        // dan konduktor membaca kejadian yang sudah basi.
        let snap = Arc::new(std::sync::Mutex::new(Progress::default()));
        let ends = Arc::new(AtomicU64::new(0));
        let played = Arc::new(AtomicU64::new(0));
        let rate = Arc::new(AtomicU64::new(48000));
        let (p2, r2) = (played.clone(), rate.clone());
        let (snap2, ends2) = (snap.clone(), ends.clone());
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                audio_thread(handle, cmd_rx, snap2.clone(), ends2.clone(), p2, r2)
            })?;
        Ok(Player {
            _stream: stream,
            tx,
            snap,
            ends,
            seen_end: 0,
            cur: Progress {
                volume: 0.8,
                ..Default::default()
            },
            played,
            rate,
        })
    }

    pub fn remote(&self) -> Remote {
        Remote { tx: self.tx.clone() }
    }

    /// Konduktor memantau dua ini untuk tahu kapan lagu habis.
    pub fn watch(&self) -> (Arc<std::sync::Mutex<Progress>>, Arc<AtomicU64>) {
        (self.snap.clone(), self.ends.clone())
    }

    pub fn play(&mut self, buf: Arc<Buf>, start_at: f64, dur: f64) {
        self.played.store(0, Ordering::Relaxed);
        self.cur = Progress {
            volume: self.cur.volume,
            dur,
            pos: start_at,
            ..Default::default()
        };
        let _ = self.tx.send(Cmd::Play(buf, start_at, dur));
    }

    pub fn pause(&mut self) {
        let _ = self.tx.send(Cmd::Pause);
    }
    pub fn resume(&mut self) {
        let _ = self.tx.send(Cmd::Resume);
    }
    pub fn stop(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
    }
    pub fn seek(&mut self, pos: f64) {
        let secs = pos.max(0.0);
        let rate = self.rate.load(Ordering::Relaxed).max(1);
        self.played
            .store((secs * rate as f64) as u64 * 2, Ordering::Relaxed);
        let _ = self.tx.send(Cmd::Seek(secs));
    }
    pub fn set_volume(&mut self, v: f32) {
        let _ = self.tx.send(Cmd::Volume(v));
    }

    /// Status terbaru. `ended` hanya true sekali per lagu.
    pub fn poll(&mut self) -> Progress {
        let mut out = self.snap.lock().unwrap().clone();
        let n = self.ends.load(Ordering::SeqCst);
        out.ended = n != self.seen_end;
        if out.ended {
            self.seen_end = n;
        }
        self.cur = out.clone();
        self.cur.ended = false;
        out
    }
}

// ---------------------------------------------------------------- dekoder

struct Audio {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    spec: SignalSpec,
    total: Option<f64>,
}

fn open_audio(buf: &Arc<Buf>) -> Result<Audio> {
    // Tunggu cukup data untuk probe tanpa menunggu seluruh file.
    buf.wait_for(96 * 1024);
    let mss = MediaSourceStream::new(Box::new(Grow::new(buf.clone())), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("m4a");
    hint.with_extension("mp4");
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions {
                enable_gapless: true,
                ..Default::default()
            },
            &MetadataOptions::default(),
        )
        .map_err(|e| anyhow!("probe: {e}"))?;
    let format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| anyhow!("tidak ada track audio"))?;
    let track_id = track.id;
    let rate = track.codec_params.sample_rate.unwrap_or(44100);
    let total = track.codec_params.n_frames.map(|n| n as f64 / rate as f64);
    let channels = track
        .codec_params
        .channels
        .unwrap_or(Channels::FRONT_LEFT | Channels::FRONT_RIGHT);
    let decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| anyhow!("codec: {e}"))?;
    Ok(Audio {
        format,
        decoder,
        track_id,
        spec: SignalSpec::new(rate, channels),
        total,
    })
}

/// Sumber sampel f32: paket AAC di-decode satu per satu, disimpan di antrean
/// supaya `next()` selalu murah. Selalu stereo.
struct AacSource {
    audio: Audio,
    pending: VecDeque<f32>,
    rate: u32,
    total: Option<Duration>,
    played: Arc<AtomicU64>,
    done: bool,
}

impl AacSource {
    fn new(audio: Audio, played: Arc<AtomicU64>) -> Self {
        let rate = audio.spec.rate;
        let total = audio.total.map(Duration::from_secs_f64);
        AacSource {
            audio,
            pending: VecDeque::with_capacity(16384),
            rate,
            total,
            played,
            done: false,
        }
    }

    fn fill(&mut self) -> bool {
        if self.done {
            return false;
        }
        loop {
            let packet = match self.audio.format.next_packet() {
                Ok(p) => p,
                Err(SymphoniaError::IoError(e))
                    if e.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    self.done = true;
                    return false;
                }
                Err(SymphoniaError::ResetRequired) => continue,
                Err(_) => {
                    self.done = true;
                    return false;
                }
            };
            if packet.track_id() != self.audio.track_id {
                continue;
            }
            let decoded = match self.audio.decoder.decode(&packet) {
                Ok(d) => d,
                Err(SymphoniaError::DecodeError(_)) => continue,
                Err(_) => {
                    self.done = true;
                    return false;
                }
            };
            // Buffer hasil decode meminjam decoder (field `self`). Salin ke
            // Vec dulu supaya pinjaman lepas sebelum antrean disentuh.
            let samples = interleave(&decoded);
            drop(decoded);
            self.pending.extend(samples);
            return true;
        }
    }

    /// Buang sampel pertama sebanyak `frames` frame (seek tanpa container).
    fn skip_frames(&mut self, frames: u64) {
        let mut need = frames * 2;
        while need > 0 {
            if self.pending.is_empty() && !self.fill() {
                return;
            }
            let take = (self.pending.len() as u64).min(need) as usize;
            self.pending.drain(..take);
            need -= take as u64;
        }
    }
}

impl Iterator for AacSource {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if let Some(s) = self.pending.pop_front() {
            self.played.fetch_add(1, Ordering::Relaxed);
            return Some(s);
        }
        if self.fill() {
            self.next()
        } else {
            None
        }
    }
}

impl Source for AacSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        2
    }
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        self.total
    }
}

/// Ubah satu buffer hasil decode menjadi sampel stereo terinterleaved.
fn interleave(buf: &AudioBufferRef<'_>) -> Vec<f32> {
    let ch = buf.spec().channels.count();
    let frames = buf.frames();
    let mono = ch == 1;
    let mut out = Vec::with_capacity(frames * 2);
    macro_rules! stereo {
        ($b:expr, $conv:expr) => {{
            for i in 0..frames {
                let l = $conv($b.chan(0)[i]);
                let r = if mono { l } else { $conv($b.chan(1)[i]) };
                out.push(l);
                out.push(r);
            }
        }};
    }
    match buf {
        AudioBufferRef::F32(b) => stereo!(b, |v: f32| v),
        AudioBufferRef::S16(b) => stereo!(b, |v: i16| v as f32 / 32768.0),
        AudioBufferRef::S32(b) => stereo!(b, |v: i32| v as f32 / 2147483648.0),
        AudioBufferRef::S24(b) => {
            stereo!(b, |v: symphonia::core::sample::i24| v.inner() as f32 / 8388608.0)
        }
        AudioBufferRef::U8(b) => stereo!(b, |v: u8| (v as f32 - 128.0) / 128.0),
        other => {
            let mut sb =
                symphonia::core::audio::SampleBuffer::<f32>::new(frames as u64, *other.spec());
            sb.copy_interleaved_ref(other.clone());
            for pair in sb.samples().chunks(2) {
                let l = pair[0];
                let r = *pair.get(1).unwrap_or(&l);
                out.push(l);
                out.push(r);
            }
        }
    }
    out
}

// ---------------------------------------------------------------- thread

struct Cur {
    sink: Sink,
    dur: f64,
    playing: bool,
}

fn audio_thread(
    handle: OutputStreamHandle,
    rx: Receiver<Cmd>,
    snap: Arc<std::sync::Mutex<Progress>>,
    ends: Arc<AtomicU64>,
    played: Arc<AtomicU64>,
    rate_slot: Arc<AtomicU64>,
) {
    let mut cur: Option<Cur> = None;
    let mut volume = 0.8f32;
    let mut error: Option<String> = None;
    let mut last: Option<Arc<Buf>> = None;
    let mut last_dur = 0.0f64;
    // Posisi dihitung dari jam dinding, bukan dari jumlah sampel yang sudah
    // ditarik sink. Hitungan sampel meleset kalau perangkat menegosiasikan laju
    // lain (PipeWire/easyeffects), dan lirik jadi makin jauh tiap menit.
    let mut base_pos = 0.0f64;
    // Sink yang sudah kosong tetap "kosong" sampai Play berikutnya datang.
    // Tanpa penanda ini `ended` dilaporkan tiap poll, dan pemanggil melompat
    // lagu berulang-ulang selama jeda muat (gejala: skip beruntun).
    let mut reported_end = false;
    // Selama sink dibangun ulang setelah seek, `cur` kosong dan status akan
    // melaporkan pos 0 + jeda — kartu sistem lalu melompat balik sekejap
    // sebelum kembali ke posisi baru. Simpan target di sini dan laporkan itu.
    let mut pos_seek: Option<f64> = None;
    // Keadaan main terakhir yang sudah dilaporkan, dipakai saat melaporkan target seek.
    let mut main_terakhir = false;

    loop {
        // Detak 20 ms dulu berarti 50 bangun per detik hanya untuk melihat
        // apakah sink sudah kosong. 60 ms cukup untuk itu (ujung lagu terlambat
        // paling banyak 60 ms) dan saat jeda/berhenti thread benar-benar tidur
        // sampai perintah berikutnya — wakeup tetap inilah yang menahan CPU
        // dari tidur nyenyak, dan di ponsel itu terasa sebagai HP anget.
        let aktif = cur.as_ref().map(|c| c.playing).unwrap_or(false);
        let msg = if aktif {
            rx.recv_timeout(Duration::from_millis(60))
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match msg {
            Ok(Cmd::Play(buf, start, dur)) => {
                if let Some(c) = cur.take() {
                    c.sink.stop();
                }
                reported_end = false;
                error = None;
                last_dur = dur;
                last = Some(buf.clone());
                base_pos = start.max(0.0);
                // Lagu baru: target seek lagu sebelumnya tidak berlaku lagi.
                pos_seek = None;
                match build(
                    &buf,
                    start,
                    &handle,
                    volume,
                    dur,
                    &played,
                    &rate_slot,
                ) {
                    Ok(sink) => {
                        cur = Some(Cur {
                            sink,
                            dur,
                            playing: true,
                        });
                    }
                    Err(e) => error = Some(e),
                }
            }
            Ok(Cmd::Pause) => {
                // Posisi dihitung dari `sink.get_pos()`, jadi base_pos tidak
                // boleh ikut ditambah elapsed di sini — dulu itu bikin posisi
                // melompat sejauh lagu yang sudah diputar setiap kali pause.
                if let Some(c) = cur.as_mut() {
                    c.sink.pause();
                    c.playing = false;
                }
            }
            Ok(Cmd::Resume) => {
                if let Some(c) = cur.as_mut() {
                    c.sink.play();
                    c.playing = true;
                }
            }
            Ok(Cmd::Stop) => {
                if let Some(c) = cur.as_mut() {
                    c.sink.stop();
                }
                cur = None;
                pos_seek = None;
            }
            Ok(Cmd::Seek(pos)) => {
                // Seek di tingkat sampel: buang audio lama, buka ulang, lalu
                // lewati `pos` detik. Tidak butuh index mp4 yang sering tidak
                // ada pada stream googlevideo.
                if let Some(c) = cur.take() {
                    c.sink.stop();
                }
                reported_end = false;
                base_pos = pos.max(0.0);
                pos_seek = Some(base_pos);
                if let Some(buf) = last.clone() {
                    match build(
                        &buf,
                        pos,
                        &handle,
                        volume,
                        last_dur,
                        &played,
                        &rate_slot,
                    ) {
                        Ok(sink) => {
                            error = None;
                            cur = Some(Cur {
                                sink,
                                dur: last_dur,
                                playing: true,
                            });
                        }
                        Err(e) => error = Some(e),
                    }
                }
            }
            Ok(Cmd::Volume(v)) => {
                volume = v;
                if let Some(c) = cur.as_mut() {
                    c.sink.set_volume(v);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }

        let status = match cur.as_mut() {
            Some(c) => {
                // Posisi diambil dari sampel yang benar-benar ditarik keluar
                // sink, bukan dari jam dinding: kalau unduhan mengalir dan
                // sesekali tersendat, jam dinding jalan terus sementara bunyi
                // berhenti — dan lirik jadi keduluan.
                let pos = base_pos + c.sink.get_pos().as_secs_f64();
                let pos = pos.max(0.0);
                let empty = c.playing && c.sink.empty();
                let ended = empty && error.is_none() && !reported_end;
                if ended {
                    reported_end = true;
                    c.playing = false;
                }
                pos_seek = None;
                Progress {
                    playing: c.playing && !empty,
                    pos: if c.dur > 0.0 { pos.min(c.dur) } else { pos },
                    dur: c.dur,
                    volume,
                    ended,
                    error: error.clone(),
                }
            }
            None => match pos_seek {
                // Sink sedang dibangun ulang karena seek: laporkan targetnya,
                // jangan 0 + jeda. Kalau tidak, bilah durasi di kartu sistem
                // melompat ke awal lalu balik lagi ke posisi baru.
                Some(target) => Progress {
                    playing: main_terakhir,
                    pos: target,
                    dur: last_dur,
                    volume,
                    ended: false,
                    error: error.clone(),
                },
                None => Progress {
                    playing: false,
                    pos: 0.0,
                    dur: 0.0,
                    volume,
                    ended: false,
                    error: error.clone(),
                },
            },
        };
        main_terakhir = status.playing;
        if status.ended {
            ends.fetch_add(1, Ordering::SeqCst);
        }
        *snap.lock().unwrap() = status;
    }
}

#[allow(clippy::too_many_arguments)]
fn build(
    buf: &Arc<Buf>,
    start: f64,
    handle: &OutputStreamHandle,
    volume: f32,
    dur: f64,
    played: &Arc<AtomicU64>,
    rate_slot: &Arc<AtomicU64>,
) -> Result<Sink, String> {
    let audio = open_audio(buf).map_err(|e| format!("{e}"))?;
    let rate = audio.spec.rate as u64;
    rate_slot.store(rate, Ordering::Relaxed);
    played.store(0, Ordering::Relaxed);
    let mut src = AacSource::new(audio, played.clone());
    let frames = (start.max(0.0) * rate as f64) as u64;
    if frames > 0 {
        src.skip_frames(frames);
    }
    played.store(frames * 2, Ordering::Relaxed);
    let _ = dur;
    if src.pending.is_empty() && !src.fill() {
        return Err("audio tidak bisa didekode".into());
    }
    let sink = Sink::try_new(handle).map_err(|e| format!("sink: {e}"))?;
    sink.set_volume(volume);
    sink.append(src.fade_in(Duration::from_millis(160)));
    Ok(sink)
}
