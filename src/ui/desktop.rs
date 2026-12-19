//! Layar lebar: navigasi kiri, bilah atas, bilah putar, panel antrean/lirik.

use super::*;

impl App {
    /// Satu baris navigasi: ikon 20 px, label 14 px, pil radius 10 px saat aktif.

    fn side_item(&mut self, ui: &mut Ui, t: Tab, active: bool, narrow: bool) -> Response {
        let s = self.scheme;
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 42.0), Sense::click());
        let pill = if narrow {
            Rect::from_center_size(rect.center(), vec2(w.min(56.0), 42.0))
        } else {
            Rect::from_center_size(rect.center(), vec2(w, 42.0))
        };
        if active {
            ui.painter()
                .rect_filled(pill, Rounding::same(12.0), s.accent_dim);
        } else if resp.hovered() {
            ui.painter().rect_filled(
                pill,
                Rounding::same(12.0),
                s.on_surface.gamma_multiply(0.06),
            );
        }
        if active && !narrow {
            // Penanda kiri tipis: warna saja kurang terbaca di layar gelap.
            ui.painter().rect_filled(
                Rect::from_center_size(pos2(pill.left() + 5.0, pill.center().y), vec2(3.0, 18.0)),
                Rounding::same(1.5),
                s.accent,
            );
        }
        let fg = if active { s.on_surface } else { s.on_surface_variant };
        let ikon_c = if active { s.accent } else { s.on_surface_variant };
        if narrow {
            draw_icon(
                ui.painter(),
                t.icon(),
                Rect::from_center_size(pill.center(), vec2(22.0, 22.0)),
                ikon_c,
            );
        } else {
            draw_icon(
                ui.painter(),
                t.icon(),
                Rect::from_min_size(
                    pos2(pill.left() + 22.0, pill.center().y - 11.0),
                    vec2(22.0, 22.0),
                ),
                ikon_c,
            );
            ui.painter().text(
                pos2(pill.left() + 48.0, pill.center().y),
                Align2::LEFT_CENTER,
                t.label(),
                FontId::proportional(14.5),
                fg,
            );
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        resp
    }


    pub(super) fn side_nav(&mut self, ui: &mut Ui, narrow: bool) {
        let s = self.scheme;

        // Merek: kotak membulat beraksen + wordmark, blok 64 px.
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
        let cx = if narrow { r.center().x } else { r.left() + 18.0 };
        let mark = Rect::from_center_size(pos2(cx, r.center().y), vec2(34.0, 34.0));
        ui.painter()
            .rect_filled(mark, Rounding::same(11.0), s.accent);
        draw_icon(
            ui.painter(),
            Icon::Logo,
            Rect::from_center_size(mark.center(), vec2(18.0, 18.0)),
            s.on_primary,
        );
        if !narrow {
            ui.painter().text(
                pos2(r.left() + 46.0, r.center().y),
                Align2::LEFT_CENTER,
                "swara",
                FontId::proportional(19.0),
                s.on_surface,
            );
        }
        ui.add_space(12.0);

        for t in [Tab::Home, Tab::Cari, Tab::Koleksi] {
            let active = self.tab == t;
            if self.side_item(ui, t, active, narrow).clicked() {
                self.goto(t);
            }
            ui.add_space(4.0);
        }

        if !narrow {
            ui.add_space(26.0);
            ui.label(ts::label("Pustaka", s.on_surface_variant));
            ui.add_space(8.0);
            if self.lib_item(ui, "Lagu disukai").clicked() {
                self.koleksi = None;
                self.view = View::Collection;
                self.tab = Tab::Koleksi;
                self.worker.send(Job::Browse("FEmusic_liked_videos".into()));
            }
            if self.lib_item(ui, "Playlist saya").clicked() {
                if self.logged.is_some() {
                    self.tab = Tab::Koleksi;
                    self.view = View::Feed;
                    self.worker.send(Job::Library);
                } else {
                    self.toast("masuk dulu lewat sesi Chromium");
                }
            }
        }

        // kaki sidebar: tema + akun
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            let mut keluar = false;
            let mut masuk = false;
            if !narrow {
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
                let ind = Rect::from_center_size(rect.center(), vec2(rect.width(), 36.0));
                if resp.hovered() {
                    ui.painter().rect_filled(
                        ind,
                        Rounding::same(shape::ROW),
                        s.on_surface.gamma_multiply(0.06),
                    );
                }
                let nama = self.logged.clone();
                let awal = nama
                    .as_ref()
                    .map(|n| n.chars().next().unwrap_or('?').to_uppercase().to_string())
                    .unwrap_or_else(|| "?".into());
                ui.painter().circle_filled(
                    pos2(ind.left() + 16.0, ind.center().y),
                    15.0,
                    if nama.is_some() {
                        s.surface_highest
                    } else {
                        s.surface_high
                    },
                );
                ui.painter().text(
                    pos2(ind.left() + 16.0, ind.center().y),
                    Align2::CENTER_CENTER,
                    awal,
                    FontId::proportional(12.5),
                    s.on_surface,
                );
                ui.painter().text(
                    pos2(ind.left() + 40.0, ind.center().y),
                    Align2::LEFT_CENTER,
                    match &nama {
                        Some(n) => pas(ui.ctx(), n, ind.width() - 56.0, 13.0),
                        None => "Masuk".to_string(),
                    },
                    FontId::proportional(13.0),
                    s.on_surface,
                );
                if resp.clicked() {
                    if nama.is_some() {
                        keluar = true;
                    } else {
                        masuk = true;
                    }
                }
                ui.add_space(4.0);
            }
            if keluar {
                self.worker.send(Job::Logout);
                self.logged = None;
                self.toast("keluar dari akun");
            }
            if masuk {
                self.toast("membaca sesi YouTube dari Chromium, tanpa kata sandi");
                self.worker.send(Job::Login);
            }
        });
    }


    fn lib_item(&mut self, ui: &mut Ui, label: &str) -> Response {
        let s = self.scheme;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(
                rect,
                Rounding::same(shape::ROW),
                s.on_surface.gamma_multiply(0.06),
            );
        }
        draw_icon(
            ui.painter(),
            Icon::Library,
            Rect::from_min_size(
                pos2(rect.left() + 22.0, rect.center().y - 8.5),
                vec2(17.0, 17.0),
            ),
            s.on_surface_variant,
        );
        ui.painter().text(
            pos2(rect.left() + 46.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            s.on_surface,
        );
        resp
    }

    /// Bilah atas: kolom cari membulat penuh di kiri, ikon di kanan.

    /// Bilah atas 64 px: kolom cari pil 44 px, tiga ikon, lalu avatar 34 px.
    pub(super) fn top_bar(&mut self, ui: &mut Ui) {
        let s = self.scheme;
        let full = ui.max_rect();
        let mut submit = false;

        let sisa = (full.width() - 210.0).max(160.0);
        let field_w = 440.0_f32.min(sisa);
        let pill = Rect::from_min_size(
            pos2(full.left(), full.center().y - 23.0),
            vec2(field_w, 46.0),
        );
        let garis = if self.search_focus {
            s.accent
        } else {
            s.outline_variant
        };
        ui.painter()
            .rect_filled(pill, Rounding::same(14.0), s.surface_high);
        ui.painter().rect_stroke(
            pill,
            Rounding::same(14.0),
            egui::Stroke::new(1.0, garis),
        );
        draw_icon(
            ui.painter(),
            Icon::Search,
            Rect::from_min_size(
                pos2(pill.left() + 18.0, pill.center().y - 8.5),
                vec2(17.0, 17.0),
            ),
            s.on_surface_variant,
        );
        let te_rect = Rect::from_min_max(
            pos2(pill.left() + 50.0, pill.top() + 12.0),
            pos2(pill.right() - 14.0, pill.bottom() - 12.0),
        );
        let te = egui::TextEdit::singleline(&mut self.query)
            .frame(false)
            .margin(vec2(0.0, 0.0));
        let resp = ui.put(te_rect, te);
        self.search_focus = resp.has_focus();
        if self.query.is_empty() && !resp.has_focus() {
            ui.painter().text(
                pos2(te_rect.left(), te_rect.center().y),
                Align2::LEFT_CENTER,
                "Cari lagu, album, artis",
                FontId::proportional(13.0),
                s.on_surface_variant,
            );
        }
        if self.focus_cari {
            resp.request_focus();
            self.focus_cari = false;
        }
        if resp.changed() {
            self.suggest_at = Some(Instant::now());
            self.show_suggest = true;
        }
        let tekan_enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        if tekan_enter && (resp.has_focus() || resp.lost_focus()) {
            submit = true;
        }

        // ---- kanan: satu kapsul berisi tema / antrean / lirik
        let cy = full.center().y;
        let caps = Rect::from_min_max(
            pos2(full.right() - 148.0, cy - 20.0),
            pos2(full.right(), cy + 20.0),
        );
        ui.painter()
            .rect_filled(caps, Rounding::same(20.0), s.surface_high);
        ui.painter().rect_stroke(
            caps,
            Rounding::same(20.0),
            egui::Stroke::new(1.0, s.outline_variant),
        );
        let mut ikon = |id: &str, k: f32, icon: Icon, aktif: bool| -> bool {
            let c = pos2(caps.left() + 28.0 + k * 44.0, cy);
            let r = Rect::from_center_size(c, vec2(19.0, 19.0));
            let hit = ui.interact(r.expand(10.0), egui::Id::new(id), Sense::click());
            if hit.hovered() {
                ui.painter()
                    .circle_filled(c, 17.0, s.on_surface.gamma_multiply(0.10));
            }
            draw_ikon(
                ui.painter(),
                icon,
                r,
                if aktif { s.accent } else { s.on_surface_variant },
                aktif,
            );
            if hit.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            hit.clicked()
        };
        let tema = ikon("tb-tema", 0.0, Icon::Theme, false);
        let antrean = ikon("tb-queue", 1.0, Icon::Queue, self.show_queue && !self.show_lyrics);
        let lirik = ikon("tb-lyrics", 2.0, Icon::Lyrics, self.show_queue && self.show_lyrics);
        if tema {
            self.scheme = theme::scheme(!s.dark, self.seed);
        }
        if antrean {
            self.show_queue = true;
            self.show_lyrics = false;
        }
        if lirik {
            self.show_queue = true;
            self.show_lyrics = true;
        }
        if let Some(at) = self.suggest_at {
            if at.elapsed() > Duration::from_millis(240) && !self.query.is_empty() {
                self.worker.send(Job::Suggest(self.query.clone()));
                self.suggest_at = None;
            }
        }
        if submit && !self.query.is_empty() {
            self.searched = self.query.clone();
            self.show_suggest = false;
            self.results.clear();
            self.last_error = None;
            self.tab = Tab::Cari;
            self.worker.send(Job::Search(self.query.clone()));
        }
    }

    fn bar_icon(&mut self, ui: &mut Ui, icon: Icon, rect: Rect, id: &str) -> bool {
        let s = self.scheme;
        let resp = ui.interact(rect, egui::Id::new(id), Sense::click());
        if resp.hovered() {
            ui.painter()
                .circle_filled(rect.center(), rect.width() * 0.52, s.on_surface.gamma_multiply(0.08));
        }
        draw_icon(ui.painter(), icon, rect.shrink(5.0), s.on_surface_variant);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        resp.clicked()
    }

    /// Pemutar bawah: kontrol rapat di kiri, info lagu tepat di tengah,
    /// ikon sekunder berderet dari kanan — susunan yang sama dengan YT Music.

    /// Bilah pemutar 90 px: info lagu di kiri, transport + durasi di tengah,
    /// ikon sekunder di kanan (kanvas `swara-ui`).
    pub(super) fn play_bar(&mut self, ui: &mut Ui, win_w: f32) {
        let s = self.scheme;
        let track = self.current.clone();
        let dur = self
            .current_info
            .as_ref()
            .map(|i| i.dur)
            .filter(|d| *d > 0.0)
            .or_else(|| track.as_ref().map(|t| t.secs))
            .unwrap_or(0.0);
        let cover = self.cover_of();
        let full = ui.max_rect();
        let mid = full.center().y;
        let pos_now = self.drag_pos.unwrap_or(self.progress.pos);
        // Dok mengapung: kotak membulat dengan garis rambut di atas latar aurora.
        ui.painter()
            .rect_filled(full, Rounding::same(20.0), s.surface_low);
        ui.painter().rect_stroke(
            full,
            Rounding::same(20.0),
            egui::Stroke::new(1.0, s.outline_variant),
        );

        // ---- kiri: sampul 52, judul 14, artis 11.5
        let art = Rect::from_min_size(pos2(full.left() + 16.0, mid - 26.0), vec2(52.0, 52.0));
        ui.painter()
            .rect_filled(art, Rounding::same(10.0), s.surface_high);
        if let Some(t) = cover {
            egui::Image::new((t.id(), t.size_vec2()))
                .fit_to_exact_size(vec2(52.0, 52.0))
                .rounding(Rounding::same(10.0))
                .paint_at(ui, art);
        }
        let tx = art.right() + 14.0;
        // Ruang teks dibatasi supaya judul tidak pernah menembus transport.
        let ruang = (full.width() * 0.26).clamp(110.0, 240.0);
        let (title, artist) = match &track {
            Some(t) => (t.title.clone(), t.artist.clone()),
            None => ("Belum ada lagu".into(), String::new()),
        };
        ui.painter().text(
            pos2(tx, mid - 9.0),
            Align2::LEFT_CENTER,
            pas(ui.ctx(), &title, ruang, 14.0),
            FontId::proportional(14.0),
            s.on_surface,
        );
        ui.painter().text(
            pos2(tx, mid + 10.0),
            Align2::LEFT_CENTER,
            pas(ui.ctx(), &artist, ruang, 11.5),
            FontId::proportional(11.5),
            s.on_surface_variant,
        );

        // ---- tengah: shuffle, prev, putar 44, next, repeat
        let cx = full.center().x;
        let y_atas = full.top() + 30.0;
        let shuffle = Rect::from_center_size(pos2(cx - 116.0, y_atas), vec2(18.0, 18.0));
        let prev = Rect::from_center_size(pos2(cx - 70.0, y_atas), vec2(22.0, 22.0));
        let play = Rect::from_center_size(pos2(cx, y_atas), vec2(44.0, 44.0));
        let nxt = Rect::from_center_size(pos2(cx + 70.0, y_atas), vec2(22.0, 22.0));
        let repeat = Rect::from_center_size(pos2(cx + 116.0, y_atas), vec2(18.0, 18.0));

        let mut tombol = |r: Rect, id: &str, icon: Icon, ukuran: f32, aktif: bool| -> bool {
            let hit = ui.interact(r.expand(8.0), egui::Id::new(id), Sense::click());
            if hit.hovered() {
                ui.painter()
                    .circle_filled(r.center(), r.width() * 0.85, s.on_surface.gamma_multiply(0.08));
            }
            draw_ikon(
                ui.painter(),
                icon,
                Rect::from_center_size(r.center(), vec2(ukuran, ukuran)),
                if aktif { s.on_surface } else { s.on_surface_variant },
                aktif,
            );
            if hit.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            hit.clicked()
        };

        let luas = win_w >= 900.0;
        if luas && tombol(shuffle, "pb-shuf", Icon::Shuffle, 18.0, self.shuffle_on) {
            self.shuffle_queue();
        }
        if tombol(prev, "pb-prev", Icon::Prev, 22.0, false) {
            self.next_track(-1);
        }
        // Tombol putar: lingkaran putih penuh, glyph hitam.
        let ph = ui.interact(play.expand(4.0), egui::Id::new("pb-play"), Sense::click());
        ui.painter().circle_filled(
            play.center(),
            22.0,
            if ph.hovered() { Color32::from_gray(235) } else { Color32::WHITE },
        );
        draw_icon(
            ui.painter(),
            if self.progress.playing {
                Icon::Pause
            } else {
                Icon::Play
            },
            play.shrink(12.0),
            s.on_primary,
        );
        if ph.clicked() {
            self.toggle_play();
        }
        if tombol(nxt, "pb-next", Icon::Next, 22.0, false) {
            self.next_track(1);
        }
        if luas && tombol(repeat, "pb-rep", Icon::Repeat, 18.0, self.ulangi > 0) {
            self.putar_ulang();
        }

        // ---- durasi: track 440 px di tengah bawah, waktu di kedua ujung
        let lebar_track = 440.0_f32.min(full.width() * 0.42);
        let ty = full.top() + 64.0;
        let track_rect = Rect::from_center_size(pos2(cx, ty), vec2(lebar_track, 3.0));
        ui.painter()
            .rect_filled(track_rect, Rounding::same(1.5), s.outline);
        if dur > 0.0 {
            let f = (pos_now / dur).clamp(0.0, 1.0) as f32;
            ui.painter().rect_filled(
                Rect::from_min_max(
                    track_rect.min,
                    pos2(track_rect.left() + track_rect.width() * f, track_rect.bottom()),
                ),
                Rounding::same(1.5),
                s.accent,
            );
        }
        let hit = ui.interact(
            track_rect.expand2(vec2(0.0, 9.0)),
            egui::Id::new("bar-seek"),
            Sense::click(),
        );
        if hit.clicked() && dur > 0.0 {
            if let Some(p) = hit.interact_pointer_pos() {
                let f = ((p.x - track_rect.left()) / track_rect.width().max(1.0)).clamp(0.0, 1.0);
                self.player.seek(f as f64 * dur);
            }
        }
        ui.painter().text(
            pos2(track_rect.left() - 10.0, ty),
            Align2::RIGHT_CENTER,
            fmt_time(pos_now),
            FontId::proportional(10.5),
            s.on_surface_variant,
        );
        ui.painter().text(
            pos2(track_rect.right() + 10.0, ty),
            Align2::LEFT_CENTER,
            fmt_time(dur),
            FontId::proportional(10.5),
            s.on_surface_variant,
        );

        // ---- kanan: ikon 18 berjarak 46 px dari tepi
        let ry = full.top() + 30.0;
        let mut kanan = |id: &str, offset: f32, icon: Icon, aktif: bool, ukuran: f32| -> bool {
            let r = Rect::from_center_size(
                pos2(full.right() - offset, ry),
                vec2(ukuran, ukuran),
            );
            let hit = ui.interact(r.expand(9.0), egui::Id::new(id), Sense::click());
            if hit.hovered() {
                ui.painter()
                    .circle_filled(r.center(), 17.0, s.on_surface.gamma_multiply(0.08));
            }
            draw_ikon(
                ui.painter(),
                icon,
                r,
                if aktif { s.on_surface } else { s.on_surface_variant },
                aktif,
            );
            if hit.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            hit.clicked()
        };
        let nilai = self
            .current
            .as_ref()
            .and_then(|t| self.rating.get(&t.id).copied())
            .unwrap_or(0);
        if win_w >= 760.0 && kanan("pb-up", 164.0, Icon::ChevronUp, false, 18.0) {
            self.expanded = true;
        }
        if kanan("pb-like", 120.0, Icon::Like, nilai == 1, 18.0) {
            self.nilai_lagu(1);
        }
        if kanan("pb-queue", 76.0, Icon::Queue, self.show_queue && !self.show_lyrics, 18.0) {
            self.show_queue = true;
            self.show_lyrics = false;
        }
        let bisu = self.progress.volume <= 0.01;
        if kanan("pb-vol", 32.0, Icon::Volume, bisu, 18.0) {
            let v = self.progress.volume;
            self.player.set_volume(if v > 0.01 { 0.0 } else { 0.8 });
        }
    }

    /// Ulangi tiga keadaan: mati, semua lagu, satu lagu.
    pub(super) fn putar_ulang(&mut self) {
        self.ulangi = (self.ulangi + 1) % 3;
        self.toast(match self.ulangi {
            1 => "ulangi: semua lagu",
            2 => "ulangi: satu lagu",
            _ => "ulangi: mati",
        });
    }

    pub(super) fn shuffle_queue(&mut self) {
        self.shuffle_on = !self.shuffle_on;
        if !self.shuffle_on {
            self.toast("acak mati");
            return;
        }
        let n = self.queue.len();
        if n < 2 {
            self.toast("antrean terlalu pendek untuk diacak");
            return;
        }
        let mut seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E3779B9);
        for i in (1..n).rev() {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let j = (seed >> 33) as usize % (i + 1);
            self.queue.swap(i, j);
        }
        self.toast("acak hidup: antrean diacak");
    }

    /// Panel kanan: antrean atau lirik, dengan tab bergaris bawah.
    pub(super) fn queue_panel(&mut self, ui: &mut Ui) {
        let s = self.scheme;
        let kartu = ui.max_rect();
        ui.painter()
            .rect_filled(kartu, Rounding::same(18.0), s.surface_low);
        ui.painter().rect_stroke(
            kartu,
            Rounding::same(18.0),
            egui::Stroke::new(1.0, s.outline_variant),
        );
        ui.add_space(2.0);
        // Kontrol segmen: dua tab dalam satu wadah membulat, tutup di kanan.
        let (seg, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let kiri = Rect::from_min_size(pos2(seg.left(), seg.top() + 3.0), vec2(196.0, 34.0));
        ui.painter()
            .rect_filled(kiri, Rounding::same(17.0), s.surface_high);
        for (i, (lbl, lyr)) in [("Berikutnya", false), ("Lirik", true)].iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(kiri.left() + i as f32 * 96.0 + 2.0, kiri.top() + 2.0),
                vec2(94.0, 30.0),
            );
            let resp = ui.interact(r, egui::Id::new(("qp-tab", i)), Sense::click());
            let sel = self.show_lyrics == *lyr;
            if sel {
                ui.painter()
                    .rect_filled(r, Rounding::same(15.0), s.accent);
            }
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                *lbl,
                FontId::proportional(13.0),
                if sel { s.surface } else { s.on_surface_variant },
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.show_lyrics = *lyr;
            }
        }
        let tutup = Rect::from_center_size(pos2(seg.right() - 16.0, seg.center().y), vec2(30.0, 30.0));
        let tr = ui.interact(tutup, egui::Id::new("qp-tutup"), Sense::click());
        if tr.hovered() {
            ui.painter()
                .circle_filled(tutup.center(), 15.0, s.on_surface.gamma_multiply(0.08));
        }
        draw_icon(ui.painter(), Icon::More, tutup.shrink(6.0), s.on_surface_variant);
        if tr.clicked() {
            self.show_queue = false;
        }
        ui.add_space(10.0);

        if self.show_lyrics {
            let h = ui.available_height();
            self.lyrics_view(ui, h);
            return;
        }

        ui.label(ts::body_s("Diputar dari", s.on_surface_variant));
        let from = self
            .current
            .as_ref()
            .map(|t| format!("Radio {}", short(&t.title, 22)))
            .unwrap_or_else(|| "Antrean".into());
        ui.label(ts::title_m(from, s.on_surface).size(14.0));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if self.chip(ui, "Semua", true).clicked() {}
            if self.chip(ui, "Berikutnya", false).clicked() {}
        });
        ui.add_space(6.0);
        let queue = self.queue.clone();
        let cur = self.current.clone();
        ScrollArea::vertical()
            .id_salt("qrows")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(t) = cur.as_ref() {
                    self.track_row(ui, t, 0, false);
                }
                for (i, t) in queue.iter().enumerate() {
                    if self.track_row(ui, t, i + 1, false) {
                        let q = queue.clone();
                        self.play_track(t.clone(), Some(q));
                    }
                }
                ui.add_space(16.0);
            });
    }

    // ---- pemutar penuh (klik chevron di bar bawah)

    /// Lembar pemutar penuh yang naik dari bawah. `t` 0..1 dari animasi bawaan
    /// egui, jadi membuka dan menutup sama-sama beranimasi.
    pub(super) fn expanded_sheet(&mut self, ctx: &egui::Context, t: f32) {
        let s = self.scheme;
        let screen = ctx.screen_rect();
        let dy = (1.0 - t) * screen.height();
        egui::Area::new("np-sheet".into())
            .fixed_pos(screen.min)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_clip_rect(screen);
                // latar aurora penuh; tepi atasnya ikut naik bersama animasi
                aurora_rect(
                    ui.painter(),
                    Rect::from_min_max(pos2(screen.left(), screen.top() + dy), screen.max),
                    &s,
                );
                ui.add_space(dy);
                // Isi tetap seukuran layar penuh, hanya digeser turun; tata
                // letaknya tidak dihitung ulang, jadi animasi turun mulus.
                let body = Rect::from_min_size(
                    pos2(screen.left(), screen.top() + dy),
                    vec2(screen.width(), screen.height()),
                );
                let clip = Rect::from_min_max(
                    pos2(screen.left(), screen.top() + dy),
                    screen.max,
                );
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(body.shrink2(vec2(24.0, 12.0)))
                        .layout(Layout::top_down(Align::Min)),
                );
                child.set_clip_rect(clip);
                self.now_playing(&mut child, screen.width());
            });
        // terus minta gambar selama animasi berjalan, termasuk saat menutup
        if t > 0.0 && t < 1.0 {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn now_playing(&mut self, ui: &mut Ui, w: f32) {
        let track = self.current.clone();
        let dur = self
            .current_info
            .as_ref()
            .map(|i| i.dur)
            .filter(|d| *d > 0.0)
            .or_else(|| track.as_ref().map(|t| t.secs))
            .unwrap_or(0.0);
        let cover = self.cover_of();
        let split = w >= 900.0;

        // kepala: turun ke beranda + pemilih panel
        ui.horizontal(|ui| {
            if self.icon_button(ui, Icon::ChevronDown, 36.0, Btn::Ghost).clicked() {
                self.expanded = false;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.chip(ui, "Lirik", self.show_lyrics).clicked() {
                    self.show_lyrics = !self.show_lyrics;
                }
                if self.chip(ui, "Antrean", !self.show_lyrics).clicked() {
                    self.show_lyrics = false;
                }
            });
        });
        ui.add_space(6.0);

        if split {
            let total_w = ui.available_width();
            let total_h = ui.available_height();
            ui.horizontal_top(|ui| {
                let side = (total_h - 210.0).clamp(150.0, total_w * 0.46).min(400.0);
                ui.vertical(|ui| {
                    ui.set_width(side);
                    self.big_art(ui, side, cover.clone());
                    ui.add_space(16.0);
                    self.player_body(ui, &track, dur);
                });
                ui.add_space(28.0);
                ui.vertical(|ui| {
                    ui.set_width((total_w - side - 28.0).max(240.0));
                    self.side_panel_body(ui, total_h - 12.0);
                });
            });
        } else {
            let side = (ui.available_width() * 0.62)
                .min(ui.available_height() * 0.40)
                .clamp(120.0, 320.0);
            ui.vertical_centered(|ui| self.big_art(ui, side, cover.clone()));
            ui.add_space(12.0);
            self.player_body(ui, &track, dur);
            ui.add_space(12.0);
            let rest = ui.available_height();
            if rest > 80.0 {
                self.side_panel_body(ui, rest - 8.0);
            }
        }
    }

    /// Isi panel kanan pada pemutar penuh: antrean atau lirik.
    pub(super) fn side_panel_body(&mut self, ui: &mut Ui, max_h: f32) {
        let s = self.scheme;
        if self.show_lyrics {
            self.lyrics_view(ui, max_h);
            return;
        }
        let queue = self.queue.clone();
        let cur = self.current.clone();
        ScrollArea::vertical()
            .id_salt("np-queue")
            .max_height(max_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(ts::label("BERIKUTNYA", s.on_surface_variant).size(10.5));
                ui.add_space(6.0);
                if let Some(t) = cur.as_ref() {
                    self.track_row(ui, t, 0, false);
                }
                for (i, t) in queue.iter().enumerate() {
                    if self.track_row(ui, t, i + 1, false) {
                        let q = queue.clone();
                        self.play_track(t.clone(), Some(q));
                    }
                }
                ui.add_space(16.0);
            });
    }

    fn big_art(&mut self, ui: &mut Ui, side: f32, cover: Option<TextureHandle>) {
        let s = self.scheme;
        let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
        ui.painter().rect_filled(
            rect.translate(vec2(0.0, 10.0)),
            Rounding::same(18.0),
            Color32::from_black_alpha(90),
        );
        ui.painter()
            .rect_filled(rect, Rounding::same(18.0), s.surface_high);
        if let Some(t) = cover {
            egui::Image::new((t.id(), t.size_vec2()))
                .fit_to_exact_size(vec2(side, side))
                .rounding(Rounding::same(18.0))
                .paint_at(ui, rect);
        }
    }

    fn player_body(&mut self, ui: &mut Ui, track: &Option<Track>, dur: f64) {
        let s = self.scheme;
        let w = ui.available_width();
        let (title, artist) = match track {
            Some(t) => (t.title.clone(), t.artist.clone()),
            None => ("Belum ada lagu".into(), "Pilih dari beranda".into()),
        };
        let chars = (w / 9.0).max(10.0) as usize;
        ui.label(
            RichText::new(short(&title, chars))
                .size(22.0)
                .strong()
                .color(s.on_surface),
        );
        ui.add_space(1.0);
        ui.label(
            RichText::new(short(&artist, chars))
                .size(14.0)
                .color(s.on_surface_variant),
        );
        // Baris aksi di bawah artis, seperti pemutar YouTube Music: suka dan
        // tidak suka berdiri sendiri, tidak lagi menumpang di baris kontrol.
        // Wrapped supaya label simpan yang panjang ("Menyimpan…") tidak
        // mendorong pil lain keluar layar.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let nilai = self
                .current
                .as_ref()
                .and_then(|t| self.rating.get(&t.id).copied())
                .unwrap_or(0);
            if self.chip_ikon(ui, Icon::Like, "Suka", nilai == 1) {
                self.nilai_lagu(1);
            }
            if self.chip_ikon(ui, Icon::Dislike, "Tidak", nilai == -1) {
                self.nilai_lagu(-1);
            }
            let (label_simpan, nyala_simpan) = self.keadaan_simpan();
            if self.chip_ikon(ui, Icon::Unduh, &label_simpan, nyala_simpan) {
                self.unduh_lagu();
            }
        });
        ui.add_space(10.0);
        if let Some(v) = self.seek_bar(ui, dur, w) {
            self.player.seek(v);
        }
        ui.horizontal(|ui| {
            ui.label(ts::label(fmt_time(self.progress.pos), s.on_surface_variant).size(11.5));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(ts::label(fmt_time(dur), s.on_surface_variant).size(11.5));
            });
        });
        ui.add_space(10.0);

        let playing = self.progress.playing;
        let mut act = 0i8;
        // Satu baris dengan geometri mutlak supaya pusat ketiga tombol benar-benar
        // sejajar, tidak bergantung pada cross-align layout egui.
        let (row, _) = ui.allocate_exact_size(vec2(w, 64.0), Sense::hover());
        let rmid = row.center().y;
        // Posisi memakai pecahan lebar baris, bukan selisih piksel tetap: di
        // ponsel sempit shuffle/ulangi bisa terdorong keluar layar sehingga
        // tombolnya "hilang" dan baris terlihat tidak seimbang.
        let fx = |f: f32| row.left() + w * f;
        let play = Rect::from_center_size(pos2(fx(0.5), rmid), vec2(56.0, 56.0));
        // Urutan tombol mengikuti YouTube Music: shuffle, prev, play, next, repeat.
        let shuffle = Rect::from_center_size(pos2(fx(0.08), rmid), vec2(22.0, 22.0));
        let prev = Rect::from_center_size(pos2(fx(0.29), rmid), vec2(26.0, 26.0));
        let next = Rect::from_center_size(pos2(fx(0.71), rmid), vec2(26.0, 26.0));
        let repeat = Rect::from_center_size(pos2(fx(0.92), rmid), vec2(22.0, 22.0));

        let ph = ui.interact(prev.expand(8.0), egui::Id::new("np-prev"), Sense::click());
        if ph.hovered() {
            ui.painter()
                .circle_filled(prev.center(), 19.0, s.on_surface.gamma_multiply(0.08));
        }
        draw_icon(ui.painter(), Icon::Prev, prev, s.on_surface);
        if ph.clicked() {
            act = -1;
        }

        let pr_hit = ui.interact(play, egui::Id::new("np-play"), Sense::click());
        let fill = if pr_hit.hovered() {
            s.on_surface.gamma_multiply(0.88)
        } else {
            s.on_surface
        };
        ui.painter().circle_filled(play.center(), 28.0, fill);
        draw_icon(
            ui.painter(),
            if playing { Icon::Pause } else { Icon::Play },
            play.shrink(16.0),
            s.surface,
        );
        if pr_hit.clicked() {
            act = 2;
        }

        let nh = ui.interact(next.expand(8.0), egui::Id::new("np-next"), Sense::click());
        if nh.hovered() {
            ui.painter()
                .circle_filled(next.center(), 19.0, s.on_surface.gamma_multiply(0.08));
        }
        draw_icon(ui.painter(), Icon::Next, next, s.on_surface);
        if nh.clicked() {
            act = 1;
        }

        for (rect, ikon, id, label, nyala) in [
            (shuffle, Icon::Shuffle, "np-shuffle", "acak", self.shuffle_on),
            (repeat, Icon::Repeat, "np-repeat", "ulangi", self.ulangi > 0),
        ] {
            let h = ui.interact(rect.expand(8.0), egui::Id::new(id), Sense::click());
            if h.hovered() {
                ui.painter()
                    .circle_filled(rect.center(), 17.0, s.on_surface.gamma_multiply(0.08));
            }
            draw_ikon(
                ui.painter(),
                ikon,
                rect,
                // on_surface, bukan on_surface_variant: di layar ponsel yang
                // gelap, ikon acak/ulangi versi redup terbaca seperti "tidak ada".
                if nyala { s.primary } else { s.on_surface },
                nyala,
            );
            if h.clicked() {
                if label == "acak" {
                    self.shuffle_queue();
                } else {
                    self.putar_ulang();
                }
            }
        }
        match act {
            -1 => self.next_track(-1),
            1 => self.next_track(1),
            2 => self.toggle_play(),
            _ => {}
        }
    }

    fn lyrics_view(&mut self, ui: &mut Ui, max_h: f32) {
        let s = self.scheme;
        let Some(l) = self.lyrics.clone() else {
            // Jangan berhenti di "memuat lirik…" selamanya: setelah beberapa
            // detik tanpa jawaban, katakan terus terang dan sediakan tombol
            // coba lagi. Dulu panel bisa menggantung di placeholder dan
            // menutupi tombol di bawahnya.
            let tunggu = self
                .lyrics_diminta
                .map(|t| t.elapsed().as_secs_f32())
                .unwrap_or(9.0);
            if tunggu < 6.0 {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.add_space(6.0);
                    ui.label(ts::body_s("Menyiapkan lirik…", s.on_surface_variant));
                });
                if tunggu > 3.0 {
                    if let Some(cur) = self.current.clone() {
                        self.minta_lirik(cur);
                    }
                }
            } else {
                ui.label(ts::body_s(
                    "Lirik tidak tersedia untuk lagu ini.",
                    s.on_surface_variant,
                ));
                ui.add_space(6.0);
                if self.chip(ui, "Coba lagi", false).clicked() {
                    if let Some(cur) = self.current.clone() {
                        self.lyrics_diminta = None;
                        self.minta_lirik(cur);
                    }
                }
            }
            return;
        };
        if l.synced.is_empty() {
            let txt = if l.text.is_empty() {
                "Tidak ada lirik untuk lagu ini".to_string()
            } else {
                l.text.clone()
            };
            ScrollArea::vertical()
                .id_salt("lyr")
                .max_height(max_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(txt)
                            .size(16.0)
                            .color(s.on_surface_variant),
                    );
                });
            return;
        }
        let pos = self.progress.pos;
        let active = l
            .synced
            .iter()
            .position(|line| line.t > pos)
            .unwrap_or(l.synced.len())
            .saturating_sub(1);
        ScrollArea::vertical()
            .id_salt("lyrsync")
            .max_height(max_h)
            .auto_shrink([false, false])
            .vertical_scroll_offset(((active as f32) * 34.0 - max_h / 2.0).max(0.0))
            .show(ui, |ui| {
                for (i, line) in l.synced.iter().enumerate() {
                    let is_now = i == active;
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(&line.text)
                            .size(if is_now { 20.0 } else { 15.0 })
                            .strong()
                            .color(if is_now { s.on_surface } else { s.on_surface_variant }),
                    );
                    ui.add_space(2.0);
                }
            });
    }

    // ---- beranda

    /// Kerangka muat: blok-blok seukuran isi asli, berdenyut pelan.
    pub(super) fn skeleton(&self, ui: &mut Ui, mobile: bool) {
        let s = self.scheme;
        let t = ui.input(|i| i.time) as f32;
        let denyut = 0.55 + 0.25 * (t * 1.8).sin().abs();
        let blok = s.surface_low.gamma_multiply(denyut);
        let garis = s.surface_high.gamma_multiply(denyut);
        let lebar = ui.available_width();
        let (area, _) = ui.allocate_exact_size(
            vec2(lebar, if mobile { 700.0 } else { 560.0 }),
            Sense::hover(),
        );
        let o = area.min;
        let p = ui.painter().clone();
        let r = |x: f32, y: f32, w: f32, h: f32, c: Color32, rad: f32| {
            p.rect_filled(
                Rect::from_min_size(pos2(o.x + x, o.y + y), vec2(w, h)),
                Rounding::same(rad),
                c,
            );
        };
        if mobile {
            // sapaan, chip, hero, judul, tiga baris, judul, tiga ubin
            r(0.0, 4.0, 168.0, 22.0, garis, 6.0);
            let mut cx = 0.0;
            for w in [104.0, 76.0, 92.0] {
                r(cx, 36.0, w, 30.0, garis, 15.0);
                cx += w + 8.0;
            }
            r(0.0, 78.0, lebar, 132.0, blok, 8.0);
            r(0.0, 230.0, 132.0, 18.0, garis, 6.0);
            for i in 0..3 {
                let y = 260.0 + i as f32 * 54.0;
                r(0.0, y + 5.0, 44.0, 44.0, garis, 6.0);
                r(56.0, y + 10.0, lebar - 120.0, 13.0, garis, 4.0);
                r(56.0, y + 30.0, (lebar - 120.0) * 0.6, 11.0, garis, 4.0);
            }
            r(0.0, 448.0, 148.0, 18.0, garis, 6.0);
            let gap = 8.0;
            let cw = ((lebar - gap * 2.0) / 3.0).floor();
            for i in 0..3 {
                let x = i as f32 * (cw + gap);
                r(x, 480.0, cw, cw, blok, 6.0);
                r(x, 480.0 + cw + 8.0, cw * 0.8, 11.0, garis, 4.0);
            }
        } else {
            // chip, hero, judul seksi, enam kartu
            let mut cx = 0.0;
            for w in [86.0, 74.0, 82.0, 70.0] {
                r(cx, 8.0, w, 32.0, garis, 16.0);
                cx += w + 8.0;
            }
            r(0.0, 56.0, lebar, 200.0, blok, 8.0);
            r(0.0, 288.0, 176.0, 18.0, garis, 6.0);
            let gap = 16.0;
            let cols = 6.0;
            let cw = ((lebar - gap * (cols - 1.0)) / cols).floor();
            for i in 0..6 {
                let x = i as f32 * (cw + gap);
                r(x, 322.0, cw, cw, blok, 6.0);
                r(x, 322.0 + cw + 12.0, cw * 0.8, 13.0, garis, 4.0);
                r(x, 322.0 + cw + 32.0, cw * 0.55, 11.0, garis, 4.0);
            }
        }
    }

    /// Hero editorial: sampul besar, judul rak pertama, tombol Putar/Acak.
    fn hero(&mut self, ui: &mut Ui, row: &Row) {
        let s = self.scheme;
        let w = ui.available_width();
        let h = 224.0;
        let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let thumb = row.items.first().map(|c| c.thumb.clone()).unwrap_or_default();
        let ctx = ui.ctx().clone();
        if !thumb.is_empty() {
            self.ensure_thumb(&ctx, &thumb);
        }
        ui.painter().rect_filled(
            rect,
            Rounding::same(22.0),
            campur(s.surface_high, s.accent, 0.20),
        );
        ui.painter().rect_stroke(
            rect,
            Rounding::same(22.0),
            Stroke::new(1.0, s.outline_variant),
        );
        let side = 164.0;
        let art = Rect::from_min_size(
            pos2(rect.left() + 30.0, rect.center().y - side / 2.0),
            vec2(side, side),
        );
        ui.painter()
            .rect_filled(art, Rounding::same(16.0), s.surface_high);
        if let Some(t) = self.thumb_of(&thumb) {
            egui::Image::new((t.id(), t.size_vec2()))
                .fit_to_exact_size(art.size())
                .rounding(Rounding::same(16.0))
                .paint_at(ui, art);
        }
        let x = art.right() + 30.0;
        // Mozaik sampul berikutnya mengisi sisi kanan panel.
        let mozaik = rect.width() >= 760.0 && row.items.len() > 1;
        if mozaik {
            let u = 96.0;
            let gap = 12.0;
            let total = u * 2.0 + gap;
            let mx = rect.right() - 28.0 - total;
            let my = rect.center().y - total / 2.0;
            for (k, c) in row.items.iter().skip(1).take(4).enumerate() {
                let col = k % 2;
                let rw = k / 2;
                let r = Rect::from_min_size(
                    pos2(mx + col as f32 * (u + gap), my + rw as f32 * (u + gap)),
                    vec2(u, u),
                );
                if !c.thumb.is_empty() {
                    self.ensure_thumb(&ctx, &c.thumb);
                }
                ui.painter()
                    .rect_filled(r, Rounding::same(14.0), s.surface_high);
                if let Some(t) = self.thumb_of(&c.thumb) {
                    egui::Image::new((t.id(), t.size_vec2()))
                        .fit_to_exact_size(r.size())
                        .rounding(Rounding::same(14.0))
                        .paint_at(ui, r);
                }
            }
        }
        let ruang = if mozaik {
            (rect.right() - x - 28.0 - 224.0).max(140.0)
        } else {
            (rect.right() - x - 28.0).max(120.0)
        };
        ui.painter().text(
            pos2(x, rect.top() + 44.0),
            Align2::LEFT_CENTER,
            "MIX PILIHAN",
            FontId::proportional(11.0),
            s.accent,
        );
        ui.painter().text(
            pos2(x, rect.top() + 84.0),
            Align2::LEFT_CENTER,
            pas(ui.ctx(), &row.title, ruang, 32.0),
            FontId::proportional(32.0),
            s.on_surface,
        );
        let sub = format!("{} lagu • dipilih untukmu", row.items.len());
        ui.painter().text(
            pos2(x, rect.top() + 118.0),
            Align2::LEFT_CENTER,
            pas(ui.ctx(), &sub, ruang, 14.0),
            FontId::proportional(14.0),
            s.on_surface_variant,
        );

        let by = rect.bottom() - 56.0;
        let play_r = Rect::from_min_size(pos2(x, by), vec2(140.0, 44.0));
        let pr = ui.interact(play_r, egui::Id::new("hero-play"), Sense::click());
        ui.painter().rect_filled(
            play_r,
            Rounding::same(22.0),
            if pr.hovered() { Color32::from_gray(230) } else { Color32::WHITE },
        );
        draw_icon(
            ui.painter(),
            Icon::Play,
            Rect::from_center_size(pos2(play_r.left() + 26.0, play_r.center().y), vec2(16.0, 16.0)),
            s.on_primary,
        );
        ui.painter().text(
            pos2(play_r.left() + 42.0, play_r.center().y),
            Align2::LEFT_CENTER,
            "Putar",
            FontId::proportional(14.0),
            s.on_primary,
        );

        let shuf_r = Rect::from_min_size(pos2(play_r.right() + 12.0, by), vec2(132.0, 44.0));
        let sr = ui.interact(shuf_r, egui::Id::new("hero-shuf"), Sense::click());
        ui.painter().rect_filled(
            shuf_r,
            Rounding::same(22.0),
            s.on_surface.gamma_multiply(if sr.hovered() { 0.14 } else { 0.07 }),
        );
        ui.painter().rect_stroke(
            shuf_r,
            Rounding::same(22.0),
            Stroke::new(1.0, s.outline_variant),
        );
        draw_icon(
            ui.painter(),
            Icon::Shuffle,
            Rect::from_center_size(pos2(shuf_r.left() + 26.0, shuf_r.center().y), vec2(16.0, 16.0)),
            s.on_surface,
        );
        ui.painter().text(
            pos2(shuf_r.left() + 42.0, shuf_r.center().y),
            Align2::LEFT_CENTER,
            "Acak",
            FontId::proportional(14.0),
            s.on_surface,
        );

        if pr.clicked() || sr.clicked() {
            let q: Vec<Track> = row
                .items
                .iter()
                .filter(|c| c.kind == "song")
                .map(|c| Track {
                    id: c.id.clone(),
                    title: c.title.clone(),
                    artist: c.sub.split('•').next().unwrap_or("").trim().to_string(),
                    album: String::new(),
                    thumb: c.thumb.clone(),
                    dur: String::new(),
                    secs: 0.0,
                })
                .collect();
            if let Some(first) = q.first().cloned() {
                let acak = sr.clicked();
                self.play_track(first, Some(q));
                if acak && !self.shuffle_on {
                    self.shuffle_queue();
                }
            } else if let Some(c) = row.items.first() {
                self.open_card(c);
            }
        }
    }

    pub(super) fn tab_home(&mut self, ui: &mut Ui, compact: bool) {
        let s = self.scheme;
        if self.home.is_empty() && !self.home_err.is_empty() {
            ui.label(ts::body(&self.home_err, s.on_surface_variant));
        }
        if self.home.is_empty() {
            self.skeleton(ui, false);
            return;
        }
        let rows = self.home.clone();
        ScrollArea::vertical()
            .id_salt("home")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(10.0);
                // Hero dari rak pertama yang cukup isi, lalu chip suasana.
                let hero_idx = rows
                    .iter()
                    .position(|r| r.items.len() >= 3)
                    .or_else(|| if rows.is_empty() { None } else { Some(0) });
                if let Some(hi) = hero_idx {
                    let r = rows[hi].clone();
                    self.hero(ui, &r);
                    ui.add_space(22.0);
                }
                // chip suasana, seperti baris mood di YouTube Music
                ScrollArea::horizontal()
                    .id_salt("moods")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            for m in [
                                "Semangat", "Santai", "Fokus", "Sedih", "Tidur", "Jalan",
                                "Kerja", "Nongkrong",
                            ] {
                                if self.chip(ui, m, self.searched == m).clicked() {
                                    self.query = m.to_string();
                                    self.searched = m.to_string();
                                    self.tab = Tab::Cari;
                                    self.results.clear();
                                    self.worker.send(Job::Search(m.to_string()));
                                }
                            }
                        });
                    });

                for (i, row) in rows.iter().enumerate() {
                    if Some(i) == hero_idx {
                        continue;
                    }
                    ui.add_space(if i == 0 { 18.0 } else { 26.0 });
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&row.title)
                                .size(if compact { 22.0 } else { 30.0 })
                                .strong()
                                .color(s.on_surface),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if self.chip(ui, "Putar semua", true).clicked() {
                                let q: Vec<Track> = row
                                    .items
                                    .iter()
                                    .filter(|c| c.kind == "song")
                                    .map(|c| Track {
                                        id: c.id.clone(),
                                        title: c.title.clone(),
                                        artist: c.sub.split('•').next().unwrap_or("").trim().to_string(),
                                        album: String::new(),
                                        thumb: c.thumb.clone(),
                                        dur: String::new(),
                                        secs: 0.0,
                                    })
                                    .collect();
                                match q.first().cloned() {
                                    Some(first) => {
                                        let all = q.clone();
                                        self.play_track(first, Some(all));
                                    }
                                    None => {
                                        if let Some(c) = row.items.first() {
                                            self.open_card(c);
                                        }
                                    }
                                }
                            }
                        });
                    });
                    ui.add_space(12.0);
                    self.card_grid_sized(ui, &row.items, compact, false);
                }
                ui.add_space(28.0);
            });
    }

    // ---- cari

    pub(super) fn tab_cari(&mut self, ui: &mut Ui) {
        let s = self.scheme;

        // Saran ditumpuk ke bawah, satu baris per saran. Dulu digeser ke
        // samping, dan di layar ponsel hampir semua saran jadi tidak terbaca.
        if self.show_suggest && !self.suggest.is_empty() {
            let list: Vec<String> = self.suggest.iter().take(8).cloned().collect();
            let mut dipilih: Option<String> = None;
            ui.add_space(10.0);
            egui::ScrollArea::vertical()
                .id_salt("sug")
                .max_height(260.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for sug in list {
                        let (r, h) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 38.0),
                            Sense::click(),
                        );
                        if h.hovered() {
                            ui.painter().rect_filled(
                                r,
                                Rounding::same(10.0),
                                s.on_surface.gamma_multiply(0.06),
                            );
                        }
                        draw_icon(
                            ui.painter(),
                            Icon::Search,
                            Rect::from_center_size(
                                pos2(r.left() + 22.0, r.center().y),
                                vec2(15.0, 15.0),
                            ),
                            s.on_surface_variant,
                        );
                        ui.painter().text(
                            pos2(r.left() + 42.0, r.center().y),
                            Align2::LEFT_CENTER,
                            pas(ui.ctx(), &sug, r.width() - 56.0, 13.5),
                            FontId::proportional(13.5),
                            s.on_surface,
                        );
                        if h.clicked() {
                            dipilih = Some(sug);
                        }
                    }
                });
            if let Some(sug) = dipilih {
                self.query = sug.clone();
                self.searched = sug.clone();
                self.show_suggest = false;
                self.worker.send(Job::Search(sug));
            }
        }

        ui.add_space(12.0);
        if self.results.is_empty() {
            if let Some(e) = self.last_error.clone() {
                ui.label(ts::body(format!("Error: {e}"), s.on_surface_variant));
            } else if !self.searched.is_empty() && !self.show_suggest {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.add_space(6.0);
                    ui.label(ts::body("Mencari…", s.on_surface_variant));
                });
            } else {
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Cari di YouTube Music")
                        .size(22.0)
                        .strong()
                        .color(s.on_surface),
                );
                ui.label(ts::body_s(
                    "Ketik judul lagu atau nama artis di kolom atas.",
                    s.on_surface_variant,
                ));
            }
            return;
        }
        ui.label(
            RichText::new(format!("Hasil untuk “{}”", short(&self.searched, 34)))
                .size(22.0)
                .strong()
                .color(s.on_surface),
        );
        ui.add_space(8.0);
        let results = self.results.clone();
        ScrollArea::vertical()
            .id_salt("results")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, t) in results.iter().enumerate() {
                    if self.track_row(ui, t, i + 1, false) {
                        let q = results.clone();
                        self.play_track(t.clone(), Some(q));
                    }
                }
                ui.add_space(20.0);
            });
    }

    // ---- koleksi

    pub(super) fn tab_koleksi(&mut self, ui: &mut Ui) {
        let s = self.scheme;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Koleksi")
                    .size(24.0)
                    .strong()
                    .color(s.on_surface),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                match self.logged.clone() {
                    Some(name) => {
                        if self.icon_button(ui, Icon::Theme, 30.0, Btn::Ghost).clicked() {
                            self.worker.send(Job::Logout);
                        }
                        ui.label(ts::body_s(short(&name, 24), s.on_surface_variant));
                    }
                    None => {
                        let label = if cfg!(target_os = "android") {
                            "Masuk lewat Google"
                        } else {
                            "Masuk lewat Chromium"
                        };
                        if self.chip(ui, label, true).clicked() {
                            self.worker.send(Job::Login);
                        }
                    }
                }
            });
        });
        ui.label(ts::body_s(
            if self.logged.is_some() {
                "Sesi dibaca dari profil Chromium di mesin ini, bukan dari kata sandi."
            } else if cfg!(target_os = "android") {
                "Login lewat halaman Google di dalam aplikasi. Swara tidak pernah meminta kata sandimu."
            } else {
                "Swara memakai sesi YouTube yang sudah ada di Chromium. Tanpa kata sandi, tanpa halaman login."
            },
            s.on_surface_variant,
        ));
        ui.add_space(10.0);

        if self.view == View::Feed {
            ui.horizontal_wrapped(|ui| {
                // Pintu masuk ke lagu yang disimpan untuk diputar tanpa jaringan.
                let n_off = crate::offline::meta().len();
                if self.chip(ui, &format!("Tersimpan offline ({n_off})"), false).clicked() {
                    if n_off == 0 {
                        self.toast("belum ada lagu tersimpan; tekan Simpan di pemutar");
                    } else {
                        self.open_card(&Card {
                            kind: "offline".into(),
                            id: "offline".into(),
                            title: "Tersimpan offline".into(),
                            sub: String::new(),
                            thumb: String::new(),
                        });
                    }
                }
                if self.chip(ui, "Playlist saya", false).clicked() {
                    if self.logged.is_some() {
                        self.worker.send(Job::Library);
                    } else {
                        self.toast("masuk dulu lewat sesi Chromium");
                    }
                }
                if self.chip(ui, "Lagu disukai", false).clicked() {
                    self.koleksi = None;
                    self.view = View::Collection;
                    self.worker.send(Job::Browse("FEmusic_liked_videos".into()));
                }
            });
            ui.add_space(8.0);
            if self.lib.is_empty() {
                ui.horizontal(|ui| {
                    if self.logged.is_some() {
                        ui.spinner();
                        ui.add_space(6.0);
                        ui.label(ts::body("Memuat playlist akun…", s.on_surface_variant));
                    } else {
                        ui.label(ts::body(
                            "Masuk lewat sesi Chromium untuk melihat playlist akun.",
                            s.on_surface_variant,
                        ));
                    }
                });
            } else {
                let lib = self.lib.clone();
                ScrollArea::vertical()
                    .id_salt("lib")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.card_grid(ui, &lib, false);
                    });
            }
            return;
        }

        let Some(c) = self.koleksi.clone() else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.add_space(6.0);
                ui.label(ts::body("Memuat koleksi…", s.on_surface_variant));
            });
            return;
        };
        // Sampul di kepala koleksi: tanpa ini halaman album terasa kosong, dan
        // itulah yang dulu terlihat seperti "fotonya tidak muncul".
        if !c.thumb.is_empty() {
            let ctx = ui.ctx().clone();
            self.ensure_thumb(&ctx, &c.thumb);
            let ukuran = 96.0;
            let (r, _) = ui.allocate_exact_size(vec2(ukuran, ukuran), Sense::hover());
            ui.painter()
                .rect_filled(r, Rounding::same(shape::RAD_CARD), s.surface_high);
            if let Some(tex) = self.thumb_of(&c.thumb) {
                egui::Image::new((tex.id(), tex.size_vec2()))
                    .fit_to_exact_size(vec2(ukuran, ukuran))
                    .rounding(Rounding::same(shape::RAD_CARD))
                    .paint_at(ui, r);
            }
            ui.add_space(8.0);
        }
        ui.horizontal(|ui| {
            if self.icon_button(ui, Icon::Prev, 32.0, Btn::Ghost).clicked() {
                self.view = View::Feed;
            }
            ui.add_space(4.0);
            ui.label(ts::title(short(&c.title, 30), s.on_surface));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !c.tracks.is_empty() && self.chip(ui, "Putar semua", true).clicked() {
                    let q = c.tracks.clone();
                    if let Some(first) = q.first().cloned() {
                        self.play_track(first, Some(q));
                    }
                }
            });
        });
        if !c.sub.is_empty() {
            ui.label(ts::body_s(short(&c.sub, 70), s.on_surface_variant));
        }
        ui.add_space(6.0);
        let tracks = c.tracks.clone();
        ScrollArea::vertical()
            .id_salt("coll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, t) in tracks.iter().enumerate() {
                    if self.track_row(ui, t, i + 1, true) {
                        let q = tracks.clone();
                        self.play_track(t.clone(), Some(q));
                    }
                }
                if tracks.is_empty() {
                    ui.label(ts::body("Belum ada lagu.", s.on_surface_variant));
                }
                ui.add_space(20.0);
            });
    }

}
