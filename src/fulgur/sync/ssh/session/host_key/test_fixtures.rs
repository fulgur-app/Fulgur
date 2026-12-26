use ssh_key::{PublicKey, known_hosts::KnownHosts};

pub(super) const SERVER_KEY_OPENSSH: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ server";

/// Host certificate signed by a throwaway authority, without its comment.
pub(in super::super) const HOST_CERTIFICATE_OPENSSH: &str = "ssh-ed25519-cert-v01@openssh.com AAAAIHNzaC1lZDI1NTE5LWNlcnQtdjAxQG9wZW5zc2guY29tAAAAIGcBsV6yUzbQ6zo6bqTD8kgJyC/j0xV58KxTLrLuddBSAAAAIENCDOGnMZElvxMFMWk7+o/RJhHZz8kkB0Q+EUjAqMORAAAAAAAAAAAAAAACAAAACXRlc3QtaG9zdAAAAA8AAAALZXhhbXBsZS5jb20AAAAAAAAAAP//////////AAAAAAAAAAAAAAAAAAAAMwAAAAtzc2gtZWQyNTUxOQAAACCclg1RMc3ocoKY2xcenlJd2xZmixo6o3N4/RjCHQD4FgAAAFMAAAALc3NoLWVkMjU1MTkAAABAXKmKe8jwqpSfwYJ6b4xFTWDy/iLbXMDBQrP/xGfz4oQPNYHlXkZRIOFpno0yfdDG82lbyj3+xjzwD8PsGun7Aw==";

pub(super) fn parse_known_host_entries(input: &str) -> Vec<ssh_key::known_hosts::Entry> {
    KnownHosts::new(input)
        .collect::<ssh_key::Result<Vec<_>>>()
        .expect("failed to parse known_hosts entries")
}

pub(super) fn server_key() -> PublicKey {
    PublicKey::from_openssh(SERVER_KEY_OPENSSH).expect("failed to parse server key")
}

pub(super) fn server_key_bytes() -> Vec<u8> {
    server_key()
        .to_bytes()
        .expect("failed to encode server key to wire format")
}
