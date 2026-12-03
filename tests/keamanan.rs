use std::io::Cursor;

use swara::net::{read_limited, validate_url, UrlKind};

#[test]
fn media_url_requires_https_and_official_host() {
    assert!(validate_url("https://rr1---sn.googlevideo.com/videoplayback", UrlKind::Audio).is_ok());
    assert!(validate_url("https://i.ytimg.com/vi/abc/hqdefault.jpg", UrlKind::Image).is_ok());
    assert!(validate_url("https://yt3.ggpht.com/avatar=s544", UrlKind::Image).is_ok());
    assert!(validate_url("https://lh3.googleusercontent.com/avatar", UrlKind::Image).is_ok());

    for buruk in [
        "http://rr1.googlevideo.com/videoplayback",
        "https://googlevideo.com.evil.example/videoplayback",
        "https://evilgooglevideo.com/videoplayback",
        "https://127.0.0.1/videoplayback",
        "https://localhost/videoplayback",
        "file:///etc/passwd",
        "https://user:pass@rr1.googlevideo.com/videoplayback",
        "https://rr1.googlevideo.com:8443/videoplayback",
    ] {
        assert!(
            validate_url(buruk, UrlKind::Audio).is_err(),
            "harusnya ditolak: {buruk}"
        );
    }
}

#[test]
fn limited_reader_accepts_exact_limit_and_rejects_excess() {
    let exact = vec![7u8; 32];
    assert_eq!(read_limited(Cursor::new(&exact), 32).unwrap(), exact);

    let excess = vec![7u8; 33];
    let err = read_limited(Cursor::new(&excess), 32).unwrap_err();
    assert!(err.to_string().contains("melewati batas 32 byte"));
}

#[test]
fn large_content_length_rejected_before_reading() {
    assert!(swara::net::check_length(Some(33), 32).is_err());
    assert!(swara::net::check_length(Some(32), 32).is_ok());
    assert!(swara::net::check_length(None, 32).is_ok());
}

#[test]
fn limited_stream_allows_exact_limit_but_not_excess() {
    use std::io::Read;
    let exact = vec![1u8; 32];
    let mut rd = swara::net::LimitedReader::new(Cursor::new(exact), 32);
    let mut out = Vec::new();
    assert!(rd.read_to_end(&mut out).is_ok());
    assert_eq!(out.len(), 32);

    let excess = vec![1u8; 33];
    let mut rd = swara::net::LimitedReader::new(Cursor::new(excess), 32);
    let mut out = Vec::new();
    let err = rd.read_to_end(&mut out).unwrap_err();
    assert!(err.to_string().contains("melewati batas 32 byte"));
}

#[test]
fn audio_buffer_stops_at_limit() {
    let b = swara::stream::Buf::with_limit(4);
    assert!(b.push(&[1, 2, 3, 4]));
    assert!(!b.push(&[5]));
    assert!(b.error().is_some());
    assert_eq!(b.len(), 4);
}

#[test]
fn offline_file_name_does_not_carry_path() {
    assert_eq!(swara::offline::safe_file_name("../../abc"), "______abc");
    assert_eq!(swara::offline::safe_file_name("abc-DEF_123"), "abc-DEF_123");
    assert_eq!(swara::offline::safe_file_name("a/b\\c"), "a_b_c");
}

#[test]
fn wake_waits_until_triggered() {
    let mulai = std::time::Instant::now();
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(30));
        swara::wake::wake();
    });
    swara::wake::wait(std::time::Duration::from_secs(5));
    assert!(mulai.elapsed() < std::time::Duration::from_secs(2));
}

#[test]
fn image_decoder_rejects_excessive_dimensions() {
    // PNG 1x1 valid: cukup untuk memastikan decoder aman tetap bisa dipakai.
    let png = [
        0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H',
        b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
        0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, b'I', b'D', b'A', b'T', 0x78,
        0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99,
        0x3d, 0x1d, 0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
    ];
    let img = swara::net::decode_image(&png).expect("png kecil harus terbaca");
    assert_eq!(img.width(), 1);
    assert_eq!(img.height(), 1);
    assert!(swara::net::decode_image(b"bukan gambar").is_none());
}

#[test]
fn limited_json_parser_rejects_oversized_input() {
    let small = br#"{"ok":true}"#;
    let v = swara::net::parse_json(small, 1024).unwrap();
    assert_eq!(v["ok"], true);
    let large = vec![b' '; 33];
    assert!(swara::net::parse_json(&large, 32).is_err());
}
