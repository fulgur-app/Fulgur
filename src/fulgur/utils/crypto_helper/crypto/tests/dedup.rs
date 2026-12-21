use super::super::{generate_key_pair, path_deduplication_id, serialize};
use super::classical_key_pair;
use sha2::{Digest, Sha256};
use std::path::Path;

#[test]
fn path_deduplication_id_is_stable_for_the_same_key_and_path() {
    let (private_key, _) = generate_key_pair();
    let stored = serialize(&private_key);
    let path = Path::new("/Users/alice/Documents/notes.md");
    let first = path_deduplication_id(&stored, path).unwrap();
    let second = path_deduplication_id(&stored, path).unwrap();
    assert_eq!(first, second);
    assert_eq!(first.len(), 64, "hex-encoded SHA-256 output");
}

#[test]
fn path_deduplication_id_is_not_the_plain_path_hash() {
    let (private_key, _) = generate_key_pair();
    let stored = serialize(&private_key);
    let path = Path::new("/Users/alice/Documents/notes.md");
    let plain_hash = hex::encode(Sha256::digest(path.as_os_str().as_encoded_bytes()));
    assert_ne!(path_deduplication_id(&stored, path).unwrap(), plain_hash);
}

#[test]
fn path_deduplication_id_differs_per_key_and_per_path() {
    let (first_key, _) = generate_key_pair();
    let (second_key, _) = generate_key_pair();
    let notes = Path::new("/Users/alice/Documents/notes.md");
    let todo = Path::new("/Users/alice/Documents/todo.md");
    let first_notes = path_deduplication_id(&serialize(&first_key), notes).unwrap();
    assert_ne!(
        first_notes,
        path_deduplication_id(&serialize(&second_key), notes).unwrap()
    );
    assert_ne!(
        first_notes,
        path_deduplication_id(&serialize(&first_key), todo).unwrap()
    );
}

#[test]
fn path_deduplication_id_uses_the_current_identity_of_a_rotated_entry() {
    let (current, _) = generate_key_pair();
    let (classical, _) = classical_key_pair();
    let current = serialize(&current);
    let rotated_entry = format!("{}\n{}", current.as_str(), classical.as_str());
    let path = Path::new("/home/alice/notes.md");
    assert_eq!(
        path_deduplication_id(&rotated_entry, path).unwrap(),
        path_deduplication_id(&current, path).unwrap()
    );
}

#[test]
fn path_deduplication_id_rejects_an_entry_without_post_quantum_identity() {
    let (classical, _) = classical_key_pair();
    assert!(path_deduplication_id(&classical, Path::new("/tmp/notes.md")).is_err());
}
