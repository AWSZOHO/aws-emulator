// SPDX-License-Identifier: CC0-1.0

//! What a git host RELAYS when it refuses a reference, and the reference names it
//! refuses to create at all.
//!
//! The rules under test:
//!
//! 1. A push whose answer the client asked to have multiplexed (`side-band-64k`, which
//!    the push advertisement offers) carries the server's reason for a refused reference
//!    as its own line — the band a git client prints prefixed with `remote: ` — beside
//!    the per-reference verdict in the status report. A client that negotiates no
//!    sideband reads the status report alone, exactly as before.
//! 2. A reference name that has the FORM of a git object name is one no repository may
//!    hold: it is indistinguishable from the commit id of the same text, so the server
//!    refuses to create it ("funny ref"), creates nothing, and the control plane holds
//!    no such branch afterwards. A name of the same LENGTH that is not an object name is
//!    created normally.
//! 3. The repository's current default branch cannot be deleted, and the relayed line
//!    names it by its fully qualified reference.
//!
//! The tables span what the rules generalise over: which refusal class the push earns,
//! whether the client negotiated the sideband, and — for the name rule — the length of
//! the name, its alphabet, the case of its hexadecimal digits and whether the object-name
//! text is the whole name or one component of it.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::git_transport::{command, parse_pkts, push_body, rpc, NULL_ID};
use crate::repository_lifecycle::{base64, emulator, error, ok, string_at};

/// The capabilities a pushing client negotiates when it wants the answer multiplexed,
/// and the ones it negotiates when it wants the status report alone.
const MULTIPLEXED: &str = "report-status side-band-64k";
const REPORT_ONLY: &str = "report-status";

/// The band the status report travels on, and the band the server's relayed lines do.
const DATA_BAND: u8 = 1;
const PROGRESS_BAND: u8 = 2;

/// The branch every row starts from, which is the repository's default.
const DEFAULT_BRANCH: &str = "trunk";

/// One repository with a commit on its default branch.
struct Repo {
    name: String,
    clone_url: String,
    tip: String,
}

/// Create `name` with one commit on [`DEFAULT_BRANCH`], which the first write makes the
/// repository's default branch.
async fn repository(router: &MultiServiceRouter, name: &str) -> Repo {
    let created = ok(router, "CreateRepository", &json!({ "repositoryName": name })).await;
    let clone_url = string_at(&created, "/repositoryMetadata/cloneUrlHttp");
    let written = ok(
        router,
        "PutFile",
        &json!({
            "repositoryName": name,
            "branchName": DEFAULT_BRANCH,
            "filePath": "README.md",
            "fileContent": base64(b"seed\n"),
            "commitMessage": "seed",
        }),
    )
    .await;
    let read = ok(router, "GetRepository", &json!({ "repositoryName": name })).await;
    assert_eq!(
        string_at(&read, "/repositoryMetadata/defaultBranch"),
        DEFAULT_BRANCH,
        "the first branch written is the repository's default"
    );
    Repo {
        name: name.to_string(),
        clone_url,
        tip: string_at(&written, "/commitId"),
    }
}

/// One answer to a push, demultiplexed: the status report's pkt-lines, and the lines the
/// server relayed.
///
/// A multiplexed answer carries the report whole in [`DATA_BAND`] and each relayed line
/// in [`PROGRESS_BAND`]; an answer that is not multiplexed IS the report, and relays
/// nothing.
struct Answered {
    report: Vec<String>,
    relayed: Vec<String>,
}

/// Read one push answer, demultiplexing it when the client asked for that.
fn answered(case: &str, body: &[u8], multiplexed: bool) -> Answered {
    if !multiplexed {
        return Answered {
            report: parse_pkts(body).0,
            relayed: Vec::new(),
        };
    }
    let (packets, rest) = parse_pkts(body);
    assert!(
        rest.is_empty(),
        "case {case:?}: a multiplexed answer ends at its flush packet, got {rest:?}"
    );
    let mut data: Vec<u8> = Vec::new();
    let mut relayed: Vec<String> = Vec::new();
    for packet in packets {
        let bytes = packet.as_bytes();
        let (band, payload) = bytes
            .split_first()
            .unwrap_or_else(|| panic!("case {case:?}: an empty sideband packet"));
        match *band {
            DATA_BAND => data.extend_from_slice(payload),
            PROGRESS_BAND => relayed.extend(
                String::from_utf8_lossy(payload)
                    .lines()
                    .map(str::to_string),
            ),
            other => panic!("case {case:?}: no band {other} is written by this transport"),
        }
    }
    Answered {
        report: parse_pkts(&data).0,
        relayed,
    }
}

/// Push one ref update, as a client that negotiated `capabilities`.
async fn push(
    router: &MultiServiceRouter,
    repo: &Repo,
    case: &str,
    capabilities: &str,
    old: &str,
    new: &str,
    reference: &str,
) -> Answered {
    let reply = rpc(
        router,
        &repo.clone_url,
        "git-receive-pack",
        push_body(&[command(old, new, reference, capabilities)], &[]),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: receive-pack reports its verdict per ref in its own status \
         report, got {} with {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    answered(case, &reply.body, capabilities.contains("side-band-64k"))
}

#[tokio::test]
async fn the_push_advertisement_offers_the_sideband_a_relayed_reason_needs() {
    let router = emulator();
    let repo = repository(&router, "relayed-advertisement").await;
    // The advertisement is where a client reads which capabilities it may negotiate, so
    // it is what makes a relayed reason reachable at all.
    let advertised = crate::git_transport::advertise(&router, &repo.clone_url, "git-receive-pack")
        .await;
    assert_eq!(
        advertised.status, 200,
        "the push advertisement must be served, got {}",
        advertised.status
    );
    let text = String::from_utf8_lossy(&advertised.body).to_string();
    for capability in ["side-band-64k", "report-status", "delete-refs"] {
        assert!(
            text.contains(capability),
            "the push advertisement must offer {capability}, got {text:?}"
        );
    }
    // A FETCH negotiates none of them: the sideband is what a push's answer is
    // multiplexed onto.
    let fetch = crate::git_transport::advertise(&router, &repo.clone_url, "git-upload-pack").await;
    let fetch = String::from_utf8_lossy(&fetch.body).to_string();
    assert!(
        !fetch.contains("side-band-64k"),
        "the fetch advertisement offers no capability this transport does not serve, got \
         {fetch:?}"
    );
}

#[tokio::test]
async fn deleting_the_default_branch_is_refused_and_the_reason_is_relayed() {
    // The rows span whether the client negotiated the sideband: the verdict is the same
    // either way, and only a client that asked for it is told the server's reason.
    for (case, capabilities, relays) in [
        ("a client that negotiated the sideband", MULTIPLEXED, true),
        ("a client that did not", REPORT_ONLY, false),
    ] {
        let router = emulator();
        let repo = repository(&router, "relayed-default-branch").await;
        let answer = push(
            &router,
            &repo,
            case,
            capabilities,
            &repo.tip,
            NULL_ID,
            &format!("refs/heads/{DEFAULT_BRANCH}"),
        )
        .await;
        assert!(
            answer
                .report
                .iter()
                .any(|line| line.trim_end()
                    == format!(
                        "ng refs/heads/{DEFAULT_BRANCH} deletion of the current branch prohibited"
                    )),
            "case {case:?}: the verdict must refuse the deletion, got {:?}",
            answer.report
        );
        let expected = if relays {
            vec![format!(
                "error: refusing to delete the current default branch 'refs/heads/{DEFAULT_BRANCH}'."
            )]
        } else {
            Vec::new()
        };
        assert_eq!(
            answer.relayed, expected,
            "case {case:?}: expected the relayed lines {expected:?}, got {:?}",
            answer.relayed
        );
        // The branch is where it stood: nothing was deleted.
        let read = ok(
            &router,
            "GetBranch",
            &json!({ "repositoryName": repo.name, "branchName": DEFAULT_BRANCH }),
        )
        .await;
        assert_eq!(
            string_at(&read, "/branch/commitId"),
            repo.tip,
            "case {case:?}: the default branch must still stand at its commit"
        );
    }
}

#[tokio::test]
async fn a_reference_named_like_an_object_is_refused_and_created_nowhere() {
    // The rows span the length of the name, its alphabet, the case of its hexadecimal
    // digits, and whether the object-name text is the whole name or one component of a
    // path. A name of the FORM of a git object name is refused; everything else of the
    // same shape is created.
    //
    // Source for the form: a git object name is 40 hexadecimal characters
    // (`src/state/git_object.rs`), which is what a reference carrying one would be
    // ambiguous with.
    let forty_hex = "42c2f13818cd739dd80889ba993dc0d584fef327";
    let rows: &[(&str, String, bool)] = &[
        (
            "a name of exactly forty hexadecimal characters",
            forty_hex.to_string(),
            false,
        ),
        (
            "the same name in upper case",
            forty_hex.to_uppercase(),
            false,
        ),
        (
            "an object name as the last component of a path",
            format!("feature/{forty_hex}"),
            false,
        ),
        (
            "forty characters with one that is not hexadecimal",
            format!("{}z", &forty_hex[..39]),
            true,
        ),
        (
            "thirty-nine hexadecimal characters",
            forty_hex[..39].to_string(),
            true,
        ),
        (
            "forty-one hexadecimal characters",
            format!("{forty_hex}a"),
            true,
        ),
        (
            "a name holding an object name inside a longer component",
            format!("release-{forty_hex}"),
            true,
        ),
    ];

    let router = emulator();
    let repo = repository(&router, "funny-refs").await;
    for (case, name, created) in rows {
        let reference = format!("refs/heads/{name}");
        let answer = push(
            &router,
            &repo,
            case,
            MULTIPLEXED,
            NULL_ID,
            &repo.tip,
            &reference,
        )
        .await;
        if *created {
            assert!(
                answer
                    .report
                    .iter()
                    .any(|line| line.trim_end() == format!("ok {reference}")),
                "case {case:?}: the reference must be created, got {:?}",
                answer.report
            );
            assert!(
                answer.relayed.is_empty(),
                "case {case:?}: an accepted reference relays nothing, got {:?}",
                answer.relayed
            );
            let read = ok(
                &router,
                "GetBranch",
                &json!({ "repositoryName": repo.name, "branchName": name }),
            )
            .await;
            assert_eq!(
                string_at(&read, "/branch/commitId"),
                repo.tip,
                "case {case:?}: the created branch must stand at the pushed commit"
            );
            continue;
        }
        assert!(
            answer
                .report
                .iter()
                .any(|line| line.trim_end() == format!("ng {reference} funny refname")),
            "case {case:?}: the reference must be refused as a funny refname, got {:?}",
            answer.report
        );
        assert_eq!(
            answer.relayed,
            vec![format!(
                "error: refusing to create funny ref '{reference}' remotely."
            )],
            "case {case:?}: expected the server to relay which reference it would not \
             create, got {:?}",
            answer.relayed
        );
        // Nothing was created: the control plane holds no such branch, and no listing
        // reports one.
        let refused = error(
            &router,
            "GetBranch",
            &json!({ "repositoryName": repo.name, "branchName": name }),
            400,
        )
        .await;
        assert_eq!(
            refused, "BranchDoesNotExistException",
            "case {case:?}: expected the branch to be absent, got {refused}"
        );
        let listed = ok(
            &router,
            "ListBranches",
            &json!({ "repositoryName": repo.name }),
        )
        .await;
        let branches = listed
            .get("branches")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(
            !branches
                .iter()
                .any(|branch| branch.as_str() == Some(name.as_str())),
            "case {case:?}: expected no such branch in {branches:?}"
        );
    }
}

#[tokio::test]
async fn the_api_creates_no_reference_the_transport_would_refuse() {
    // The same rule on the other face of the service: a name a push may not create is a
    // name `CreateBranch` may not create either, so the two cannot disagree about which
    // references a repository holds.
    let router = emulator();
    let repo = repository(&router, "funny-refs-api").await;
    let forty_hex = "42c2f13818cd739dd80889ba993dc0d584fef327";
    for (case, name, created) in [
        ("a name of exactly forty hexadecimal characters", forty_hex.to_string(), false),
        ("forty characters with one that is not hexadecimal", format!("{}z", &forty_hex[..39]), true),
    ] {
        let body = json!({
            "repositoryName": repo.name,
            "branchName": name,
            "commitId": repo.tip,
        });
        if created {
            ok(&router, "CreateBranch", &body).await;
            let read = ok(
                &router,
                "GetBranch",
                &json!({ "repositoryName": repo.name, "branchName": name }),
            )
            .await;
            assert_eq!(
                string_at(&read, "/branch/commitId"),
                repo.tip,
                "case {case:?}: the created branch must stand at the named commit"
            );
            continue;
        }
        let refused = error(&router, "CreateBranch", &body, 400).await;
        assert_eq!(
            refused, "InvalidBranchNameException",
            "case {case:?}: expected the name to be refused, got {refused}"
        );
    }
}
