//! Private to the offline rehearsal launcher. No network or product gateway.
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
    signature,
};
use std::io::{Read, Write};

fn verify(bytes: &[u8]) -> Result<()> {
    let key = STANDARD.decode(include_str!("../../../config/local-demo.pub").trim())?;
    let sig = STANDARD.decode(include_str!("../../../fixtures/local-demo/contract.sig").trim())?;
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(bytes, &sig)
        .map_err(|_| anyhow::anyhow!("unsigned rehearsal"))?;
    ensure!(factorium_domain::profiles::local_contract(
        &serde_json::from_slice(bytes)?
    ));
    Ok(())
}

fn crypt(input: &[u8], seal: bool) -> Result<Vec<u8>> {
    // The supervisor supplies the key and expected owner/project/tree digest over stdin.
    ensure!(input.len() >= 64);
    let (key, tail) = input.split_at(32);
    let (context, data) = tail.split_at(32);
    let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, key)?);
    let aad = aead::Aad::from(context);
    if seal {
        let mut nonce = [0; 12];
        SystemRandom::new().fill(&mut nonce)?;
        let mut body = data.to_vec();
        key.seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(nonce), aad, &mut body)?;
        Ok([nonce.as_slice(), body.as_slice()].concat())
    } else {
        ensure!(data.len() >= 28);
        let (nonce, body) = data.split_at(12);
        let mut body = body.to_vec();
        Ok(key
            .open_in_place(
                aead::Nonce::try_assume_unique_for_key(nonce)?,
                aad,
                &mut body,
            )?
            .to_vec())
    }
}

fn main() -> Result<()> {
    let mut data = Vec::new();
    std::io::stdin().take(2_000_001).read_to_end(&mut data)?;
    ensure!(data.len() <= 2_000_000);
    match std::env::args().nth(1).as_deref() {
        Some("render") => {
            let input = serde_json::from_slice(&data)?;
            serde_json::to_writer(
                std::io::stdout(),
                &factorium_pilot::provider::local_source::render(&input)?,
            )?;
        }
        Some("verify") => verify(&data)?,
        Some(mode @ ("seal" | "restore")) => {
            std::io::stdout().write_all(&crypt(&data, mode == "seal")?)?
        }
        _ => anyhow::bail!("unknown operation"),
    }
    Ok(())
}

#[test]
fn subject_and_evidence() {
    let mut contract = include_bytes!("../../../fixtures/local-demo/contract.json").to_vec();
    verify(&contract).unwrap();
    contract.push(b' ');
    assert!(verify(&contract).is_err());
    let mut input = vec![1; 64];
    input.extend_from_slice(b"demo");
    let sealed = crypt(&input, true).unwrap();
    input.truncate(64);
    input.extend_from_slice(&sealed);
    assert_eq!(crypt(&input, false).unwrap(), b"demo");
    input[32] ^= 1;
    assert!(crypt(&input, false).is_err());
}
