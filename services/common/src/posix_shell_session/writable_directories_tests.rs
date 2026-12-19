// SPDX-License-Identifier: CC0-1.0

//! The tests of ONE rule of the shared shell session: a session whose own tree the caller
//! declared writable only under some directories
//! ([`super::ShellSession::writable_only_under`]) — an environment whose storage is READ-ONLY
//! apart from those directories.
//!
//! Their own file so that each file of this module stays inside this project's own length
//! limit.

use super::{OutputLimits, SessionConfig, ShellSession, NULL_DEVICE};
use std::collections::BTreeMap;

/// The directory the sessions below may write, and the directory they are rooted at — a
/// program's own working directory, UNDER the writable one, as an environment whose source
/// directory it may write has it.
const WRITABLE: &str = "/tmp";
const ROOT: &str = "/tmp/work/src";

/// A session rooted at [`ROOT`] whose tree is writable only under [`WRITABLE`], holding
/// `seeded` already — what the ENVIRONMENT put there, which is not one of its program's
/// writes.
fn session(seeded: &[(&str, &str)]) -> ShellSession {
    let mut held = ShellSession::new(
        BTreeMap::new(),
        SessionConfig {
            output: Some(OutputLimits {
                lines: 16,
                line_bytes: 256,
            }),
            ..SessionConfig::default()
        },
    )
    .with_file_utilities()
    .rooted_at(ROOT)
    .writable_only_under(&[WRITABLE]);
    for (path, contents) in seeded {
        assert!(
            held.put_file(path, contents),
            "the environment seeds {path:?} whatever the program may write"
        );
    }
    held
}

/// RULE: a program of such a session writes under the directories the caller declared — by an
/// absolute path, or by one taken against the directory it is in, which is under one of them —
/// and every write, removal and directory outside them is refused.
#[test]
fn a_program_writes_only_under_the_declared_directories() {
    // (case, the command, the status it answers, whether the tree then holds the path)
    let rows: [(&str, &str, bool); 10] = [
        ("a write under the writable directory", "echo kept > /tmp/kept.txt", true),
        (
            "a write by a path taken against the working directory",
            "echo kept > relative.txt",
            true,
        ),
        ("a file created under it", "touch /tmp/created.txt", true),
        ("a directory made under it", "mkdir -p /tmp/made", true),
        ("a write at the writable directory's own root", "echo kept > /tmp/at-root", true),
        ("a write outside it", "echo kept > /outside.txt", false),
        (
            "a write in another directory entirely",
            "echo kept > /var/outside.txt",
            false,
        ),
        ("a file created outside it", "touch /outside-created.txt", false),
        ("a directory made outside it", "mkdir -p /outside-made", false),
        (
            "a write that climbs out of the working directory",
            "echo kept > ../../../outside-climbed.txt",
            false,
        ),
    ];

    for (case, command, written) in rows {
        let mut held = session(&[]);
        let status = held.run(command);
        assert_eq!(
            status == 0,
            written,
            "case {case:?}: expected the command to succeed = {written}, got status {status} \
             with {:?}",
            held.errors()
        );
    }
}

/// RULE: what such a session holds outside those directories is READ-ONLY rather than absent —
/// a program reads it, and neither a write over it nor a removal of it happens.
#[test]
fn what_lies_outside_them_is_read_only_rather_than_absent() {
    // (case, the command, the status it answers)
    let rows: [(&str, &str, bool); 5] = [
        ("the seeded file read", "cat /etc/seeded", true),
        ("the same file written over", "echo replaced > /etc/seeded", false),
        ("the same file appended to", "echo more >> /etc/seeded", false),
        ("the same file removed", "rm /etc/seeded", false),
        (
            "the same file read after the write that failed",
            "echo replaced > /etc/seeded || cat /etc/seeded",
            true,
        ),
    ];

    for (case, command, succeeds) in rows {
        let mut held = session(&[("/etc/seeded", "seeded\n")]);
        let status = held.run(command);
        assert_eq!(
            status == 0,
            succeeds,
            "case {case:?}: expected the command to succeed = {succeeds}, got status {status} \
             with {:?}",
            held.errors()
        );
        let after = held
            .tree_files()
            .into_iter()
            .find(|(path, _)| *path == "/etc/seeded")
            .map(|(_, contents)| contents.to_string());
        assert_eq!(
            after.as_deref(),
            Some("seeded\n"),
            "case {case:?}: expected the seeded file to stand as it was, got {after:?}"
        );
    }
}

/// RULE: the NULL DEVICE is writable in such a session however read-only its storage is — what
/// is written there is stored nowhere — so a command that sends a stream to it does what it
/// asked rather than failing the way a write to the read-only storage fails.
#[test]
fn the_null_device_is_writable_whatever_the_storage_is() {
    // (case, the command, the status it answers)
    let rows: [(&str, String, bool); 4] = [
        (
            "a write under the writable directory with its diagnostics discarded",
            format!("echo kept > /tmp/kept.txt 2>{NULL_DEVICE}"),
            true,
        ),
        (
            "a stream sent to the device itself",
            format!("echo discarded > {NULL_DEVICE}"),
            true,
        ),
        (
            "the diagnostics of a command that failed, discarded",
            format!("cat /tmp/absent.txt 2>{NULL_DEVICE}"),
            false,
        ),
        (
            "a write outside the writable directory, diagnostics discarded",
            format!("echo kept > /outside.txt 2>{NULL_DEVICE}"),
            false,
        ),
    ];

    for (case, command, succeeds) in rows {
        let mut held = session(&[]);
        let status = held.run(&command);
        assert_eq!(
            status == 0,
            succeeds,
            "case {case:?}: expected the command to succeed = {succeeds}, got status {status} \
             with {:?}",
            held.errors()
        );
        assert!(
            !held
                .tree_files()
                .iter()
                .any(|(path, _)| *path == "/outside.txt"),
            "case {case:?}: the read-only storage took no write, got {:?}",
            held.tree_files()
        );
    }
}

/// RULE: a session that declares NO writable directory has a tree its programs write
/// throughout, which is every session that does not ask for one.
#[test]
fn a_session_that_declares_none_writes_throughout_its_tree() {
    for command in [
        "echo kept > /outside.txt",
        "touch /outside-created.txt",
        "mkdir -p /outside-made",
        "echo kept > relative.txt",
    ] {
        let mut held = ShellSession::new(BTreeMap::new(), SessionConfig::default())
            .with_file_utilities()
            .rooted_at(ROOT);
        let status = held.run(command);
        assert_eq!(
            status, 0,
            "case {command:?}: a tree writable throughout takes it, got status {status} with \
             {:?}",
            held.errors()
        );
    }
}
