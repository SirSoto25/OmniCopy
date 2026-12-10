use omnicopy_core::cancel::CancelToken;
use omnicopy_core::hash::{StreamHasher, hash_bytes, hash_file, verify_file};
use omnicopy_core::model::HashAlgorithm;
use std::fs;
use tempfile::tempdir;

#[test]
fn known_vectors_for_abc() {
    assert_eq!(hash_bytes(HashAlgorithm::Crc32, b"abc"), "352441c2");
    assert_eq!(
        hash_bytes(HashAlgorithm::Md5, b"abc"),
        "900150983cd24fb0d6963f7d28e17f72"
    );
    assert_eq!(
        hash_bytes(HashAlgorithm::Sha1, b"abc"),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
    assert_eq!(
        hash_bytes(HashAlgorithm::Sha256, b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hash_bytes(HashAlgorithm::Blake3, b"abc"),
        "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
    );
}

#[test]
fn chunked_and_one_shot_agree() {
    let data = b"the quick brown fox";
    let mut hasher = StreamHasher::new(HashAlgorithm::Sha256);
    for chunk in data.chunks(4) {
        hasher.update(chunk);
    }
    assert_eq!(hasher.finish(), hash_bytes(HashAlgorithm::Sha256, data));
}

#[test]
fn hash_file_matches_bytes_and_reports_progress() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a.bin");
    fs::write(&path, b"abcdef").unwrap();
    let mut seen = 0u64;
    let hex = hash_file(&path, HashAlgorithm::Sha256, &CancelToken::default(), |n| {
        seen += n
    })
    .unwrap();
    assert_eq!(hex, hash_bytes(HashAlgorithm::Sha256, b"abcdef"));
    assert_eq!(seen, 6);
}

#[test]
fn verify_file_detects_corruption() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a.bin");
    fs::write(&path, b"abc").unwrap();
    let expected = hash_bytes(HashAlgorithm::Sha256, b"abc");
    assert!(
        verify_file(
            &path,
            &expected,
            HashAlgorithm::Sha256,
            &CancelToken::default()
        )
        .unwrap()
    );
    fs::write(&path, b"abd").unwrap();
    assert!(
        !verify_file(
            &path,
            &expected,
            HashAlgorithm::Sha256,
            &CancelToken::default()
        )
        .unwrap()
    );
}

#[test]
fn cancelled_hash_stops() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("big.bin");
    fs::write(&path, vec![0u8; 4 << 20]).unwrap();
    let cancel = CancelToken::default();
    cancel.cancel();
    assert!(hash_file(&path, HashAlgorithm::Sha256, &cancel, |_| {}).is_err());
}
