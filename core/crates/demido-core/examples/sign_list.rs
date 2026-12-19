//! Signs a list of tools as its keeper would (DECISIONS C19):
//!
//!     cargo run --manifest-path core/Cargo.toml --example sign_list -- <list.json> <key file>
//!
//! The key file is a minisign secret key without a password, with its public key beside it (`<key file>.pub`); it is
//! made when it is not there. Writes `<list.json>.minisig` and prints the public key, which is what a person gives
//! Demido with the list's address.

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [list, key] = &args[..] else {
        eprintln!("usage: sign_list <list.json> <key file>");
        std::process::exit(2);
    };
    let (list, key) = (PathBuf::from(list), PathBuf::from(key));
    let pair = if key.is_file() {
        // Kept without a password (as made below), or an older one written with an empty one.
        let text = std::fs::read_to_string(&key).expect("the key file");
        let sk = minisign::SecretKeyBox::from_string(&text)
            .and_then(|b| b.into_unencrypted_secret_key())
            .or_else(|_| minisign::SecretKey::from_file(&key, Some(String::new())))
            .expect("a minisign secret key without a password");
        let pk = minisign::PublicKey::from_file(key.with_extension("pub")).expect("its public key beside it, <key>.pub");
        minisign::KeyPair { pk, sk }
    } else {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().expect("a key can be made");
        if let Some(dir) = key.parent() {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(&key, pair.sk.to_box(None).unwrap().to_string()).unwrap();
        std::fs::write(key.with_extension("pub"), pair.pk.to_box().unwrap().to_string()).unwrap();
        eprintln!("Made a key: {} (secret) and its .pub", key.display());
        pair
    };
    let bytes = std::fs::read(&list).expect("the list");
    let name = list.file_name().unwrap().to_string_lossy().into_owned();
    let sig = minisign::sign(Some(&pair.pk), &pair.sk, std::io::Cursor::new(&bytes), Some(&name), None).unwrap();
    std::fs::write(format!("{}.minisig", list.display()), sig.to_string()).unwrap();
    println!("{}", pair.pk.to_base64());
}
