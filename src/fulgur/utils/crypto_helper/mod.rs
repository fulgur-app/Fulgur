mod backend;
mod crypto;
mod keychain;
mod secrets_file;

pub use backend::init_keychain_backend;
pub use crypto::{
    ProfileKeyFailure, check_private_public_keys, decrypt_bytes, describe_key_failures,
    encrypt_bytes, ensure_active_profile_keypairs, ensure_profile_keypair, generate_key_pair,
    is_post_quantum_key_upgrade, is_valid_public_key, path_deduplication_id,
    public_key_fingerprint, serialize,
};
#[cfg(all(test, feature = "gpui-test-support"))]
pub use keychain::set_device_api_key_unreadable;
pub use keychain::{
    load_device_api_key_from_keychain, load_private_key_from_keychain,
    save_device_api_key_to_keychain, save_private_key_to_keychain,
};
pub use secrets_file::SECRETS_FILE_NAME;
// Prefixes used to namespace per-profile entries inside the keychain.
const PRIVATE_KEY_PREFIX: &str = "private_key";
const DEVICE_API_KEY_PREFIX: &str = "device_api_key";

const SERVICE_NAME: &str = "Fulgur";
