//! Signs firmware images for the updater of Paperust, and makes the keys to sign them with
//! (`paperust_platform::firmware::signature`; docs/RELEASE.md).
//!
//! - `paperust-sign sign IMAGE KEY`: signs the image in place with the private key in the PEM
//!   file KEY (PKCS#8, as `openssl genpkey -algorithm ed25519` writes it).
//! - `paperust-sign keygen KEY`: makes a new key, writes its private half to KEY (which must
//!   not exist; mode 0600) and prints the public half as a `TrustedKey` for
//!   `RELEASE_KEYS`.
//! - `paperust-sign public KEY`: prints the public half and id of a key.
//! - `paperust-sign check IMAGE`: prints the signature block of an image and whether a trusted
//!   key of this build (the release keys and the development key) made it.
//! - `paperust-sign manifest VERSION KEY OUT BOARD=IMAGE...`: writes the signed manifest of a
//!   release (`paperust_platform::firmware::release`) to OUT, for images already signed with
//!   KEY. Each must be Paperust's own of VERSION for its board (`x4pro`, `xteink_c3`).

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use ed25519_compact::{KeyPair, Seed};
use paperust_hal::{Rng, SystemRng};
use paperust_platform::firmware::release::{self, FileDigest, ReleaseImage, Version};
use paperust_platform::firmware::signature::{self, Block, DEV_KEY, KeyId, RELEASE_KEYS, TrustedKey};

const USAGE: &str = "usage: paperust-sign sign IMAGE KEY | keygen KEY | public KEY | check IMAGE | manifest VERSION KEY OUT BOARD=IMAGE...";

fn read_key(path: &Path) -> Result<KeyPair, String> {
    let pem = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    KeyPair::from_pem(&pem).map_err(|error| format!("{}: not an Ed25519 private key in PEM: {error}", path.display()))
}

fn public_key(pair: &KeyPair) -> [u8; 32] {
    *pair.pk
}

/// The public half as Rust source for `RELEASE_KEYS`.
fn trusted_key_source(public: &[u8; 32]) -> String {
    let bytes: Vec<String> = public.iter().map(|byte| format!("0x{byte:02x}")).collect();
    format!("TrustedKey {{ name: \"release-N\", public: [{}] }}", bytes.join(", "))
}

fn sign(image_path: &Path, key_path: &Path) -> Result<(), String> {
    let pair = read_key(key_path)?;
    let public = public_key(&pair);
    let key = KeyId::of(&public);
    let mut image = fs::read(image_path).map_err(|error| format!("{}: {error}", image_path.display()))?;
    signature::sign_image(&mut image, key, |message| *pair.sk.sign(message, None))
        .map_err(|error| format!("{}: cannot sign: {error}", image_path.display()))?;
    // What goes to the file is checked first, as the updater will check it.
    signature::check_image(&image, &[TrustedKey { name: "signer", public }])
        .map_err(|error| format!("{}: the signed image does not check: {error}", image_path.display()))?;
    // Written next to the image and renamed over it, so a failure leaves the old file.
    let temporary = image_path.with_extension("bin.signing");
    fs::write(&temporary, &image)
        .and_then(|()| fs::rename(&temporary, image_path))
        .map_err(|error| error.to_string())?;
    let which = if public == DEV_KEY.public { " (the development key: local builds only)" } else { "" };
    println!("{}: signed with key {key}{which}", image_path.display());
    Ok(())
}

fn keygen(path: &Path) -> Result<(), String> {
    if path.exists() {
        return Err(format!("{} exists; not overwritten", path.display()));
    }
    let mut seed = [0u8; 32];
    SystemRng.fill(&mut seed);
    let pair = KeyPair::from_seed(Seed::new(seed));
    let pem = pair.sk.to_pem();
    write_private(path, pem.as_bytes()).map_err(|error| format!("{}: {error}", path.display()))?;
    let public = public_key(&pair);
    println!("private key: {} (keep it outside the repository)", path.display());
    println!("key id: {}", KeyId::of(&public));
    println!("for RELEASE_KEYS: {}", trusted_key_source(&public));
    Ok(())
}

#[cfg(unix)]
fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?.write_all(data)
}

#[cfg(not(unix))]
fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    fs::OpenOptions::new().write(true).create_new(true).open(path)?.write_all(data)
}

fn public(path: &Path) -> Result<(), String> {
    let public = public_key(&read_key(path)?);
    println!("key id: {}", KeyId::of(&public));
    println!("{}", trusted_key_source(&public));
    Ok(())
}

fn check(path: &Path) -> Result<bool, String> {
    let image = fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    // The descriptor starts the first segment, after the image and segment headers.
    let Some(block) = image.get(32..).and_then(Block::read) else {
        println!("{}: not signed", path.display());
        return Ok(false);
    };
    let known: Vec<TrustedKey> = RELEASE_KEYS.iter().copied().chain([DEV_KEY]).collect();
    match known.iter().find(|key| key.id() == block.key) {
        Some(key) => println!("{}: signature block of key {} ({})", path.display(), block.key, key.name),
        None => println!("{}: signature block of key {}, not one of this build", path.display(), block.key),
    }
    // The signature itself is checked by the updater's rules: `verify_image` example.
    Ok(true)
}

/// A NUL-terminated field of the descriptor, which starts at byte 32 of the image.
fn descriptor_field(image: &[u8], offset: usize) -> Option<&str> {
    let field = image.get(32 + offset..32 + offset + 32)?;
    std::str::from_utf8(field.split(|&byte| byte == 0).next()?).ok()
}

fn manifest(version: &str, key_path: &Path, out: &Path, images: &[&str]) -> Result<(), String> {
    let number = Version::parse(version).filter(|number| number.to_string() == version);
    let number = number.ok_or_else(|| format!("{version}: not a version of three numbers"))?;
    let pair = read_key(key_path)?;
    let signer = TrustedKey { name: "signer", public: public_key(&pair) };
    let mut listed = Vec::new();
    for argument in images {
        let (board, path) = argument.split_once('=').ok_or(USAGE)?;
        let image = fs::read(path).map_err(|error| format!("{path}: {error}"))?;
        signature::check_image(&image, &[signer]).map_err(|error| format!("{path}: {error}"))?;
        // `version[32]` at 16 and `project_name[32]` at 48.
        let (its_version, name) = (descriptor_field(&image, 16), descriptor_field(&image, 48));
        if its_version != Some(version) || name != Some(&format!("paperust-{board}")) {
            return Err(format!("{path}: is {name:?} {its_version:?}, not paperust-{board} {version}"));
        }
        let file = Path::new(path).file_name().and_then(|name| name.to_str()).ok_or(USAGE)?;
        let mut digest = FileDigest::default();
        digest.update(&image);
        let entry = ReleaseImage { size: image.len() as u64, sha256: digest.finish(), file: file.to_string() };
        listed.push((board, entry));
    }
    let text = release::write(number, &listed, signer.id(), |message| *pair.sk.sign(message, None));
    // Read back as the devices will.
    for (board, image) in &listed {
        let read = release::read(text.as_bytes(), board, &[signer]).map_err(|error| error.to_string())?;
        if read.version != number || read.image.as_ref() != Some(image) {
            return Err(format!("{board}: the manifest does not read back"));
        }
    }
    fs::write(out, text).map_err(|error| format!("{}: {error}", out.display()))?;
    println!("{}: release {version}, {} images, key {}", out.display(), listed.len(), signer.id());
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["sign", image, key] => sign(Path::new(image), Path::new(key)),
        ["keygen", key] => keygen(Path::new(key)),
        ["public", key] => public(Path::new(key)),
        ["check", image] => check(Path::new(image)).map(|_| ()),
        ["manifest", version, key, out, images @ ..] if !images.is_empty() => {
            manifest(version, Path::new(key), Path::new(out), images)
        }
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_committed_development_key_is_the_trusted_one() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/paperust-platform/keys/paperust-development-signing-key.pem");
        let pair = read_key(&path).unwrap();
        assert_eq!(public_key(&pair), DEV_KEY.public);
        assert_eq!(DEV_KEY.id().to_string(), "759b6640");
    }

    #[test]
    fn release_keys_are_not_the_development_key() {
        assert!(RELEASE_KEYS.iter().all(|key| key.public != DEV_KEY.public));
    }
}
