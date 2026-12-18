//! The English translation of each error detail must read like its `Display` text, which
//! the logs use. Tests run in the default English locale and never switch it.

use super::{ConnectionProblem, SftpProblem, SshError, UrlProblem};

/// One value of every `UrlProblem` variant.
fn url_problems() -> Vec<UrlProblem> {
    vec![
        UrlProblem::Empty,
        UrlProblem::EmptyHost,
        UrlProblem::EmptyPort,
        UrlProblem::UnclosedIpv6Bracket,
        UrlProblem::InvalidPort("99999".to_string()),
        UrlProblem::InvalidIpv6Suffix("junk".to_string()),
    ]
}

/// One value of every `ConnectionProblem` variant.
fn connection_problems() -> Vec<ConnectionProblem> {
    let endpoint = "example.com:22".to_string();
    let error = "boom".to_string();
    vec![
        ConnectionProblem::Ssh(error.clone()),
        ConnectionProblem::Resolve {
            endpoint: endpoint.clone(),
            error: error.clone(),
        },
        ConnectionProblem::NoAddresses {
            endpoint: endpoint.clone(),
        },
        ConnectionProblem::Tcp(error.clone()),
        ConnectionProblem::NoHostKey,
        ConnectionProblem::HostKeyRejected { endpoint },
        ConnectionProblem::UnrecognizedHostKey,
        ConnectionProblem::KnownHostsOpen(error.clone()),
        ConnectionProblem::KnownHostsRead(error.clone()),
        ConnectionProblem::KnownHostsWrite(error.clone()),
        ConnectionProblem::AuthRequest(error),
        ConnectionProblem::HomeUnresolved,
        ConnectionProblem::HomeNotAbsolute,
    ]
}

/// One value of every `SftpProblem` variant.
fn sftp_problems() -> Vec<SftpProblem> {
    let path = "/srv/notes.txt".to_string();
    let error = "permission denied".to_string();
    vec![
        SftpProblem::Subsystem(error.clone()),
        SftpProblem::ResolveHome(error.clone()),
        SftpProblem::HomeNotUtf8 { path: path.clone() },
        SftpProblem::Inspect {
            path: path.clone(),
            error: error.clone(),
        },
        SftpProblem::ListDirectory {
            path: path.clone(),
            error: error.clone(),
        },
        SftpProblem::Open {
            path: path.clone(),
            error: error.clone(),
        },
        SftpProblem::Read {
            path: path.clone(),
            error: error.clone(),
        },
        SftpProblem::NotRegularFile { path: path.clone() },
        SftpProblem::TooLarge {
            path: path.clone(),
            limit_mib: 64,
        },
        SftpProblem::Write {
            path: path.clone(),
            error: error.clone(),
        },
        SftpProblem::TempAndDirectWrite {
            temp_path: "/srv/.notes.txt.fulgur.tmp".to_string(),
            temp_error: error.clone(),
            path: path.clone(),
            error: error.clone(),
        },
        SftpProblem::Replace { path, error },
    ]
}

#[test]
fn english_details_match_their_log_text() {
    let details = url_problems()
        .into_iter()
        .map(|problem| (problem.to_string(), problem.user_message()))
        .chain(
            connection_problems()
                .into_iter()
                .map(|problem| (problem.to_string(), problem.user_message())),
        )
        .chain(
            sftp_problems()
                .into_iter()
                .map(|problem| (problem.to_string(), problem.user_message())),
        );
    for (log_text, user_text) in details {
        assert_eq!(user_text.as_ref(), log_text);
    }
}

#[test]
fn user_message_wraps_the_detail_in_its_category() {
    let error = SshError::SftpError(SftpProblem::NotRegularFile {
        path: "/dev/zero".to_string(),
    });
    assert_eq!(error.user_message(), error.to_string());
}
