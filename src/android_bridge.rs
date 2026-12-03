//! Jembatan JNI ke sisi Java: layanan pemutaran latar dan halaman login WebView.
//!
//! Di Android tidak ada D-Bus dan tidak ada profil Chromium, jadi dua hal yang
//! di desktop ditangani MPRIS dan `swara --login` di sini ditangani Activity
//! Java: `PlaybackService` menjaga proses tetap hidup saat layar mati, `Login` membuka
//! WebView untuk login lalu menulis cookie ke berkas.
//!
//! Kelas Java dicari lewat `ClassLoader` milik aplikasi, bukan `FindClass`:
//! dari thread native, `FindClass` hanya tahu classpath sistem dan berakhir
//! dengan `ClassNotFoundException`.

use crate::player::{Progress, Remote};
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

/// Aksi tombol dari notifikasi/layar kunci, ditampung dulu lalu dijalankan UI.
static AKSI: Mutex<Vec<i32>> = Mutex::new(Vec::new());

pub const AKSI_TOGGLE: i32 = 0;
pub const AKSI_NEXT: i32 = 1;
pub const AKSI_PREV: i32 = 2;
pub const AKSI_PAUSE: i32 = 3;
pub const AKSI_PLAY: i32 = 4;
pub const AKSI_SUKA: i32 = 5;
/// Tombol back dari Activity (`Ui.onBackPressed`).
pub const AKSI_BACK: i32 = 6;

/// Pegangan pemutar untuk tombol dari kartu bawaan Android. Dipakai saat
/// jendela sedang tidak menggambar (aplikasi di latar, layar mati): egui tidak
/// memanggil `update`, jadi aksi yang hanya ditumpuk di antrean tidak akan
/// pernah dijalankan sampai aplikasi dibuka lagi.
static REMOTE: OnceLock<Remote> = OnceLock::new();
static SNAP: OnceLock<Arc<Mutex<Progress>>> = OnceLock::new();
/// Konduktor memegang antrean di luar UI, jadi tombol berikutnya/sebelumnya
/// tetap bekerja saat jendela tidak menggambar.
static COND: OnceLock<crate::conductor::Ctl> = OnceLock::new();
/// Keadaan konduktor (antrean + lagu aktif), dibaca untuk menyegarkan kartu
/// sistem setelah tombol berikutnya/sebelumnya ditekan dari sana.
static COND_STATE: OnceLock<Mutex<std::sync::Arc<std::sync::Mutex<crate::conductor::Cond>>>> =
    OnceLock::new();
/// Judul/artis/sampul terakhir yang dikirim ke kartu sistem; dipakai untuk
/// menyegarkan kartu setelah tombol di sana ditekan saat jendela diam.
static LAST_MAIN: AtomicBool = AtomicBool::new(false);
/// Kanal kerja UI + keadaan suka bersama, dipakai tombol suka di kartu sistem
/// saat jendela tidak menggambar.
static PINTU: OnceLock<crate::worker::Pintu> = OnceLock::new();
static SUKA: OnceLock<Arc<Mutex<crate::ctl::Keadaan>>> = OnceLock::new();
static INFO: Mutex<(String, String, String, bool)> =
    Mutex::new((String::new(), String::new(), String::new(), false));

/// Detak terakhir `App::update`, dalam mikrodetik sejak proses mulai.
static DETAK: AtomicU64 = AtomicU64::new(0);
static AWAL: OnceLock<Instant> = OnceLock::new();

/// Target seek yang sedang dalam perjalanan: (posisi detik, waktu dikirim).
/// Kartu Android sudah menggeser bilahnya sendiri saat jari dilepas, lalu pos
/// lama yang masih di antrean (dari UI yang belum sempat poll) sempat dikirim
/// balik. Selama seek belum mendarat, laporkan target, bukan pos lama.
static SEEK: Mutex<Option<(f64, Instant)>> = Mutex::new(None);

/// Pos yang boleh dilaporkan ke kartu: target seek kalau masih baru dan pos
/// yang diminta jelas berbeda (selisih lebih dari 0,8 detik).
fn pos_terkini(pos: f64) -> f64 {
    if let Ok(g) = SEEK.lock() {
        if let Some((target, kirim)) = *g {
            if kirim.elapsed() < std::time::Duration::from_millis(2500) && (pos - target).abs() > 0.8
            {
                return target;
            }
        }
    }
    pos
}

fn sekarang_us() -> u64 {
    AWAL.get_or_init(Instant::now).elapsed().as_micros() as u64
}

/// Dipanggil UI setiap giliran gambar: tanda jendela masih hidup.
pub fn detak() {
    DETAK.store(sekarang_us(), Ordering::Relaxed);
}

pub fn pasang_kendali(
    remote: Remote,
    snap: Arc<Mutex<Progress>>,
    cond: crate::conductor::Ctl,
    cond_state: Arc<Mutex<crate::conductor::Cond>>,
    pintu: crate::worker::Pintu,
    suka: Arc<Mutex<crate::ctl::Keadaan>>,
) {
    let _ = REMOTE.set(remote);
    let _ = SNAP.set(snap);
    let _ = COND.set(cond);
    let _ = COND_STATE.set(Mutex::new(cond_state));
    let _ = PINTU.set(pintu);
    let _ = SUKA.set(suka);
    // Kartu sistem ikut berganti saat konduktor memutar lagu berikutnya
    // sendiri (lagu habis di latar). Tanpa ini notifikasi tetap menunjuk lagu
    // lama dan tidak ada tombol yang bisa dipakai melanjutkan.
    std::thread::spawn(|| {
        let mut seq_akhir = 0u64;
        let mut dur_terakhir = 0.0f64;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(700));
            let seq = match COND_STATE.get().and_then(|m| m.lock().ok()) {
                Some(g) => match g.lock() {
                    Ok(c) => c.seq,
                    Err(_) => continue,
                },
                None => continue,
            };
            if seq != seq_akhir {
                seq_akhir = seq;
                dur_terakhir = 0.0;
                segarkan_kartu(Some(true));
            } else if durasi_siap() && dur_terakhir <= 0.0 {
                // Durasi lagu baru baru saja terbaca: kirim ulang supaya bilah
                // durasi di kartu langsung muncul tanpa perlu pause.
                dur_terakhir = snap_dur();
                segarkan_kartu(None);
            } else if main_sekarang() != last_main() {
                // main/pause berubah tanpa lewat UI (mis. lagu habis).
                segarkan_kartu(None);
            } else if main_sekarang() {
                // Kirim posisi terbaru: tanpa ini bilah durasi di kartu diam di
                // angka terakhir yang dikirim UI sebelum jendela tidur.
                segarkan_kartu(None);
            }
        }
    });
}

/// Keadaan main yang terakhir dikirim ke kartu, untuk mendeteksi perubahan
/// yang terjadi tanpa lewat UI.
fn last_main() -> bool {
    LAST_MAIN.load(Ordering::Relaxed)
}

/// Jendela dianggap hidup kalau ada detak dalam 1,2 detik terakhir.
fn ui_hidup() -> bool {
    let d = DETAK.load(Ordering::Relaxed);
    d != 0 && sekarang_us().saturating_sub(d) < 1_200_000
}

fn main_sekarang() -> bool {
    SNAP.get()
        .and_then(|s| s.lock().ok().map(|g| g.playing))
        .unwrap_or(false)
}

fn jalankan_langsung(aksi: i32) -> bool {
    let (Some(r), Some(_)) = (REMOTE.get(), SNAP.get()) else {
        return false;
    };
    eprintln!("[swara] kendali langsung aksi={aksi} main={}", main_sekarang());
    match aksi {
        AKSI_NEXT | AKSI_PREV => {
            let Some(c) = COND.get() else { return false };
            let lama = lagu_sekarang().map(|t| t.id);
            // Saat window diam, konduktor tidur pada receiver 120ms. Beri jeda
            // sedikit supaya Step masuk ke antrean setelah receiver bangun,
            // bukan bersamaan dengan timeout yang baru saja lewat.
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(30));
                c.step(if aksi == AKSI_NEXT { 1 } else { -1 });
                for _ in 0..60 {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    let id_baru = lagu_sekarang().map(|t| t.id);
                    if id_baru.is_some() && id_baru != lama {
                        break;
                    }
                }
                // Kartu baru harus membawa durasi lagu BARU. Posisi yang masih
                // besar berarti snap belum berpindah, dan durasi lama akan
                // dikirim sebagai durasi lagu baru (bilah durasi jadi kacau).
                for _ in 0..48 {
                    if posisi_baru_siap() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
                segarkan_kartu(None);
            });
        }
        AKSI_SUKA => {
            let Some(t) = lagu_sekarang() else { return false };
            let baru = !suka_sekarang();
            if let (Some(p), Some(sk)) = (PINTU.get(), SUKA.get()) {
                {
                    let Ok(mut g) = sk.lock() else { return false };
                    g.id = t.id.clone();
                    g.suka = baru;
                    crate::ctl::write(sk);
                }
                p.send(crate::worker::Job::Rate(t.id.clone(), baru));
            }
            if let Ok(mut i) = INFO.lock() {
                i.3 = baru;
            }
            segarkan_kartu(Some(true));
        }
        AKSI_PAUSE => {
            r.pause();
            segarkan_kartu(Some(false));
        }
        AKSI_PLAY | AKSI_TOGGLE => {
            if main_sekarang() {
                r.pause();
                segarkan_kartu(Some(false));
            } else {
                r.resume();
                segarkan_kartu(Some(true));
            }
        }
        _ => return false,
    }
    true
}

/// Pemutar sudah pindah ke lagu baru dan durasinya diketahui: posisi kecil,
/// durasi masuk akal. Tanpa syarat posisi, durasi lagu lama ikut terkirim.
fn posisi_baru_siap() -> bool {
    SNAP.get()
        .and_then(|s| {
            s.lock()
                .ok()
                .map(|g| g.dur > 1.0 && g.pos < 5.0)
        })
        .unwrap_or(false)
}

/// Durasi yang sedang dipegang pemutar.
fn snap_dur() -> f64 {
    SNAP.get()
        .and_then(|s| s.lock().ok().map(|g| g.dur))
        .unwrap_or(0.0)
}

/// Durasi lagu aktif sudah diketahui.
fn durasi_siap() -> bool {
    SNAP.get()
        .and_then(|s| s.lock().ok().map(|g| g.dur > 1.0))
        .unwrap_or(false)
}

/// Keadaan suka terakhir yang dikirim ke kartu.
fn suka_sekarang() -> bool {
    INFO.lock().map(|i| i.3).unwrap_or(false)
}

/// Lagu yang sedang dipegang konduktor, kalau ada.
fn lagu_sekarang() -> Option<crate::api::Track> {
    let g = COND_STATE.get()?.lock().ok()?;
    let c = g.lock().ok()?;
    c.track.clone()
}

/// Kirim ulang keadaan terakhir ke kartu pemutar Android. Tanpa ini ikon di
/// kartu tetap menunjukkan keadaan lama, dan tombol main tidak bisa melanjutkan.
fn segarkan_kartu(main: Option<bool>) {
    // Kalau konduktor sudah memegang lagu lain (habis atau lompat), kartu
    // memakai lagu itu, bukan judul lama yang tersimpan.
    let hidup = lagu_sekarang();
    let (judul, artis, sampul, suka) = match (hidup, INFO.lock()) {
        (Some(t), Ok(i)) => (t.title.clone(), t.artist.clone(), t.thumb.clone(), i.3),
        (None, Ok(i)) => i.clone(),
        _ => return,
    };
    let (pos, dur, jalan) = match SNAP.get() {
        Some(s) => {
            let g = s.lock().unwrap();
            (g.pos, g.dur, g.playing)
        }
        None => (0.0, 0.0, false),
    };
    perbarui_media(
        &judul,
        &artis,
        &sampul,
        suka,
        main.unwrap_or(jalan),
        pos,
        dur,
    );
    LAST_MAIN.store(main.unwrap_or(jalan), Ordering::Relaxed);
}

static VM: OnceLock<JavaVM> = OnceLock::new();
static AKTIVITAS: OnceLock<GlobalRef> = OnceLock::new();
static PEMUAT: OnceLock<GlobalRef> = OnceLock::new();

/// Dipanggil sekali di `android_main`, sebelum apa pun yang butuh Java.
pub fn simpan_handle(app: &android_activity::AndroidApp) {
    unsafe {
        if let Ok(vm) = JavaVM::from_raw(app.vm_as_ptr() as *mut jni::sys::JavaVM) {
            let _ = VM.set(vm);
        }
    }
    dengan_env(|e| unsafe {
        let akt = JObject::from_raw(app.activity_as_ptr() as jni::sys::jobject);
        if let Ok(g) = e.new_global_ref(&akt) {
            let _ = AKTIVITAS.set(g);
        }
        // ClassLoader aplikasi, dipakai untuk menemukan kelas Swara dari thread ini.
        if let Ok(cl) = e.call_method(&akt, "getClassLoader", "()Ljava/lang/ClassLoader;", &[]) {
            if let Ok(obj) = cl.l() {
                if let Ok(g) = e.new_global_ref(&obj) {
                    let _ = PEMUAT.set(g);
                }
            }
        }
    });
}

/// Jalankan sesuatu dengan `JNIEnv` yang sudah terpasang di thread ini.
fn dengan_env<T>(f: impl FnOnce(&mut JNIEnv) -> T) -> Option<T> {
    let vm = VM.get()?;
    let mut guard = vm.attach_current_thread().ok()?;
    let env: &mut JNIEnv = &mut guard;
    Some(f(env))
}

/// Cari kelas Swara lewat ClassLoader aplikasi.
fn kelas<'a>(e: &mut JNIEnv<'a>, nama: &str) -> Option<JClass<'a>> {
    let pemuat = PEMUAT.get()?;
    let nama = e.new_string(nama).ok()?;
    let hasil = e
        .call_method(
            pemuat.as_obj(),
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&nama)],
        )
        .ok()?;
    if e.exception_check().unwrap_or(false) {
        let _ = e.exception_clear();
        return None;
    }
    let obj: JObject<'a> = hasil.l().ok()?;
    Some(JClass::from(obj))
}

fn panggil(kelas_java: &str, nama: &str) {
    dengan_env(|e| {
        let Some(akt) = AKTIVITAS.get() else { return };
        let Some(k) = kelas(e, kelas_java) else {
            eprintln!("[swara] kelas {kelas_java} tidak ketemu");
            return;
        };
        if let Err(err) = e.call_static_method(
            &k,
            nama,
            "(Landroid/content/Context;)V",
            &[JValue::Object(akt.as_obj())],
        ) {
            eprintln!("[swara] {kelas_java}.{nama} gagal: {err}");
            if e.exception_check().unwrap_or(false) {
                let _ = e.exception_describe();
                let _ = e.exception_clear();
            }
        }
    });
}

/// Nyalakan foreground service supaya pemutaran tidak dibunuh saat layar mati.
pub fn mulai_layanan_pemutaran() {
    panggil("com.hanxthvy.swara.PlaybackService", "mulai");
}

/// Buka halaman login WebView. Hasilnya dibaca lewat [`baca_cookie`].
pub fn buka_login() {
    panggil("com.hanxthvy.swara.Login", "buka");
}

/// Hapus cookie WebView dan berkas sesi lokal saat logout.
pub fn logout_account() {
    panggil("com.hanxthvy.swara.Login", "logout");
}

/// Cookie yang sudah ditulis halaman login, dalam bentuk header `Cookie`.
pub fn baca_cookie() -> Option<String> {
    dengan_env(|e| {
        let akt = AKTIVITAS.get()?;
        let k = kelas(e, "com.hanxthvy.swara.Login")?;
        let hasil = e
            .call_static_method(
                &k,
                "cookie",
                "(Landroid/content/Context;)Ljava/lang/String;",
                &[JValue::Object(akt.as_obj())],
            )
            .ok()?;
        if e.exception_check().unwrap_or(false) {
            let _ = e.exception_clear();
            return None;
        }
        let obj = hasil.l().ok()?;
        if obj.is_null() {
            return None;
        }
        let jstr = JString::from(obj);
        let teks: String = e.get_string(&jstr).ok()?.into();
        if teks.trim().is_empty() {
            None
        } else {
            Some(teks)
        }
    })
    .flatten()
}

/// Dipanggil Java dari sesi media: tombol di notifikasi, layar kunci, atau
/// headset. Hanya menampung; UI yang menjalankannya supaya jalurnya sama
/// dengan tombol di layar.
#[no_mangle]
pub extern "system" fn Java_com_hanxthvy_swara_Player_kendaliNative(
    _env: *mut jni::sys::JNIEnv,
    _kelas: jni::sys::jclass,
    aksi: jni::sys::jint,
) {
    // Saat jendela tidak menggambar, jeda/lanjut/berikutnya/sebelumnya
    // dikerjakan langsung di sini. Suka tetap lewat UI karena butuh sesi akun.
    if !ui_hidup() && jalankan_langsung(aksi) {
        return;
    }
    if let Ok(mut g) = AKSI.lock() {
        g.push(aksi);
    }
}

/// Geser posisi dari kartu pemutar Android (bilah durasi bisa digeser).
#[no_mangle]
pub extern "system" fn Java_com_hanxthvy_swara_Player_kendaliSeekNative(
    _env: *mut jni::sys::JNIEnv,
    _kelas: jni::sys::jclass,
    ms: jni::sys::jlong,
) {
    let Some(r) = REMOTE.get() else { return };
    let detik = (ms.max(0) as f64) / 1000.0;
    if let Ok(mut g) = SEEK.lock() {
        *g = Some((detik, Instant::now()));
    }
    r.seek(detik);
    eprintln!("[swara] seek dari kartu {detik:.1}s");
    // Kartu disegarkan setelah posisi berpindah supaya bilahnya ikut.
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(400));
        segarkan_kartu(None);
    });
}

/// Bawa aplikasi ke latar lewat `Activity.moveTaskToBack`. Dipakai tombol back
/// saat sudah di akar: `finish()` akan menghancurkan Activity, dan
/// `onDestroy` → `dlclose` libswara.so bisa menggantung.
pub fn ke_belakang() {
    eprintln!("[swara] tombol back: pindah ke latar");
    dengan_env(|e| {
        let Some(akt) = AKTIVITAS.get() else { return };
        let Some(k) = kelas(e, "com.hanxthvy.swara.Player") else {
            return;
        };
        let _ = e.call_static_method(
            &k,
            "keBelakang",
            "(Landroid/content/Context;)V",
            &[JValue::Object(akt.as_obj())],
        );
    });
}

/// Ambil aksi yang menumpuk sejak frame terakhir.
pub fn ambil_aksi() -> Vec<i32> {
    AKSI.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default()
}

/// Tulis keadaan pemutaran ke sesi media Android (notifikasi + layar kunci).
/// Dibatasi supaya tidak memanggil Java 60 kali per detik untuk posisi.
pub fn perbarui_media(
    judul: &str,
    artis: &str,
    sampul: &str,
    suka: bool,
    main: bool,
    pos: f64,
    dur: f64,
) {
    static TERAKHIR: Mutex<(String, String, String, bool, bool, Option<std::time::Instant>)> =
        Mutex::new((String::new(), String::new(), String::new(), false, false, None));
    if let Ok(mut i) = INFO.lock() {
        if i.0 != judul || i.1 != artis || i.2 != sampul || i.3 != suka {
            *i = (judul.to_string(), artis.to_string(), sampul.to_string(), suka);
        }
    }
    let pos = pos_terkini(pos);
    let perlu = {
        let Ok(mut g) = TERAKHIR.lock() else { return };
        let berubah = g.0 != judul || g.1 != artis || g.2 != sampul || g.3 != suka || g.4 != main;
        let basi = g.5.map(|t| t.elapsed().as_millis() >= 900).unwrap_or(true);
        if berubah || basi {
            *g = (
                judul.to_string(),
                artis.to_string(),
                sampul.to_string(),
                suka,
                main,
                Some(std::time::Instant::now()),
            );
            true
        } else {
            false
        }
    };
    if !perlu {
        return;
    }
    dengan_env(|e| {
        let Some(akt) = AKTIVITAS.get() else { return };
        let Some(k) = kelas(e, "com.hanxthvy.swara.Player") else {
            eprintln!("[swara] kelas Player tidak ketemu");
            return;
        };
        let (Ok(j), Ok(a), Ok(u)) = (
            e.new_string(judul),
            e.new_string(artis),
            e.new_string(sampul),
        ) else {
            return;
        };
        let hasil = e.call_static_method(
            &k,
            "perbarui",
            "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ZZJJ)V",
            &[
                JValue::Object(akt.as_obj()),
                JValue::Object(&j),
                JValue::Object(&a),
                JValue::Object(&u),
                JValue::Bool(u8::from(suka)),
                JValue::Bool(u8::from(main)),
                JValue::Long((pos.max(0.0) * 1000.0) as i64),
                JValue::Long((dur.max(0.0) * 1000.0) as i64),
            ],
        );
        if let Err(err) = hasil {
            eprintln!("[swara] Player.refresh gagal: {err}");
            if e.exception_check().unwrap_or(false) {
                let _ = e.exception_describe();
                let _ = e.exception_clear();
            }
        }
    });
}

/// Tinggi bilah navigasi sistem (area gestur) dalam piksel fisik.
pub fn inset_bawah_px() -> f32 {
    perkara("insetBawah")
}

/// Tinggi bilah status sistem, dalam piksel fisik. Nol kalau tidak terbaca.
pub fn inset_atas_px() -> f32 {
    perkara("insetAtas")
}

fn perkara(nama: &str) -> f32 {
    dengan_env(|e| {
        let Some(akt) = AKTIVITAS.get() else { return 0.0 };
        let Some(k) = kelas(e, "com.hanxthvy.swara.Screen") else {
            return 0.0;
        };
        let hasil = match e.call_static_method(
            &k,
            nama,
            "(Landroid/content/Context;)F",
            &[JValue::Object(akt.as_obj())],
        ) {
            Ok(v) => v,
            Err(_) => {
                let _ = e.exception_clear();
                return 0.0;
            }
        };
        hasil.f().unwrap_or(0.0)
    })
    .unwrap_or(0.0)
}

/// Activity sudah dihancurkan: hentikan layanan latar lalu matikan proses.
/// Tanpa ini, layanan foreground menjaga proses tetap hidup setelah kartu
/// aplikasi di-swipe dari daftar recent.
pub fn hentikan_proses() {
    dengan_env(|e| {
        let Some(akt) = AKTIVITAS.get() else { return };
        let Some(k) = kelas(e, "com.hanxthvy.swara.PlaybackService") else { return };
        if let Err(err) = e.call_static_method(
            &k,
            "berhenti",
            "(Landroid/content/Context;)V",
            &[JValue::Object(akt.as_obj())],
        ) {
            eprintln!("[swara] PlaybackService.stop gagal: {err}");
            let _ = e.exception_clear();
        }
    });
    std::process::exit(0);
}
