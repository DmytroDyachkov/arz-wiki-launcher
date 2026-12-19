//! Подпись релиза лаунчера для автообновления (ed25519).
//!   cargo run --release --example sign -- gen  <файл ключа>
//!   cargo run --release --example sign -- sign <файл ключа> <exe> <версия> <url> [что нового]
//! Первая команда создаёт закрытый ключ и печатает открытый (его вписать в self_update.rs → PUBKEY).
//! Вторая печатает готовый update.json. Закрытый ключ в git и на сервер не класть.
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("gen") => {
            let mut seed = [0u8; 32];
            getrandom::getrandom(&mut seed).unwrap();
            let k = SigningKey::from_bytes(&seed);
            std::fs::write(&a[2], hex::encode(seed)).unwrap();
            println!("PUBKEY = \"{}\"", hex::encode(k.verifying_key().to_bytes()));
        }
        Some("sign") => {
            let seed: [u8; 32] = hex::decode(std::fs::read_to_string(&a[2]).unwrap().trim()).unwrap().try_into().unwrap();
            let k = SigningKey::from_bytes(&seed);
            let data = std::fs::read(&a[3]).unwrap();
            let sig = k.sign(&data);
            let json = serde_json::json!({
                "version": a[4],
                "url": a[5],
                "size": data.len(),
                "sha256": hex::encode(Sha256::digest(&data)),
                "signature": hex::encode(sig.to_bytes()),
                "notes": a.get(6).cloned().unwrap_or_default()
            });
            println!("{}", serde_json::to_string_pretty(&json).unwrap());
        }
        _ => eprintln!("использование: gen <key> | sign <key> <exe> <version> <url>"),
    }
}
