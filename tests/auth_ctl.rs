#[test]
fn cookie_header_keeps_only_session_cookies() {
    let header = "SAPISID=s; PREF=p; __Secure-3PAPISID=t; NID=n; \
                  __Secure-3PSID=u; SID=v; junk; =kosong; HSID=h; \
                  __Host-1PLSID=x; VISITOR_INFO1_LIVE=z";
    let jar = swara::auth::parse_cookie_header(header);
    let names: Vec<_> = jar.keys().map(String::as_str).collect();
    assert!(names.contains(&"SAPISID"));
    assert!(names.contains(&"__Secure-3PAPISID"));
    assert!(names.contains(&"__Secure-3PSID"));
    assert!(names.contains(&"SID"));
    assert!(names.contains(&"HSID"));
    assert!(!names.contains(&"__Host-1PLSID"));
    assert!(!names.contains(&"PREF"));
    assert!(!names.contains(&"NID"));
    assert!(!names.contains(&"VISITOR_INFO1_LIVE"));
    assert_eq!(jar.get("SAPISID").map(String::as_str), Some("s"));
}

#[test]
fn cookie_header_ignores_duplicate_empty_values() {
    let header = "SAPISID=; SID=a; SID=b; __Secure-3PSID=c=d";
    let jar = swara::auth::parse_cookie_header(header);
    assert!(!jar.contains_key("SAPISID"));
    assert_eq!(jar.get("SID").map(String::as_str), Some("b"));
    assert_eq!(jar.get("__Secure-3PSID").map(String::as_str), Some("c=d"));
}

#[cfg(target_os = "linux")]
#[test]
fn state_json_escapes_quotes_and_backslashes() {
    let k = swara::ctl::Keadaan {
        id: "abc\"\\\n".into(),
        suka: true,
        masuk: true,
    };
    let json = swara::ctl::state_json(&k);
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed["id"], "abc\"\\\n");
    assert_eq!(parsed["suka"], true);
    assert_eq!(parsed["masuk"], true);
}

#[test]
fn cookie_host_allows_only_exact_google_youtube_domains() {
    for host in [
        ".youtube.com",
        "youtube.com",
        "music.youtube.com",
        ".google.com",
        "accounts.google.com",
    ] {
        assert!(swara::auth::is_allowed_cookie_host(host), "{host}");
    }
    for host in [
        "evilyoutube.com",
        "youtube.com.evil.example",
        "google.com.attacker.test",
        "notgoogle.com",
        "",
    ] {
        assert!(!swara::auth::is_allowed_cookie_host(host), "{host}");
    }
}

#[test]
fn loaded_session_drops_non_session_cookies() {
    let mut cookies = std::collections::BTreeMap::new();
    cookies.insert("SAPISID".into(), "a".into());
    cookies.insert("PREF".into(), "b".into());
    cookies.insert("NID".into(), "c".into());
    let s = swara::auth::Session {
        profile: "uji".into(),
        label: "uji".into(),
        cookies,
        saved_at: 1,
    };
    let clean = swara::auth::filter_session(s);
    assert!(clean.cookies.contains_key("SAPISID"));
    assert!(!clean.cookies.contains_key("PREF"));
    assert!(!clean.cookies.contains_key("NID"));
}
