// SPDX-License-Identifier: CC0-1.0

//! How every paginated read of this service refuses a pagination token it never issued.
//!
//! RULE: a pagination token (`NextToken` or `Marker`) that names no entry of the result
//! set was never issued by a page of that read, so the read is refused with HTTP 400,
//! error code `BadRequest` and ONE fixed sentence
//! ([`state::INVALID_PAGINATION_TOKEN_MESSAGE`]) — the same sentence for every one of
//! these operations and both token spellings, with nothing from the request in it: the
//! rejected value is not echoed back.
//!
//! The rule is asserted over a TABLE that spans the class twice over: every paginated
//! read this service's model declares a `BadRequest` for — `DescribeAccessPoints`,
//! `DescribeFileSystems`, `DescribeMountTargets`, `DescribeTags`,
//! `ListTagsForResource` and `DescribeReplicationConfigurations`
//! (`smithy_query(query="operation",operation="DescribeAccessPoints,DescribeFileSystems,DescribeMountTargets,DescribeTags,ListTagsForResource,DescribeReplicationConfigurations")`)
//! — crossed with the token forms a client arrives with: a forged string, the shortest
//! and the longest value the modelled `Token`/`Marker` admit (length 1..128), a
//! well-formed resource id this account holds no resource for, an id of this account with
//! its last character dropped, and a key carried over from another resource's tag set.
//! The two calls the issue quoted — an unissued `NextToken` on `DescribeAccessPoints` and
//! an unissued `Marker` on `DescribeFileSystems` — are two rows of it.
//!
//! `DescribeAccountPreferences` is the one read with a token member left out: its model
//! declares no `BadRequest` at all (only `InternalServerError`), and one account holds a
//! single preference per Region, so it has no page to refuse a continuation of.
//!
//! The second test is the other half of the rule: a token a page DID issue still resumes
//! the walk, so the refusal is a check against the result set rather than a blanket
//! rejection of every token.

use serde_json::json;
use service_com_amazonaws_efs_magnolioapiservice_v20150201::state;

use crate::harness::{Emulator, Reply};

/// The paginated reads the rule covers, each with the token member it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Read {
    AccessPoints,
    FileSystems,
    MountTargets,
    FileSystemTags,
    ResourceTags,
    Replications,
}

/// Every row of the operation axis.
const READS: [Read; 6] = [
    Read::AccessPoints,
    Read::FileSystems,
    Read::MountTargets,
    Read::FileSystemTags,
    Read::ResourceTags,
    Read::Replications,
];

impl Read {
    /// The input member this read's pagination token arrives on.
    fn token_member(self) -> &'static str {
        match self {
            Read::AccessPoints | Read::ResourceTags | Read::Replications => "NextToken",
            Read::FileSystems | Read::MountTargets | Read::FileSystemTags => "Marker",
        }
    }

    /// The output member the next page's token is reported in.
    fn next_token_member(self) -> &'static str {
        match self {
            Read::AccessPoints | Read::ResourceTags | Read::Replications => "NextToken",
            Read::FileSystems | Read::MountTargets | Read::FileSystemTags => "NextMarker",
        }
    }

    /// The input member that bounds the page.
    fn page_size_member(self) -> &'static str {
        match self {
            Read::AccessPoints | Read::ResourceTags | Read::Replications => "MaxResults",
            Read::FileSystems | Read::MountTargets | Read::FileSystemTags => "MaxItems",
        }
    }

    /// The output member the described entries are listed under.
    fn items_member(self) -> &'static str {
        match self {
            Read::AccessPoints => "AccessPoints",
            Read::FileSystems => "FileSystems",
            Read::MountTargets => "MountTargets",
            Read::FileSystemTags | Read::ResourceTags => "Tags",
            Read::Replications => "Replications",
        }
    }

    /// The query members this read needs before any pagination member. `DescribeMountTargets`
    /// documents that one of `FileSystemId`, `MountTargetId` or `AccessPointId` "must be
    /// included in your request", so it names the fixture's file system; the others select
    /// over the whole account.
    fn selector(self, fixture: &Fixture) -> String {
        match self {
            Read::MountTargets => format!("FileSystemId={}", fixture.file_system_id),
            _ => String::new(),
        }
    }
}

/// The resources the rows are read against: two file systems — so the file-system listing
/// has a page boundary of its own — the first of them carrying tags and access points.
struct Fixture {
    file_system_id: String,
    access_point_ids: Vec<String>,
    tag_keys: Vec<String>,
}

/// The tags the fixture's first file system holds, as `(Key, Value)` pairs.
fn fixture_tags() -> Vec<(String, String)> {
    (0..3)
        .map(|index| (format!("key-{index:02}"), format!("value-{index}")))
        .collect()
}

async fn fixture(efs: &Emulator) -> Fixture {
    let tags = fixture_tags();
    let created = efs
        .create_file_system(json!({
            "CreationToken": "pagination-token-refusal",
            "Tags": tags
                .iter()
                .map(|(key, value)| json!({ "Key": key, "Value": value }))
                .collect::<Vec<_>>(),
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "fixture: CreateFileSystem expected 201, got {} {:?}",
        created.status, created.body
    );
    let file_system_id = created.string("FileSystemId");
    efs.wait_until_available(&file_system_id).await;
    // A SECOND file system, so the account-wide file-system listing holds more than one
    // page at a page size of one.
    let second = efs.available_file_system("pagination-token-refusal-2").await;
    assert_ne!(
        second, file_system_id,
        "fixture: the two file systems must be distinct"
    );

    let mut access_point_ids = Vec::new();
    for index in 0..2 {
        let reply = efs
            .create_access_point(json!({
                "ClientToken": format!("pagination-token-refusal-{index}"),
                "FileSystemId": file_system_id,
            }))
            .await;
        assert_eq!(
            reply.status, 200,
            "fixture: CreateAccessPoint {index} expected 200, got {} {:?}",
            reply.status, reply.body
        );
        access_point_ids.push(reply.string("AccessPointId"));
    }

    Fixture {
        file_system_id,
        access_point_ids,
        tag_keys: tags.into_iter().map(|(key, _)| key).collect(),
    }
}

/// One paginated read, with `query` appended to whatever the read selects by.
async fn read_page(efs: &Emulator, read: Read, fixture: &Fixture, query: &str) -> Reply {
    let selector = read.selector(fixture);
    let query = match (selector.is_empty(), query.is_empty()) {
        (true, _) => query.to_string(),
        (false, true) => selector,
        (false, false) => format!("{selector}&{query}"),
    };
    match read {
        Read::AccessPoints => efs.describe_access_points(&query).await,
        Read::FileSystems => efs.describe_file_systems(&query).await,
        Read::MountTargets => efs.describe_mount_targets(&query).await,
        Read::Replications => efs.describe_replication_configurations(&query).await,
        // `DescribeTags` and `ListTagsForResource` bind the resource as a path label.
        Read::FileSystemTags => {
            get(efs, &format!("/2015-02-01/tags/{}", fixture.file_system_id), &query).await
        }
        Read::ResourceTags => {
            get(
                efs,
                &format!("/2015-02-01/resource-tags/{}", fixture.file_system_id),
                &query,
            )
            .await
        }
    }
}

/// `GET path` with `query` appended when there is one.
async fn get(efs: &Emulator, path: &str, query: &str) -> Reply {
    let path = if query.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{query}")
    };
    efs.send("GET", &path, None).await
}

/// One row of the token axis: a value no page of any of these reads issued.
struct TokenCase {
    case: String,
    token: String,
}

/// The token forms the rule is asserted over. Their lengths stay inside the modelled
/// `Token`/`Marker` bounds (`length 1..128`, `pattern ^.+$`), because a value outside
/// those is refused by the framework's own constraint check before a handler sees it.
fn token_table(fixture: &Fixture) -> Vec<TokenCase> {
    let first_access_point = fixture
        .access_point_ids
        .first()
        .expect("the fixture holds access points");
    let mut truncated_id = first_access_point.clone();
    truncated_id.pop();
    vec![
        TokenCase {
            case: "a string no page ever issued".to_string(),
            token: "not-a-pagination-token".to_string(),
        },
        TokenCase {
            case: "one character, the shortest value the member admits".to_string(),
            token: "0".to_string(),
        },
        TokenCase {
            case: "128 characters, the longest value the member admits".to_string(),
            token: "t".repeat(128),
        },
        TokenCase {
            case: "a well-formed file system id this account holds nothing for".to_string(),
            token: "fs-deadbeefdeadbeef".to_string(),
        },
        TokenCase {
            case: "a well-formed access point id this account holds nothing for".to_string(),
            token: "fsap-deadbeefdeadbeef".to_string(),
        },
        TokenCase {
            case: format!("the issued id {first_access_point} with its last character dropped"),
            token: truncated_id,
        },
        TokenCase {
            case: "a tag key none of these resources carries".to_string(),
            token: "key-99".to_string(),
        },
    ]
}

/// Assert one refusal: the status, the error code on both channels, the fixed sentence,
/// and that the rejected value is nowhere in the document.
fn assert_invalid_token_refusal(case: &str, token: &str, reply: &Reply) {
    assert_eq!(
        (reply.status, reply.error_type.as_deref()),
        (400, Some("BadRequest")),
        "case {case}: expected a 400 BadRequest, got {} {:?} {:?}",
        reply.status,
        reply.error_type,
        reply.body
    );
    assert_eq!(
        reply.string("ErrorCode"),
        "BadRequest",
        "case {case}: unexpected ErrorCode, got {:?}",
        reply.get("ErrorCode")
    );
    assert_eq!(
        reply.string("Message"),
        state::INVALID_PAGINATION_TOKEN_MESSAGE,
        "case {case}: expected the fixed sentence {:?}, got {:?}",
        state::INVALID_PAGINATION_TOKEN_MESSAGE,
        reply.get("Message")
    );
    // Nothing from the request is interpolated: a value this long cannot be a substring
    // of the fixed sentence by accident.
    if token.len() >= 8 {
        let document = reply.body.to_string();
        assert!(
            !document.contains(token),
            "case {case}: the refusal must not echo the rejected token {token:?}, got \
             {document}"
        );
    }
}

#[tokio::test]
async fn every_paginated_read_refuses_an_unissued_token_with_the_same_fixed_sentence() {
    let efs = Emulator::new();
    let fixture = fixture(&efs).await;

    for read in READS {
        for row in token_table(&fixture) {
            let case = format!(
                "{read:?} with {} = {:?} ({})",
                read.token_member(),
                row.token,
                row.case
            );
            let reply = read_page(
                &efs,
                read,
                &fixture,
                &format!("{}={}", read.token_member(), row.token),
            )
            .await;
            assert_invalid_token_refusal(&case, &row.token, &reply);
        }
    }
}

#[tokio::test]
async fn an_issued_token_still_resumes_the_walk_it_came_from() {
    let efs = Emulator::new();
    let fixture = fixture(&efs).await;

    // The reads whose page size the request can bound, each with more entries than one
    // page: two access points, two file systems, three tags.
    for read in [Read::AccessPoints, Read::FileSystems, Read::ResourceTags] {
        let first = read_page(
            &efs,
            read,
            &fixture,
            &format!("{}=1", read.page_size_member()),
        )
        .await;
        assert_eq!(
            first.status, 200,
            "{read:?}: the first page expected 200, got {} {:?}",
            first.status, first.body
        );
        let issued = first
            .get(read.next_token_member())
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "{read:?}: a truncated page must hand back a {}, got {:?}",
                    read.next_token_member(),
                    first.body
                )
            })
            .to_string();

        let resumed = read_page(
            &efs,
            read,
            &fixture,
            &format!("{}={issued}", read.token_member()),
        )
        .await;
        assert_eq!(
            resumed.status, 200,
            "{read:?}: the token {issued:?} this read issued must resume it, got {} {:?}",
            resumed.status, resumed.body
        );
        let resumed_items = resumed
            .get(read.items_member())
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            !resumed_items.is_empty(),
            "{read:?}: resuming from {issued:?} must report the rest of the set, got {:?}",
            resumed.body
        );

        // That same token with its last character dropped is one this read never issued,
        // so it falls under the rule above.
        let mut truncated = issued.clone();
        truncated.pop();
        let refused = read_page(
            &efs,
            read,
            &fixture,
            &format!("{}={truncated}", read.token_member()),
        )
        .await;
        assert_invalid_token_refusal(
            &format!("{read:?} with the issued token {issued:?} truncated"),
            &truncated,
            &refused,
        );
    }

    // The fixture's tag keys are what the resource-tag walk resumes by, so a key it does
    // hold is accepted where the forged ones above are not.
    let held = fixture
        .tag_keys
        .get(1)
        .expect("the fixture holds three tags")
        .clone();
    let resumed = read_page(
        &efs,
        Read::ResourceTags,
        &fixture,
        &format!("NextToken={held}"),
    )
    .await;
    assert_eq!(
        resumed.status, 200,
        "a NextToken naming a held tag key must be served, got {} {:?}",
        resumed.status, resumed.body
    );
}
