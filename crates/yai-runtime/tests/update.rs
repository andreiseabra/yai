//! `yai update`: only what the release key signed, and only forward.

use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::net::TcpListener;

use minisign::KeyPair;
use yai_runtime::update::{UpdateError, asset_name, fetch, public_key};

const TARGET: &str = "x86_64-unknown-linux-gnu";

/// Serves `files` by path on this machine only.
fn serve(files: HashMap<String, Vec<u8>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 2048];
            let read = stream.read(&mut request).unwrap_or(0);
            let line = String::from_utf8_lossy(&request[..read]).into_owned();
            let path = line.split(' ').nth(1).unwrap_or_default();
            let (status, body) = match files.get(path.trim_start_matches('/')) {
                Some(body) => ("200 OK", body.clone()),
                None => ("404 Not Found", Vec::new()),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    base
}

/// A throwaway key pair and a release signed with it.
fn release(comment: &str, served: &[u8]) -> (String, String) {
    let pair =
        KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).expect("keys");
    let signature = minisign::sign(
        None,
        &pair.sk,
        Cursor::new(b"new binary"),
        Some(comment),
        None,
    )
    .expect("sign");
    let name = asset_name(TARGET);
    let base = serve(HashMap::from([
        (
            format!("{name}.minisig"),
            signature.into_string().into_bytes(),
        ),
        (name, served.to_vec()),
    ]));
    (base, pair.pk.to_box().expect("box").into_string())
}

#[test]
fn a_newer_signed_release_is_fetched() {
    let (base, key) = release(&format!("yai 0.2.0 {TARGET}"), b"new binary");
    let key = public_key(&key).expect("key");
    let found = fetch(&base, &key, "0.1.0", TARGET)
        .expect("fetch")
        .expect("newer");
    assert_eq!(
        (found.version.as_str(), found.binary),
        ("0.2.0", b"new binary".to_vec())
    );
}

#[test]
fn the_same_or_an_older_release_changes_nothing() {
    for version in ["0.1.0", "0.0.9"] {
        let (base, key) = release(&format!("yai {version} {TARGET}"), b"new binary");
        let key = public_key(&key).expect("key");
        assert!(
            fetch(&base, &key, "0.1.0", TARGET)
                .expect("fetch")
                .is_none()
        );
    }
}

#[test]
fn what_the_key_did_not_sign_is_refused() {
    let comment = format!("yai 0.2.0 {TARGET}");
    let (tampered, key) = release(&comment, b"other binary");
    let refused = fetch(&tampered, &public_key(&key).expect("key"), "0.1.0", TARGET);
    assert!(
        matches!(refused, Err(UpdateError::Signature)),
        "{refused:?}"
    );

    let (base, _) = release(&comment, b"new binary");
    let (_, stranger) = release(&comment, b"new binary");
    let refused = fetch(&base, &public_key(&stranger).expect("key"), "0.1.0", TARGET);
    assert!(
        matches!(refused, Err(UpdateError::Signature)),
        "{refused:?}"
    );
}

#[test]
fn a_release_for_another_platform_is_refused() {
    let (base, key) = release("yai 0.2.0 aarch64-apple-darwin", b"new binary");
    let refused = fetch(&base, &public_key(&key).expect("key"), "0.1.0", TARGET);
    assert!(matches!(refused, Err(UpdateError::Mismatch)), "{refused:?}");
}

#[test]
fn the_key_file_without_a_key_turns_updating_off() {
    assert!(public_key("untrusted comment: nothing yet\n").is_none());
}
