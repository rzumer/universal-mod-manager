//! Helpers the integration tests share: files, archives and a fake Thunderstore.
//!
//! Each test file is its own crate and uses only some of these.
#![allow(dead_code)]

use flate2::write::GzEncoder;
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use umm_core::Session;
use umm_sources::net::FakeHttp;
use umm_sources::thunderstore::ecosystem::ECOSYSTEM_URL;

/// Keeps the test away from the machine's own Steam: no Steam install is found, so only the
/// libraries a test makes (beside the game it sets up) are read.
pub fn no_machine_steam() {
    std::env::set_var("UMM_STEAM_ROOTS", "");
}

/// Writes a file (text or bytes), creating its folders.
pub fn write(p: &Path, body: impl AsRef<[u8]>) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, body).unwrap();
}

/// A zip of these files (text or bytes), by path.
pub fn zip_of<B: AsRef<[u8]>>(files: &[(&str, B)]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in files {
        w.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(body.as_ref()).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// `s` gzipped, as Thunderstore serves its package lists.
pub fn gz(s: &str) -> Vec<u8> {
    let mut e = GzEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(s.as_bytes()).unwrap();
    e.finish().unwrap()
}

/// The game's `games/<id>/game.toml`, its folder created.
pub fn def_file(s: &Session, id: &str) -> PathBuf {
    let p = s.data().game(id).def_path();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    p
}

/// A fake Thunderstore: its game list (`ecosystem`), and a community's package list (its index
/// at `index`) in one chunk.
pub fn thunderstore(ecosystem: &str, index: &str, listing: &str) -> FakeHttp {
    FakeHttp::default()
        .with(ECOSYSTEM_URL, ecosystem)
        .with(index, gz(r#"["https://cdn/chunk1"]"#))
        .with("https://cdn/chunk1", gz(listing))
}
