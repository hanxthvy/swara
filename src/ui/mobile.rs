//! Layar ponsel: header, tab bawah, mini player, pemutar penuh.

use super::*;

impl App {

    /// Header: logo Music di kiri, lonceng dan avatar di kanan.

    fn mobile_header(&mut self, ui: &mut Ui) {
        let s = self.scheme;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
            draw_icon(ui.painter(), Icon::Logo, r, Color32::WHITE);
            ui.label(
                RichText::new("Music")
                    .size(19.0)
                    .strong()
                    .color(s.on_surface),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let logged = self.logged.clone();
                let (av, avr) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                ui.painter()
                    .circle_filled(av.center(), 14.0, s.surface_highest);
                let initial = logged
                    .as_ref()
                    .map(|n| n.chars().next().unwrap_or('?').to_uppercase().to_string())
                    .unwrap_or_else(|| "H".into());
                ui.painter().text(
                    av.center(),
                    Align2::CENTER_CENTER,
                    initial,
                    FontId::proportional(12.5),
                    s.on_surface,
                );
                if avr.clicked() {
                    match logged {
                        Some(_) => {
                            self.worker.send(Job::Logout);
                            self.logged = None;
                            self.toast("keluar dari akun");
                        }
                        None => {
                            self.worker.send(Job::Login);
                        }
                    }
                }
                ui.add_space(10.0);
                // Segarkan beranda. Lonceng notifikasi yang dulu di sini sudah
                // dihapus: isinya cuma badge "1" pajangan tanpa menu.
                if self.icon_button(ui, Icon::Refresh, 26.0, Btn::Ghost).clicked() {
                    self.muat_beranda();
                }
            });
        });
    }

    /// Bilah tab bawah: Beranda, Sampel, Telusuri, Koleksi. Tab "Upgrade" milik
    /// YouTube Music sengaja tidak dipakai -- Swara gratis, tidak ada langganan.

    /// Tiga tab: Beranda, Telusuri, Koleksi. Tab aktif putih penuh dengan
    /// titik 4 px di bawah label.
    fn mobile_nav(&mut self, ui: &mut Ui) {
        let s = self.scheme;
        // Tiga tab: Beranda, Telusuri, Koleksi. "Sampel" dibuang atas permintaan
        // hanzu — isinya belum pernah ada.
        let w = ui.available_width() / 3.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let aktif = s.on_surface;
            let redup = s.on_surface_variant;
            if nav_item(ui, Icon::Home, "Beranda", self.tab == Tab::Home, aktif, redup, w) {
                self.goto(Tab::Home);
            }
            if nav_item(ui, Icon::Search, "Telusuri", self.tab == Tab::Cari, aktif, redup, w) {
                self.goto(Tab::Cari);
            }
            if nav_item(ui, Icon::Library, "Koleksi", self.tab == Tab::Koleksi, aktif, redup, w) {
                self.goto(Tab::Koleksi);
            }
        });
    }

    /// Mini player di atas bilah tab: sampul, judul, cast, putar/jeda.

    /// Mini player 68 px: sampul 48, judul 13.5, artis 11.5, durasi 3 px di dasar.
    fn mobile_mini(&mut self, ui: &mut Ui) {
        let s = self.scheme;
        let ctx = ui.ctx().clone();
        let cur = self.current.clone();
        let Some(t) = cur else { return };
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::click());
        self.ensure_thumb(&ctx, &t.thumb);
        let img = Rect::from_center_size(
            pos2(rect.left() + 31.0, rect.center().y - 3.0),
            vec2(46.0, 46.0),
        );
        ui.painter()
            .rect_filled(img, Rounding::same(6.0), s.surface_high);
        if let Some(tex) = self.thumb_of(&t.thumb) {
            egui::Image::new((tex.id(), tex.size_vec2()))
                .fit_to_exact_size(vec2(46.0, 46.0))
                .rounding(Rounding::same(6.0))
                .paint_at(ui, img);
        }
        ui.painter().text(
            pos2(img.right() + 12.0, rect.center().y - 11.0),
            Align2::LEFT_CENTER,
            short(&t.title, 26),
            FontId::proportional(14.0),
            s.on_surface,
        );
        ui.painter().text(
            pos2(img.right() + 12.0, rect.center().y + 9.0),
            Align2::LEFT_CENTER,
            short(&t.artist, 30),
            FontId::proportional(12.0),
            s.on_surface_variant,
        );
        let pr = Rect::from_center_size(
            pos2(rect.right() - 26.0, rect.center().y - 3.0),
            vec2(22.0, 22.0),
        );
        draw_icon(
            ui.painter(),
            if self.progress.playing {
                Icon::Pause
            } else {
                Icon::Play
            },
            pr,
            s.on_surface,
        );
        let cr = Rect::from_center_size(
            pos2(rect.right() - 68.0, rect.center().y - 3.0),
            vec2(20.0, 20.0),
        );
        draw_icon(ui.painter(), Icon::Cast, cr, s.on_surface_variant);
        // garis durasi tipis di dasar bilah
        let dur = self.progress.dur;
        let frac = if dur > 0.0 {
            (self.progress.pos / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let bar = Rect::from_min_max(
            pos2(rect.left(), rect.bottom() - 2.0),
            pos2(rect.right(), rect.bottom()),
        );
        ui.painter()
            .rect_filled(bar, Rounding::ZERO, s.surface_highest);
        ui.painter().rect_filled(
            Rect::from_min_max(bar.min, pos2(bar.left() + bar.width() * frac, bar.bottom())),
            Rounding::ZERO,
            s.primary,
        );
        if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                if (p.x - pr.center().x).abs() < 24.0 {
                    self.toggle_play();
                } else if (p.x - cr.center().x).abs() < 22.0 {
                    self.toast("cast belum didukung");
                } else {
                    self.expanded = true;
                }
            }
        }
    }

    /// Isi tab Beranda di ponsel: chip suasana, daftar "Pilihan cepat", grid pintasan.
    fn mobile_feed(&mut self, ui: &mut Ui) {
        let s = self.scheme;
        let rows = self.home.clone();
        ScrollArea::vertical()
            .id_salt("mfeed")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ScrollArea::horizontal()
                    .id_salt("mchips")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            for m in [
                                "Mengisi energi",
                                "Senang",
                                "Bersantai",
                                "Sedih",
                                "Perjalanan",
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
                ui.add_space(14.0);

                if rows.is_empty() {
                    self.skeleton(ui, true);
                    return;
                }

                // ---- seksi pertama: daftar baris, seperti "Pilihan cepat"
                let baris = rows[0].items.clone();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&rows[0].title)
                            .size(21.0)
                            .strong()
                            .color(s.on_surface),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.chip(ui, "Putar semua", false).clicked() {
                            let q: Vec<Track> = baris
                                .iter()
                                .filter(|c| c.kind == "song")
                                .map(|c| Track {
                                    id: c.id.clone(),
                                    title: c.title.clone(),
                                    artist: c
                                        .sub
                                        .split('•')
                                        .next()
                                        .unwrap_or("")
                                        .trim()
                                        .to_string(),
                                    album: String::new(),
                                    thumb: c.thumb.clone(),
                                    dur: String::new(),
                                    secs: 0.0,
                                })
                                .collect();
                            if let Some(first) = q.first().cloned() {
                                self.play_track(first, Some(q));
                            } else if let Some(c) = baris.first() {
                                self.open_card(c);
                            }
                        }
                    });
                });
                ui.add_space(6.0);
                for (i, c) in baris.iter().take(6).enumerate() {
                    if self.mobile_row(ui, c, i) {
                        self.open_card(c);
                    }
                }

                // ---- seksi berikutnya: grid 3 kolom dengan judul di atas gambar.
                // Dulu cuma tiga seksi, jadi beranda ponsel jauh lebih pendek
                // daripada desktop tanpa alasan.
                for row in rows.iter().skip(1) {
                    ui.add_space(20.0);
                    ui.horizontal(|ui| {
                        if row.title.to_lowercase().contains("pintasan") {
                            let (av, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                            ui.painter()
                                .circle_filled(av.center(), 11.0, s.surface_highest);
                        }
                        ui.label(
                            RichText::new(&row.title)
                                .size(21.0)
                                .strong()
                                .color(s.on_surface),
                        );
                    });
                    ui.add_space(8.0);
                    let gap = 8.0;
                    let avail = ui.available_width();
                    let cw = ((avail - gap * 2.0) / 3.0).floor();
                    for chunk in row.items.chunks(3) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for c in chunk {
                                self.mobile_tile(ui, c, cw);
                            }
                        });
                        ui.add_space(gap);
                    }
                }
                ui.add_space(48.0);
            });
    }

    /// Baris daftar ponsel: tinggi 54, sampul 44, judul 14 tebal, sub 11,5.
    fn mobile_row(&mut self, ui: &mut Ui, c: &Card, idx: usize) -> bool {
        let s = self.scheme;
        let _ = idx;
        let ctx = ui.ctx().clone();
        let playing = self.current.as_ref().map(|t| t.id == c.id).unwrap_or(false);
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::click());
        let lihat = ui.is_rect_visible(rect);
        if lihat {
            self.ensure_thumb(&ctx, &c.thumb);
        }
        let img = Rect::from_center_size(
            pos2(rect.left() + 26.0, rect.center().y),
            vec2(52.0, 52.0),
        );
        ui.painter()
            .rect_filled(img, Rounding::same(6.0), s.surface_high);
        if let Some(tex) = if lihat {
            self.thumb_of(&c.thumb)
        } else {
            None
        } {
            egui::Image::new((tex.id(), tex.size_vec2()))
                .fit_to_exact_size(vec2(52.0, 52.0))
                .rounding(Rounding::same(6.0))
                .paint_at(ui, img);
        }
        let x = img.right() + 12.0;
        ui.painter().text(
            pos2(x, rect.center().y - 10.0),
            Align2::LEFT_CENTER,
            short(&c.title, 30),
            FontId::proportional(14.5),
            if playing { s.primary } else { s.on_surface },
        );
        ui.painter().text(
            pos2(x, rect.center().y + 10.0),
            Align2::LEFT_CENTER,
            // YouTube Music cuma menampilkan artis + jumlah pemutaran; potongan
            // lirik di segmen ketiga membuat subteks sesak dan kepotong.
            short(
                &c.sub
                    .split('•')
                    .take(2)
                    .map(str::trim)
                    .collect::<Vec<_>>()
                    .join(" · "),
                30,
            ),
            FontId::proportional(12.0),
            s.on_surface_variant,
        );
        draw_icon(
            ui.painter(),
            Icon::More,
            Rect::from_center_size(
                pos2(rect.right() - 16.0, rect.center().y),
                vec2(18.0, 18.0),
            ),
            s.on_surface_variant,
        );
        resp.clicked()
    }

    /// Kartu 3 kolom: sampul radius 6, judul 11,5 tebal di bawahnya.
    fn mobile_tile(&mut self, ui: &mut Ui, c: &Card, w: f32) -> bool {
        let s = self.scheme;
        let ctx = ui.ctx().clone();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, w), Sense::click());
        let lihat = ui.is_rect_visible(rect);
        if lihat {
            self.ensure_thumb(&ctx, &c.thumb);
        }
        ui.painter()
            .rect_filled(rect, Rounding::same(6.0), s.surface_high);
        if let Some(tex) = if lihat {
            self.thumb_of(&c.thumb)
        } else {
            None
        } {
            egui::Image::new((tex.id(), tex.size_vec2()))
                .fit_to_exact_size(vec2(w, w))
                .rounding(Rounding::same(6.0))
                .paint_at(ui, rect);
        }
        // gradasi gelap di kaki kartu supaya judul terbaca
        let kaki = Rect::from_min_max(pos2(rect.left(), rect.bottom() - w * 0.42), rect.max);
        let mut mesh = egui::Mesh::default();
        let atas = s.surface.gamma_multiply(0.0);
        let bawah = Color32::from_black_alpha(190);
        mesh.colored_vertex(kaki.left_top(), atas);
        mesh.colored_vertex(kaki.right_top(), atas);
        mesh.colored_vertex(kaki.left_bottom(), bawah);
        mesh.colored_vertex(kaki.right_bottom(), bawah);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 3, 2);
        ui.painter().add(Shape::mesh(mesh));
        ui.painter().text(
            pos2(rect.center().x, rect.bottom() - 8.0),
            Align2::CENTER_BOTTOM,
            short(&c.title, (w / 7.4).max(8.0) as usize),
            FontId::proportional(11.5),
            Color32::WHITE,
        );
        if resp.clicked() {
            self.open_card(c);
            return true;
        }
        false
    }

    /// Kerangka layar ponsel: header, isi tab, mini player, bilah tab.

    pub(super) fn mobile(&mut self, ctx: &egui::Context, _w: f32) {
        let s = self.scheme;
        let bawah = self.inset_bawah;
        egui::TopBottomPanel::bottom("mnav")
            .resizable(false)
            .exact_height(56.0 + bawah)
            .frame(
                egui::Frame::none()
                    .fill(s.surface_low)
                    .inner_margin(egui::Margin {
                        left: 0.0,
                        right: 0.0,
                        top: 2.0,
                        bottom: 2.0 + bawah,
                    }),
            )
            .show(ctx, |ui| self.mobile_nav(ui));

        if self.current.is_some() {
            egui::TopBottomPanel::bottom("mmini")
                .resizable(false)
                .exact_height(58.0)
                .frame(
                    egui::Frame::none()
                        .fill(s.surface_low)
                        .inner_margin(egui::Margin::symmetric(12.0, 0.0)),
                )
                .show(ctx, |ui| self.mobile_mini(ui));
        }

        let atas = self.inset_atas;
        egui::TopBottomPanel::top("mhead")
            .resizable(false)
            .exact_height(54.0 + atas)
            .frame(
                egui::Frame::none()
                    .fill(s.surface)
                    .inner_margin(egui::Margin {
                        left: 14.0,
                        right: 14.0,
                        top: 10.0 + atas,
                        bottom: 10.0,
                    }),
            )
            .show(ctx, |ui| self.mobile_header(ui));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(s.surface)
                    .inner_margin(egui::Margin::symmetric(14.0, 0.0)),
            )
            .show(ctx, |ui| match self.tab {
                Tab::Home => self.mobile_feed(ui),
                Tab::Cari => {
                    self.mobile_search(ui);
                }
                Tab::Koleksi => self.tab_koleksi(ui),
            });
    }

    /// Kolom cari di ponsel, di atas hasil pencarian.
    fn mobile_search(&mut self, ui: &mut Ui) {
        let s = self.scheme;
        let mut submit = false;
        ui.add_space(6.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, Rounding::same(21.0), s.surface_high);
        draw_icon(
            ui.painter(),
            Icon::Search,
            Rect::from_center_size(pos2(rect.left() + 22.0, rect.center().y), vec2(18.0, 18.0)),
            s.on_surface_variant,
        );
        let te_rect = Rect::from_min_max(
            pos2(rect.left() + 40.0, rect.top() + 11.0),
            pos2(rect.right() - 14.0, rect.bottom() - 11.0),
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
            self.cari_at = Some(Instant::now());
        }
        // Saran pencarian: jalur desktop memintanya di `fn ui()`, yang di ponsel
        // tidak pernah dipanggil — jadi di Android daftar saran tidak pernah
        // muncul. Permintaannya dibuat di sini, dengan jeda 240 ms seperti desktop.
        if let Some(at) = self.suggest_at {
            if at.elapsed() > Duration::from_millis(240) && !self.query.is_empty() {
                self.worker.send(Job::Suggest(self.query.clone()));
                self.suggest_at = None;
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(120));
            }
        }
        let tekan_enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        if tekan_enter && (resp.has_focus() || resp.lost_focus()) {
            submit = true;
        }
        // Cari sendiri setelah berhenti mengetik: papan ketik Android tidak
        // mengirim Enter ke egui, dulu kolom ini diam saja setelah diketik.
        // Saran dibiarkan tampil lebih dulu — dulu pencarian langsung jalan
        // setelah 800 ms sehingga daftar saran cuma berkelebat.
        if let Some(at) = self.cari_at {
            // Selama daftar saran masih ditampilkan, tahan pencarian otomatis
            // lebih lama: dengan 900 ms, jawaban saran dari jaringan sering
            // datang setelah pencarian sudah jalan, jadi daftarnya cuma
            // berkelebat (atau tidak sempat terlihat sama sekali).
            let tunggu = if self.show_suggest {
                Duration::from_millis(3200)
            } else {
                Duration::from_millis(900)
            };
            if at.elapsed() > tunggu {
                self.cari_at = None;
                let q = self.query.trim().to_string();
                if !q.is_empty() && q != self.searched {
                    submit = true;
                }
            }
        }
        if submit && !self.query.is_empty() {
            self.searched = self.query.clone();
            self.show_suggest = false;
            self.results.clear();
            self.last_error = None;
            self.worker.send(Job::Search(self.query.clone()));
        }
        ui.add_space(8.0);
        self.tab_cari(ui);
    }

    /// Pemutar penuh di ponsel: sampul besar, aksi, bilah durasi, kontrol.

    /// Pemutar penuh ponsel: sampul selebar layar dengan gradasi pudar di tepi,
    /// judul 24, chip kapital, durasi, lalu transport dengan tombol putar 60 px.

    /// Pemutar penuh ponsel.
    ///
    /// Tata letaknya dibagi menjadi pita tetap yang dihitung dari bawah, bukan
    /// ditumpuk dari atas: baris atas 44, blok teks 58, chip 40, dan blok
    /// bawah (durasi + transport) 116. Sisa tinggi menjadi satu pita tengah
    /// yang isinya — sampul atau panel lirik/antrean — tidak pernah bisa
    /// menabrak tombol, karena pita itu dipotong di batasnya sendiri.

    /// Pemutar penuh ponsel, mengikuti koordinat kanvas `M · Pemutar penuh`
    /// (390x844). Angka bawah dihitung dari dasar layar supaya tetap masuk di
    /// layar yang lebih pendek, sedang sampul menyesuaikan sisa ruang.
    /// Lembar pemutar penuh ponsel. `t` 0..1 dari animasi bawaan egui: isinya
    /// digeser naik dari bawah sementara latarnya memudar masuk, jadi membuka
    /// dan menutup pemutar sama-sama beranimasi (dulu langsung melompat).
    pub(super) fn mobile_player(&mut self, ctx: &egui::Context, t: f32) {
        let s = self.scheme;
        let screen = ctx.screen_rect();
        let dy = (1.0 - t) * screen.height();
        egui::Area::new("np-phone".into())
            .fixed_pos(screen.min)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_clip_rect(screen);
                // Latar ikut memudar: `surface` dikalikan `t`, jadi feed di
                // belakangnya masih tembus selama animasi berjalan.
                ui.painter().rect_filled(
                    Rect::from_min_max(pos2(screen.left(), screen.top() + dy), screen.max),
                    Rounding::ZERO,
                    s.surface.gamma_multiply(t),
                );
                // Menelan ketukan supaya feed di belakang tidak ikut tertekan.
                ui.interact(screen, egui::Id::new("np-phone-blok"), Sense::click());
                let body = Rect::from_min_max(
                    pos2(screen.left() + 18.0, screen.top() + dy + 12.0 + self.inset_atas),
                    pos2(screen.right() - 18.0, screen.bottom()),
                );
                let clip =
                    Rect::from_min_max(pos2(screen.left(), screen.top() + dy), screen.max);
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(body)
                        .layout(Layout::top_down(Align::Min)),
                );
                child.set_clip_rect(clip);
                self.mobile_body(&mut child);
            });
        // terus minta gambar selama animasi berjalan, termasuk saat menutup
        if t > 0.0 && t < 1.0 {
            ctx.request_repaint();
        }
    }

    /// Isi pemutar penuh ponsel, dipisah dari pembungkusnya karena `CentralPanel`
    /// tidak bisa bersarang di dalam `Area` yang dianimasikan.
    fn mobile_body(&mut self, ui: &mut Ui) {
        let s = self.scheme;
        let cur = self.current.clone();
        let dur = self.progress.dur;
        let mut tutup = false;
        let mut seek_ke: Option<f64> = None;
        let bawah = self.inset_bawah;
                // ---- baris atas
                ui.horizontal(|ui| {
                    let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
                    draw_icon(ui.painter(), Icon::ChevronDown, r, s.on_surface);
                    if resp.clicked() {
                        tutup = true;
                    }
                });
                ui.add_space(10.0);

                // ---- sampul besar
                // Saat panel lirik/antrean dibuka, sampul besar dilepas supaya
                // ruangnya dipakai isi panel; di ponsel tidak ada panel samping.
                let w = ui.available_width();
                if !(self.show_lyrics || self.show_queue) {
                    let img = Rect::from_center_size(
                        pos2(ui.max_rect().center().x, ui.cursor().top() + w / 2.0),
                        vec2(w, w),
                    );
                    ui.painter()
                        .rect_filled(img, Rounding::same(10.0), s.surface_high);
                    if let Some(t) = &cur {
                        let ctx2 = ui.ctx().clone();
                        self.ensure_thumb(&ctx2, &t.thumb);
                        if let Some(tex) = self.thumb_of(&t.thumb) {
                            egui::Image::new((tex.id(), tex.size_vec2()))
                                .fit_to_exact_size(vec2(w, w))
                                .rounding(Rounding::same(10.0))
                                .paint_at(ui, img);
                        }
                    }
                    ui.advance_cursor_after_rect(img);
                    ui.add_space(16.0);
                }

                // ---- judul + artis
                let judul = cur.as_ref().map(|t| t.title.clone()).unwrap_or_default();
                let artis = cur.as_ref().map(|t| t.artist.clone()).unwrap_or_default();
                ui.label(RichText::new(short(&judul, 30)).size(22.0).strong().color(s.on_surface));
                ui.label(RichText::new(short(&artis, 36)).size(13.0).color(s.on_surface_variant));
                ui.add_space(12.0);

                // ---- pil aksi
                // Bisa digeser ke samping: label "Menyimpan"/"Tersimpan" membuat
                // baris lebih lebar dari layar ponsel, dan dulu pil terakhir
                // sekadar terpotong tanpa cara menjangkaunya.
                egui::ScrollArea::horizontal()
                    .id_salt("pil-aksi-pon")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .drag_to_scroll(true)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (label_simpan, nyala_simpan) = self.keadaan_simpan();
                    let label_simpan = label_simpan.as_str();
                    let aksi: [(Icon, &str); 5] = [
                        (Icon::Like, "Suka"),
                        (Icon::Dislike, "Tidak"),
                        (Icon::Unduh, label_simpan),
                        (Icon::Lyrics, "Lirik"),
                        (Icon::Queue, "Antrean"),
                    ];
                    let nilai = self
                        .current
                        .as_ref()
                        .and_then(|t| self.rating.get(&t.id).copied())
                        .unwrap_or(0);
                    for (ikon, label) in aksi {
                        let nyala = match ikon {
                            Icon::Like => nilai == 1,
                            Icon::Dislike => nilai == -1,
                            Icon::Unduh => nyala_simpan,
                            Icon::Lyrics => self.show_lyrics && !self.show_queue,
                            Icon::Queue => self.show_queue && !self.show_lyrics,
                            _ => false,
                        };
                        if self.chip_ikon(ui, ikon, label, nyala) {
                            match ikon {
                                Icon::Like => self.nilai_lagu(1),
                                Icon::Dislike => self.nilai_lagu(-1),
                                Icon::Unduh => self.unduh_lagu(),
                                Icon::Lyrics => {
                                    let buka = !(self.show_lyrics && !self.show_queue);
                                    self.show_lyrics = buka;
                                    self.show_queue = false;
                                }
                                Icon::Queue => {
                                    let buka = !(self.show_queue && !self.show_lyrics);
                                    self.show_queue = buka;
                                    self.show_lyrics = false;
                                }
                                _ => self.toast("belum didukung"),
                            }
                        }
                    }
                        });
                    });
                // ---- kemajuan unduhan: unduhan lagu berjalan beberapa detik,
                // tanpa bilah ini tombol simpan terlihat diam.
                if let Some(p) = self
                    .current
                    .as_ref()
                    .and_then(|t| crate::offline::progres(&t.id))
                {
                    ui.add_space(6.0);
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 3.0), Sense::hover());
                    ui.painter()
                        .rect_filled(r, Rounding::same(2.0), s.on_surface.gamma_multiply(0.12));
                    let mut isi = r;
                    isi.set_width(r.width() * p.clamp(0.0, 1.0));
                    ui.painter().rect_filled(isi, Rounding::same(2.0), s.primary);
                }
                ui.add_space(10.0);

                // ---- panel lirik / antrean
                if self.show_lyrics || self.show_queue {
                    let h = (ui.available_height() - 156.0).clamp(110.0, 420.0);
                    self.side_panel_body(ui, h);
                    ui.add_space(6.0);
                }

                ui.add_space(4.0);

                // ---- bilah durasi
                if let Some(v) = self.seek_bar(ui, dur, ui.available_width()) {
                    seek_ke = Some(v);
                }
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(fmt_time(self.progress.pos))
                            .size(11.5)
                            .color(s.on_surface_variant),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(fmt_time(dur))
                                .size(11.5)
                                .color(s.on_surface_variant),
                        );
                    });
                });
                ui.add_space(8.0);

                // ---- kontrol
                let w = ui.available_width();
                let (rect, _) = ui.allocate_exact_size(vec2(w, 66.0), Sense::hover());
                let cy = rect.center().y;
                let xs = [
                    rect.left() + 24.0,
                    rect.left() + w * 0.30,
                    rect.center().x,
                    rect.left() + w * 0.70,
                    rect.right() - 24.0,
                ];
                for (i, ikon) in [Icon::Shuffle, Icon::Prev, Icon::Play, Icon::Next, Icon::Repeat]
                    .into_iter()
                    .enumerate()
                {
                    if i == 2 {
                        let besar = Rect::from_center_size(pos2(xs[2], cy), vec2(62.0, 62.0));
                        ui.painter().circle_filled(besar.center(), 31.0, s.on_surface);
                        draw_icon(
                            ui.painter(),
                            if self.progress.playing {
                                Icon::Pause
                            } else {
                                Icon::Play
                            },
                            Rect::from_center_size(besar.center(), vec2(28.0, 28.0)),
                            s.surface,
                        );
                        let r = ui.interact(besar, egui::Id::new("mplay"), Sense::click());
                        if r.clicked() {
                            self.toggle_play();
                        }
                    } else {
                        let r = ui.interact(
                            Rect::from_center_size(pos2(xs[i], cy), vec2(40.0, 40.0)),
                            egui::Id::new(("mctl", i)),
                            Sense::click(),
                        );
                        let nyala = (i == 0 && self.shuffle_on) || (i == 4 && self.ulangi > 0);
                        // Acak/ulangi memakai on_surface: versi redup
                        // (on_surface_variant) di layar gelap terbaca seperti
                        // tombolnya tidak ada, dan baris kontrol jadi terlihat
                        // miring karena dua ikon ujungnya hilang.
                        let warna = if nyala { s.primary } else { s.on_surface };
                        draw_ikon(
                            ui.painter(),
                            ikon,
                            Rect::from_center_size(pos2(xs[i], cy), vec2(22.0, 22.0)),
                            warna,
                            nyala,
                        );
                        if r.clicked() {
                            match i {
                                0 => self.shuffle_queue(),
                                1 => self.next_track(-1),
                                3 => self.next_track(1),
                                _ => self.putar_ulang(),
                            }
                        }
                    }
                }
                ui.add_space(10.0);

                // ---- handle + Mix
                let (h, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
                ui.painter().rect_filled(
                    Rect::from_center_size(h.center(), vec2(34.0, 3.0)),
                    Rounding::same(2.0),
                    s.on_surface_variant.gamma_multiply(0.5),
                );
                ui.add_space(6.0);
                if self.chip(ui, &format!("Mix {}", short(&judul, 18)), false).clicked() {
                    if let Some(t) = self.current.clone() {
                        self.worker.send(Job::Radio(t.id));
                    }
                }
        ui.add_space(12.0 + bawah);
        if let Some(v) = seek_ke {
            self.player.seek(v);
        }
        if tutup {
            self.expanded = false;
        }
    }

}
