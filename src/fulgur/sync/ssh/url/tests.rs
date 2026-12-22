use super::*;
use crate::fulgur::sync::ssh::REMOTE_ROOT_PATH;

#[test]
fn ssh_url_basic() {
    let spec = parse_remote_url("ssh://user@example.com/etc/nginx.conf").unwrap();
    assert_eq!(spec.host, "example.com");
    assert_eq!(spec.port, 22);
    assert_eq!(spec.user.as_deref(), Some("user"));
    assert_eq!(spec.path, "/etc/nginx.conf");
    assert!(spec.password_in_url.is_none());
}

#[test]
fn sftp_scheme_alias() {
    let spec = parse_remote_url("sftp://user@example.com/home/user/file.txt").unwrap();
    assert_eq!(spec.host, "example.com");
    assert_eq!(spec.port, 22);
    assert_eq!(spec.path, "/home/user/file.txt");
}

#[test]
fn custom_port() {
    let spec = parse_remote_url("ssh://admin@host.example.com:2222/srv/config").unwrap();
    assert_eq!(spec.port, 2222);
    assert_eq!(spec.host, "host.example.com");
}

#[test]
fn password_in_url() {
    let spec = parse_remote_url("ssh://alice:s3cr3t@host/path/to/file").unwrap();
    assert_eq!(spec.user.as_deref(), Some("alice"));
    let pw = spec.password_in_url.unwrap();
    assert_eq!(pw.as_str(), "s3cr3t");
}

#[test]
fn no_user_in_url() {
    let spec = parse_remote_url("ssh://host.example.com/etc/hosts").unwrap();
    assert!(spec.user.is_none());
}

#[test]
fn scp_style_absolute() {
    let spec = parse_remote_url("user@server:/etc/nginx.conf").unwrap();
    assert_eq!(spec.host, "server");
    assert_eq!(spec.port, 22);
    assert_eq!(spec.user.as_deref(), Some("user"));
    assert_eq!(spec.path, "/etc/nginx.conf");
}

#[test]
fn scp_style_relative() {
    let spec = parse_remote_url("user@server:notes/todo.txt").unwrap();
    assert_eq!(spec.path, "~/notes/todo.txt");
}

#[test]
fn scp_style_no_user() {
    let spec = parse_remote_url("server:/etc/hosts").unwrap();
    assert!(spec.user.is_none());
    assert_eq!(spec.host, "server");
    assert_eq!(spec.path, "/etc/hosts");
}

#[test]
fn ipv6_with_port() {
    let spec = parse_remote_url("ssh://user@[::1]:2222/home/user/file").unwrap();
    assert_eq!(spec.host, "::1");
    assert_eq!(spec.port, 2222);
}

#[test]
fn ipv6_default_port() {
    let spec = parse_remote_url("ssh://user@[::1]/home/user/file").unwrap();
    assert_eq!(spec.host, "::1");
    assert_eq!(spec.port, 22);
}

#[test]
fn scp_style_bracket_ipv6_absolute_path() {
    let spec = parse_remote_url("user@[::1]:/etc/hosts").unwrap();
    assert_eq!(spec.user.as_deref(), Some("user"));
    assert_eq!(spec.host, "::1");
    assert_eq!(spec.port, 22);
    assert_eq!(spec.path, "/etc/hosts");
}

#[test]
fn scp_style_bracket_ipv6_relative_path() {
    let spec = parse_remote_url("user@[::1]:notes/todo.txt").unwrap();
    assert_eq!(spec.user.as_deref(), Some("user"));
    assert_eq!(spec.host, "::1");
    assert_eq!(spec.path, "~/notes/todo.txt");
}

#[test]
fn bracketed_ipv6_with_invalid_suffix_fails() {
    assert!(parse_remote_url("ssh://user@[::1]junk/path").is_err());
}

#[test]
fn bracketed_ipv6_with_empty_port_fails() {
    assert!(parse_remote_url("ssh://user@[::1]:/path").is_err());
}

#[test]
fn ssh_url_without_path_defaults_to_root() {
    let spec = parse_remote_url("ssh://user@host").unwrap();
    assert_eq!(spec.user.as_deref(), Some("user"));
    assert_eq!(spec.host, "host");
    assert_eq!(spec.path, REMOTE_ROOT_PATH);
}

#[test]
fn root_path_is_allowed() {
    let spec = parse_remote_url("ssh://user@host/").unwrap();
    assert_eq!(spec.path, REMOTE_ROOT_PATH);
}

#[test]
fn scp_host_only_defaults_to_root() {
    let spec = parse_remote_url("user@server").unwrap();
    assert_eq!(spec.user.as_deref(), Some("user"));
    assert_eq!(spec.host, "server");
    assert_eq!(spec.path, REMOTE_ROOT_PATH);
}

#[test]
fn empty_input_fails() {
    assert!(parse_remote_url("").is_err());
}

#[test]
fn invalid_port_fails() {
    assert!(parse_remote_url("ssh://user@host:notaport/path").is_err());
}

#[test]
fn port_out_of_range_fails() {
    assert!(parse_remote_url("ssh://user@host:99999/path").is_err());
}

#[test]
fn whitespace_trimmed() {
    let spec = parse_remote_url("  ssh://user@host/path  ").unwrap();
    assert_eq!(spec.host, "host");
}

#[test]
fn history_url_omits_the_default_port_and_the_password() {
    let spec = parse_remote_url("ssh://alice:secret@example.com:22/etc/hosts").unwrap();
    assert_eq!(
        format_remote_history_url(&spec),
        "ssh://alice@example.com/etc/hosts"
    );
}

#[test]
fn history_url_keeps_a_non_default_port() {
    let spec = parse_remote_url("ssh://alice@example.com:2222").unwrap();
    assert_eq!(
        format_remote_history_url(&spec),
        "ssh://alice@example.com:2222/"
    );
}

#[test]
fn history_url_merges_spellings_of_the_same_location() {
    let canonical = [
        "10.0.0.1",
        "ssh://10.0.0.1",
        "ssh://10.0.0.1:22/",
        "sftp://10.0.0.1/",
    ]
    .map(|input| format_remote_history_url(&parse_remote_url(input).unwrap()));
    assert!(
        canonical.iter().all(|url| url == "ssh://10.0.0.1/"),
        "every spelling must share one entry, got {canonical:?}"
    );
}

#[test]
fn history_url_keeps_a_host_and_a_file_on_it_distinct() {
    let host = format_remote_history_url(&parse_remote_url("ssh://10.0.0.1").unwrap());
    let file = format_remote_history_url(&parse_remote_url("ssh://10.0.0.1/path/to/file").unwrap());
    assert_eq!(host, "ssh://10.0.0.1/");
    assert_eq!(file, "ssh://10.0.0.1/path/to/file");
}

#[test]
fn history_url_roundtrips_home_relative_and_ipv6_locations() {
    for input in ["ssh://bob@[::1]:2200/~/notes.md", "bob@[::1]:notes.md"] {
        let original = parse_remote_url(input).unwrap();
        let formatted = format_remote_history_url(&original);
        let parsed = parse_remote_url(&formatted).unwrap();
        assert_eq!(parsed.host, original.host, "{formatted}");
        assert_eq!(parsed.port, original.port, "{formatted}");
        assert_eq!(parsed.user, original.user, "{formatted}");
        assert_eq!(parsed.path, original.path, "{formatted}");
    }
}

#[test]
fn format_remote_url_roundtrips_absolute_path() {
    let original = RemoteSpec {
        host: "example.com".to_string(),
        port: 2222,
        user: Some("alice".to_string()),
        path: "/var/log/syslog".to_string(),
        password_in_url: None,
    };
    let formatted = format_remote_url(&original);
    let parsed = parse_remote_url(&formatted).unwrap();

    assert_eq!(parsed.host, original.host);
    assert_eq!(parsed.port, original.port);
    assert_eq!(parsed.user, original.user);
    assert_eq!(parsed.path, original.path);
    assert!(parsed.password_in_url.is_none());
}

#[test]
fn format_remote_url_roundtrips_home_relative_path() {
    let original = RemoteSpec {
        host: "::1".to_string(),
        port: 22,
        user: Some("bob".to_string()),
        path: "~/projects/fulgur/notes.md".to_string(),
        password_in_url: None,
    };
    let formatted = format_remote_url(&original);
    let parsed = parse_remote_url(&formatted).unwrap();

    assert_eq!(parsed.host, original.host);
    assert_eq!(parsed.port, original.port);
    assert_eq!(parsed.user, original.user);
    assert_eq!(parsed.path, original.path);
    assert!(parsed.password_in_url.is_none());
}

#[test]
fn format_ssh_endpoint_always_writes_the_port() {
    let cases = [
        ("alice", "example.com", 22, "alice@example.com:22"),
        ("alice", "example.com", 2222, "alice@example.com:2222"),
        ("", "example.com", 22, "example.com:22"),
        ("bob", "10.0.0.1", 22, "bob@10.0.0.1:22"),
        ("alice", "::1", 2222, "alice@[::1]:2222"),
        ("", "[::1]", 22, "[::1]:22"),
    ];

    for (user, host, port, expected) in cases {
        assert_eq!(
            format_ssh_endpoint(user, host, port, EndpointPort::Always),
            expected,
            "user={user:?} host={host:?} port={port}"
        );
    }
}

#[test]
fn format_ssh_endpoint_omits_only_the_default_port() {
    let cases = [
        ("alice", "example.com", 22, "alice@example.com"),
        ("alice", "example.com", 2222, "alice@example.com:2222"),
        ("", "example.com", 2222, "example.com:2222"),
        ("", "2001:db8::1", 22, "[2001:db8::1]"),
        ("", "2001:db8::1", 2222, "[2001:db8::1]:2222"),
        ("alice", "2001:db8::1", 2222, "alice@[2001:db8::1]:2222"),
    ];

    for (user, host, port, expected) in cases {
        assert_eq!(
            format_ssh_endpoint(user, host, port, EndpointPort::UnlessDefault),
            expected,
            "user={user:?} host={host:?} port={port}"
        );
    }
}
