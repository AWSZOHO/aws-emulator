// SPDX-License-Identifier: CC0-1.0

//! What a REPORT of a repository carries for `Repository$repositoryUri`: the value that
//! repository was PUBLISHED at, read back from the record its registry keeps, and never a value
//! composed again from the endpoint the report itself arrived at.
//!
//! The rule under test: **`Repository$repositoryUri` is the authority the repository's own
//! registry was published at — ONE authority, recorded for that registry the first time one was
//! published — followed by a single path segment that is exactly `Repository$repositoryName`,
//! and every operation that reports a repository reports that one value, whatever endpoint the
//! reporting call arrived at.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations": a client splits the value on the FIRST `/`, dials what is
//! ahead of it as the registry and asks that registry for the path — so the value a read reports
//! has to be the value the repository was published at, or a client that discovered the
//! repository through a read holds a different address from the one the create handed out and
//! the two cannot be compared, cached or pinned. `DescribeRepositories` is the documented
//! discovery path for an existing repository's push and pull address, so it is the read this
//! turns on.
//!
//! The class the rule generalises over is the repository crossed with the endpoint the reporting
//! call arrives at: the rows span the Regions of four partitions, the name forms
//! `RepositoryName`'s pattern allows, every operation that reports a `Repository`
//! (`CreateRepository`, `DescribeRepositories` by name and as a page, `DeleteRepository`) and
//! four arrival endpoints, including arrivals this emulator answers registry requests at. The
//! expected value is read out of the ENGINE's own record of what that registry was published at
//! and out of the create's own answer, never spelled here, so a value taken from the arrival
//! endpoint, from the account or from the Region of the host a caller addressed fails these
//! rows.
//!
//! The second test holds the case the record is for: a registry this emulator opened no socket
//! of its own for, where the authority is composed over the endpoint the publishing call reached
//! this emulator on. Reports of such a repository carry the authority its create published, not
//! one derived again from each reader's own arrival endpoint.
//!
//! Siblings: `crate::repository_uri_registry_layout` reads the layout off the response that
//! carries it, `crate::published_registry_address` holds what the published authority SERVES,
//! and `crate::cached_repository_uri_is_origin_independent` holds the same independence for a
//! pull through cache mirror.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    at, dialled_repository_reference, emulator_with_engine, ok_addressed_to,
    published_registry_authority,
};

/// The Regions the rows hold repositories in: one of four partitions, so a value that took the
/// Region from anywhere but the record shows up here. None is the Region this crate's harness
/// signs for by default.
const HOLDING_REGIONS: [&str; 4] = ["us-west-2", "ap-southeast-2", "us-gov-east-1", "cn-north-1"];

/// The repository names the rows span, which are the forms `RepositoryName`'s pattern allows —
/// `^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$` with
/// `@length(min: 2, max: 256)` — the shortest the pattern admits, a plain name, a namespaced
/// one and one carrying the separators the pattern allows:
///
/// ```text
/// smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
/// ```
const REPOSITORY_NAMES: [&str; 4] = ["ab", "app", "team/app", "a.b_c--d"];

/// The endpoints the rows make their calls arrive at. Each is an address this emulator answers
/// registry requests at, and the ports differ, so a value composed from the arrival endpoint
/// rather than read from the record differs between the create and each read.
const ARRIVAL_ENDPOINTS: [&str; 4] = [
    "127.0.0.1:9297",
    "127.0.0.1:40001",
    "localhost:40002",
    "127.0.0.1:40003",
];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// The repository an ECR repository ARN names: everything after the `repository/` of
/// `arn:<partition>:ecr:<region>:<account>:repository/<name>`.
fn arn_repository(case: &str, arn: &str) -> String {
    arn.split_once(":repository/")
        .map(|(_prefix, repository)| repository.to_string())
        .unwrap_or_else(|| panic!("case {case:?}: {arn:?} names no repository"))
}

/// Call one operation of this service in `region`, addressed to `host` — the arrival endpoint
/// the rows vary, through the harness's own reading of such a call
/// ([`crate::wire::ok_addressed_to`]), so nothing here hand-builds a request.
async fn call_at(
    router: &MultiServiceRouter,
    case: &str,
    host: &str,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    ok_addressed_to(router, case, host, region, operation, body).await
}

/// Assert the `Repository` at `pointer` in `body` reports `name` at `published` — the value the
/// create published — and that the value is still ONE authority followed by exactly that
/// repository's name, as a client splits it.
fn assert_reported_uri(case: &str, body: &Value, pointer: &str, name: &str, published: &str) {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    assert_eq!(
        uri, published,
        "case {case:?}: expected {pointer} to report the URI this repository was published at, \
         {published:?}, got {uri:?}"
    );
    let (authority, path) = dialled_repository_reference(case, &uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected everything after the first `/` of {uri:?} to be the repository \
         name {name:?}, got {path:?}"
    );
    assert!(
        !authority.contains('/'),
        "case {case:?}: expected ONE authority ahead of the repository name in {uri:?}, got \
         {authority:?}"
    );
    // The same name is reported beside the value by the members modelled for that identity, so
    // the path a client takes the repository from and the members a client reads it from cannot
    // disagree.
    let reported_name = text(case, body, &format!("{pointer}/repositoryName"));
    assert_eq!(
        path, reported_name,
        "case {case:?}: expected the path of {uri:?} to be the reported repositoryName \
         {reported_name:?}, got {path:?}"
    );
    let arn_name = arn_repository(case, &text(case, body, &format!("{pointer}/repositoryArn")));
    assert_eq!(
        path, arn_name,
        "case {case:?}: expected the path of {uri:?} to be the repository its ARN names \
         {arn_name:?}, got {path:?}"
    );
}

/// Create `name` in `region` through `created_at`, then report it back through every operation
/// that reports a `Repository`, each arriving at a DIFFERENT endpoint, and assert all of them
/// carry the URI the create published.
async fn assert_one_published_uri(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    name: &str,
) -> String {
    let created = call_at(
        router,
        case,
        ARRIVAL_ENDPOINTS[0],
        region,
        "CreateRepository",
        &json!({"repositoryName": name}),
    )
    .await;
    let published = text(case, &created, "/repository/repositoryUri");
    assert_reported_uri(case, &created, "/repository", name, &published);

    // The documented discovery path, by name and as a page, each arriving somewhere else.
    let described = call_at(
        router,
        case,
        ARRIVAL_ENDPOINTS[1],
        region,
        "DescribeRepositories",
        &json!({"repositoryNames": [name]}),
    )
    .await;
    assert_reported_uri(case, &described, "/repositories/0", name, &published);

    let listed = call_at(
        router,
        case,
        ARRIVAL_ENDPOINTS[2],
        region,
        "DescribeRepositories",
        &json!({}),
    )
    .await;
    assert_reported_uri(case, &listed, "/repositories/0", name, &published);

    // The delete echoes the repository it removed, which is the last report of it.
    let removed = call_at(
        router,
        case,
        ARRIVAL_ENDPOINTS[3],
        region,
        "DeleteRepository",
        &json!({"repositoryName": name}),
    )
    .await;
    assert_reported_uri(case, &removed, "/repository", name, &published);

    published
}

// ---------------------------------------------------------------------------
// RULE: every operation that reports a repository reports the URI that repository was published
// at — the authority recorded for its registry followed by exactly its own name — whatever
// endpoint the reporting call arrived at.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_report_of_a_repository_carries_the_uri_its_create_published() {
    for region in HOLDING_REGIONS {
        for name in REPOSITORY_NAMES {
            let (router, engine) = emulator_with_engine();
            let case = format!("{region}, repository {name}");

            let published = assert_one_published_uri(&router, &case, region, name).await;

            // The authority ahead of the name is the one the engine RECORDED for that registry,
            // so what is reported is read from the record rather than composed per call.
            let (authority, _path) = dialled_repository_reference(&case, &published);
            let recorded = published_registry_authority(&engine, region);
            assert_eq!(
                authority, recorded,
                "case {case:?}: expected {published:?} to carry the authority recorded for the \
                 registry this account owns in {region:?}, {recorded:?}, got {authority:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE, for a registry this emulator opened no socket of its own for: the authority its
// repositories are published at is recorded when the first of them is published, and every
// later report carries that recorded value rather than one derived again from the endpoint the
// report arrived at.
// ---------------------------------------------------------------------------

/// Driven on a runtime with NO IO driver, which is a runtime no socket can be bound on — what a
/// host process that drives this emulator in process may hand a request. The registry then has
/// no socket of its own and its authority is composed over the endpoint the publishing call
/// reached this emulator on, which is the case the record exists for: the rows read the
/// repository back through endpoints with other ports, so a value re-derived per call differs
/// from the create's.
#[test]
fn a_registry_with_no_socket_of_its_own_publishes_one_authority_for_every_report() {
    let runtime = ::tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("a runtime with no IO driver builds");
    runtime.block_on(async {
        for region in HOLDING_REGIONS {
            for name in REPOSITORY_NAMES {
                let (router, engine) = emulator_with_engine();
                let case = format!("no socket of its own, {region}, repository {name}");

                let published = assert_one_published_uri(&router, &case, region, name).await;

                // The row exercised the case it is for: nothing bound a socket for this
                // registry, so the authority above cannot have come from one.
                let state =
                    service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::state::service_state(
                        &*engine,
                    )
                    .expect("the ecr store is reachable");
                let sockets = state.lock().registry_sockets.len();
                assert_eq!(
                    sockets, 0,
                    "case {case:?}: expected a runtime with no IO driver to leave this registry \
                     without a socket of its own, got {sockets} open"
                );

                // And it is the RECORD every report read, not the endpoint each one arrived at.
                let recorded = published_registry_authority(&engine, region);
                let (authority, _path) = dialled_repository_reference(&case, &published);
                assert_eq!(
                    authority, recorded,
                    "case {case:?}: expected {published:?} to carry the authority recorded for \
                     this registry, {recorded:?}, got {authority:?}"
                );
            }
        }
    });
}
