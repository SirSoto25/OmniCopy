use omnicopy_core::checksum::{
    algorithm_for_extension, extension_for, parse, parse_from_clipboard, render,
};
use omnicopy_core::model::HashAlgorithm;
use std::fs;
use tempfile::tempdir;

#[test]
fn extensions_round_trip() {
    for algorithm in [
        HashAlgorithm::Crc32,
        HashAlgorithm::Md5,
        HashAlgorithm::Sha1,
        HashAlgorithm::Sha256,
        HashAlgorithm::Blake3,
    ] {
        let extension = extension_for(algorithm);
        assert_eq!(algorithm_for_extension(extension), Some(algorithm));
    }
    assert_eq!(algorithm_for_extension("sfv"), Some(HashAlgorithm::Crc32));
    assert_eq!(algorithm_for_extension("txt"), None);
}

#[test]
fn render_and_parse_round_trip() {
    let text = render(
        HashAlgorithm::Sha256,
        &[
            ("aa".repeat(32), "src/a.txt".into()),
            ("bb".repeat(32), "src/b b.txt".into()),
        ],
    );
    assert!(text.contains("  src/a.txt\n"));
    let entries = parse(&text, HashAlgorithm::Sha256).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].relative_path, "src/b b.txt");
    assert_eq!(entries[0].hash, "aa".repeat(32));
}

#[test]
fn parse_accepts_gnu_binary_marker_and_crlf() {
    let text = "a9993e364706816aba3e25717850c26c9cd0d89d *src/a.txt\r\n";
    let entries = parse(text, HashAlgorithm::Sha1).unwrap();
    assert_eq!(entries[0].relative_path, "src/a.txt");
    assert_eq!(entries[0].hash.len(), 40);
}

#[test]
fn parse_rejects_malformed_lines() {
    let text = "not-a-hash  src/a.txt\n";
    assert!(parse(text, HashAlgorithm::Sha256).is_err());
    let wrong_length = "aa  src/a.txt\n";
    assert!(parse(wrong_length, HashAlgorithm::Sha256).is_err());
}

#[test]
fn clipboard_detects_algorithm() {
    let sha = "a9993e364706816aba3e25717850c26c9cd0d89d";
    let (algorithm, entries) = parse_from_clipboard(sha).unwrap();
    assert_eq!(algorithm, HashAlgorithm::Sha1);
    assert_eq!(entries.len(), 1);

    let with_name = "900150983cd24fb0d6963f7d28e17f72  a.txt";
    let (algorithm, entries) = parse_from_clipboard(with_name).unwrap();
    assert_eq!(algorithm, HashAlgorithm::Md5);
    assert_eq!(entries[0].relative_path, "a.txt");

    assert!(parse_from_clipboard("hello world").is_none());
}

#[test]
fn checksum_file_round_trip_with_verdict() {
    use omnicopy_core::checksum::verify_text;
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let text = render(
        HashAlgorithm::Sha256,
        &[(
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".to_string(),
            "src/a.txt".to_string(),
        )],
    );
    let verdict = verify_text(&text, dir.path(), HashAlgorithm::Sha256).unwrap();
    assert_eq!(verdict.checked, 1);
    assert!(!verdict.failed());

    fs::write(src.join("a.txt"), b"abd").unwrap();
    let verdict = verify_text(&text, dir.path(), HashAlgorithm::Sha256).unwrap();
    assert_eq!(verdict.mismatched, 1);
    assert!(verdict.failed());
}
