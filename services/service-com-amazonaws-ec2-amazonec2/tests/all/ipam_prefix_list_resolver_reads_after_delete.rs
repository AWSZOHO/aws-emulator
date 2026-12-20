// SPDX-License-Identifier: CC0-1.0

//! What the READS of the IPAM prefix-list-resolver family report, driven over the wire the
//! service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=…`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rules under test:
//!
//! * a resolver reports the status of its most recent version creation for the whole of that
//!   creation's life: "the status for the last time a version was created"
//!   (`IpamPrefixListResolver$LastVersionCreationStatus`, the
//!   `IpamPrefixListResolverVersionCreationStatus` catalog
//!   `smithy_query(query="shape",shape="IpamPrefixListResolverVersionCreationStatus")`) is the
//!   in-flight member from the create that starts the first version build onwards, and the
//!   terminal one once the clock has settled that build, at which point "the status message for
//!   the last time a version was created" (`$LastVersionCreationStatusMessage`) names the version
//!   it created — so a client polling for the build's outcome watches the member MOVE rather
//!   than appear out of nothing;
//! * a resource of this family whose deletion has SETTLED is one the account no longer holds, so
//!   no read reports it: a describe scoped to its id is refused with that resource's own
//!   `NotFound` code and the fixed sentence the describes of this family word that refusal with,
//!   and a describe naming no id leaves it out of the set while still reporting the siblings the
//!   delete did not name.
//!
//! Each row is a distinct input along what those rules generalise over: which address family the
//! resolver holds, how many CIDR selection rules and tags it was created with, whether its target
//! tracks the prefix list's latest version or is pinned to one, and which of the two resources of
//! the family the delete takes away. No row is the specification.

use std::time::{Duration, Instant};

use ec2::state::{
    ADDRESS_FAMILY_IPV4, ADDRESS_FAMILY_IPV6, FIRST_IPAM_PREFIX_LIST_RESOLVER_VERSION,
    FIRST_PREFIX_LIST_VERSION, INVALID_IPAM_PREFIX_LIST_RESOLVER_ID_NOT_FOUND,
    INVALID_IPAM_PREFIX_LIST_RESOLVER_TARGET_ID_NOT_FOUND,
    IPAM_PREFIX_LIST_RESOLVER_REFUSAL_NAME, IPAM_PREFIX_LIST_RESOLVER_TARGET_REFUSAL_NAME,
    IPAM_PREFIX_LIST_RESOLVER_VERSION_CREATION_PENDING,
    IPAM_PREFIX_LIST_RESOLVER_VERSION_CREATION_SUCCESS, IPAM_STATE_CREATE_COMPLETE,
    IPAM_STATE_CREATE_IN_PROGRESS, PREFIX_LIST_ADDRESS_FAMILY_IPV4,
    RESOURCE_TYPE_IPAM_PREFIX_LIST_RESOLVER, TRANSITION_DELAY,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message, indexed};
use super::wire::{Param, param};

/// The Region every call here is signed for, which is therefore each IPAM's home Region and the
/// Region every prefix list lives in.
const REGION: &str = "us-east-1";

const CREATE_RESOLVER: &str = "CreateIpamPrefixListResolver";
const DESCRIBE_RESOLVERS: &str = "DescribeIpamPrefixListResolvers";
const DELETE_RESOLVER: &str = "DeleteIpamPrefixListResolver";
const CREATE_TARGET: &str = "CreateIpamPrefixListResolverTarget";
const DESCRIBE_TARGETS: &str = "DescribeIpamPrefixListResolverTargets";
const DELETE_TARGET: &str = "DeleteIpamPrefixListResolverTarget";

/// One rule type of the modelled catalog
/// (`ec2::ops::types::IPAM_PREFIX_LIST_RESOLVER_RULE_TYPE_VALUES`), used to give a resolver CIDR
/// selection rules of its own.
const RULE_TYPE_STATIC_CIDR: &str = "static-cidr";

/// How often a wait below looks again at the condition it is waiting for.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How long any of those waits may go on for: many times the span the store owes a transition, so
/// a loaded host has room and nothing here is bounded by how fast this one runs.
fn polling_deadline() -> Instant {
    Instant::now() + TRANSITION_DELAY * 60
}

/// The emulator the suites drive, as the shared harness builds it.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One `action` call signed for [`REGION`].
async fn invoke(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = invoke(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a body, or a panic naming the case.
fn first(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// One IPAM, through the operation that owns it: the id a resolver create names it by, and one
/// of the scopes it came up with, which a CIDR selection rule may select from.
async fn create_ipam(case: &str, router: &MultiServiceRouter) -> (String, String) {
    let body = ok(case, router, "CreateIpam", &[]).await;
    (
        first(case, &body, "ipamId"),
        first(case, &body, "privateDefaultScopeId"),
    )
}

/// One customer-managed prefix list carrying one entry, as its id.
async fn create_prefix_list(case: &str, router: &MultiServiceRouter, name: &str) -> String {
    let body = ok(
        case,
        router,
        "CreateManagedPrefixList",
        &[
            param("PrefixListName", name),
            param("AddressFamily", PREFIX_LIST_ADDRESS_FAMILY_IPV4),
            param("MaxEntries", "5"),
            param("Entry.1.Cidr", "10.0.0.0/24"),
        ],
    )
    .await;
    first(case, &body, "prefixListId")
}

/// The form fields for one `ipam-prefix-list-resolver` tag specification over `tags`.
fn tag_params(tags: &[(&str, &str)]) -> Vec<Param> {
    let mut params = Vec::new();
    if tags.is_empty() {
        return params;
    }
    params.push(param(
        "TagSpecification.1.ResourceType",
        RESOURCE_TYPE_IPAM_PREFIX_LIST_RESOLVER,
    ));
    for (nth, (key, value)) in tags.iter().enumerate() {
        params.push(param(&format!("TagSpecification.1.Tag.{}.Key", nth + 1), key));
        params.push(param(
            &format!("TagSpecification.1.Tag.{}.Value", nth + 1),
            value,
        ));
    }
    params
}

/// The form fields for `rules` CIDR selection rules selecting from `scope_id`.
fn rule_params(scope_id: &str, rules: usize) -> Vec<Param> {
    let mut params = Vec::new();
    for nth in 1..=rules {
        params.push(param(
            &format!("Rule.{nth}.IpamScopeId"),
            scope_id,
        ));
        params.push(param(
            &format!("Rule.{nth}.RuleType"),
            RULE_TYPE_STATIC_CIDR,
        ));
        params.push(param(
            &format!("Rule.{nth}.StaticCidr"),
            &format!("10.{nth}.0.0/16"),
        ));
    }
    params
}

/// The status and the message the resolver `resolver_id` reports for its last version creation,
/// as the describe reports them now.
async fn reported_version_outcome(
    case: &str,
    router: &MultiServiceRouter,
    resolver_id: &str,
) -> (Option<String>, Option<String>) {
    let body = ok(
        case,
        router,
        DESCRIBE_RESOLVERS,
        &indexed("IpamPrefixListResolverId", &[resolver_id]),
    )
    .await;
    (
        element(&body, "lastVersionCreationStatus"),
        element(&body, "lastVersionCreationStatusMessage"),
    )
}

/// Look at the describe for `resolver_id` until it reports `wanted` as the resolver's state.
async fn until_the_resolver_reports(
    case: &str,
    router: &MultiServiceRouter,
    resolver_id: &str,
    wanted: &str,
) {
    let deadline = polling_deadline();
    loop {
        let body = ok(
            case,
            router,
            DESCRIBE_RESOLVERS,
            &indexed("IpamPrefixListResolverId", &[resolver_id]),
        )
        .await;
        let state = element(&body, "state").unwrap_or_default();
        if state == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {resolver_id} to reach {wanted:?}, it is {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look at the describe `action`, scoped to `id` through the `id_parameter` list, until it is
/// REFUSED, and answer the body it refused with.
///
/// The wait is for that CONDITION — looked at again until it holds or a generous deadline passes
/// — because the clock, not a later call, is what settles the deletion.
async fn until_the_describe_refuses(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    id_parameter: &str,
    id: &str,
) -> String {
    let deadline = polling_deadline();
    loop {
        let (status, body) = invoke(router, action, &indexed(id_parameter, &[id])).await;
        if status == 400 {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {action} to stop reporting {id}, it answered {status} with \
             body {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row of the table: the shape of the resolver and of the target the row builds, which is
/// what the two rules are then asserted over.
struct Row {
    case: &'static str,
    /// The address family the resolver is created for.
    family: &'static str,
    /// How many CIDR selection rules the create carries.
    rules: usize,
    /// The tags the create carries.
    tags: &'static [(&'static str, &'static str)],
    /// Whether the target tracks the prefix list's latest version.
    tracking: bool,
    /// The version the target is pinned to, or `None` when it pins none.
    pinned: Option<i64>,
}

/// The table: each row differs in the address family, the number of rules, the tags kept and how
/// the target is pointed at a version of its prefix list.
fn rows() -> [Row; 3] {
    [
        Row {
            case: "a bare IPv4 resolver whose target tracks the latest version",
            family: ADDRESS_FAMILY_IPV4,
            rules: 0,
            tags: &[],
            tracking: true,
            pinned: None,
        },
        Row {
            case: "a tagged IPv6 resolver with two rules, whose target pins the first version",
            family: ADDRESS_FAMILY_IPV6,
            rules: 2,
            tags: &[("Name", "pinned"), ("Team", "network")],
            tracking: false,
            pinned: Some(FIRST_PREFIX_LIST_VERSION),
        },
        Row {
            case: "an IPv4 resolver with one rule and one tag, whose target pins nothing",
            family: ADDRESS_FAMILY_IPV4,
            rules: 1,
            tags: &[("Name", "unpinned")],
            tracking: false,
            pinned: None,
        },
    ]
}

/// The rule: the version-creation status is reported from the create onwards, in flight first and
/// terminal once the clock has settled the build, with the message naming the version created.
#[tokio::test]
async fn a_resolver_reports_its_version_build_from_the_create_onwards() {
    let router = emulator();
    let (ipam, scope) = create_ipam("the IPAM the resolvers belong to", &router).await;

    for row in rows() {
        let case = row.case;
        let mut params = vec![
            param("IpamId", &ipam),
            param("AddressFamily", row.family),
        ];
        params.extend(tag_params(row.tags));
        params.extend(rule_params(&scope, row.rules));
        let created = ok(case, &router, CREATE_RESOLVER, &params).await;
        let resolver_id = first(case, &created, "ipamPrefixListResolverId");

        assert_eq!(
            element(&created, "state").as_deref(),
            Some(IPAM_STATE_CREATE_IN_PROGRESS),
            "case {case:?}: the create answers the resolver while it is still coming up, got \
             {created}"
        );
        assert_eq!(
            element(&created, "lastVersionCreationStatus").as_deref(),
            Some(IPAM_PREFIX_LIST_RESOLVER_VERSION_CREATION_PENDING),
            "case {case:?}: expected the create to report the first version build as \
             {IPAM_PREFIX_LIST_RESOLVER_VERSION_CREATION_PENDING}, got {created}"
        );
        assert_eq!(
            element(&created, "lastVersionCreationStatusMessage"),
            None,
            "case {case:?}: no version has been created to name in a message yet, got {created}"
        );

        // The clock settles that build on its own, and from then on both members report its
        // outcome — the message naming the version the store counted, not a number written out
        // by whoever reports it.
        until_the_resolver_reports(case, &router, &resolver_id, IPAM_STATE_CREATE_COMPLETE).await;
        let (status, message) = reported_version_outcome(case, &router, &resolver_id).await;
        assert_eq!(
            status.as_deref(),
            Some(IPAM_PREFIX_LIST_RESOLVER_VERSION_CREATION_SUCCESS),
            "case {case:?}: expected the settled build's terminal status, got {status:?}"
        );
        assert_eq!(
            message.as_deref(),
            Some(
                format!(
                    "Successfully created version {FIRST_IPAM_PREFIX_LIST_RESOLVER_VERSION}."
                )
                .as_str()
            ),
            "case {case:?}: expected the message to name the version created, got {message:?}"
        );

        // A read must not change what a later caller sees.
        let (again, again_message) = reported_version_outcome(case, &router, &resolver_id).await;
        assert_eq!(
            (again, again_message),
            (status, message),
            "case {case:?}: a second read must report the same version outcome"
        );
    }
}

/// The rule: a resource of this family whose deletion has settled is reported by no read — the
/// scoped describe refuses it, and the unscoped one leaves it out while still reporting the
/// sibling the delete did not name.
#[tokio::test]
async fn a_settled_deletion_is_reported_by_no_read() {
    for row in rows() {
        let case = row.case;
        let router = emulator();
        let (ipam, scope) = create_ipam(case, &router).await;

        // Two resolvers, each with a target of its own: the row deletes one of each and the
        // other is what proves the delete took away only what it named.
        let mut ids = Vec::new();
        for nth in 0..2 {
            let mut params = vec![
                param("IpamId", &ipam),
                param("AddressFamily", row.family),
            ];
            params.extend(tag_params(row.tags));
            params.extend(rule_params(&scope, row.rules));
            let created = ok(case, &router, CREATE_RESOLVER, &params).await;
            let resolver_id = first(case, &created, "ipamPrefixListResolverId");

            let prefix_list =
                create_prefix_list(case, &router, &format!("read-after-delete-{nth}")).await;
            let mut target_params = vec![
                param("IpamPrefixListResolverId", &resolver_id),
                param("PrefixListId", &prefix_list),
                param("PrefixListRegion", REGION),
                param("TrackLatestVersion", if row.tracking { "true" } else { "false" }),
            ];
            if let Some(pinned) = row.pinned {
                target_params.push(param("DesiredVersion", &pinned.to_string()));
            }
            let target = ok(case, &router, CREATE_TARGET, &target_params).await;
            ids.push((
                resolver_id,
                first(case, &target, "ipamPrefixListResolverTargetId"),
            ));
        }
        let (gone_resolver, gone_target) = ids[0].clone();
        let (kept_resolver, kept_target) = ids[1].clone();

        // The TARGET first: a resolver cannot be deleted while it still holds one.
        ok(
            case,
            &router,
            DELETE_TARGET,
            &[param("IpamPrefixListResolverTargetId", &gone_target)],
        )
        .await;
        let refused = until_the_describe_refuses(
            case,
            &router,
            DESCRIBE_TARGETS,
            "IpamPrefixListResolverTargetId",
            &gone_target,
        )
        .await;
        assert_eq!(
            error_code(&refused),
            INVALID_IPAM_PREFIX_LIST_RESOLVER_TARGET_ID_NOT_FOUND,
            "case {case:?}: expected {INVALID_IPAM_PREFIX_LIST_RESOLVER_TARGET_ID_NOT_FOUND}, \
             got body {refused}"
        );
        assert_eq!(
            error_message(&refused),
            format!(
                "The specified {IPAM_PREFIX_LIST_RESOLVER_TARGET_REFUSAL_NAME} does not exist."
            ),
            "case {case:?}: expected the fixed sentence the describes of this family word that \
             refusal with, got body {refused}"
        );
        let listed = ok(case, &router, DESCRIBE_TARGETS, &[]).await;
        assert!(
            !listed.contains(&gone_target) && listed.contains(&kept_target),
            "case {case:?}: expected the account's targets to be {kept_target} alone, got {listed}"
        );

        // And then the RESOLVER, by the same rule and with its own code and sentence.
        ok(
            case,
            &router,
            DELETE_RESOLVER,
            &[param("IpamPrefixListResolverId", &gone_resolver)],
        )
        .await;
        let refused = until_the_describe_refuses(
            case,
            &router,
            DESCRIBE_RESOLVERS,
            "IpamPrefixListResolverId",
            &gone_resolver,
        )
        .await;
        assert_eq!(
            error_code(&refused),
            INVALID_IPAM_PREFIX_LIST_RESOLVER_ID_NOT_FOUND,
            "case {case:?}: expected {INVALID_IPAM_PREFIX_LIST_RESOLVER_ID_NOT_FOUND}, got body \
             {refused}"
        );
        assert_eq!(
            error_message(&refused),
            format!("The specified {IPAM_PREFIX_LIST_RESOLVER_REFUSAL_NAME} does not exist."),
            "case {case:?}: expected the fixed sentence the describes of this family word that \
             refusal with, got body {refused}"
        );
        let listed = ok(case, &router, DESCRIBE_RESOLVERS, &[]).await;
        assert!(
            !listed.contains(&gone_resolver) && listed.contains(&kept_resolver),
            "case {case:?}: expected the account's resolvers to be {kept_resolver} alone, got \
             {listed}"
        );

        // A describe of the gone resolver's TARGETS is refused for the same reason: the id it
        // would narrow by names no resolver the account holds any more.
        let (status, refused) = invoke(
            &router,
            DESCRIBE_TARGETS,
            &[param("IpamPrefixListResolverId", &gone_resolver)],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the target describe narrowed by a gone resolver to be \
             refused, got {status} with body {refused}"
        );
        assert_eq!(
            error_code(&refused),
            INVALID_IPAM_PREFIX_LIST_RESOLVER_ID_NOT_FOUND,
            "case {case:?}: expected {INVALID_IPAM_PREFIX_LIST_RESOLVER_ID_NOT_FOUND}, got body \
             {refused}"
        );
    }
}
