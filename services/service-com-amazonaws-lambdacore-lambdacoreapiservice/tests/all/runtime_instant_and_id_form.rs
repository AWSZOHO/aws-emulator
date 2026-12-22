// SPDX-License-Identifier: CC0-1.0

//! The FORM the customer-managed runtime tree reports its SERVICE-GENERATED values in, end to
//! end over HTTP.
//!
//! Two rules are pinned here, each over a set of inputs rather than one example:
//!
//! 1. every instant member of the tree (`Created`, `LastModified`, `PendingDeletionAt`,
//!    all of them `RuntimeTimestamp`, "a timestamp, represented as a string", with no
//!    `@timestampFormat` to read a rendering off) is written as the ISO-8601 / RFC 3339 UTC
//!    date-time this control plane reports an instant as, to the MILLISECOND
//!    (`yyyy-MM-dd'T'HH:mm:ss.SSSZ`), so one pattern parses every instant a client reads here
//!    and two of them compare as strings the way they compare as instants;
//! 2. the runtime `Id` the service assigns ("the unique identifier of the runtime") is an
//!    OPAQUE token — nothing of it can be predicted and nothing of it says in which order the
//!    store's runtimes were created, so an id minted in one run never names a resource of
//!    another run.
//!
//! The rows vary which resource of the tree (runtime, version, alias), which operation
//! reports it (the create, each `Get…`, each `Update…`, each listing, the restore), which
//! state the resource is in (active, scheduled for deletion), and which recovery window the
//! schedule was asked for. The harness is the sibling connector suite's
//! ([`crate::network_connector_lifecycle`]), so this service is driven one way.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::network_connector_lifecycle::{
    call, emulator, poll_until, signed_for, text, Answer, REGION,
};

/// The URI prefix every customer-managed runtime operation is bound under.
const PREFIX: &str = "/2026-10-01/runtimes";

/// The form every instant member of this control plane is written in, spelled here as the
/// epoch instant: `yyyy-MM-dd'T'HH:mm:ss.SSS` and the UTC designator. Each digit position of
/// the template stands for a digit, each other position for exactly the character written
/// here.
const INSTANT_TEMPLATE: &str = "1970-01-01T00:00:00.000Z";

/// The time-zone designator of that form: UTC, written as ISO-8601 / RFC 3339 designates it.
const UTC_DESIGNATOR: &str = "Z";

/// The widths of the five groups of a UUID's canonical rendering.
const TOKEN_GROUP_WIDTHS: [usize; 5] = [8, 4, 4, 4, 12];

/// Assert `rendered` is an instant written in [`INSTANT_TEMPLATE`]'s form.
fn assert_instant_form(case: &str, rendered: &str) {
    assert_eq!(
        rendered.len(),
        INSTANT_TEMPLATE.len(),
        "case {case:?}: an instant of this control plane is written as {INSTANT_TEMPLATE:?}, \
         got {rendered:?}"
    );
    for (position, (actual, template)) in rendered.chars().zip(INSTANT_TEMPLATE.chars()).enumerate()
    {
        let holds = if template.is_ascii_digit() {
            actual.is_ascii_digit()
        } else {
            actual == template
        };
        assert!(
            holds,
            "case {case:?}: position {position} of an instant written as {INSTANT_TEMPLATE:?} \
             must hold {}, got {actual:?} in {rendered:?}",
            if template.is_ascii_digit() {
                "a digit".to_string()
            } else {
                format!("{template:?}")
            }
        );
    }
    assert!(
        rendered.ends_with(UTC_DESIGNATOR),
        "case {case:?}: an instant of this control plane is written in UTC, under the \
         {UTC_DESIGNATOR:?} designator, got {rendered:?}"
    );
}

/// Assert every member of `answer` at `pointers` is an instant in that one form, and that the
/// answer reports it at all.
fn assert_instants(case: &str, answer: &Answer, pointers: &[&str]) {
    for pointer in pointers {
        let rendered = text(&answer.body, pointer);
        assert!(
            !rendered.is_empty(),
            "case {case:?}: {pointer} must be reported, got {:?}",
            answer.body
        );
        assert_instant_form(&format!("{case} {pointer}"), &rendered);
    }
}

/// Whether `id` is a runtime `Id` of the form the service mints: an opaque token and nothing
/// else, the canonical rendering of a version-4 UUID — five groups of lowercase hexadecimal of
/// widths 8-4-4-4-12, the third carrying the version digit `4` and the fourth one of the
/// variant digits `8`, `9`, `a` or `b`.
pub(crate) fn names_an_opaque_runtime_id(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.len() == TOKEN_GROUP_WIDTHS.len()
        && groups
            .iter()
            .map(|group| group.len())
            .eq(TOKEN_GROUP_WIDTHS)
        && groups
            .iter()
            .all(|group| group.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
        && groups[2].starts_with('4')
        && matches!(groups[3].as_bytes().first(), Some(b'8' | b'9' | b'a' | b'b'))
}

/// `CreateRuntime` for `name`, with `extra` merged into the request body.
async fn create_runtime(router: &MultiServiceRouter, name: &str, extra: Value) -> Answer {
    let mut request = json!({ "Name": name });
    for (key, value) in extra.as_object().cloned().unwrap_or_default() {
        request[key] = value;
    }
    call(router, "POST", PREFIX, Some(request)).await
}

/// The resource `uri` addresses once it is `ACTIVE`. Waits for the CONDITION, never for a span
/// of the wall clock.
async fn active(router: &MultiServiceRouter, uri: &str, what: &str) -> Answer {
    poll_until(
        &format!("{what} reaches ACTIVE"),
        || call(router, "GET", uri, None),
        |answer| answer.status == 200 && text(&answer.body, "/State") == "ACTIVE",
    )
    .await
}

/// A `Delete…` of the resource `uri` addresses, asking for `window` days of recovery — the
/// `RecoveryWindowInDays` every delete of this tree binds to a request HEADER, which the
/// sibling harness has no connector operation to carry.
async fn delete_with_window(
    router: &MultiServiceRouter,
    uri: &str,
    window: Option<&str>,
) -> Answer {
    let mut builder = ::http::Request::builder()
        .method("DELETE")
        .uri(uri)
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("authorization", signed_for(REGION));
    if let Some(days) = window {
        builder = builder.header("x-amzn-runtime-recovery-window-in-days", days);
    }
    let request = builder
        .body(Bytes::new())
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "DELETE {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// RULE: every `RuntimeTimestamp` member of this tree is written as the ISO-8601 / RFC 3339
/// UTC date-time this control plane reports an instant as, to the millisecond — whichever
/// resource reports it, through whichever operation, in whichever state.
#[tokio::test]
async fn every_runtime_instant_is_reported_in_the_control_plane_s_iso_8601_form() {
    let router = emulator();

    let created = create_runtime(
        &router,
        "python3.14",
        json!({ "Description": "the house runtime", "LicenseInfo": "Apache-2.0" }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "setup: CreateRuntime must succeed, got {} with {:?}",
        created.status, created.body
    );
    assert_instants("CreateRuntime", &created, &["/Created", "/LastModified"]);

    let runtime_uri = format!("{PREFIX}/python3.14");
    let read = call(&router, "GET", &runtime_uri, None).await;
    assert_eq!(
        read.status, 200,
        "setup: GetRuntime must succeed, got {} with {:?}",
        read.status, read.body
    );
    assert_instants("GetRuntime", &read, &["/Created", "/LastModified"]);

    let updated = call(
        &router,
        "PUT",
        &runtime_uri,
        Some(json!({ "Description": "the house runtime, described again" })),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "setup: UpdateRuntime must succeed, got {} with {:?}",
        updated.status, updated.body
    );
    assert_instants("UpdateRuntime", &updated, &["/Created", "/LastModified"]);

    let listed = call(&router, "GET", PREFIX, None).await;
    assert_instants(
        "ListRuntimes",
        &listed,
        &["/Items/0/Created", "/Items/0/LastModified"],
    );

    let version = call(
        &router,
        "POST",
        &format!("{PREFIX}/python3.14/versions"),
        Some(json!({
            "Name": "v1",
            "ImageUri": "123456789012.dkr.ecr.eu-west-1.amazonaws.com/runtimes:v1",
        })),
    )
    .await;
    assert_eq!(
        version.status, 201,
        "setup: CreateRuntimeVersion must succeed, got {} with {:?}",
        version.status, version.body
    );
    assert_instants("CreateRuntimeVersion", &version, &["/Created", "/LastModified"]);

    let version_uri = format!("{PREFIX}/python3.14/versions/v1");
    let settled_version = active(&router, &version_uri, "the runtime version \"v1\"").await;
    assert_instants(
        "GetRuntimeVersion",
        &settled_version,
        &["/Created", "/LastModified"],
    );

    let noted = call(
        &router,
        "PATCH",
        &version_uri,
        Some(json!({ "ReleaseNotes": "the first cut" })),
    )
    .await;
    assert_eq!(
        noted.status, 200,
        "setup: UpdateRuntimeVersion must succeed, got {} with {:?}",
        noted.status, noted.body
    );
    assert_instants("UpdateRuntimeVersion", &noted, &["/Created", "/LastModified"]);

    let listed_versions = call(
        &router,
        "GET",
        &format!("{PREFIX}/python3.14/versions"),
        None,
    )
    .await;
    assert_instants(
        "ListRuntimeVersions",
        &listed_versions,
        &["/Items/0/Created", "/Items/0/LastModified"],
    );

    let alias = call(
        &router,
        "POST",
        &format!("{PREFIX}/python3.14/aliases"),
        Some(json!({ "Name": "live", "RuntimeVersion": "v1" })),
    )
    .await;
    assert_eq!(
        alias.status, 201,
        "setup: CreateRuntimeAlias must succeed, got {} with {:?}",
        alias.status, alias.body
    );
    assert_instants("CreateRuntimeAlias", &alias, &["/Created", "/LastModified"]);

    let alias_uri = format!("{PREFIX}/python3.14/aliases/live");
    let settled_alias = active(&router, &alias_uri, "the runtime alias \"live\"").await;
    assert_instants(
        "GetRuntimeAlias",
        &settled_alias,
        &["/Created", "/LastModified"],
    );

    let moved = call(
        &router,
        "PUT",
        &alias_uri,
        Some(json!({ "RuntimeVersion": "v1", "Description": "the pointer callers consume" })),
    )
    .await;
    assert_eq!(
        moved.status, 200,
        "setup: UpdateRuntimeAlias must succeed, got {} with {:?}",
        moved.status, moved.body
    );
    assert_instants("UpdateRuntimeAlias", &moved, &["/Created", "/LastModified"]);

    let listed_aliases = call(&router, "GET", &format!("{PREFIX}/python3.14/aliases"), None).await;
    assert_instants(
        "ListRuntimeAliases",
        &listed_aliases,
        &["/Items/0/Created", "/Items/0/LastModified"],
    );

    // A runtime of its own for the runtime-level schedule: one that still parents a live child
    // cannot be scheduled at all.
    let alone = create_runtime(&router, "scheduled.alone", json!({})).await;
    assert_eq!(
        alone.status, 202,
        "setup: the second CreateRuntime must succeed, got {} with {:?}",
        alone.status, alone.body
    );

    // Each resource of the tree, scheduled for deletion: the window a request named and the
    // one it named none for. A child is released before its parent, which is the order this
    // control plane requires.
    let scheduled = [
        (
            "the alias",
            alias_uri.clone(),
            Some("7"),
            format!("{PREFIX}/python3.14/restore?RuntimeAlias=live"),
        ),
        (
            "the version",
            version_uri.clone(),
            Some("30"),
            format!("{PREFIX}/python3.14/restore?RuntimeVersion=v1"),
        ),
        (
            "the runtime itself, with no window named",
            format!("{PREFIX}/scheduled.alone"),
            None,
            format!("{PREFIX}/scheduled.alone/restore"),
        ),
    ];

    for (case, uri, window, _) in &scheduled {
        let answer = delete_with_window(&router, uri, *window).await;
        assert_eq!(
            answer.status, 202,
            "case {case:?}: the delete must be accepted, got {} with {:?}",
            answer.status, answer.body
        );

        let read = call(&router, "GET", uri, None).await;
        assert_eq!(
            text(&read.body, "/State"),
            "PENDING_DELETION",
            "case {case:?}: a scheduled resource is PENDING_DELETION, got {:?}",
            read.body
        );
        assert_instants(
            &format!("{case}, scheduled for deletion"),
            &read,
            &["/Created", "/LastModified", "/PendingDeletionAt"],
        );
    }

    for (case, _, _, restore) in scheduled.iter().rev() {
        let restored = call(&router, "POST", restore, None).await;
        assert_eq!(
            restored.status, 200,
            "case {case:?}: the restore must succeed, got {} with {:?}",
            restored.status, restored.body
        );
        assert_instants(&format!("{case}, restored"), &restored, &["/LastModified"]);
    }
}

/// RULE: the `Id` the service assigns a runtime is an opaque token — unpredictable, carrying
/// nothing of the order the store's runtimes were created in — and it is the same id on every
/// later read of that runtime.
///
/// The rows are several runtimes created in a row, each created in TWO independent emulators:
/// one store's runtimes stand for the order inside a run, the second store for another run of
/// the same workload. A store counter would make the two stores agree on every id; an opaque
/// token makes them agree on none.
#[tokio::test]
async fn a_runtime_id_is_an_opaque_token_rather_than_a_store_ordinal() {
    let first = emulator();
    let second = emulator();

    let mut minted: Vec<String> = Vec::new();
    for case in ["python3.14", "bare.runtime-1", "nodejs24.x"] {
        for (which, router) in [("one run", &first), ("another run", &second)] {
            let created = create_runtime(router, case, json!({})).await;
            assert_eq!(
                created.status, 202,
                "case {case:?} in {which}: CreateRuntime must succeed, got {} with {:?}",
                created.status, created.body
            );
        }

        let read = call(&first, "GET", &format!("{PREFIX}/{case}"), None).await;
        let id = text(&read.body, "/Id");
        let other = text(
            &call(&second, "GET", &format!("{PREFIX}/{case}"), None)
                .await
                .body,
            "/Id",
        );

        for (which, reported) in [("one run", &id), ("another run", &other)] {
            assert!(
                names_an_opaque_runtime_id(reported),
                "case {case:?} in {which}: the Id is an opaque token, got {reported:?}"
            );
        }
        assert_ne!(
            id, other,
            "case {case:?}: the same runtime created in another run carries another Id, got \
             {id:?} twice"
        );
        assert!(
            !minted.contains(&id),
            "case {case:?}: every runtime of a store carries its own Id, got {id:?} again among \
             {minted:?}"
        );

        let reread = call(&first, "GET", &format!("{PREFIX}/{case}"), None).await;
        assert_eq!(
            text(&reread.body, "/Id"),
            id,
            "case {case:?}: every read of the runtime reports the Id assigned at creation, got \
             {:?}",
            reread.body
        );

        minted.push(id);
    }
}
