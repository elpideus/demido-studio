//! Signing in from elsewhere (DECISIONS F24 to F27): its rules, and a passkey made and used for real, in the headless
//! shell with Chrome's own virtual authenticator standing in for the person's device.

use super::*;

fn signin() -> SignIn {
    let db = Arc::new(Db::memory().unwrap());
    SignIn::new(db.clone(), Arc::new(EventLog::new(db)))
}

/// The code an authenticator app would show now for the secret being set up, or the one kept.
fn code_now(s: &SignIn, host: &str, kept: bool) -> String {
    use base64::Engine as _;
    let secret = if kept { base64::engine::general_purpose::STANDARD.decode(s.secret("code").unwrap().unwrap()).unwrap() } else { s.pending().code.clone().unwrap().1 };
    SignIn::totp(&secret, host).unwrap().generate(now_ms() as u64 / 1000).to_string()
}

#[test]
fn passkeys_only_at_a_name_over_https_and_never_on_this_computer() {
    assert!(SignIn::party("demido.example.org:7443", true).is_ok());
    assert!(SignIn::party("demido.example.org:7443", false).unwrap_err().contains("HTTPS"));
    assert!(SignIn::party("192.168.1.20:7443", true).unwrap_err().contains("not at an address by numbers"));
    assert!(SignIn::party("[fd00::5]:7443", true).unwrap_err().contains("not at an address by numbers"));
    assert!(SignIn::party("localhost:7341", true).unwrap_err().contains("demido open"));
    // A name under localhost is secure to a browser over plain HTTP.
    assert!(SignIn::party("demido.localhost:7398", false).is_ok());
    let s = signin();
    let (_, asked) = s.passkey_start("demido.example.org:7443", true, "My phone").unwrap();
    let asked = serde_json::to_value(&asked).unwrap();
    assert_eq!(asked["publicKey"]["rp"]["id"], "demido.example.org");
    assert_eq!(asked["publicKey"]["authenticatorSelection"]["userVerification"], "required");
    assert!(s.sign_in_start("demido.example.org:7443", true, "1.2.3.4").unwrap_err().to_string().contains("No passkey was made"));
    let here = s.here("192.168.1.20:7443", true).unwrap();
    assert!(!here.passkeys_possible && !here.password && !here.this_computer);
}

#[test]
fn a_password_and_a_code_together_each_code_once_and_wrong_guesses_held_back() {
    let s = signin();
    let host = "192.168.1.20:7443";
    assert!(s.set_password(Some("short")).unwrap_err().to_string().contains("at least 12"));
    s.set_password(Some("grey herons wade at dawn")).unwrap();
    assert!(s.sign_in_with_password("grey herons wade at dawn", "123456", host, "a").unwrap_err().to_string().contains("needs a password and a code"));
    // The code, set up with the app's first code.
    let set_up = s.code_start(host).unwrap();
    assert!(set_up.address.starts_with("otpauth://totp/Demido%20Studio:192.168.1.20") && set_up.picture.contains("<svg") && !set_up.secret.is_empty(), "{}", set_up.address);
    let first = code_now(&s, host, false);
    let wrong = format!("{:06}", (first.parse::<u32>().unwrap() + 500_000) % 1_000_000);
    assert!(s.code_finish(&wrong, host).is_err());
    s.code_finish(&first, host).unwrap();
    assert!(s.here(host, true).unwrap().password);
    // The code just used to set it up does not sign in: each works once. The next step's would; here a wrong
    // password with any code is refused, as is the right password with a wrong code.
    assert!(s.sign_in_with_password("grey herons wade at dawn", &first, host, "a").is_err());
    assert!(s.sign_in_with_password("not the password at all", &first, host, "a").is_err());
    // Two more wrong tries make five from "a": it is held back, while "b" is not.
    let _ = s.sign_in_with_password("wrong again, and again", "111111", host, "a");
    let _ = s.sign_in_with_password("wrong again, and again", "111111", host, "a");
    let _ = s.sign_in_with_password("wrong again, and again", "111111", host, "a");
    assert!(s.may_try("a").unwrap_err().to_string().contains("Too many wrong tries"));
    assert!(s.may_try("b").is_ok());
    // A code of the next step works, once (the step before it was used).
    let step = now_ms() as u64 / 1000 / 30;
    use base64::Engine as _;
    let secret = base64::engine::general_purpose::STANDARD.decode(s.secret("code").unwrap().unwrap()).unwrap();
    let next = SignIn::totp(&secret, host).unwrap().generate((step + 1) * 30).to_string();
    s.sign_in_with_password("grey herons wade at dawn", &next, host, "b").unwrap();
    assert!(s.sign_in_with_password("grey herons wade at dawn", &next, host, "b").is_err(), "a code works once");
    assert!(code_now(&s, host, true).len() == 6);
}

#[test]
fn many_tries_at_once_are_no_way_round_the_wait() {
    let s = signin();
    // None of them is known to be wrong yet when the next begins.
    let begun = (0..200).filter(|_| s.begin_try("a").is_ok()).count();
    assert_eq!(begun, TRIES);
    let Err(Error::TooFast { why, wait }) = s.may_try("a") else { panic!("it waits") };
    assert_eq!(why, "Too many wrong tries from here: try again in 15 minutes.");
    assert!(wait <= WAITS && wait > WAITS - Duration::from_secs(5));
    // The log says it once, however many of them were wrong.
    let held = |s: &SignIn| s.events.latest(50).unwrap().iter().filter(|e| e.kind == "signin.held_back").count();
    assert_eq!(held(&s), 0);
    for _ in 0..TRIES {
        s.wrong("a", "password");
    }
    assert_eq!(held(&s), 1);
    // The fifth was the right one: nothing is held against who made it.
    for _ in 0..TRIES {
        s.begin_try("b").unwrap();
    }
    s.right("b");
    assert!(s.may_try("b").is_ok() && s.begin_try("b").is_ok());
    // Each time after, twice as long.
    s.tries().get_mut("a").unwrap().until = None;
    for _ in 0..TRIES {
        s.begin_try("a").unwrap();
    }
    assert!(matches!(s.may_try("a"), Err(Error::TooFast { wait, .. }) if wait > WAITS && wait <= WAITS * 2));
}

#[test]
fn passwords_tried_at_once_by_one_address_are_looked_at_five_times_at_most() {
    let s = signin();
    let host = "192.168.1.20:7443";
    s.set_password(Some("grey herons wade at dawn")).unwrap();
    s.code_start(host).unwrap();
    s.code_finish(&code_now(&s, host, false), host).unwrap();
    let said: Vec<String> = std::thread::scope(|scope| {
        let tries: Vec<_> = (0..12)
            .map(|n| {
                scope.spawn({
                    let s = &s;
                    move || s.sign_in_with_password(&format!("a guess, number {n}"), "123456", host, "a").unwrap_err().to_string()
                })
            })
            .collect();
        tries.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(said.iter().filter(|w| w.starts_with("The password or the code")).count(), TRIES, "{said:?}");
    assert_eq!(said.iter().filter(|w| w.starts_with("Too many wrong tries")).count(), 12 - TRIES, "{said:?}");
}

#[test]
fn a_code_used_twice_at_the_same_moment_works_once() {
    let s = signin();
    let host = "192.168.1.20:7443";
    s.set_password(Some("grey herons wade at dawn")).unwrap();
    s.code_start(host).unwrap();
    s.code_finish(&code_now(&s, host, false), host).unwrap();
    s.keep_secret("code_step", None).unwrap();
    let code = code_now(&s, host, true);
    let let_in: usize = std::thread::scope(|scope| {
        let tries: Vec<_> = (0..4)
            .map(|n| {
                scope.spawn({
                    let (s, code) = (&s, &code);
                    move || s.sign_in_with_password("grey herons wade at dawn", code, host, &format!("{n}")).is_ok()
                })
            })
            .collect();
        tries.into_iter().map(|t| usize::from(t.join().unwrap())).sum()
    });
    assert_eq!(let_in, 1);
}

#[test]
fn an_address_is_counted_with_its_network_and_forgotten_after_a_day() {
    let of = |ip: &str| guesser(ip.parse().unwrap());
    assert_eq!(of("2001:db8:1:2:3:4:5:6"), "2001:db8:1:2::/64");
    assert_eq!(of("2001:db8:1:2:ffff::1"), of("2001:db8:1:2::9"));
    assert_ne!(of("2001:db8:1:3::1"), of("2001:db8:1:2::1"));
    assert_eq!((of("::ffff:192.168.1.7"), of("192.168.1.7"), of("::1")), ("192.168.1.7".into(), "192.168.1.7".into(), "::1".into()));

    let s = signin();
    for n in 0..MOST_TRIED {
        s.begin_try(&format!("n{n}")).unwrap();
    }
    for _ in 1..TRIES {
        s.begin_try("n0").unwrap();
    }
    // Full: the one that tried longest ago gives its place, not one that waits.
    s.begin_try("new").unwrap();
    assert_eq!(s.tries().len(), MOST_TRIED);
    assert!(s.may_try("n0").is_err() && !s.tries().contains_key("n1"));
    // The computer may have been on for less than a day: an instant that long ago need not exist.
    if let Some(long_ago) = Instant::now().checked_sub(TRIES_KEPT) {
        s.tries().values_mut().for_each(|t| t.last = long_ago);
        s.begin_try("newer").unwrap();
        assert_eq!(s.tries().len(), 1);
    }
}

#[test]
fn a_device_pairs_once_with_a_code_and_is_taken_back() {
    let s = signin();
    let code = s.pairing_code(Vec::new());
    assert_eq!(code.len(), 14);
    let (device, token) = s.pair(&code.to_lowercase(), "The laptop", "a").unwrap();
    assert!(token.starts_with(DEVICE_TOKEN) && token.len() > 60);
    assert_eq!(s.device(&token).as_deref(), Some(device.id.as_str()));
    assert!(s.devices().unwrap()[0].used_at.is_some());
    assert!(s.pair(&code, "Again", "a").is_err(), "a code works once");
    assert!(s.device("dmd_not-a-token").is_none() && s.device(&code).is_none());
    assert!(s.is_paired(&device.id));
    assert!(s.forget_device(&device.id).unwrap());
    assert!(s.device(&token).is_none() && !s.is_paired(&device.id));
}

/// A passkey made and used in the real browser, through the same calls the window makes.
#[tokio::test]
async fn a_passkey_is_made_and_then_signs_in_with_the_browsers_own_authenticator() {
    let Some(program) = std::env::var("DEMIDO_TRY_BROWSER").ok().map(std::path::PathBuf::from).filter(|p| p.is_file()) else {
        eprintln!("Skipped: DEMIDO_TRY_BROWSER does not name a headless shell.");
        return;
    };
    use axum::Json;
    use axum::extract::State;
    let s = Arc::new(signin());
    let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = format!("demido.localhost:{}", door.local_addr().unwrap().port());
    type Shared = (Arc<SignIn>, String);
    let page = "<!doctype html><title>Sign in</title><p>Demido</p>";
    let app = axum::Router::new()
        .route("/", axum::routing::get(move || async move { axum::response::Html(page) }))
        .route(
            "/make/start",
            axum::routing::post(|State((s, host)): State<Shared>| async move {
                let (id, asked) = s.passkey_start(&host, false, "The test").unwrap();
                Json(json!({ "id": id, "asked": asked }))
            }),
        )
        .route(
            "/make/finish",
            axum::routing::post(|State((s, _)): State<Shared>, Json(b): Json<serde_json::Value>| async move {
                let made: RegisterPublicKeyCredential = serde_json::from_value(b["made"].clone()).unwrap();
                Json(json!({ "ok": s.passkey_finish(b["id"].as_str().unwrap(), &made, false).map_err(|e| e.to_string()).is_ok() }))
            }),
        )
        .route(
            "/in/start",
            axum::routing::post(|State((s, host)): State<Shared>| async move {
                let (id, asked) = s.sign_in_start(&host, false, "t").unwrap();
                Json(json!({ "id": id, "asked": asked }))
            }),
        )
        .route(
            "/in/finish",
            axum::routing::post(|State((s, _)): State<Shared>, Json(b): Json<serde_json::Value>| async move {
                let signed: PublicKeyCredential = serde_json::from_value(b["signed"].clone()).unwrap();
                Json(json!({ "ok": s.sign_in_finish(b["id"].as_str().unwrap(), &signed, false, "t").map_err(|e| e.to_string()) }))
            }),
        )
        .with_state((s.clone(), host.clone()));
    tokio::spawn(async move { axum::serve(door, app).await.unwrap() });

    let profile = crate::testing::TempDir::new("demido-passkey-browser");
    let args: Vec<String> = vec!["--remote-debugging-pipe".into(), "--no-first-run".into(), format!("--user-data-dir={}", profile.display()), "about:blank".into()];
    let cdp = crate::browser::cdp::Cdp::start(&program, &args).unwrap();
    let target = cdp.call("Target.createTarget", json!({ "url": "about:blank" }), None).await.unwrap()["targetId"].as_str().unwrap().to_string();
    let page_session = cdp.call("Target.attachToTarget", json!({ "targetId": target, "flatten": true }), None).await.unwrap()["sessionId"].as_str().unwrap().to_string();
    let page = Some(page_session.as_str());
    cdp.call("Page.enable", json!({}), page).await.unwrap();
    // The person's device: a platform authenticator that keeps passkeys and checks it is them.
    cdp.call("WebAuthn.enable", json!({}), page).await.unwrap();
    cdp.call(
        "WebAuthn.addVirtualAuthenticator",
        json!({ "options": { "protocol": "ctap2", "transport": "internal", "hasResidentKey": true, "hasUserVerification": true, "isUserVerified": true, "automaticPresenceSimulation": true } }),
        page,
    )
    .await
    .unwrap();
    cdp.call("Page.navigate", json!({ "url": format!("http://{host}/") }), page).await.unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    let run = |script: String| {
        let (cdp, page_session) = (cdp.clone(), page_session.clone());
        async move {
            let got = cdp.call("Runtime.evaluate", json!({ "expression": script, "awaitPromise": true, "returnByValue": true }), Some(&page_session)).await.unwrap();
            assert!(got.get("exceptionDetails").is_none(), "{got}");
            got["result"]["value"].clone()
        }
    };
    let post = "const post = (to, body) => fetch(to, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body || {}) }).then((r) => r.json());";
    // Made, as the window makes one.
    let made = run(format!("(async () => {{ {post} const s = await post('/make/start'); const c = await navigator.credentials.create({{ publicKey: PublicKeyCredential.parseCreationOptionsFromJSON(s.asked.publicKey) }}); return post('/make/finish', {{ id: s.id, made: c.toJSON() }}); }})()")).await;
    assert_eq!(made["ok"], true, "{made}");
    assert_eq!(s.passkeys().unwrap().len(), 1);
    // Used, as the sign-in page uses it.
    let signed = run(format!("(async () => {{ {post} const s = await post('/in/start'); const c = await navigator.credentials.get({{ publicKey: PublicKeyCredential.parseRequestOptionsFromJSON(s.asked.publicKey) }}); return post('/in/finish', {{ id: s.id, signed: c.toJSON() }}); }})()")).await;
    assert_eq!(signed["ok"]["Ok"], serde_json::Value::Null, "{signed}");
    assert!(signed["ok"].get("Err").is_none(), "{signed}");
    assert!(s.passkeys().unwrap()[0].used_at.is_some());
    cdp.end().await;
}
