// SPDX-License-Identifier: CC0-1.0

//! Projects end to end: `CreateProject` then `GetProject` over HTTP, through the same
//! `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! A create mints a project of this account and region and stores it: a generated
//! `ProjectResourceId` of the documented `proj_` form, the `ProjectArn` that id spells, the
//! display name the request carried, `status` `active` with no `archivedAt`, the
//! data-retention mode the request named — or `inherit` when it named none, which the
//! member documents — and the tags it carried. A read of EITHER spelling a
//! `ProjectIdentifier` admits (the id, the ARN) reports exactly that stored project and
//! changes nothing. A create carrying more tags than one resource may hold (the 50 tags
//! `TooManyTagsException` documents) is refused 400 `TooManyTagsException` with that one
//! sentence and stores nothing.
//!
//! # What the tables below generalise over
//!
//! [`every_created_project_is_reported_back_by_both_identifier_spellings`] drives one row
//! per combination the rule generalises over: the `name` (a one-character name, the longest
//! `ProjectName`'s `@length(1..127)` admits, one carrying spaces and non-ASCII letters), the
//! `dataRetention` (omitted, and every value `DataRetentionMode` publishes — `default`,
//! `none`, `aws_review`, `provider_data_share`, `inherit`, from
//! `smithy_query(query="shape",shape="DataRetentionMode")`) and the `tags` (absent, the
//! empty list, a few, and the whole per-resource quota). Two rows carry the SAME name, so
//! the suite also witnesses that names need not be unique — the model says they "do not have
//! to be unique" — and that each create still mints its own id.
//!
//! [`a_create_carrying_more_tags_than_a_resource_may_hold_is_refused_and_stores_nothing`]
//! drives the counts past that quota, up to the 200 entries `TagList`'s own `@length(0..200)`
//! admits, [`a_create_past_the_account_project_quota_is_refused`] the create past the
//! account's own project bound, and [`an_identifier_naming_no_project_of_this_account_is_refused`]
//! the identifiers that resolve to nothing: an id never minted, a bare word, another
//! account's ARN, and — in both spellings — a project this account really holds in ANOTHER
//! region, which the same suite then reads successfully in the region that holds it.
//!
//! The listing is the same projection seen from the other side:
//! [`a_listing_reports_every_project_through_the_projection_a_read_reports`] drives it over
//! an account with no project at all, over three projects carrying different retention
//! modes, over a page size of one (so the pages must partition it) and over each value
//! `ProjectStatus` publishes, and
//! [`a_listing_refuses_a_page_size_outside_the_published_bound_and_a_token_it_did_not_issue`]
//! over each published bound of `maxResults` and one past it.

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{emulator, label, wall_clock_seconds, Emulator, Reply, ACCOUNT, REGION};
use crate::tagging::{list_tags, listed, request_list_sentence, tag, tag_list, MAX_TAGS};

/// A region these suites do NOT sign for, so a project created in it is a project of
/// another account-region.
const OTHER_REGION: &str = "eu-central-1";

/// The most projects this account may hold, past which a create is refused with the
/// modelled `ServiceQuotaExceededException`.
const MAX_PROJECTS: usize = bedrock::state::MAX_PROJECTS_PER_ACCOUNT;

/// The URI `CreateProject` and `ListProjects` are bound to
/// (`smithy_query(query="operation",operation="CreateProject")`).
const PROJECTS_URI: &str = "/projects";

/// What a generated project id starts with: `ProjectResourceId` documents "a named
/// project's generated ID starts with `proj_`".
const ID_PREFIX: &str = "proj_";

/// How many characters that id carries after the prefix, and the alphabet they are drawn
/// from: `TaggableResourcesArn` spells a project ARN as
/// `:project/(proj_[a-z2-7]{20}|default)$`
/// (`smithy_query(query="shape",shape="TooManyTagsException")`).
const ID_SUFFIX_WIDTH: usize = 20;

/// The status a project a create mints carries: `ProjectStatus` is `[active, archived]` and
/// documents `active` as "The project has not been archived".
const STATUS_ACTIVE: &str = "active";

/// The mode a create that named none leaves the project in, as
/// `CreateProjectRequest$dataRetention` documents it.
const INHERITED_MODE: &str = "inherit";

/// The sentence a read of an identifier that names no project of this account is refused
/// with. Spelled out here rather than read off the handler, so a re-wording of it fails
/// this suite instead of following it. It carries nothing of the request: no identifier, no
/// account, no region.
const NOT_FOUND_SENTENCE: &str = "The requested project was not found.";

/// `POST /projects` with `body`.
async fn create(emulator: &Emulator, body: Value) -> Reply {
    emulator.call("POST", PROJECTS_URI, Some(body)).await
}

/// `GET /projects/{projectIdentifier}`, the identifier percent-encoded the way an SDK
/// writes it into a path label.
async fn get(emulator: &Emulator, identifier: &str) -> Reply {
    emulator
        .call(
            "GET",
            &format!("{PROJECTS_URI}/{}", label(identifier)),
            None,
        )
        .await
}

/// How many projects this account's store holds, read off the very store the handlers
/// write — so a row asserting that a REFUSED create stored nothing asserts it about the
/// store rather than about a listing.
fn stored_project_count(emulator: &Emulator) -> usize {
    let state = bedrock::state::service_state(&*emulator.engine)
        .expect("the shared engine carries this service's store");
    let count = state.lock().projects.len();
    count
}

/// `count` distinct tags, each key and value inside `TagKey`/`TagValue`'s own pattern
/// (`^[a-zA-Z0-9\s._:/=+@-]*$`).
fn many_tags(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({ "key": format!("key-{index}"), "value": format!("value-{index}") }))
            .collect(),
    )
}

/// Whether `id` is the generated project id the model's own ARN pattern spells.
fn is_generated_id(id: &str) -> bool {
    let Some(suffix) = id.strip_prefix(ID_PREFIX) else {
        return false;
    };
    suffix.chars().count() == ID_SUFFIX_WIDTH
        && suffix
            .chars()
            .all(|character| character.is_ascii_lowercase() || ('2'..='7').contains(&character))
}

/// One row of the create table.
struct Row {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The `name` the create carries.
    name: String,
    /// The `dataRetention.mode` it carries, or `None` when it carries no `dataRetention`.
    mode: Option<&'static str>,
    /// The `tags` it carries, or `None` when it carries none.
    tags: Option<Value>,
}

/// The rows the create table is driven over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the shortest name, nothing else",
            name: "a".to_string(),
            mode: None,
            tags: None,
        },
        Row {
            case: "the longest name ProjectName admits",
            name: "n".repeat(127),
            mode: Some("inherit"),
            tags: None,
        },
        Row {
            case: "a name carrying spaces and non-ASCII letters",
            name: "projet de données 2026".to_string(),
            mode: Some("default"),
            tags: Some(tag_list(&[("owner", "platform")])),
        },
        Row {
            case: "zero data retention and several tags",
            name: "shared name".to_string(),
            mode: Some("none"),
            tags: Some(tag_list(&[
                ("owner", "platform"),
                ("cost-centre", "4711"),
                ("stage", "test"),
            ])),
        },
        Row {
            case: "the same name again, with an empty tag list",
            name: "shared name".to_string(),
            mode: Some("aws_review"),
            tags: Some(json!([])),
        },
        Row {
            case: "the whole per-resource tag quota",
            name: "fully tagged".to_string(),
            mode: Some("provider_data_share"),
            tags: Some(many_tags(MAX_TAGS)),
        },
    ]
}

/// The request body one row carries.
fn body(row: &Row) -> Value {
    let mut request = json!({ "name": row.name });
    if let Some(mode) = row.mode {
        request["dataRetention"] = json!({ "mode": mode });
    }
    if let Some(tags) = row.tags.clone() {
        request["tags"] = tags;
    }
    request
}

#[tokio::test]
async fn every_created_project_is_reported_back_by_both_identifier_spellings() {
    let emulator = emulator();
    let mut minted: Vec<String> = Vec::new();

    for row in rows() {
        let case = row.case;
        let before = wall_clock_seconds();
        let created = create(&emulator, body(&row)).await;
        let after = wall_clock_seconds();
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateProject must answer 200, got {} {:?}",
            created.status, created.body
        );

        let id = created.text("id");
        assert!(
            is_generated_id(&id),
            "case {case:?}: a generated project id is {ID_PREFIX:?} and {ID_SUFFIX_WIDTH} \
             characters of [a-z2-7], got {id:?}"
        );
        assert!(
            !minted.contains(&id),
            "case {case:?}: every create mints its own id, got {id:?} again among {minted:?}"
        );
        minted.push(id.clone());

        let arn = created.text("arn");
        let expected_arn = format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:project/{id}");
        assert_eq!(
            arn, expected_arn,
            "case {case:?}: expected the ARN {expected_arn:?}, got {arn:?}"
        );
        assert_eq!(
            created.text("name"),
            row.name,
            "case {case:?}: the create must report the name it stored, got {:?}",
            created.get("name")
        );
        assert_eq!(
            created.text("status"),
            STATUS_ACTIVE,
            "case {case:?}: a created project is {STATUS_ACTIVE:?}, got {:?}",
            created.get("status")
        );
        assert_eq!(
            created.get("archivedAt"),
            Value::Null,
            "case {case:?}: nothing has archived the project, so there is no archivedAt, \
             got {:?}",
            created.body
        );
        let expected_mode = row.mode.unwrap_or(INHERITED_MODE);
        assert_eq!(
            created.get("dataRetention"),
            json!({ "mode": expected_mode }),
            "case {case:?}: expected the mode {expected_mode:?}, got {:?}",
            created.get("dataRetention")
        );
        let created_at = created.text("createdAt");
        let created_seconds = created.instant("createdAt");
        assert!(
            created_seconds >= before - 1.0 && created_seconds <= after + 1.0,
            "case {case:?}: createdAt must be the instant of the create, expected within \
             [{before}, {after}], got {created_seconds}"
        );

        // Either spelling a `ProjectIdentifier` admits reports the SAME stored project, and
        // reading it twice reports it unchanged: GetProject is @readonly.
        for (spelling, identifier) in [("the id", id.as_str()), ("the ARN", arn.as_str())] {
            for attempt in 1..=2 {
                let read = get(&emulator, identifier).await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?} by {spelling} attempt {attempt}: GetProject must answer 200, \
                     got {} {:?}",
                    read.status, read.body
                );
                assert_eq!(
                    read.body, created.body,
                    "case {case:?} by {spelling} attempt {attempt}: expected the read to report \
                     the created project {:?}, got {:?}",
                    created.body, read.body
                );
                assert_eq!(
                    read.text("createdAt"),
                    created_at,
                    "case {case:?} by {spelling} attempt {attempt}: expected the creation \
                     instant {created_at:?}, got {:?}",
                    read.get("createdAt")
                );
            }
        }
    }
}

#[tokio::test]
async fn the_tags_a_create_carried_are_the_tags_a_tagging_call_reads() {
    // One copy of a project's tags: the list the create filled is the list a tagging call
    // reads and writes, so a pair added later joins the ones the create carried.
    let emulator = emulator();
    let carried = [("owner", "platform"), ("stage", "test")];
    let created = create(
        &emulator,
        json!({ "name": "tagged project", "tags": tag_list(&carried) }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the create must answer 200, got {} {:?}",
        created.status, created.body
    );
    let arn = created.text("arn");

    let mut reported = listed("a created project's own tags", &list_tags(&emulator, &arn).await);
    reported.sort();
    let mut expected: Vec<(String, String)> = carried
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    expected.sort();
    assert_eq!(
        reported, expected,
        "case a created project's own tags: expected {expected:?}, got {reported:?}"
    );

    let added = tag(&emulator, &arn, tag_list(&[("added", "later")])).await;
    assert_eq!(
        added.status, 200,
        "case a later tagging call: TagResource must answer 200, got {} {:?}",
        added.status, added.body
    );
    let mut after = listed("a later tagging call", &list_tags(&emulator, &arn).await);
    after.sort();
    expected.push(("added".to_string(), "later".to_string()));
    expected.sort();
    assert_eq!(
        after, expected,
        "case a later tagging call: expected {expected:?}, got {after:?}"
    );
}

#[tokio::test]
async fn a_create_carrying_more_tags_than_a_resource_may_hold_is_refused_and_stores_nothing() {
    // (case, how many tags the create carries) — one key past the bound, several past it,
    // and the 200 entries `TagList`'s own @length(0..200) admits, which is the most a
    // request can carry at all.
    let refused: &[(&str, usize)] = &[
        ("one tag past the bound", MAX_TAGS + 1),
        ("ten tags past the bound", MAX_TAGS + 10),
        ("the longest TagList the model admits", 200),
    ];

    let emulator = emulator();
    for (case, count) in refused {
        let held = stored_project_count(&emulator);
        let reply = create(
            &emulator,
            json!({ "name": format!("over quota {count}"), "tags": many_tags(*count) }),
        )
        .await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: a create past the tag quota is refused 400, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some("TooManyTagsException"),
            "case {case:?}: the tag quota is reported as TooManyTagsException, got {:?}",
            reply.error
        );
        assert_eq!(
            reply.text("message"),
            request_list_sentence(),
            "case {case:?}: expected the sentence {:?}, got {:?}",
            request_list_sentence(),
            reply.get("message")
        );
        assert_eq!(
            reply.get("resourceName"),
            Value::Null,
            "case {case:?}: the refusal names no resource — there is none yet — got {:?}",
            reply.body
        );
        assert_eq!(
            stored_project_count(&emulator),
            held,
            "case {case:?}: a refused create must store nothing"
        );
    }

    // And the bound itself is admitted, so the refusals above are about the count past it
    // rather than about tags at all.
    let accepted = create(
        &emulator,
        json!({ "name": "at the bound", "tags": many_tags(MAX_TAGS) }),
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "case at the bound: a create carrying the whole quota must answer 200, got {} {:?}",
        accepted.status, accepted.body
    );
}

#[tokio::test]
async fn a_create_past_the_account_project_quota_is_refused() {
    // The quota is what bounds this part of the store, since a project name is no index:
    // the account's last admitted project is the one at the bound, and the next create is
    // refused however it is named.
    let emulator = emulator();
    for index in 0..MAX_PROJECTS {
        let reply = create(&emulator, json!({ "name": format!("quota filler {index}") })).await;
        assert_eq!(
            reply.status, 200,
            "case project {index} of the quota: CreateProject must answer 200, got {} {:?}",
            reply.status, reply.body
        );
    }

    for case in ["the first create past the quota", "and the one after it"] {
        let refused = create(&emulator, json!({ "name": "one project too many" })).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: a create past the quota is refused 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error.as_deref(),
            Some("ServiceQuotaExceededException"),
            "case {case:?}: the account quota is reported as ServiceQuotaExceededException, \
             got {:?}",
            refused.error
        );
        assert!(
            refused.text("message").contains(&MAX_PROJECTS.to_string()),
            "case {case:?}: the refusal states the bound it reports, got {:?}",
            refused.get("message")
        );
        assert_eq!(
            stored_project_count(&emulator),
            MAX_PROJECTS,
            "case {case:?}: a refused create must store nothing"
        );
    }
}

/// `GET /projects` with `query` appended (empty for no query at all).
async fn list(emulator: &Emulator, query: &str) -> Reply {
    emulator
        .call("GET", &format!("{PROJECTS_URI}{query}"), None)
        .await
}

/// The summaries a listing reported, in the order it reported them.
fn summaries(case: &str, reply: &Reply) -> Vec<Value> {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListProjects must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("projectSummaries")
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: projectSummaries is @required and admits zero entries, so it is \
                 a present array, got {:?}",
                reply.body
            )
        })
        .clone()
}

#[tokio::test]
async fn a_listing_reports_every_project_through_the_projection_a_read_reports() {
    let emulator = emulator();

    // No project yet: the member is @required and the list admits zero entries, so an
    // account with none reports the empty list rather than omitting it, and pages no
    // further.
    let empty = list(&emulator, "").await;
    assert!(
        summaries("no project at all", &empty).is_empty(),
        "case no project at all: expected no summary, got {:?}",
        empty.body
    );
    assert_eq!(
        empty.get("nextToken"),
        Value::Null,
        "case no project at all: an exhausted listing hands back no nextToken, got {:?}",
        empty.body
    );

    // Three projects, each carrying a different data-retention mode, so a summary that
    // reported another project's record would be caught.
    let mut read_bodies: Vec<Value> = Vec::new();
    for (index, mode) in ["inherit", "none", "aws_review"].iter().enumerate() {
        let created = create(
            &emulator,
            json!({ "name": format!("listed project {index}"), "dataRetention": { "mode": mode } }),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case setup {index}: CreateProject must answer 200, got {} {:?}",
            created.status, created.body
        );
        let read = get(&emulator, &created.text("id")).await;
        assert_eq!(
            read.status, 200,
            "case setup {index}: GetProject must answer 200, got {} {:?}",
            read.status, read.body
        );
        read_bodies.push(read.body);
    }

    // A summary carries the same record a read does: the listing is a projection of the
    // very projects the reads report, so the two agree member for member.
    let listed_rows = summaries("every project", &list(&emulator, "").await);
    assert_eq!(
        listed_rows.len(),
        read_bodies.len(),
        "case every project: expected {} summaries, got {listed_rows:?}",
        read_bodies.len()
    );
    for body in &read_bodies {
        assert!(
            listed_rows.contains(body),
            "case every project: expected the listing to report the read projection {body:?}, \
             got {listed_rows:?}"
        );
    }

    // Paged one row at a time, the pages partition the listing: every project once, in the
    // order the listing reports them, and the walk ends.
    let mut walked: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    for page in 0..=read_bodies.len() {
        let query = match token.as_deref() {
            Some(cursor) => format!("?maxResults=1&nextToken={}", label(cursor)),
            None => "?maxResults=1".to_string(),
        };
        let reply = list(&emulator, &query).await;
        let rows = summaries(&format!("page {page}"), &reply);
        assert!(
            rows.len() <= 1,
            "case page {page}: a page of one carries at most one summary, got {rows:?}"
        );
        walked.extend(rows);
        token = reply.get("nextToken").as_str().map(ToString::to_string);
        if token.is_none() {
            break;
        }
    }
    assert_eq!(
        walked, listed_rows,
        "case the paged walk: expected the pages to partition the listing {listed_rows:?}, \
         got {walked:?}"
    );

    // The status filter follows the status the projects actually hold: every one of them is
    // active, and none is archived.
    let active = summaries("statusFilter=active", &list(&emulator, "?statusFilter=active").await);
    assert_eq!(
        active, listed_rows,
        "case statusFilter=active: expected every project, got {active:?}"
    );
    let archived = summaries(
        "statusFilter=archived",
        &list(&emulator, "?statusFilter=archived").await,
    );
    assert!(
        archived.is_empty(),
        "case statusFilter=archived: nothing has archived a project, got {archived:?}"
    );
}

#[tokio::test]
async fn a_listing_refuses_a_page_size_outside_the_published_bound_and_a_token_it_did_not_issue() {
    let emulator = emulator();
    let created = create(&emulator, json!({ "name": "bounded listing" })).await;
    assert_eq!(
        created.status, 200,
        "the fixture create must answer 200, got {} {:?}",
        created.status, created.body
    );

    // `ProjectMaxResults` is @range(1..100), so each published bound is admitted and a
    // value one past either of them is refused.
    for admitted in ["?maxResults=1", "?maxResults=100"] {
        let reply = list(&emulator, admitted).await;
        assert_eq!(
            reply.status, 200,
            "case {admitted:?}: a page size inside the bound must answer 200, got {} {:?}",
            reply.status, reply.body
        );
    }
    for refused in ["?maxResults=0", "?maxResults=101"] {
        let reply = list(&emulator, refused).await;
        assert_eq!(
            reply.status, 400,
            "case {refused:?}: a page size outside @range(1..100) is refused 400, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some("ValidationException"),
            "case {refused:?}: a constraint violation is a ValidationException, got {:?}",
            reply.error
        );
    }

    // A token this listing did not issue is refused rather than read as some other page.
    let reply = list(&emulator, "?nextToken=not-a-cursor").await;
    assert_eq!(
        reply.status, 400,
        "case a foreign nextToken: it is refused 400, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error.as_deref(),
        Some("ValidationException"),
        "case a foreign nextToken: it is a ValidationException, got {:?}",
        reply.error
    );
}

#[tokio::test]
async fn an_identifier_naming_no_project_of_this_account_is_refused() {
    let emulator = emulator();
    // A project this account DOES hold, so each refusal is checked against a store that is
    // not empty.
    let created = create(&emulator, json!({ "name": "the one project" })).await;
    assert_eq!(
        created.status, 200,
        "the fixture create must answer 200, got {} {:?}",
        created.status, created.body
    );
    let held_id = created.text("id");

    // A project of ANOTHER region, addressed here by the very ARN its create minted: the
    // identifier resolves a project only in the region the request addresses, so this one
    // names no project of this request's region even though the store holds it.
    let elsewhere = emulator
        .call_in_region(
            OTHER_REGION,
            "POST",
            PROJECTS_URI,
            Some(json!({ "name": "a project of another region" })),
        )
        .await;
    assert_eq!(
        elsewhere.status, 200,
        "the fixture create in {OTHER_REGION} must answer 200, got {} {:?}",
        elsewhere.status, elsewhere.body
    );
    let foreign_arn = elsewhere.text("arn");
    let foreign_id = elsewhere.text("id");

    // (case, the identifier the read carries) — every value is inside `ProjectIdentifier`'s
    // own pattern, so each one reaches the handler. This service reads an ARN's region
    // itself only for the resource types it validates that way, and a project is not one of
    // them, so a foreign region's project ARN simply names no project here.
    let missing: &[(&str, String)] = &[
        (
            "an id of the generated form that was never minted",
            format!("{ID_PREFIX}{}", "a".repeat(ID_SUFFIX_WIDTH)),
        ),
        ("a bare word that is no project id", "nosuchproject".to_string()),
        (
            "this account's project ARN in another region",
            format!("arn:aws:bedrock:{OTHER_REGION}:{ACCOUNT}:project/{held_id}"),
        ),
        (
            "the ARN of a project this account holds in another region",
            foreign_arn.clone(),
        ),
        (
            "the id of a project this account holds in another region",
            foreign_id.clone(),
        ),
        (
            "another account's project ARN",
            format!("arn:aws:bedrock:{REGION}:111111111111:project/{held_id}"),
        ),
    ];

    for (case, identifier) in missing {
        let reply = get(&emulator, identifier).await;
        assert_eq!(
            reply.status, 404,
            "case {case:?}: an identifier naming no project is refused 404, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case:?}: a missing project is a ResourceNotFoundException, got {:?}",
            reply.error
        );
        assert_eq!(
            reply.text("message"),
            NOT_FOUND_SENTENCE,
            "case {case:?}: expected the sentence {NOT_FOUND_SENTENCE:?}, got {:?}",
            reply.get("message")
        );
    }

    // The project this account does hold is still readable, so the rows above refused the
    // identifier rather than the operation — and the one of another region is readable
    // THERE, so it was the region that decided those rows and not a missing record.
    let read = get(&emulator, &held_id).await;
    assert_eq!(
        read.status, 200,
        "case the held project: GetProject must still answer 200, got {} {:?}",
        read.status, read.body
    );
    let there = emulator
        .call_in_region(
            OTHER_REGION,
            "GET",
            &format!("{PROJECTS_URI}/{}", label(&foreign_arn)),
            None,
        )
        .await;
    assert_eq!(
        there.status, 200,
        "case the project of another region, read there: GetProject must answer 200, got {} {:?}",
        there.status, there.body
    );
    assert_eq!(
        there.text("arn"),
        foreign_arn,
        "case the project of another region, read there: expected {foreign_arn:?}, got {:?}",
        there.get("arn")
    );
}
