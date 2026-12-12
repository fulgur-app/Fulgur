use age::{pq, secrecy::ExposeSecret, x25519};
use zeroize::Zeroizing;

/// Generate a matching pair of hybrid post-quantum private/public keys
///
/// ### Returns
/// - `(pq::Identity, pq::Recipient)`: The generated (private, public) key pair
#[must_use]
pub fn generate_key_pair() -> (pq::Identity, pq::Recipient) {
    let private_key = pq::Identity::generate();
    let public_key = private_key.to_public();
    log::info!("New post-quantum public and private keys generated!");
    (private_key, public_key)
}

/// Serializes the private key to a zeroizing string. The returned `Zeroizing<String>`
/// ensures the key material is overwritten with zeros when dropped.
///
/// ### Arguments
/// - `private_key`: the private key to serialize
///
/// ### Returns
/// - `Zeroizing<String>`: The serialized private key, zeroed on drop
#[must_use]
pub fn serialize(private_key: &pq::Identity) -> Zeroizing<String> {
    let secret = private_key.to_string();
    Zeroizing::new(secret.expose_secret().to_string())
}

/// One age identity held in a profile's keychain entry.
pub(super) enum StoredIdentity {
    /// The hybrid ML-KEM-768 + X25519 identity used for new shares.
    PostQuantum(pq::Identity),
    /// A classical identity retired by the post-quantum rotation, kept to decrypt
    /// the shares encrypted to it before the rotation.
    Classical(x25519::Identity),
}

impl StoredIdentity {
    /// Parse one serialized age identity of either supported type.
    ///
    /// ### Arguments
    /// - `line`: The serialized identity (`AGE-SECRET-KEY-PQ-1...` or `AGE-SECRET-KEY-1...`)
    ///
    /// ### Errors
    /// - Returns an error if the line is neither a post-quantum nor an X25519 identity.
    ///
    /// ### Returns
    /// - `Ok(StoredIdentity)`: The parsed identity
    /// - `Err(anyhow::Error)`: The line is not a supported age identity
    fn parse(line: &str) -> anyhow::Result<Self> {
        line.parse::<pq::Identity>()
            .map(Self::PostQuantum)
            .or_else(|_| line.parse::<x25519::Identity>().map(Self::Classical))
            .map_err(|e| anyhow::anyhow!("Failed to parse stored private key: {e}"))
    }

    /// Serialize the identity, keeping the key material zeroized on drop.
    ///
    /// ### Returns
    /// - `Zeroizing<String>`: The serialized identity
    fn serialize(&self) -> Zeroizing<String> {
        let secret = match self {
            Self::PostQuantum(identity) => identity.to_string(),
            Self::Classical(identity) => identity.to_string(),
        };
        Zeroizing::new(secret.expose_secret().to_string())
    }

    /// View the identity through age's decryption trait.
    ///
    /// ### Returns
    /// - `&dyn age::Identity`: The identity, usable by an `age::Decryptor`
    pub(super) fn as_age_identity(&self) -> &dyn age::Identity {
        match self {
            Self::PostQuantum(identity) => identity,
            Self::Classical(identity) => identity,
        }
    }
}

/// The age identities stored in a profile's keychain entry, one per line.
///
/// The current post-quantum identity comes first; any classical identity retired
/// by the post-quantum rotation follows it, so shares still pending on the server
/// from before the rotation stay decryptable.
pub(super) struct ProfileIdentities(pub(super) Vec<StoredIdentity>);

impl ProfileIdentities {
    /// Parse a keychain entry holding one serialized identity per line.
    ///
    /// ### Arguments
    /// - `stored`: The keychain entry; blank lines are ignored
    ///
    /// ### Errors
    /// - Returns an error if a non-blank line is not a supported age identity.
    ///
    /// ### Returns
    /// - `Ok(ProfileIdentities)`: The parsed identities, in stored order
    /// - `Err(anyhow::Error)`: A line could not be parsed
    pub(super) fn parse(stored: &str) -> anyhow::Result<Self> {
        stored
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(StoredIdentity::parse)
            .collect::<anyhow::Result<Vec<_>>>()
            .map(Self)
    }

    /// The post-quantum identity new shares are encrypted to.
    ///
    /// ### Returns
    /// - `Some(&pq::Identity)`: The first post-quantum identity of the entry
    /// - `None`: The entry only holds classical identities and needs a rotation
    pub(super) fn current(&self) -> Option<&pq::Identity> {
        self.0.iter().find_map(|identity| match identity {
            StoredIdentity::PostQuantum(identity) => Some(identity),
            StoredIdentity::Classical(_) => None,
        })
    }

    /// Put a newly generated post-quantum identity in front of the stored ones,
    /// keeping the retired identities for decryption.
    ///
    /// ### Returns
    /// - `pq::Recipient`: The public key of the new identity
    pub(super) fn rotate_to_post_quantum(&mut self) -> pq::Recipient {
        let (private_key, public_key) = generate_key_pair();
        self.0.insert(0, StoredIdentity::PostQuantum(private_key));
        public_key
    }

    /// Serialize the identities as a keychain entry, one per line.
    ///
    /// ### Returns
    /// - `Zeroizing<String>`: The keychain entry, zeroed on drop
    pub(super) fn serialize(&self) -> Zeroizing<String> {
        let lines: Vec<Zeroizing<String>> = self.0.iter().map(StoredIdentity::serialize).collect();
        let mut entry = Zeroizing::new(String::new());
        for line in &lines {
            if !entry.is_empty() {
                entry.push('\n');
            }
            entry.push_str(line);
        }
        entry
    }
}
