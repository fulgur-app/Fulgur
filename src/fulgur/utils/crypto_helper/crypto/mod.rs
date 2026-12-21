mod cipher;
mod dedup;
mod identities;
mod profile_keys;
mod recipients;

pub use cipher::{decrypt_bytes, encrypt_bytes};
pub use dedup::path_deduplication_id;
pub use identities::{generate_key_pair, serialize};
pub use profile_keys::{
    ProfileKeyFailure, check_private_public_keys, describe_key_failures,
    ensure_active_profile_keypairs, ensure_profile_keypair,
};
pub use recipients::{is_post_quantum_key_upgrade, is_valid_public_key, public_key_fingerprint};

#[cfg(test)]
mod tests;
