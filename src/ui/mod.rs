//! Antarmuka Swara — Material 3 Expressive di atas egui.
//!
//! Semua ukuran mengikuti lebar jendela: rail navigasi menyempit, grid kartu
//! menghitung sendiri jumlah kolomnya, dan pemutar berpindah dari panel kanan
//! ke mini player mengapung saat ruang tidak cukup.
//!
//! Isi berkas: `mod.rs` = keadaan `App`, widget bersama, dan router layar;
//! `desktop.rs` = layar lebar (nav kiri, top bar, bilah putar, panel);
//! `mobile.rs` = layar ponsel (header, tab, mini player, pemutar penuh).
mod desktop;
mod mobile;

use crate::api::{Card, Collection, Lyrics, Row, Stream, Track};
use crate::player::{Player, Progress};
use crate::mpris::Ctl as MprisCtl;
use crate::theme::{self, shape, type_scale as ts, Scheme};
use crate::worker::{Job, Out, Worker};
use egui::{
    pos2, vec2, Align, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Layout, Rect,
    Response, RichText, Rounding, ScrollArea, Sense, Shape, Stroke, TextureHandle, Ui,
};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type ThumbOut = (String, Option<(Vec<u8>, TextureHandle)>);

/// Jaga jumlah pengunduh sampul maksimum empat. Slot selalu dilepas saat
/// thread selesai atau panic.
struct ThumbnailSlot(Arc<std::sync::atomic::AtomicUsize>);

impl Drop for ThumbnailSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Home,
    Cari,
    Koleksi,
}

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Tab::Home => "Beranda",
            Tab::Cari => "Cari",
            Tab::Koleksi => "Koleksi",
        }
    }
    fn icon(self) -> Icon {
        match self {
            Tab::Home => Icon::Home,
            Tab::Cari => Icon::Search,
            Tab::Koleksi => Icon::Library,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Feed,
    Collection,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Icon {
    Play,
    Pause,
    Next,
    Prev,
    Home,
    Search,
    Library,
    Lyrics,
    Volume,
    Theme,
    ChevronDown,
    ChevronUp,
    Queue,
    Like,
    Dislike,
    More,
    Shuffle,
    Repeat,
    Bell,
    Cast,
    Sample,
    Upgrade,
    Logo,
    Unduh,
    Refresh,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Btn {
    Filled,
    Tonal,
    Ghost,
}

// ------------------------------------------------------------------ ikon

fn draw_icon(p: &egui::Painter, icon: Icon, r: Rect, c: Color32) {
    let m = r.center();
    let s = r.width().min(r.height());
    match icon {
        Icon::Play => {
            let tri = vec![
                pos2(m.x - s * 0.26, m.y - s * 0.32),
                pos2(m.x - s * 0.26, m.y + s * 0.32),
                pos2(m.x + s * 0.34, m.y),
            ];
            p.add(Shape::convex_polygon(tri, c, Stroke::NONE));
        }
        Icon::Pause => {
            for dx in [-0.20, 0.06] {
                let bar = Rect::from_center_size(
                    pos2(m.x + s * dx, m.y),
                    vec2(s * 0.14, s * 0.62),
                );
                p.rect_filled(bar, Rounding::same(s * 0.06), c);
            }
        }
        Icon::Next | Icon::Prev => {
            // Cermin sempurna: segitiga dan palang sama-sama 0,60 s, jadi
            // tinggi kedua ikon selalu identik.
            let flip = if icon == Icon::Next { 1.0 } else { -1.0 };
            let tri = vec![
                pos2(m.x - s * 0.22 * flip, m.y - s * 0.30),
                pos2(m.x - s * 0.22 * flip, m.y + s * 0.30),
                pos2(m.x + s * 0.20 * flip, m.y),
            ];
            p.add(Shape::convex_polygon(tri, c, Stroke::NONE));
            let bar = Rect::from_center_size(
                pos2(m.x + s * 0.32 * flip, m.y),
                vec2(s * 0.10, s * 0.60),
            );
            p.rect_filled(bar, Rounding::same(s * 0.03), c);
        }
        Icon::Home => {
            let roof = vec![
                pos2(m.x, m.y - s * 0.34),
                pos2(m.x - s * 0.36, m.y - s * 0.02),
                pos2(m.x + s * 0.36, m.y - s * 0.02),
            ];
            p.add(Shape::convex_polygon(roof, c, Stroke::NONE));
            p.rect_filled(
                Rect::from_center_size(pos2(m.x, m.y + s * 0.16), vec2(s * 0.50, s * 0.34)),
                Rounding::same(s * 0.07),
                c,
            );
        }
        Icon::Search => {
            p.circle_stroke(
                pos2(m.x - s * 0.06, m.y - s * 0.06),
                s * 0.26,
                Stroke::new(s * 0.11, c),
            );
            p.line_segment(
                [
                    pos2(m.x + s * 0.16, m.y + s * 0.16),
                    pos2(m.x + s * 0.34, m.y + s * 0.34),
                ],
                Stroke::new(s * 0.11, c),
            );
        }
        Icon::Library => {
            for (dx, h) in [(-0.24, 0.56), (0.0, 0.44), (0.24, 0.62)] {
                let bar = Rect::from_center_size(
                    pos2(m.x + s * dx, m.y),
                    vec2(s * 0.12, s * h),
                );
                p.rect_filled(bar, Rounding::same(s * 0.06), c);
            }
        }
        Icon::Lyrics => {
            for (i, w) in [0.52f32, 0.40, 0.46].iter().enumerate() {
                let y = m.y + s * (i as f32 - 1.0) * 0.20;
                let bar = Rect::from_center_size(pos2(m.x, y), vec2(s * w, s * 0.08));
                p.rect_filled(bar, Rounding::same(s * 0.04), c);
            }
        }
        Icon::Volume => {
            let tri = vec![
                pos2(m.x - s * 0.30, m.y - s * 0.12),
                pos2(m.x - s * 0.30, m.y + s * 0.12),
                pos2(m.x - s * 0.08, m.y + s * 0.26),
                pos2(m.x - s * 0.08, m.y - s * 0.26),
            ];
            p.add(Shape::convex_polygon(tri, c, Stroke::NONE));
            p.circle_stroke(
                pos2(m.x - s * 0.02, m.y),
                s * 0.22,
                Stroke::new(s * 0.07, c),
            );
        }
        Icon::ChevronDown => {
            let p1 = pos2(m.x - s * 0.22, m.y - s * 0.08);
            let p2 = pos2(m.x, m.y + s * 0.16);
            let p3 = pos2(m.x + s * 0.22, m.y - s * 0.08);
            p.line_segment([p1, p2], Stroke::new(s * 0.11, c));
            p.line_segment([p2, p3], Stroke::new(s * 0.11, c));
        }
        Icon::ChevronUp => {
            let p1 = pos2(m.x - s * 0.22, m.y + s * 0.08);
            let p2 = pos2(m.x, m.y - s * 0.16);
            let p3 = pos2(m.x + s * 0.22, m.y + s * 0.08);
            p.line_segment([p1, p2], Stroke::new(s * 0.11, c));
            p.line_segment([p2, p3], Stroke::new(s * 0.11, c));
        }
        Icon::Queue => {
            for (i, w) in [0.54f32, 0.54, 0.36].iter().enumerate() {
                let y = m.y + s * (i as f32 - 1.0) * 0.22;
                let bar = Rect::from_center_size(pos2(m.x + s * 0.03, y), vec2(s * w, s * 0.09));
                p.rect_filled(bar, Rounding::same(s * 0.045), c);
            }
            for i in 0..3 {
                let y = m.y + s * (i as f32 - 1.0) * 0.22;
                p.circle_filled(pos2(m.x - s * 0.32, y), s * 0.055, c);
            }
        }
        Icon::Like => {
            let up = vec![
                pos2(m.x - s * 0.34, m.y + s * 0.34),
                pos2(m.x - s * 0.34, m.y - s * 0.02),
                pos2(m.x - s * 0.10, m.y - s * 0.02),
                pos2(m.x + s * 0.02, m.y - s * 0.36),
                pos2(m.x + s * 0.16, m.y - s * 0.30),
                pos2(m.x + s * 0.10, m.y - s * 0.02),
                pos2(m.x + s * 0.34, m.y - s * 0.02),
                pos2(m.x + s * 0.34, m.y + s * 0.34),
            ];
            p.add(Shape::convex_polygon(up, c, Stroke::NONE));
        }
        Icon::Dislike => {
            let down = vec![
                pos2(m.x - s * 0.34, m.y - s * 0.34),
                pos2(m.x - s * 0.34, m.y + s * 0.02),
                pos2(m.x - s * 0.10, m.y + s * 0.02),
                pos2(m.x + s * 0.02, m.y + s * 0.36),
                pos2(m.x + s * 0.16, m.y + s * 0.30),
                pos2(m.x + s * 0.10, m.y + s * 0.02),
                pos2(m.x + s * 0.34, m.y + s * 0.02),
                pos2(m.x + s * 0.34, m.y - s * 0.34),
            ];
            p.add(Shape::convex_polygon(down, c, Stroke::NONE));
        }
        Icon::More => {
            for dx in [-0.24, 0.0, 0.24] {
                p.circle_filled(pos2(m.x + s * dx, m.y), s * 0.07, c);
            }
        }
        Icon::Shuffle => {
            let mut a = pos2(m.x - s * 0.34, m.y - s * 0.22);
            let mut b = pos2(m.x + s * 0.30, m.y + s * 0.22);
            p.line_segment([a, b], Stroke::new(s * 0.09, c));
            let tri = vec![
                pos2(b.x - s * 0.14, b.y - s * 0.02),
                pos2(b.x + s * 0.02, b.y + s * 0.02),
                pos2(b.x - s * 0.02, b.y - s * 0.16),
            ];
            p.add(Shape::convex_polygon(tri, c, Stroke::NONE));
            a = pos2(m.x - s * 0.34, m.y + s * 0.22);
            b = pos2(m.x + s * 0.30, m.y - s * 0.22);
            p.line_segment([a, b], Stroke::new(s * 0.09, c));
            let tri2 = vec![
                pos2(b.x - s * 0.14, b.y + s * 0.02),
                pos2(b.x + s * 0.02, b.y - s * 0.02),
                pos2(b.x - s * 0.02, b.y + s * 0.16),
            ];
            p.add(Shape::convex_polygon(tri2, c, Stroke::NONE));
        }
        Icon::Repeat => {
            let r = s * 0.24;
            for (a0, a1) in [(0.55f32, 2.15f32), (3.70, 5.30)] {
                let n = 14;
                let pts: Vec<egui::Pos2> = (0..=n)
                    .map(|i| {
                        let a = a0 + (a1 - a0) * (i as f32 / n as f32);
                        pos2(m.x + a.cos() * r, m.y + a.sin() * r)
                    })
                    .collect();
                p.add(Shape::line(pts, Stroke::new(s * 0.09, c)));
            }
            let tip = pos2(m.x + 0.55f32.cos() * r, m.y + 0.55f32.sin() * r);
            let tri = vec![
                pos2(tip.x - s * 0.04, tip.y - s * 0.10),
                pos2(tip.x + s * 0.10, tip.y + s * 0.02),
                pos2(tip.x - s * 0.10, tip.y + s * 0.02),
            ];
            p.add(Shape::convex_polygon(tri, c, Stroke::NONE));
        }
        Icon::Bell => {
            let pts: Vec<egui::Pos2> = vec![
                pos2(m.x - s * 0.28, m.y + s * 0.20),
                pos2(m.x - s * 0.24, m.y - s * 0.02),
                pos2(m.x - s * 0.18, m.y - s * 0.20),
                pos2(m.x, m.y - s * 0.28),
                pos2(m.x + s * 0.18, m.y - s * 0.20),
                pos2(m.x + s * 0.24, m.y - s * 0.02),
                pos2(m.x + s * 0.28, m.y + s * 0.20),
            ];
            p.add(Shape::line(pts, Stroke::new(s * 0.09, c)));
            p.line_segment(
                [
                    pos2(m.x - s * 0.28, m.y + s * 0.20),
                    pos2(m.x + s * 0.28, m.y + s * 0.20),
                ],
                Stroke::new(s * 0.09, c),
            );
            p.circle_filled(pos2(m.x, m.y + s * 0.30), s * 0.06, c);
        }
        Icon::Cast => {
            let r = Rect::from_center_size(
                pos2(m.x + s * 0.04, m.y - s * 0.02),
                vec2(s * 0.52, s * 0.40),
            );
            p.rect_stroke(r, Rounding::same(s * 0.06), Stroke::new(s * 0.08, c));
            p.circle_filled(pos2(m.x - s * 0.28, m.y + s * 0.22), s * 0.045, c);
            p.add(Shape::line(
                vec![
                    pos2(m.x - s * 0.28, m.y + s * 0.36),
                    pos2(m.x - s * 0.06, m.y + s * 0.36),
                ],
                Stroke::new(s * 0.07, c),
            ));
        }
        Icon::Sample => {
            // Dua segitiga ke kanan ("fast forward"), ikon tab Sampel di
            // YouTube Music -- bukan grafik batang seperti versi pertama.
            for dx in [-0.36f32, 0.01] {
                let tri = vec![
                    pos2(m.x + s * dx, m.y - s * 0.26),
                    pos2(m.x + s * dx, m.y + s * 0.26),
                    pos2(m.x + s * (dx + 0.31), m.y),
                ];
                p.add(Shape::convex_polygon(tri, c, Stroke::NONE));
            }
        }
        Icon::Upgrade => {
            // Cincin dengan segitiga play di tengah, seperti logo YouTube
            // Music yang dipakai tab Upgrade.
            p.circle_stroke(m, s * 0.42, Stroke::new(s * 0.09, c));
            let tri = vec![
                pos2(m.x - s * 0.10, m.y - s * 0.17),
                pos2(m.x - s * 0.10, m.y + s * 0.17),
                pos2(m.x + s * 0.19, m.y),
            ];
            p.add(Shape::convex_polygon(tri, c, Stroke::NONE));
        }
        Icon::Logo => {
            p.circle_filled(m, s * 0.48, Color32::from_rgb(255, 0, 0));
            draw_icon(p, Icon::Play, Rect::from_center_size(m, vec2(s * 0.46, s * 0.46)), Color32::WHITE);
        }
        Icon::Theme => {
            p.circle_filled(m, s * 0.26, c);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::PI / 4.0;
                p.line_segment(
                    [
                        pos2(m.x + a.cos() * s * 0.33, m.y + a.sin() * s * 0.33),
                        pos2(m.x + a.cos() * s * 0.46, m.y + a.sin() * s * 0.46),
                    ],
                    Stroke::new(s * 0.08, c),
                );
            }
        }
        Icon::Unduh => draw_ikon(p, Icon::Unduh, r, c, false),
        Icon::Refresh => draw_ikon(p, Icon::Refresh, r, c, false),
    }
}

/// Ikon yang punya dua keadaan. Suka/tidak suka digambar garis saat mati dan
/// penuh saat hidup; acak/ulangi memakai warna aksen plus titik kecil di bawah,
/// supaya keadaan tombolnya kelihatan tanpa harus ditekan dulu.
fn draw_ikon(p: &egui::Painter, icon: Icon, r: Rect, c: Color32, aktif: bool) {
    if icon == Icon::Unduh {
        // Panah ke bawah di atas rak: garis = belum disimpan, penuh = tersimpan.
        let m = r.center();
        let s = r.width().min(r.height());
        let st = Stroke::new(s * 0.08, c);
        p.line_segment([pos2(m.x, m.y - s * 0.36), pos2(m.x, m.y + s * 0.08)], st);
        p.line_segment([pos2(m.x - s * 0.17, m.y - s * 0.06), pos2(m.x, m.y + s * 0.10)], st);
        p.line_segment([pos2(m.x + s * 0.17, m.y - s * 0.06), pos2(m.x, m.y + s * 0.10)], st);
        let y = m.y + s * 0.30;
        if aktif {
            p.rect_filled(
                Rect::from_center_size(pos2(m.x, y), vec2(s * 0.64, s * 0.16)),
                Rounding::same(s * 0.04),
                c,
            );
        } else {
            p.line_segment([pos2(m.x - s * 0.32, y - s * 0.05), pos2(m.x - s * 0.32, y + s * 0.07)], st);
            p.line_segment([pos2(m.x + s * 0.32, y - s * 0.05), pos2(m.x + s * 0.32, y + s * 0.07)], st);
            p.line_segment([pos2(m.x - s * 0.32, y + s * 0.07), pos2(m.x + s * 0.32, y + s * 0.07)], st);
        }
        return;
    }
    if icon == Icon::Refresh {
        // Busur hampir penuh plus kepala panah: "minta ulang", bukan panah balik.
        let m = r.center();
        let s = r.width().min(r.height());
        let rr = s * 0.32;
        let (a0, sapu) = (-0.5f32, std::f32::consts::TAU * 0.80);
        let mut pts = Vec::new();
        for i in 0..=28 {
            let a = a0 + sapu * (i as f32 / 28.0);
            pts.push(pos2(m.x + a.cos() * rr, m.y + a.sin() * rr));
        }
        p.add(egui::Shape::line(pts, Stroke::new(s * 0.09, c)));
        let a = a0 + sapu;
        let ujung = pos2(m.x + a.cos() * rr, m.y + a.sin() * rr);
        let t = vec2(-a.sin(), a.cos());
        let n = vec2(a.cos(), a.sin());
        let w = s * 0.11;
        p.add(egui::Shape::convex_polygon(
            vec![
                ujung + n * w,
                ujung - n * w,
                ujung + t * (w * 2.6) - n * (w * 0.2),
            ],
            c,
            Stroke::NONE,
        ));
        return;
    }
    match icon {
        Icon::Refresh => {}
        Icon::Like | Icon::Dislike => {
            let m = r.center();
            let s = r.width().min(r.height());
            let d = if icon == Icon::Like { -1.0 } else { 1.0 };
            let pts = vec![
                pos2(m.x - s * 0.34, m.y - s * 0.34 * d),
                pos2(m.x - s * 0.34, m.y + s * 0.02 * d),
                pos2(m.x - s * 0.10, m.y + s * 0.02 * d),
                pos2(m.x + s * 0.02, m.y + s * 0.36 * d),
                pos2(m.x + s * 0.16, m.y + s * 0.30 * d),
                pos2(m.x + s * 0.10, m.y + s * 0.02 * d),
                pos2(m.x + s * 0.34, m.y + s * 0.02 * d),
                pos2(m.x + s * 0.34, m.y - s * 0.34 * d),
            ];
            if aktif {
                p.add(Shape::convex_polygon(pts.clone(), c, Stroke::NONE));
            } else {
                p.add(Shape::closed_line(pts, Stroke::new(s * 0.08, c)));
            }
        }
        Icon::Shuffle | Icon::Repeat => {
            draw_icon(p, icon, r, c);
            if aktif {
                p.circle_filled(pos2(r.center().x, r.bottom() + 2.0), 2.0, c);
            }
        }
        _ => draw_icon(p, icon, r, c),
    }
}

// ------------------------------------------------------------------ app

pub struct App {
    api: Arc<crate::api::Api>,
    player: Player,
    worker: Worker,

    tab: Tab,
    view: View,
    home: Vec<Row>,
    home_err: String,
    koleksi: Option<Collection>,
    lib: Vec<Card>,
    logged: Option<String>,

    /// Lagu yang status sukanya sedang/ sudah ditanyakan ke akun, supaya ikon
    /// hati di kartu sistem tidak menampilkan "belum disukai" untuk lagu yang
    /// sudah pernah disukai sebelum aplikasi dibuka.
    rating_diminta: Option<String>,

    /// Lagu yang sudah tersimpan untuk diputar tanpa jaringan.
    unduh: std::collections::HashSet<String>,
    /// Lagu yang sedang disimpan (belum selesai) — dipakai untuk keadaan tombol.
    unduh_aktif: std::collections::HashSet<String>,
    /// Baris "Tersimpan offline" sudah ditempel ke beranda.
    offline_sisip: bool,

    query: String,
    results: Vec<Track>,
    suggest: Vec<String>,
    show_suggest: bool,
    suggest_at: Option<Instant>,
    /// Pencarian otomatis setelah berhenti mengetik. Di Android tombol Enter
    /// dari papan ketik tidak sampai ke egui, jadi tanpa ini kolom cari
    /// tidak pernah mengirim pencarian.
    cari_at: Option<Instant>,
    searched: String,
    focus_cari: bool,

    lyrics: Option<Lyrics>,
    lyrics_id: String,
    /// Kapan permintaan lirik terakhir dikirim; dipakai jaring pengaman di
    /// `lyrics_view` supaya panel tidak berhenti di "memuat lirik…".
    lyrics_diminta: Option<std::time::Instant>,
    show_lyrics: bool,
    /// Keadaan yang harus terbaca dari ikonnya: acak, ulangi, dan nilai
    /// suka/tidak suka per lagu (1 suka, -1 tidak, 0 belum).
    shuffle_on: bool,
    ulangi: u8,
    rating: std::collections::HashMap<String, i8>,
    /// Keadaan suka lagu yang sedang main, dibagi dengan pengendali luar
    /// (soket `swara --ctl`), supaya ikon di jendela dan di pill islet sama.
    suka: crate::ctl::Bersama,
    show_queue: bool,
    /// Tinggi bilah status Android dalam titik; dipakai layar ponsel supaya
    /// judul tidak tertutup jam dan notifikasi.
    inset_atas: f32,
    /// Tinggi area gestur Android di bawah, supaya tab paling bawah tidak
    /// tertimpa bilah navigasi.
    inset_bawah: f32,
    /// Berapa kali inset dibaca; beberapa frame pertama belum stabil, jadi
    /// nilai terkecil yang masuk akal yang dipakai.
    inset_coba: u8,
    /// Kolom cari sedang dipegang kursor ketik; pintasan huruf dimatikan.
    search_focus: bool,

    queue: Vec<Track>,
    current: Option<Track>,
    current_info: Option<Stream>,
    loading: bool,
    progress: Progress,
    drag_pos: Option<f64>,

    thumbs: HashMap<String, Option<TextureHandle>>,
    thumb_pending: HashSet<String>,
    /// Kapan tiap sampul terakhir dipakai (nomor bingkai). Cache dibatasi
    /// `batasi_sampul`: tanpa batas RAM naik terus selama menjelajah (78 sampul
    /// ≈ 66 MB) dan tidak pernah turun.
    thumb_pakai: std::cell::RefCell<HashMap<String, u64>>,
    bingkai: u64,
    thumb_rx: Receiver<ThumbOut>,
    thumb_tx: Sender<ThumbOut>,
    /// Izin pengunduh sampul. Tanpa batas, scrolling cepat membuat satu thread
    /// per thumbnail dan RAM melonjak.
    thumb_slot: Arc<std::sync::atomic::AtomicUsize>,

    scheme: Scheme,
    seed: Option<[u8; 3]>,
    toast: Option<(String, Instant)>,
    last_error: Option<String>,
    autoplay: Option<String>,
    /// Kendali MPRIS (tulis saja). Perintah dari panel sistem ditangani
    /// `bridge.rs`, bukan di sini — saat jendela di workspace lain `update`
    /// tidak dipanggil sama sekali.
    mpris: Option<MprisCtl>,
    expanded: bool,
    debug_seek: Option<f64>,
    debug_next: Option<(f64, std::time::Instant)>,
    cond: Arc<Mutex<crate::conductor::Cond>>,
    cond_seq: u64,
    /// Berkas di kotak unggah (nama, ukuran) di layar ponsel.
    unggahan: Vec<(String, f64)>,
    unggah_info: Option<String>,
    tab_warna: Vec<Color32>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        api: Arc<crate::api::Api>,
        player: Player,
        worker: Worker,
        autoplay: Option<String>,
        play_id: Option<String>,
        play_list: Option<String>,
        mpris: Option<MprisCtl>,
        cond: Arc<Mutex<crate::conductor::Cond>>,
        suka: crate::ctl::Bersama,
    ) -> Self {
        install_fonts(&cc.egui_ctx);
        worker.attach(cc.egui_ctx.clone());
        let (thumb_tx, thumb_rx) = channel();
        let mut app = App {
            api,
            player,
            cond,
            worker,
            tab: Tab::Home,
            view: View::Feed,
            home: Vec::new(),
            home_err: String::new(),
            koleksi: None,
            lib: Vec::new(),
            logged: None,
            rating_diminta: None,
            unduh: crate::offline::daftar().into_iter().collect(),
            unduh_aktif: std::collections::HashSet::new(),
            offline_sisip: false,
            query: String::new(),
            results: Vec::new(),
            suggest: Vec::new(),
            show_suggest: false,
            suggest_at: None,
            cari_at: None,
            searched: String::new(),
            focus_cari: false,
            lyrics: None,
            lyrics_id: String::new(),
            lyrics_diminta: None,
            // Uji manual: SWARA_LIRIK_TAB=1 membuka panel lirik saat mulai.
            show_lyrics: std::env::var("SWARA_LIRIK_TAB").is_ok()
                || std::env::var("SWARA_PANEL").map(|v| v == "lirik").unwrap_or(false),
            shuffle_on: false,
            ulangi: 0,
            rating: std::collections::HashMap::new(),
            suka,
            show_queue: std::env::var("SWARA_PANEL")
                .map(|v| v == "lirik" || v == "antrean")
                .unwrap_or(false),
            inset_atas: 0.0,
            inset_bawah: 0.0,
            inset_coba: 0,
            search_focus: false,
            queue: Vec::new(),
            current: None,
            current_info: None,
            loading: false,
            progress: Progress {
                volume: 0.8,
                ..Default::default()
            },
            drag_pos: None,
            thumbs: HashMap::new(),
            thumb_pending: HashSet::new(),
            thumb_pakai: std::cell::RefCell::new(HashMap::new()),
            bingkai: 0,
            thumb_rx,
            thumb_tx,
            thumb_slot: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            scheme: theme::scheme(true, None),
            seed: None,
            toast: None,
            last_error: None,
            autoplay,
            mpris,
            expanded: std::env::var("SWARA_EXPAND")
                .map(|v| !v.is_empty() && v != "0")
                .unwrap_or(false),
            // Uji tampilan: SWARA_PANEL=lirik|antrean dibaca di atas.
            cond_seq: 0,
            unggahan: Vec::new(),
            unggah_info: None,
            tab_warna: vec![
                Color32::from_rgb(140, 120, 220),
                Color32::from_rgb(220, 140, 120),
                Color32::from_rgb(120, 180, 140),
                Color32::from_rgb(200, 170, 100),
            ],
    debug_next: std::env::var("SWARA_NEXT")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .map(|d| (d, std::time::Instant::now())),
    debug_seek: std::env::var("SWARA_SEEK")
        .ok()
        .and_then(|v| v.parse::<f64>().ok()),
        };
        app.logged = if app.api.logged_in() {
            app.api.session_label()
        } else {
            None
        };
        app.worker.send(Job::Home);
        if let Some(id) = play_list {
            // Playlist akun jadi antrean penuh; lagu pertama langsung jalan.
            app.worker.send(Job::PlayList(id));
        } else if let Some(id) = play_id {
            // Lagu tertentu: judulnya menyusul dari `Out::Loaded` (Stream),
            // jadi `track` di sini cukup id-nya.
            app.play_track(
                Track {
                    id,
                    ..Default::default()
                },
                None,
            );
        }
        if let Some(q) = app.autoplay.clone() {
            app.tab = Tab::Cari;
            app.query = q.clone();
            app.searched = q.clone();
            app.worker.send(Job::Search(q));
        }
        app
    }

    fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn apply_out(&mut self, out: Out) {
        match out {
            Out::Home(rows) => {
                if rows.is_empty() {
                    self.home_err = "beranda kosong, periksa koneksi".into();
                }
                self.home = rows;
                self.sisip_offline();
            }
            Out::Search(q, t) => {
                if q == self.query {
                    self.results = t;
                    self.show_suggest = false;
                    if self.autoplay.is_some() {
                        self.autoplay = None;
                        if let Some(first) = self.results.first().cloned() {
                            let queue = self.results.clone();
                            self.play_track(first, Some(queue));
                        }
                    }
                }
            }
            Out::Suggest(q, s) => {
                if q == self.query {
                    self.suggest = s;
                    self.show_suggest = true;
                }
            }
            Out::Browse(c) => self.koleksi = Some(c),
            Out::PlayList(t) => self.play_queue(t),
            Out::Logged(l) => {
                self.logged = l;
                if let Some(name) = self.logged.clone() {
                    self.toast(format!("tersambung: {name}"));
                } else {
                    self.toast("sesi akun dilepas");
                    self.lib.clear();
                }
            }
            Out::Library(cards) => {
                if cards.is_empty() {
                    self.toast("belum ada playlist di akun ini");
                }
                self.lib = cards;
            }
            Out::Rating(id, suka) => {
                // Pengguna mungkin sudah menekan tombol sebelum jawaban tiba:
                // jangan timpa pilihan yang lebih baru.
                if self.rating.contains_key(&id) {
                    return;
                }
                if self.current.as_ref().map(|c| c.id == id).unwrap_or(false) {
                    if suka {
                        self.rating.insert(id.clone(), 1);
                    }
                    {
                        let mut g = self.suka.lock().unwrap();
                        g.id = id.clone();
                        g.suka = suka;
                        drop(g);
                        crate::ctl::write(&self.suka);
                    }
                }
            }
            Out::Terunduh(id, ok) => {
                self.unduh_aktif.remove(&id);
                if ok {
                    self.unduh.insert(id);
                    self.sisip_offline();
                    self.toast("tersimpan, bisa diputar tanpa jaringan");
                } else {
                    self.toast("gagal menyimpan lagu");
                }
            }
            Out::DownloadFailed(id, e) => {
                self.unduh_aktif.remove(&id);
                self.toast(format!("gagal menyimpan: {e}"));
            }
            Out::Rated(id, like) => {
                let _ = id;
                self.toast(if like {
                    "ditambahkan ke lagu disukai"
                } else {
                    "dihapus dari lagu disukai"
                });
            }
            Out::Radio(id, t) => {
                if self.current.as_ref().map(|c| c.id == id).unwrap_or(false) {
                    let have: HashSet<String> = self.queue.iter().map(|x| x.id.clone()).collect();
                    for item in t {
                        if !have.contains(&item.id) {
                            self.queue.push(item);
                        }
                    }
                    let cur_id = self.current.as_ref().map(|c| c.id.clone()).unwrap_or_default();
                    self.cond.lock().unwrap().set_queue(&self.queue, &cur_id);
                }
            }
            Out::Lyrics(id, l) => {
                eprintln!(
                    "[swara] lirik {} (diminta untuk {}): {} baris{}",
                    id,
                    self.lyrics_id,
                    l.synced.len(),
                    if id == self.lyrics_id { "" } else { " -- BASI, dibuang" }
                );
                if id == self.lyrics_id {
                    self.lyrics = Some(l);
                }
            }
            Out::Loaded(track, info, audio, art) => {
                self.loading = false;
                eprintln!("[swara] loaded {}", track.id);
                if self.current.as_ref().map(|c| c.id != track.id).unwrap_or(true) {
                    return;
                }
                let dur = if info.dur > 0.0 { info.dur } else { track.secs };
                self.current_info = Some(info);
                // Judul/artis dari `Stream` mengisi kekosongan pada track yang
                // datang tanpa metadata (mis. diputar lewat `SWARA_PLAY`).
                if let Some(c) = self.current.as_mut() {
                    if c.title.is_empty() {
                        c.title = self.current_info.as_ref().map(|i| i.title.clone()).unwrap_or_default();
                    }
                    if c.artist.is_empty() {
                        c.artist = self.current_info.as_ref().map(|i| i.artist.clone()).unwrap_or_default();
                    }
                    if c.thumb.is_empty() {
                        c.thumb = self.current_info.as_ref().map(|i| i.thumb.clone()).unwrap_or_default();
                    }
                    if c.secs <= 0.0 {
                        c.secs = dur;
                    }
                }
                self.player.play(audio, 0.0, dur);
                self.progress.dur = dur;
                self.progress.ended = false;
                // Konduktor ikut menyimpan metadata lengkap lagu ini: kartu
                // pemutar sistem membacanya dari sana, bukan dari UI.
                if let Some(c) = self.current.clone() {
                    self.cond.lock().unwrap().set_track(c);
                }
                if self.seed.is_none() {
                    if let Some(bytes) = art {
                        if let Some(img) = crate::net::decode_image(&bytes) {
                            self.set_seed(&img);
                        }
                    }
                }
                if let Some(m) = &self.mpris {
                    if let Some(cur) = &self.current {
                        m.track(cur, dur, &cur.thumb.clone());
                        m.status(true);
                        m.position(0.0);
                    }
                }
                self.minta_lirik(track);
            }
            Out::Failed(e) => {
                eprintln!("[swara] {e}");
                self.loading = false;
                self.last_error = Some(e.clone());
                self.toast(format!("gagal: {e}"));
            }
        }
    }

    /// Ambil alih lagu yang dipilih konduktor. Ini terjadi kalau lagu berganti
    /// saat jendela tersembunyi — `update` baru jalan lagi ketika jendela
    /// tampil, lalu menyusul keadaan yang sudah berjalan.
    fn adopt(&mut self, t: Track, s: Option<crate::api::Stream>) {
        self.current = Some(t.clone());
        self.loading = false;
        self.seed = None;
        self.drag_pos = None;
        self.lyrics = None;
        self.lyrics_id = t.id.clone();
        if let Some(info) = s {
            let dur = if info.dur > 0.0 { info.dur } else { t.secs };
            self.progress.dur = dur;
            self.current_info = Some(info.clone());
            if let Some(m) = &self.mpris {
                m.track(&t, dur, &info.thumb);
                m.status(true);
                m.position(0.0);
            }
        }
        if !self.queue.iter().any(|x| x.id == t.id) {
            self.queue.push(t.clone());
        }
        self.minta_lirik(t);
    }

    /// Pasang antrean penuh lalu mulai dari lagu pertama. Dipakai playlist
    /// akun (`SWARA_LIST`) supaya yang diputar bukan cuma satu lagu + radio.
    fn play_queue(&mut self, tracks: Vec<Track>) {
        if tracks.is_empty() {
            return;
        }
        eprintln!("[swara] antrean {} lagu", tracks.len());
        self.queue = tracks;
        let first = self.queue[0].clone();
        self.play_track(first, None);
    }

    fn play_track(&mut self, track: Track, queue: Option<Vec<Track>>) {
        eprintln!("[swara] play {}", track.id);
        if let Some(q) = queue {
            self.queue = q;
        }
        self.current = Some(track.clone());
        self.current_info = None;
        self.lyrics = None;
        self.lyrics_id = track.id.clone();
        self.loading = true;
        self.seed = None;
        self.drag_pos = None;
        // Audio lama harus berhenti sekarang, kalau tidak bar durasi masih
        // memutar posisi lagu sebelumnya selama lagu baru dimuat.
        self.player.stop();
        self.progress = Progress {
            volume: self.progress.volume,
            ..Default::default()
        };
        self.worker.send(Job::Load(track.clone()));
        if !self.queue.iter().any(|t| t.id == track.id) {
            self.queue.insert(0, track.clone());
        }
        self.cond.lock().unwrap().set_queue(&self.queue, &track.id);
        // Siapkan lagu berikutnya di latar supaya pindah lagu tidak menunggu
        // jaringan.
        if let Some(n) = self
            .queue
            .iter()
            .position(|t| t.id == track.id)
            .and_then(|i| self.queue.get(i + 1))
            .cloned()
        {
            self.api.prefetch(&n);
        }
        self.worker.send(Job::Radio(track.id.clone()));
    }

    fn next_track(&mut self, step: isize) {
        let Some(cur) = self.current.clone() else {
            return;
        };
        let len = self.queue.len() as isize;
        if len == 0 {
            return;
        }
        if step > 0 && self.ulangi == 2 {
            // ulangi satu lagu: tombol next tetap pindah, tapi pemutaran ulang
            // otomatis di ujung lagu juga memakai jalur ini.
            if self.progress.pos > 0.5 && self.progress.dur > 0.0 {
                self.player.seek(0.0);
                self.player.resume();
                return;
            }
        }
        let idx = self.queue.iter().position(|t| t.id == cur.id);
        let next = match idx {
            Some(i) => {
                let j = i as isize + step;
                if step > 0 && self.ulangi == 0 && j >= len {
                    self.player.pause();
                    self.toast("antrean habis");
                    return;
                }
                j.rem_euclid(len) as usize
            }
            None => 0,
        };
        if let Some(t) = self.queue.get(next).cloned() {
            if t.id != cur.id {
                self.play_track(t, None);
            }
        }
    }

    /// Minta lirik sekali untuk satu lagu.
    ///
    /// Tanpa penjaga ini, satu pergantian lagu bisa mengirim beberapa
    /// permintaan sekaligus (dari `Loaded`, dari konduktor, dan dari panel
    /// lirik). Worker memproses permintaan satu per satu lewat jaringan, jadi
    /// antrean ganda membuat panel berhenti di "memuat lirik…" puluhan detik
    /// sampai semua permintaan lama selesai.
    fn minta_lirik(&mut self, t: Track) {
        let masih_jalan = self.lyrics_id == t.id
            && self
                .lyrics_diminta
                .map(|x| x.elapsed() < std::time::Duration::from_secs(4))
                .unwrap_or(false);
        if masih_jalan {
            return;
        }
        self.lyrics_id = t.id.clone();
        self.lyrics_diminta = Some(std::time::Instant::now());
        self.worker.send(Job::Lyrics(t));
    }

    /// Tombol back Android. Turun satu tingkat dulu, dan baru di akar aplikasi
    /// dipindah ke latar — bukan `finish()`, karena Activity yang dihancurkan
    /// membuat `dlclose` libswara.so menggantung.
    fn tombol_back(&mut self) {
        if self.expanded {
            self.expanded = false;
            return;
        }
        if self.show_lyrics || self.show_queue {
            self.show_lyrics = false;
            self.show_queue = false;
            return;
        }
        if self.view == View::Collection {
            self.view = View::Feed;
            self.koleksi = None;
            return;
        }
        if self.tab != Tab::Home {
            self.goto(Tab::Home);
            return;
        }
        #[cfg(target_os = "android")]
        crate::android_bridge::ke_belakang();
    }

    /// Minta ulang beranda dari YouTube Music. Dulu tidak ada jalan sama sekali
    /// untuk menyegarkan beranda selain menutup aplikasi.
    fn muat_beranda(&mut self) {
        self.home_err.clear();
        self.worker.send(Job::Home);
        self.toast("menyegarkan beranda");
    }

    /// Tiga keadaan tombol simpan: belum, sedang mengunduh, sudah tersimpan.
    fn keadaan_simpan(&self) -> (String, bool) {
        let Some(t) = self.current.as_ref() else {
            return ("Simpan".to_string(), false);
        };
        if self.unduh_aktif.contains(&t.id) {
            // Persen, bukan titik-titik: unduhan lagu bisa beberapa detik, dan
            // tanpa angka tombolnya terlihat diam.
            let p = crate::offline::progres(&t.id).unwrap_or(0.0);
            return (format!("Menyimpan {}%", (p * 100.0) as i32), false);
        }
        if self.unduh.contains(&t.id) {
            return ("Tersimpan".to_string(), true);
        }
        ("Simpan".to_string(), false)
    }

    /// Simpan lagu yang sedang main ke penyimpanan privat aplikasi, atau hapus
    /// kalau sudah tersimpan. Berkasnya ikut hilang saat aplikasi di-uninstall.
    fn unduh_lagu(&mut self) {
        let Some(t) = self.current.clone() else {
            self.toast("belum ada lagu");
            return;
        };
        if self.unduh.contains(&t.id) {
            match crate::offline::hapus(&t.id) {
                Ok(()) => {
                    self.unduh.remove(&t.id);
                    self.sisip_offline();
                    self.toast("dihapus dari simpanan");
                }
                Err(e) => self.toast(&format!("gagal hapus: {e}")),
            }
            return;
        }
        if !self.unduh_aktif.insert(t.id.clone()) {
            self.toast("masih disimpan, tunggu sebentar");
            return;
        }
        self.toast(format!("menyimpan “{}”…", short(&t.title, 28)));
        self.worker.send(crate::worker::Job::Unduh(t));
    }

    /// Nyatakan suka (+1) atau tidak suka (-1) untuk lagu yang sedang main.
    /// Ditekan lagi pada pilihan yang sama berarti membatalkannya.
    fn nilai_lagu(&mut self, nilai: i8) {
        let Some(id) = self.current.as_ref().map(|t| t.id.clone()) else {
            self.toast("belum ada lagu");
            return;
        };
        // Sengaja tidak ada penjaga `self.logged` di sini: tombol suka di kartu
        // pemutar Android masuk lewat jalur ini, dan dulu penjaga itu membuat
        // tombolnya diam saja (toast "masuk dulu lewat sesi Chromium") padahal
        // sesi WebView-nya hidup — pemeriksaan login cuma berhasil kalau
        // `Job::Login` sempat jalan. Kalau memang tidak ada sesi, `api.rate`
        // gagal dan `Out::Failed` memberi tahu dengan pesan aslinya.
        let lama = self.rating.get(&id).copied().unwrap_or(0);
        let baru = if lama == nilai { 0 } else { nilai };
        if baru == 0 {
            self.rating.remove(&id);
        } else {
            self.rating.insert(id.clone(), baru);
        }
        {
            let mut g = self.suka.lock().unwrap();
            g.id = id.clone();
            g.suka = baru == 1;
            drop(g);
            crate::ctl::write(&self.suka);
        }
        self.worker.send(Job::Rate(id, baru == 1));
        self.toast(match baru {
            1 => "disukai",
            -1 => "tidak disukai",
            _ => "penilaian dibatalkan",
        });
    }

    fn toggle_play(&mut self) {
        if self.progress.playing {
            self.player.pause();
        } else if self.progress.dur > 0.0 {
            self.player.resume();
        } else if let Some(t) = self.current.clone().or_else(|| self.queue.first().cloned()) {
            self.play_track(t, None);
        }
    }

    fn set_seed(&mut self, img: &image::DynamicImage) {
        if let Some(seed) = cover_seed(img) {
            self.seed = Some(seed);
            self.scheme = theme::scheme(self.scheme.dark, self.seed);
        }
    }

    fn ensure_thumb(&mut self, ctx: &egui::Context, url: &str) {
        if url.is_empty() || self.thumbs.contains_key(url) || self.thumb_pending.contains(url) {
            return;
        }
        // Empat unduhan serentak cukup untuk layar; lebih dari itu hanya
        // menumpuk thread dan alokasi gambar.
        const MAX_THUMBNAIL_DOWNLOADS: usize = 4;
        if self
            .thumb_slot
            .try_update(
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
                |n| (n < MAX_THUMBNAIL_DOWNLOADS).then_some(n + 1),
            )
            .is_err()
        {
            return;
        }
        self.thumb_pending.insert(url.to_string());
        let api = self.api.clone();
        let tx = self.thumb_tx.clone();
        let c = ctx.clone();
        let u = url.to_string();
        let slot = ThumbnailSlot(self.thumb_slot.clone());
        std::thread::spawn(move || {
            let _slot = slot;
            let got = api.fetch_image(&u).ok().and_then(|b| {
                crate::net::decode_image(&b).map(|img| {
                    // Simpan tekstur sekecil yang dibutuhkan layar. JPEG bisa
                    // saja jauh lebih besar dari 544 px.
                    let small = img.thumbnail(544, 544);
                    let tex = load_texture(&c, &format!("t{}", hash_name(&u)), &small);
                    (b, tex)
                })
            });
            let _ = tx.send((u, got));
            crate::wake::wake();
            c.request_repaint();
        });
    }

    fn thumb_of(&self, url: &str) -> Option<TextureHandle> {
        if self.thumbs.contains_key(url) {
            self.thumb_pakai
                .borrow_mut()
                .insert(url.to_string(), self.bingkai);
        }
        self.thumbs.get(url).and_then(|x| x.clone())
    }

    /// Buang sampul yang paling lama tidak dipakai kalau cache melewati batas.
    /// Yang dipakai pada bingkai ini sedang terlihat (atau baru selesai dimuat),
    /// jadi tidak pernah ikut dibuang: membuangnya hanya memicu unduhan ulang
    /// tiap bingkai — itu justru membuat CPU 100% dan sampul berkedip.
    fn batasi_sampul(&mut self) {
        const MAKS: usize = 32;
        if self.thumbs.len() <= MAKS {
            return;
        }
        let pakai = self.thumb_pakai.borrow();
        let mut urut: Vec<(u64, String)> = self
            .thumbs
            .keys()
            .filter_map(|k| {
                let p = pakai.get(k).copied().unwrap_or(0);
                if p == self.bingkai {
                    None
                } else {
                    Some((p, k.clone()))
                }
            })
            .collect();
        drop(pakai);
        urut.sort_unstable();
        let buang = self.thumbs.len() - MAKS;
        for (_, k) in urut.into_iter().take(buang) {
            self.thumbs.remove(&k);
            self.thumb_pakai.borrow_mut().remove(&k);
        }
        // Peta pemakaian tidak boleh terus tumbuh walau tidak ada tekstur.
        if self.thumb_pakai.borrow().len() > MAKS * 2 {
            self.thumb_pakai.borrow_mut().clear();
        }
    }

    fn cover_of(&self) -> Option<TextureHandle> {
        let t = self.current.as_ref()?;
        self.thumb_of(&t.thumb)
    }
}

// ------------------------------------------------------------------ komponen

impl App {
    fn layer(&self, ui: &Ui, rect: Rect, radius: f32, resp: &Response, alpha: f32) -> f32 {
        let t = ui
            .ctx()
            .animate_bool_with_time(resp.id.with("layer"), resp.hovered(), 0.12);
        if t > 0.001 {
            ui.painter().rect_filled(
                rect,
                Rounding::same(radius),
                self.scheme.on_surface.gamma_multiply(alpha * t),
            );
        }
        t
    }

    fn chip(&self, ui: &mut Ui, label: &str, selected: bool) -> Response {
        let s = self.scheme;
        // Pil kaca: tanpa isi saat biasa (hanya garis rambut), putih penuh
        // saat terpilih.
        let (bg, fg, stroke) = if selected {
            (s.on_surface, s.surface, Stroke::NONE)
        } else {
            (
                s.on_surface.gamma_multiply(0.06),
                s.on_surface,
                Stroke::new(1.0, s.outline_variant),
            )
        };
        ui.add(
            egui::Button::new(ts::title_m(label, fg).size(13.0))
                .fill(bg)
                .stroke(stroke)
                .rounding(Rounding::same(17.0))
                .min_size(vec2(0.0, 34.0)),
        )
    }

    /// Pil aksi berikon: dipakai baris suka/lirik/antrean di pemutar ponsel.
    fn chip_ikon(&self, ui: &mut Ui, icon: Icon, label: &str, aktif: bool) -> bool {
        let s = self.scheme;
        let teks_w = label.chars().count() as f32 * 7.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(20.0 + 8.0 + teks_w + 14.0, 34.0), Sense::click());
        ui.painter().rect_filled(
            rect,
            Rounding::same(17.0),
            if aktif { s.primary_container } else { s.surface_high },
        );
        let fg = if aktif { s.on_primary_container } else { s.on_surface };
        draw_ikon(
            ui.painter(),
            icon,
            Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(17.0, 17.0)),
            fg,
            aktif,
        );
        ui.painter().text(
            pos2(rect.left() + 34.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.5),
            fg,
        );
        resp.clicked()
    }

    fn icon_button(&self, ui: &mut Ui, icon: Icon, size: f32, style: Btn) -> Response {
        let s = self.scheme;
        let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
        let (bg, fg) = match style {
            Btn::Filled => (s.primary, s.on_primary),
            Btn::Tonal => (s.secondary_container, s.on_secondary_container),
            Btn::Ghost => (Color32::TRANSPARENT, s.on_surface),
        };
        if style == Btn::Ghost {
            self.layer(ui, rect, size / 2.0, &resp, 0.09);
        } else {
            let t = ui
                .ctx()
                .animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
            let fill = if t > 0.0 {
                bg.lerp_to_gamma(fg, 0.10 * t)
            } else {
                bg
            };
            ui.painter()
                .circle_filled(rect.center(), size / 2.0, fill);
        }
        let icon_rect = Rect::from_center_size(rect.center(), vec2(size * 0.44, size * 0.44));
        draw_icon(ui.painter(), icon, icon_rect, fg);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        resp
    }

    /// Seek bar Material: garis 4 px, kenop muncul saat disentuh.
    fn seek_bar(&mut self, ui: &mut Ui, dur: f64, width: f32) -> Option<f64> {
        let s = self.scheme;
        let pos = self.drag_pos.unwrap_or(self.progress.pos);
        let (rect, resp) =
            ui.allocate_exact_size(vec2(width.max(80.0), 22.0), Sense::click_and_drag());
        let cy = rect.center().y;
        let track = Rect::from_min_max(
            pos2(rect.left(), cy - 2.0),
            pos2(rect.right(), cy + 2.0),
        );
        ui.painter()
            .rect_filled(track, Rounding::same(2.0), s.surface_highest);
        let frac = if dur > 0.0 {
            (pos / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let filled = Rect::from_min_max(
            track.min,
            pos2(track.left() + track.width() * frac, track.max.y),
        );
        ui.painter()
            .rect_filled(filled, Rounding::same(2.0), s.accent);
        let t = ui
            .ctx()
            .animate_bool_with_time(resp.id.with("thumb"), resp.hovered() || resp.dragged(), 0.1);
        if t > 0.01 {
            ui.painter()
                .circle_filled(pos2(filled.right(), cy), 6.0 * t, s.accent);
        }
        let mut out = None;
        if (resp.dragged() || resp.clicked()) && dur > 0.0 {
            if let Some(ptr) = resp.interact_pointer_pos() {
                let f = ((ptr.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0);
                let v = f as f64 * dur;
                if resp.dragged() {
                    self.drag_pos = Some(v);
                }
                if resp.drag_stopped() || resp.clicked() {
                    self.drag_pos = None;
                    out = Some(v);
                }
            }
        }
        out
    }

    fn volume(&mut self, ui: &mut Ui, width: f32) {
        let s = self.scheme;
        let mut vol = self.progress.volume;
        let (rect, resp) =
            ui.allocate_exact_size(vec2(width.max(48.0), 20.0), Sense::click_and_drag());
        let cy = rect.center().y;
        let track = Rect::from_min_max(pos2(rect.left(), cy - 2.0), pos2(rect.right(), cy + 2.0));
        ui.painter()
            .rect_filled(track, Rounding::same(2.0), s.surface_highest);
        let filled = Rect::from_min_max(
            track.min,
            pos2(track.left() + track.width() * vol, track.max.y),
        );
        ui.painter()
            .rect_filled(filled, Rounding::same(2.0), s.accent);
        if resp.hovered() || resp.dragged() {
            ui.painter().circle_filled(
                pos2(filled.right(), cy),
                5.0,
                s.accent,
            );
        }
        if resp.dragged() || resp.clicked() {
            if let Some(ptr) = resp.interact_pointer_pos() {
                vol = ((ptr.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0);
                self.player.set_volume(vol);
            }
        }
    }

    fn art(&mut self, ui: &mut Ui, side: f32, round: f32, url: &str) {
        let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
        let s = self.scheme;
        ui.painter()
            .rect_filled(rect, Rounding::same(round), s.surface_high);
        if let Some(t) = self.thumb_of(url) {
            egui::Image::new((t.id(), t.size_vec2()))
                .fit_to_exact_size(vec2(side, side))
                .rounding(Rounding::same(round))
                .paint_at(ui, rect);
        } else if !url.is_empty() {
            let tt = ui.input(|i| i.time) as f32;
            let a = 0.16 + 0.16 * (tt * 1.7).sin().abs();
            ui.painter()
                .circle_filled(rect.center(), side * 0.05, s.on_surface.gamma_multiply(a));
        }
        if resp.hovered() {
            self.layer(ui, rect, round, &resp, 0.05);
        }
    }


    fn track_row(&mut self, ui: &mut Ui, t: &Track, idx: usize, dense: bool) -> bool {
        let s = self.scheme;
        let _ = idx;
        let playing_this = self.current.as_ref().map(|c| c.id == t.id).unwrap_or(false);
        let ctx = ui.ctx().clone();
        let h = if dense { 50.0 } else { 56.0 };
        let side = if dense { 38.0 } else { 40.0 };
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
        // `ScrollArea` menjalankan semua baris walau sudah di luar layar; tanpa
        // cek ini sampul seluruh halaman ikut dimuat dan tinggal di RAM. Cek
        // yang sama dipakai saat memakai teksturnya: `thumb_of` mencatat
        // pemakaian, dan sampul di luar layar tidak boleh ikut tercatat.
        let lihat = ui.is_rect_visible(rect);
        if lihat {
            self.ensure_thumb(&ctx, &t.thumb);
        }
        if playing_this {
            ui.painter()
                .rect_filled(rect, Rounding::same(10.0), s.surface_high);
        } else if resp.hovered() {
            ui.painter().rect_filled(
                rect,
                Rounding::same(10.0),
                s.on_surface.gamma_multiply(0.06),
            );
        }
        let mid = rect.center().y;
        let img = Rect::from_min_size(pos2(rect.left() + 4.0, mid - side / 2.0), vec2(side, side));
        ui.painter()
            .rect_filled(img, Rounding::same(shape::RAD_THUMB), s.surface_high);
        if let Some(tex) = if lihat {
            self.thumb_of(&t.thumb)
        } else {
            None
        } {
            egui::Image::new((tex.id(), tex.size_vec2()))
                .fit_to_exact_size(vec2(side, side))
                .rounding(Rounding::same(shape::RAD_THUMB))
                .paint_at(ui, img);
        }
        if playing_this {
            ui.painter().rect_filled(
                img,
                Rounding::same(shape::RAD_THUMB),
                Color32::from_black_alpha(150),
            );
            draw_icon(
                ui.painter(),
                Icon::Play,
                Rect::from_center_size(img.center(), vec2(13.0, 13.0)),
                Color32::WHITE,
            );
        }

        let x = img.right() + 12.0;
        let dur_w = 46.0;
        let text_w = (rect.right() - x - dur_w - 12.0).max(60.0);
        ui.painter().text(
            pos2(x, mid - 8.0),
            Align2::LEFT_CENTER,
            pas(ui.ctx(), &t.title, text_w, 14.0),
            FontId::proportional(14.0),
            if playing_this { s.accent } else { s.on_surface },
        );
        ui.painter().text(
            pos2(x, mid + 10.0),
            Align2::LEFT_CENTER,
            pas(ui.ctx(), &t.artist, text_w, 12.0),
            FontId::proportional(12.0),
            s.on_surface_variant,
        );
        ui.painter().text(
            pos2(rect.right() - 10.0, mid),
            Align2::RIGHT_CENTER,
            &t.dur,
            FontId::proportional(11.0),
            s.on_surface_variant,
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        resp.clicked()
    }


    /// Kartu sampul polos: tanpa kotak latar, sudut sampul 14, dan tombol
    /// putar putih yang melayang naik saat kursor mendekat.
    fn card(&mut self, ui: &mut Ui, card: &Card, w: f32) {
        let s = self.scheme;
        let ctx = ui.ctx().clone();
        let tinggi = w + 64.0;
        let (wadah, resp) = ui.allocate_exact_size(vec2(w, tinggi), Sense::click());
        let lihat = ui.is_rect_visible(wadah);
        if lihat {
            self.ensure_thumb(&ctx, &card.thumb);
        }
        let tex = if lihat {
            self.thumb_of(&card.thumb)
        } else {
            None
        };
        let rect = Rect::from_min_size(wadah.min, vec2(w, w));
        let rad = 14.0;
        ui.painter()
            .rect_filled(rect, Rounding::same(rad), s.surface_high);
        if let Some(t) = tex {
            egui::Image::new((t.id(), t.size_vec2()))
                .fit_to_exact_size(rect.size())
                .rounding(Rounding::same(rad))
                .paint_at(ui, rect);
        } else if !card.thumb.is_empty() {
            let tt = ui.input(|i| i.time) as f32;
            let a = 0.16 + 0.16 * (tt * 1.7).sin().abs();
            ui.painter().circle_filled(
                rect.center(),
                rect.width() * 0.045,
                s.on_surface.gamma_multiply(a),
            );
        }
        let t = ctx.animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.14);
        if t > 0.001 {
            ui.painter().rect_filled(
                rect,
                Rounding::same(rad),
                Color32::from_black_alpha((60.0 * t) as u8),
            );
            let c = pos2(rect.right() - 26.0, rect.bottom() - 26.0 + (1.0 - t) * 8.0);
            ui.painter().circle_filled(c, 23.0, Color32::from_black_alpha(120));
            ui.painter()
                .circle_filled(c, 21.0, Color32::from_white_alpha((255.0 * t) as u8));
            draw_icon(
                ui.painter(),
                Icon::Play,
                Rect::from_center_size(c, vec2(16.0, 16.0)),
                s.on_primary.gamma_multiply(t),
            );
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            self.open_card(card);
        }
        ui.painter().text(
            pos2(wadah.left() + 2.0, rect.bottom() + 20.0),
            Align2::LEFT_CENTER,
            pas(ui.ctx(), &card.title, w - 4.0, 13.5),
            FontId::proportional(13.5),
            if resp.hovered() { Color32::WHITE } else { s.on_surface },
        );
        let sub = card.sub.split('•').take(2).collect::<Vec<_>>().join("•");
        ui.painter().text(
            pos2(wadah.left() + 2.0, rect.bottom() + 40.0),
            Align2::LEFT_CENTER,
            pas(ui.ctx(), sub.trim(), w - 4.0, 11.5),
            FontId::proportional(11.5),
            s.on_surface_variant,
        );
    }

    fn card_grid(&mut self, ui: &mut Ui, items: &[Card], compact: bool) {
        self.card_grid_sized(ui, items, compact, false)
    }

    /// `hero` memperbesar kartu baris pertama: momen editorial khas Expressive.
    fn card_grid_sized(&mut self, ui: &mut Ui, items: &[Card], compact: bool, hero: bool) {
        let avail = ui.available_width();
        let gap = 20.0;
        let target = if compact { 128.0 } else { 190.0 };
        let max_cols = if compact { 3 } else { 5 };
        let cols = (((avail + gap) / (target + gap)).floor() as usize)
            .clamp(1, max_cols)
            .min(items.len().max(1));
        let _ = hero;
        let cw = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor();
        for chunk in items.chunks(cols) {
            // `horizontal_top`, bukan `horizontal`: yang kedua memusatkan tiap
            // item terhadap tinggi baris, dan itu yang membuat kartu di kanan
            // turun satu per satu.
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for card in chunk {
                    self.card(ui, card, cw);
                }
            });
            ui.add_space(gap);
        }
    }

    fn sisip_offline(&mut self) {
        self.home.retain(|r| r.title != "Tersimpan offline");
        let meta = crate::offline::meta();
        if meta.is_empty() {
            return;
        }
        let kartu = Card {
            kind: "offline".into(),
            id: "offline".into(),
            title: "Tersimpan offline".into(),
            sub: format!("{} lagu • di perangkat ini", meta.len()),
            thumb: meta[0].sampul.clone(),
        };
        self.home.insert(
            0,
            Row {
                title: "Tersimpan offline".into(),
                items: vec![kartu],
            },
        );
    }

    fn open_card(&mut self, card: &Card) {
        if card.kind == "offline" {
            // Daftar dari indeks lokal: tetap jalan walau jaringan mati.
            let tracks: Vec<Track> = crate::offline::meta()
                .iter()
                .map(|m| m.track())
                .collect();
            if tracks.is_empty() {
                self.toast("belum ada lagu tersimpan");
                return;
            }
            self.koleksi = Some(Collection {
                id: "offline".into(),
                title: "Tersimpan offline".into(),
                sub: format!("{} lagu di perangkat ini", tracks.len()),
                thumb: tracks.first().map(|t| t.thumb.clone()).unwrap_or_default(),
                tracks,
            });
            self.view = View::Collection;
            self.tab = Tab::Koleksi;
            return;
        }
        if card.kind == "song" {
            let t = Track {
                id: card.id.clone(),
                title: card.title.clone(),
                artist: card
                    .sub
                    .split('•')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string(),
                album: String::new(),
                thumb: card.thumb.clone(),
                dur: String::new(),
                secs: 0.0,
            };
            self.play_track(t, None);
        } else {
            self.koleksi = None;
            self.view = View::Collection;
            self.tab = Tab::Koleksi;
            self.worker.send(Job::Browse(card.id.clone()));
        }
    }
}
impl App {
    fn ui(&mut self, ctx: &egui::Context) {
        let s = self.scheme;
        let w = ctx.screen_rect().width();
        // Breakpoint tetap seperti sebelumnya; yang berubah hanya geometri.
        let narrow = w < 1312.0;
        let side_w = if narrow { 88.0 } else { 236.0 };

        latar_aurora(ctx, &s);

        // Bilah pemutar mengapung: panel transparan setinggi dok + margin,
        // dock-nya sendiri digambar membulat di dalam `play_bar`.
        if self.current.is_some() {
            egui::TopBottomPanel::bottom("bar")
                .resizable(false)
                .exact_height(96.0)
                .frame(
                    egui::Frame::none()
                        .fill(Color32::TRANSPARENT)
                        .inner_margin(egui::Margin::symmetric(16.0, 6.0)),
                )
                .show(ctx, |ui| self.play_bar(ui, w));
        }

        egui::SidePanel::left("nav")
            .resizable(false)
            .exact_width(side_w)
            .frame(
                egui::Frame::none()
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(egui::Margin::symmetric(12.0, 10.0)),
            )
            .show(ctx, |ui| self.side_nav(ui, narrow));

        egui::TopBottomPanel::top("top")
            .resizable(false)
            .exact_height(68.0)
            .frame(
                egui::Frame::none()
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(egui::Margin::symmetric(24.0, 12.0)),
            )
            .show(ctx, |ui| self.top_bar(ui));

        // Panel kanan mengapung sebagai kartu terpisah, berhenti di atas dok.
        if self.show_queue {
            let qw = if narrow { (w * 0.42).clamp(300.0, 384.0) } else { 384.0 };
            egui::SidePanel::right("queue")
                .resizable(false)
                .exact_width(qw + 16.0)
                .frame(
                    egui::Frame::none()
                        .fill(Color32::TRANSPARENT)
                        .inner_margin(egui::Margin::symmetric(8.0, 8.0)),
                )
                .show(ctx, |ui| self.queue_panel(ui));
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none().fill(Color32::TRANSPARENT).inner_margin(egui::Margin {
                    left: 24.0,
                    right: 24.0,
                    top: 4.0,
                    bottom: 8.0,
                }),
            )
            .show(ctx, |ui| match self.tab {
                Tab::Home => self.tab_home(ui, narrow),
                Tab::Cari => self.tab_cari(ui),
                Tab::Koleksi => self.tab_koleksi(ui),
            });

        // ---- lembar pemutar penuh, naik dari bawah
        let anim = ctx.animate_bool_with_time(egui::Id::new("np-expand"), self.expanded, 0.26);
        if anim > 0.001 {
            self.expanded_sheet(ctx, anim);
        }
    }

    fn goto(&mut self, t: Tab) {
        self.tab = t;
        if t == Tab::Koleksi {
            self.view = View::Feed;
            if self.koleksi.is_none() {
                self.worker.send(Job::Browse("FEmusic_liked_playlists".into()));
            }
            // Langsung tarik playlist akun; jangan menunggu tombol ditekan.
            if self.lib.is_empty() && self.logged.is_some() {
                self.worker.send(Job::Library);
            }
        }
        if t == Tab::Cari {
            self.focus_cari = true;
        }
    }
}

// ------------------------------------------------------------------ util

/// Campur dua warna (0..1).
fn campur(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Latar "aurora": gradasi vertikal dari hue aksen ke dasar, plus dua pijar
/// lembut di sudut. Digambar di layer background sebelum panel apa pun.
fn latar_aurora(ctx: &egui::Context, s: &theme::Scheme) {
    let p = ctx.layer_painter(egui::LayerId::background());
    aurora_rect(&p, ctx.screen_rect(), s);
}

/// Versi bebas-latar: gradasi vertikal hue aksen ke dasar di dalam `r`.
fn aurora_rect(p: &egui::Painter, r: Rect, s: &theme::Scheme) {
    let atas = campur(s.surface, s.accent, 0.14);
    let bawah = s.surface;
    let mut m = egui::Mesh::default();
    m.colored_vertex(r.left_top(), atas);
    m.colored_vertex(r.right_top(), atas);
    m.colored_vertex(r.right_bottom(), bawah);
    m.colored_vertex(r.left_bottom(), bawah);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(m));
    // Pijar: tumpukan lingkaran tipis, makin kecil makin kuat.
    for (cx, cy, rad) in [
        (r.right() - 80.0, r.top() + 40.0, 420.0_f32),
        (r.left() + 300.0, r.bottom() - 40.0, 380.0_f32),
    ] {
        let pusat = pos2(cx, cy);
        for i in 0..5 {
            let rr = rad * (1.0 - i as f32 * 0.17);
            let c = campur(s.surface, s.accent, 0.018);
            p.circle_filled(pusat, rr, c);
        }
    }
}

/// Ikon di panel bawah ponsel: digambar dengan painter, label di bawahnya.
fn nav_item(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    active: bool,
    fg: Color32,
    redup: Color32,
    w: f32,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 50.0), Sense::click());
    let c = if active { fg } else { redup };
    draw_icon(
        ui.painter(),
        icon,
        Rect::from_center_size(pos2(rect.center().x, rect.center().y - 8.0), vec2(23.0, 23.0)),
        c,
    );
    ui.painter().text(
        pos2(rect.center().x, rect.bottom() - 9.0),
        Align2::CENTER_BOTTOM,
        label,
        FontId::proportional(10.0),
        c,
    );
    // Tab aktif ditandai pil putih kecil di bawah label, sama seperti di
    // aplikasi YouTube Music -- warnanya saja tidak cukup di layar gelap.
    if active {
        ui.painter().rect_filled(
            Rect::from_center_size(pos2(rect.center().x, rect.bottom() - 1.5), vec2(18.0, 3.0)),
            Rounding::same(1.5),
            fg,
        );
    }
    resp.clicked()
}

/// Baris berkas untuk kotak unggah (gambar/video) di layar ponsel.
fn berkas_baris(ui: &mut Ui, nama: &str, ukuran: f64, warna: Color32, teks: Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::click());
    let bulat = Rect::from_min_size(
        pos2(rect.left(), rect.center().y - 20.0),
        vec2(40.0, 40.0),
    );
    ui.painter().rect_filled(bulat, Rounding::same(8.0), warna);
    let (ikon, ket) = if nama.to_lowercase().ends_with(".mp4")
        || nama.to_lowercase().ends_with(".mkv")
        || nama.to_lowercase().ends_with(".webm")
    {
        (Icon::Play, "video")
    } else {
        (Icon::Upgrade, "gambar")
    };
    draw_icon(ui.painter(), ikon, Rect::from_center_size(bulat.center(), vec2(18.0, 18.0)), teks);
    ui.painter().text(
        pos2(bulat.right() + 12.0, rect.center().y - 8.0),
        Align2::LEFT_CENTER,
        short(nama, 34),
        FontId::proportional(13.5),
        teks,
    );
    ui.painter().text(
        pos2(bulat.right() + 12.0, rect.center().y + 10.0),
        Align2::LEFT_CENTER,
        format!("{ket} • {:.0} KB", ukuran / 1024.0),
        FontId::proportional(11.5),
        teks.gamma_multiply(0.75),
    );
    resp.clicked()
}

/// Potong teks supaya benar-benar muat di `lebar` px pada ukuran font itu.
/// Dipakai di semua tempat yang menggambar teks dengan `painter().text`,
/// karena teks seperti itu tidak pernah dibungkus dan bisa menembus induknya.
///
/// Diukur dengan lebar font asli, bukan jumlah karakter: huruf lebar seperti
/// "W" dan "M" membuat hitungan karakter meleset. Hasilnya di-cache karena
/// teks yang sama digambar tiap frame.
fn pas(ctx: &egui::Context, teks: &str, lebar: f32, size: f32) -> String {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        static CACHE: RefCell<HashMap<(String, u32, u32), String>> = RefCell::new(HashMap::new());
    }
    if lebar <= 8.0 {
        return String::new();
    }
    let kunci = (teks.to_owned(), lebar.round() as u32, (size * 10.0) as u32);
    if let Some(hit) = CACHE.with(|c| c.borrow().get(&kunci).cloned()) {
        return hit;
    }
    let font = FontId::proportional(size);
    let ukur = |s: &str| -> f32 {
        ctx.fonts(|f| {
            f.layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE)
                .size()
                .x
        })
    };
    let hasil = if ukur(teks) <= lebar {
        teks.to_owned()
    } else {
        // Bagi dua jumlah karakter: beberapa pengukuran saja, bukan satu per huruf.
        let huruf: Vec<char> = teks.chars().collect();
        let (mut lo, mut hi) = (0usize, huruf.len());
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            let coba: String = huruf[..mid].iter().collect::<String>() + "…";
            if ukur(&coba) <= lebar {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let potong: String = huruf[..lo].iter().collect();
        format!("{}…", potong.trim_end())
    };
    CACHE.with(|c| {
        let mut m = c.borrow_mut();
        if m.len() > 512 {
            m.clear();
        }
        m.insert(kunci, hasil.clone());
    });
    hasil
}

fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(n.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn fmt_time(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn hash_name(s: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn cover_seed(img: &image::DynamicImage) -> Option<[u8; 3]> {
    let small = img
        .resize(8, 8, image::imageops::FilterType::Triangle)
        .to_rgb8();
    let mut acc = [0u32; 3];
    let mut n = 0u32;
    for p in small.pixels() {
        acc[0] += p[0] as u32;
        acc[1] += p[1] as u32;
        acc[2] += p[2] as u32;
        n += 1;
    }
    if n == 0 {
        None
    } else {
        Some([(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8])
    }
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let candidates = [
        // Linux
        "/usr/share/fonts/roboto/Roboto[ital,wdth,wght].ttf",
        "/usr/share/fonts/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/LiberationSans-Regular.ttf",
        // Windows
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "C:\\Windows\\Fonts\\msyh.ttc",
        // macOS
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/System/Library/Fonts/PingFang.ttc",
        // Android
        "/system/fonts/Roboto-Regular.ttf",
        "/system/fonts/NotoSansCJK-Regular.ttc",
        "/system/fonts/NotoSansSymbols-Regular.ttf",
    ];
    let mut loaded = Vec::new();
    for (i, path) in candidates.iter().enumerate() {
        if let Ok(bytes) = std::fs::read(path) {
            let name = format!("sys{i}");
            fonts
                .font_data
                .insert(name.clone(), FontData::from_owned(bytes));
            loaded.push(name);
        }
    }
    for fam in [FontFamily::Proportional, FontFamily::Monospace] {
        let list = fonts.families.entry(fam).or_default();
        for name in loaded.iter().rev() {
            list.push(name.clone());
        }
    }
    ctx.set_fonts(fonts);
}

fn load_texture(ctx: &egui::Context, name: &str, img: &image::DynamicImage) -> TextureHandle {
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    ctx.load_texture(name.to_string(), color, Default::default())
}

// ------------------------------------------------------------------ eframe

impl eframe::App for App {
    fn clear_color(&self, _v: &eframe::egui::Visuals) -> [f32; 4] {
        let c = self.scheme.surface;
        [
            c.r() as f32 / 255.0,
            c.g() as f32 / 255.0,
            c.b() as f32 / 255.0,
            1.0,
        ]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Nomor bingkai untuk cache sampul: `thumb_of` mencatat bingkai terakhir
        // tiap sampul dipakai, `batasi_sampul` membuang yang sudah lama.
        self.bingkai += 1;
        // Unduhan berjalan di thread pekerja dan kemajuannya dibaca dari peta
        // bersama, jadi bingkai harus diminta sendiri selama masih ada unduhan.
        if !self.unduh_aktif.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        // Beberapa frame pertama ukuran inset belum benar (pernah terbaca dua
        // kali lipat tinggi bilah status). Ambil nilai terkecil selama 40
        // frame pertama, lalu berhenti membaca.
        #[cfg(target_os = "android")]
        if self.inset_coba < 40 {
            self.inset_coba += 1;
            let ppp = ctx.pixels_per_point().max(0.5);
            let px = crate::android_bridge::inset_atas_px();
            if px > 0.0 {
                let titik = px / ppp;
                if self.inset_atas == 0.0 || titik < self.inset_atas {
                    self.inset_atas = titik;
                    eprintln!("[swara] inset atas {:.1} titik", self.inset_atas);
                }
            }
            let pb = crate::android_bridge::inset_bawah_px();
            if pb > 0.0 {
                let titik = pb / ppp;
                if self.inset_bawah == 0.0 || titik < self.inset_bawah {
                    self.inset_bawah = titik;
                    eprintln!("[swara] inset bawah {:.1} titik", self.inset_bawah);
                }
            }
        }
        self.sinkron_suka();
        // Baris "Tersimpan offline" perlu ada sejak frame pertama: kalau jaringan
        // mati, beranda tidak pernah datang dan tanpa baris ini lagu tersimpan
        // tidak bisa dijangkau sama sekali.
        if !self.offline_sisip {
            self.offline_sisip = true;
            self.sisip_offline();
        }
        // Status suka lagu yang sedang diputar: tanya sekali per lagu. Tanpa ini
        // kartu sistem mengira lagu yang sudah pernah disukai masih kosong, jadi
        // ikonnya garis dan menekannya tidak mengubah apa pun.
        if let Some(cur) = self.current.clone() {
            if self.logged.is_some() && self.rating_diminta.as_deref() != Some(cur.id.as_str()) {
                self.rating_diminta = Some(cur.id.clone());
                self.worker.send(crate::worker::Job::Rating(cur.id));
            }
        }
        // Tombol dari notifikasi, layar kunci, dan headset Android.
        #[cfg(target_os = "android")]
        {
            use crate::android_bridge as ja;
            ja::detak();
            for aksi in ja::ambil_aksi() {
                match aksi {
                    ja::AKSI_TOGGLE => self.toggle_play(),
                    ja::AKSI_PAUSE => {
                        if self.progress.playing {
                            self.player.pause();
                        }
                    }
                    ja::AKSI_PLAY => {
                        if !self.progress.playing {
                            self.toggle_play();
                        }
                    }
                    ja::AKSI_SUKA => self.nilai_lagu(1),
                    ja::AKSI_BACK => self.tombol_back(),
                    ja::AKSI_NEXT => self.next_track(1),
                    ja::AKSI_PREV => self.next_track(-1),
                    _ => {}
                }
            }
            // Keadaan untuk kartu pemutar bawaan Android.
            let (judul, artis, sampul) = self
                .current
                .as_ref()
                .map(|c| (c.title.clone(), c.artist.clone(), c.thumb.clone()))
                .unwrap_or_default();
            let suka = self
                .current
                .as_ref()
                .map(|c| self.rating.get(&c.id).copied().unwrap_or(0) == 1)
                .unwrap_or(false);
            ja::perbarui_media(
                &judul,
                &artis,
                &sampul,
                suka,
                self.progress.playing,
                self.progress.pos,
                self.progress.dur,
            );
        }
        while let Ok(out) = self.worker.rx.try_recv() {
            self.apply_out(out);
        }
        while let Ok((u, got)) = self.thumb_rx.try_recv() {
            self.thumb_pending.remove(&u);
            if let Some((bytes, tex)) = got {
                let is_cover = self.current.as_ref().map(|c| c.thumb == u).unwrap_or(false);
                if is_cover && self.seed.is_none() {
                    if let Some(img) = crate::net::decode_image(&bytes) {
                        self.set_seed(&img);
                    }
                }
                self.thumb_pakai.borrow_mut().insert(u.clone(), self.bingkai);
                self.thumbs.insert(u, Some(tex));
            } else {
                // Gagal permanen (404/host ditolak): catat sebagai kosong supaya
                // `ensure_thumb` tidak meminta ulang tiap bingkai. Entri ini ikut
                // dibuang `batasi_sampul`, jadi masih bisa dicoba lagi nanti.
                self.thumbs.insert(u, None);
            }
        }

        // Sampul lagu aktif harus tetap diminta walau mode daftar tidak tampak.
        if let Some(t) = self.current.clone() {
            if !t.thumb.is_empty() {
                self.ensure_thumb(ctx, &t.thumb);
            }
        }

        let prog = self.player.poll();
        if let Some(e) = prog.error.clone() {
            if self.last_error.as_deref() != Some(e.as_str()) {
                self.last_error = Some(e.clone());
                self.toast(format!("gagal memutar: {e}"));
            }
        }
        // Selama lagu baru dimuat, jangan biarkan posisi/durasi lagu lama
        // menempel di bar durasi.
        self.progress = if self.loading && !prog.playing {
            Progress {
                volume: prog.volume,
                ..Default::default()
            }
        } else {
            prog
        };
        // Lagu berikutnya dipilih konduktor, bukan di sini: kalau jendela
        // tersembunyi, `update` tidak dipanggil sama sekali.

        // Konduktor memutar lagu baru tanpa lewat UI; ambil alih tampilannya.
        let adopted = {
            let g = self.cond.lock().unwrap();
            if g.seq != self.cond_seq && g.seq > 0 {
                let id = g.seq;
                let t = g.track.clone();
                let s = g.stream.clone();
                Some((id, t, s))
            } else {
                None
            }
        };
        if let Some((seq, Some(t), s)) = adopted {
            self.cond_seq = seq;
            self.adopt(t, s);
        }

        // Uji manual: SWARA_NEXT=12 menekan "lagu berikutnya" sekali setelah
        // 12 detik, untuk menguji jalur lirik pada pergantian lagu.
        if let Some((detik, mulai)) = self.debug_next {
            if mulai.elapsed().as_secs_f64() >= detik && self.progress.playing {
                self.debug_next = None;
                eprintln!("[swara] uji: menekan next");
                self.next_track(1);
            }
        }

        // Uji manual: SWARA_SEEK=120 melompat sekali setelah pemutaran jalan.
        if let Some(v) = self.debug_seek.take() {
            if !self.loading && self.progress.dur > 0.0 && self.progress.pos > 2.0 {
                self.player.seek(v);
                self.progress.pos = v;
            } else {
                self.debug_seek = Some(v);
            }
        }

        // Kendali dari panel sistem (islet, playerctl, waybar) ditangani
        // `bridge.rs`; di sini tinggal memantulkan keadaan ke D-Bus saat UI
        // sendiri yang mengganti lagu. Posisi/status dikabarkan jembatan, yang
        // tetap hidup walau jendela tidak menggambar.

        // Tetap bangun walau jendela disembunyikan di workspace lain. Tanpa
        // detak ini egui hanya menggambar saat ada input, jadi lagu yang habis
        // tidak pernah lanjut ke antrean berikutnya sampai jendelanya dibuka.
        //
        // 200 ms, bukan 80: bilah durasi cukup 5 bingkai per detik, dan tiap
        // bingkai penuh (tesselasi + unggah + tukar buffer) itu biaya CPU/GPU
        // terus-menerus — di Pixel 6 inilah yang membuat HP anget saat memutar
        // musik. Saat jeda tidak ada yang bergerak, jadi 1 detik saja. Animasi
        // egui (lembar pemutar, toast, gulir) meminta bingkainya sendiri, jadi
        // tidak ada yang jadi patah-patah karena ini.
        if std::env::var("SWARA_TICK_DEBUG").is_ok() {
            eprintln!("[tick] pos={:.1} fps_ok", self.progress.pos);
        }
        let tick = if self.loading || self.progress.playing {
            200
        } else {
            1000
        };
        ctx.request_repaint_after(std::time::Duration::from_millis(tick));

        // Semua pintasan huruf diabaikan saat ada kolom teks yang fokus, jadi
        // mengetik "f" di pencarian tidak lagi membuka pemutar penuh.
        let typing =
            self.search_focus || ctx.wants_keyboard_input() || ctx.memory(|m| m.focused().is_some());
        ctx.input(|i| {
            if !typing && i.key_pressed(egui::Key::F) {
                self.expanded = !self.expanded;
            }
            if i.key_pressed(egui::Key::Escape) {
                self.expanded = false;
            }
        });
        if !typing {
            let mut seek_delta = 0.0;
            let mut step = 0;
            ctx.input(|i| {
                if i.key_pressed(egui::Key::Space) {
                    step = 99;
                }
                if i.key_pressed(egui::Key::ArrowRight) {
                    seek_delta = 5.0;
                }
                if i.key_pressed(egui::Key::ArrowLeft) {
                    seek_delta = -5.0;
                }
                if i.key_pressed(egui::Key::N) {
                    step = 1;
                }
                if i.key_pressed(egui::Key::P) {
                    step = -1;
                }
            });
            if step == 99 {
                self.toggle_play();
            } else if step != 0 {
                self.next_track(step);
            }
            if seek_delta != 0.0 {
                let target = (self.progress.pos + seek_delta).max(0.0);
                self.player.seek(target);
            }
        }

        let s = self.scheme;
        let mut style = (*ctx.style()).clone();
        style.visuals = if s.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        style.visuals.panel_fill = s.surface;
        style.visuals.window_fill = s.surface_low;
        style.visuals.extreme_bg_color = s.surface_highest;
        style.visuals.override_text_color = Some(s.on_surface);
        style.visuals.hyperlink_color = s.primary;
        style.visuals.selection.bg_fill = s.primary.gamma_multiply(0.35);
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(14.0, 7.0);
        for w in [
            &mut style.visuals.widgets.inactive,
            &mut style.visuals.widgets.hovered,
            &mut style.visuals.widgets.active,
            &mut style.visuals.widgets.noninteractive,
        ] {
            w.bg_fill = s.surface_highest;
            w.weak_bg_fill = s.surface_highest;
            w.bg_stroke = Stroke::NONE;
            w.fg_stroke = Stroke::new(1.0_f32, s.on_surface);
            w.rounding = Rounding::same(shape::CHIP);
        }
        style.visuals.widgets.hovered.bg_fill = s.surface_highest;
        style.visuals.widgets.active.bg_fill = s.surface_highest;
        ctx.set_style(style);

        let lebar = ctx.screen_rect().width();
        if lebar < 800.0 || cfg!(target_os = "android") {
            // Di layar ponsel tata letaknya mengikuti aplikasi YouTube Music:
            // header, chip suasana, daftar, grid pintasan, mini player, tab bawah.
            // Lembar pemutar digambar DI ATAS feed dan dianimasikan, jadi
            // mini player tetap ada di belakangnya selama geseran berjalan.
            self.mobile(ctx, lebar);
            let t = ctx.animate_bool_with_time(egui::Id::new("np-phone"), self.expanded, 0.22);
            if t > 0.0 {
                self.mobile_player(ctx, t);
            }
        } else {
            self.ui(ctx);
        }
        // Toast digambar di luar cabang tata letak: dulu cuma ada di jalur
        // desktop, jadi di ponsel pesan seperti "tersimpan" tidak pernah tampil.
        self.gambar_toast(ctx);
        self.batasi_sampul();
    }
}

impl App {
    /// Pesan singkat di bawah layar, 4 detik.
    fn gambar_toast(&mut self, ctx: &egui::Context) {
        let Some((msg, at)) = self.toast.clone() else {
            return;
        };
        if at.elapsed() >= Duration::from_secs(4) {
            self.toast = None;
            return;
        }
        // Lebar dibatasi dulu, baru teksnya diminta tidak membungkus: Area tanpa
        // batas lebar membuat egui memilih kolom sempit dan pesan satu baris
        // pecah jadi bertumpuk ke atas.
        let lebar = (ctx.screen_rect().width() * 0.8).clamp(160.0, 460.0);
        egui::Area::new("toast".into())
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -110.0))
            .show(ctx, |ui| {
                ui.set_max_width(lebar);
                egui::Frame::none()
                    .fill(self.scheme.surface_highest)
                    .rounding(Rounding::same(shape::ROW))
                    .inner_margin(egui::Margin::symmetric(16.0, 10.0))
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(ts::body(&msg, self.scheme.on_surface))
                                .wrap_mode(egui::TextWrapMode::Wrap),
                        );
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(350));
    }
}

impl App {
    /// Samakan peta `rating` dengan keadaan yang dibagi ke pengendali luar.
    /// Dua arah: lagu baru kita laporkan keluar, perubahan dari soket kita
    /// ikuti masuk — kalau tidak, ikon hati di jendela bisa berbeda dengan
    /// yang dilihat islet.
    fn sinkron_suka(&mut self) {
        let Some(id) = self.current.as_ref().map(|t| t.id.clone()) else {
            return;
        };
        let masuk = self.logged.is_some();
        let mut g = self.suka.lock().unwrap();
        g.masuk = masuk;
        if g.id == id {
            if g.suka {
                self.rating.insert(id, 1);
            } else {
                self.rating.remove(&id);
            }
            return;
        }
        let suka = self.rating.get(&id).copied().unwrap_or(0) == 1;
        g.id = id;
        g.suka = suka;
        drop(g);
        crate::ctl::write(&self.suka);
    }
}
