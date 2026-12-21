mod cipher;
mod dedup;
mod profile_keys;

use age::secrecy::ExposeSecret;
use zeroize::Zeroizing;

/// Generate a classical X25519 keypair, as releases without post-quantum keys did.
///
/// ### Returns
/// - `(Zeroizing<String>, String)`: The serialized (private, public) key pair
#[allow(
    deprecated,
    reason = "tests the rotation and the decryption of shares sent to pre-rotation keys"
)]
pub(super) fn classical_key_pair() -> (Zeroizing<String>, String) {
    let identity = age::x25519::Identity::generate();
    let public_key = identity.to_public().to_string();
    let private_key = Zeroizing::new(identity.to_string().expose_secret().to_string());
    (private_key, public_key)
}
