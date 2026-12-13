// SPDX-License-Identifier: CC0-1.0

//! RULE: the `at '<field>'` token of a Route 53 constraint-validation message names the
//! validation field this service publishes for the IDENTIFIER TYPE the rejected member
//! targets — not the member's own name.
//!
//! Route 53 refuses an identifier outside its modelled constraints with HTTP 400
//! `InvalidInput` (the one input error this model declares) stating the per-member envelope
//! `1 validation error detected: Value '<value>' at '<field>' failed to satisfy constraint:
//! <requirement>`. The envelope, the echoed value and the requirement are the framework's;
//! what this suite pins is the FIELD token, which belongs to the type:
//!
//! * `resourceId` for every member that ADDRESSES a resource of type `ResourceId`,
//!   `TrafficPolicyId` or `TrafficPolicyInstanceId`;
//! * `queryLoggingConfigId` for a member targeting `QueryLoggingConfigId`;
//! * `id` for the CIDR collection's `UUID`;
//! * the framework's own path for every member of another type (a health check's id, a page
//!   marker) and for a listing's CONTINUATION POSITION, whichever type it is spelled in,
//!   which already is the field the API spells.
//!
//! The rows differ along what the rule generalises over: the identifier type, the member
//! name the model gives it (`Id`, `HostedZoneId`, `CollectionId`, `DelegationSetId`, a
//! marker), the binding the value arrived in (a path label or the query string), the
//! constraint class (a `@length` maximum or a `@pattern`), the operation (cited and uncited
//! alike, since the token is the type's) and whether the token happens to equal the member's
//! own name.
//!
//! The second rule pinned here: a `@pattern` requirement quotes the expression WITHOUT the
//! `^`/`$` pair the model wraps a whole-value match in, which is how a client that compiles
//! the quoted expression gets the one the service publishes.
//!
//! The harness (`router`, `call`, `Reply`) comes from `hosted_zone_records`, so every
//! request goes through the same router a socket-served request goes through.

use super::hosted_zone_records::{call, router};

/// The one input error this service's model declares for an input it cannot use —
/// `InvalidInput`, HTTP 400 (`smithy_query(query="shape",shape="InvalidInput")`).
const INVALID_INPUT: &str = "InvalidInput";

/// The expression `com.amazonaws.route53#UUID` declares, as a refusal QUOTES it: the model's
/// `^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$`
/// (`smithy_query(query="shape",shape="UUID")`) less the pair that makes the find a
/// whole-value match.
const UUID_PATTERN: &str = "[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}";

/// A value that is no CIDR collection UUID at all, so the `@pattern` is the one constraint
/// it breaks.
const NOT_A_UUID: &str = "not-a-collection-uuid";

/// The requirement clause for a value past a `@length` maximum.
fn over_length(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The requirement clause for a value the `@pattern` does not admit.
fn pattern_clause(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// A string of `length` ASCII letters — a value one character past a `@length` maximum.
fn filler(length: usize) -> String {
    "a".repeat(length)
}

/// One request carrying an identifier outside its modelled constraints.
struct Row {
    /// What this row is, named in every assertion it drives.
    case: &'static str,
    method: &'static str,
    uri: String,
    body: String,
    /// The value the request submitted, which the clause has to echo.
    value: String,
    /// The field the clause must be stated at.
    field: &'static str,
    /// The requirement the clause must state.
    requirement: String,
}

#[tokio::test]
async fn an_identifier_is_refused_at_the_field_its_type_is_stated_at() {
    let router = router();

    // The over-long identifiers, one character past the maximum their type declares: 32 for
    // `ResourceId`, 36 for `QueryLoggingConfigId`, `TrafficPolicyId` and
    // `TrafficPolicyInstanceId`, 64 for `HealthCheckId`
    // (`smithy_query(query="shape",shape="ResourceId,QueryLoggingConfigId,TrafficPolicyId,\
    // TrafficPolicyInstanceId,HealthCheckId")`).
    let long_resource_id = filler(33);
    let long_policy_id = filler(37);
    let long_health_check_id = filler(65);
    let long_marker = filler(65);

    let rows = vec![
        // `ResourceId`, the hosted zone / delegation set id, as a path label …
        Row {
            case: "a hosted zone id at the DeleteHostedZone label",
            method: "DELETE",
            uri: format!("/2013-04-01/hostedzone/{long_resource_id}"),
            body: String::new(),
            value: long_resource_id.clone(),
            field: "resourceId",
            requirement: over_length(32),
        },
        Row {
            case: "a hosted zone id at the GetHostedZone label",
            method: "GET",
            uri: format!("/2013-04-01/hostedzone/{long_resource_id}"),
            body: String::new(),
            value: long_resource_id.clone(),
            field: "resourceId",
            requirement: over_length(32),
        },
        Row {
            case: "a hosted zone id at the GetDNSSEC label",
            method: "GET",
            uri: format!("/2013-04-01/hostedzone/{long_resource_id}/dnssec"),
            body: String::new(),
            value: long_resource_id.clone(),
            field: "resourceId",
            requirement: over_length(32),
        },
        Row {
            case: "a hosted zone id at the ActivateKeySigningKey label",
            method: "POST",
            uri: format!("/2013-04-01/keysigningkey/{long_resource_id}/ksk-name/activate"),
            body: String::new(),
            value: long_resource_id.clone(),
            field: "resourceId",
            requirement: over_length(32),
        },
        Row {
            case: "a hosted zone id at the DeactivateKeySigningKey label",
            method: "POST",
            uri: format!("/2013-04-01/keysigningkey/{long_resource_id}/ksk-name/deactivate"),
            body: String::new(),
            value: long_resource_id.clone(),
            field: "resourceId",
            requirement: over_length(32),
        },
        // … and in the query string, which is reported the same way.
        Row {
            case: "a hosted zone id in the ListQueryLoggingConfigs query string",
            method: "GET",
            uri: format!("/2013-04-01/queryloggingconfig?hostedzoneid={long_resource_id}"),
            body: String::new(),
            value: long_resource_id.clone(),
            field: "resourceId",
            requirement: over_length(32),
        },
        Row {
            case: "a delegation set id in the ListHostedZones query string",
            method: "GET",
            uri: format!("/2013-04-01/hostedzone?delegationsetid={long_resource_id}"),
            body: String::new(),
            value: long_resource_id.clone(),
            field: "resourceId",
            requirement: over_length(32),
        },
        Row {
            case: "a hosted zone id marker in the ListTrafficPolicyInstances query string",
            method: "GET",
            uri: format!("/2013-04-01/trafficpolicyinstances?hostedzoneid={long_resource_id}"),
            body: String::new(),
            value: long_resource_id.clone(),
            field: "hostedZoneIdMarker",
            requirement: over_length(32),
        },
        // `TrafficPolicyId` and `TrafficPolicyInstanceId` are reported at the same field as
        // a hosted zone id, under their own 36-character maximum.
        Row {
            case: "a traffic policy id at the CreateTrafficPolicyVersion label",
            method: "POST",
            uri: format!("/2013-04-01/trafficpolicy/{long_policy_id}"),
            body: "<CreateTrafficPolicyVersionRequest \
                   xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
                   <Document>{}</Document></CreateTrafficPolicyVersionRequest>"
                .to_string(),
            value: long_policy_id.clone(),
            field: "resourceId",
            requirement: over_length(36),
        },
        Row {
            case: "a traffic policy id at the ListTrafficPolicyVersions label",
            method: "GET",
            uri: format!("/2013-04-01/trafficpolicies/{long_policy_id}/versions"),
            body: String::new(),
            value: long_policy_id.clone(),
            field: "resourceId",
            requirement: over_length(36),
        },
        Row {
            case: "a traffic policy id marker in the ListTrafficPolicies query string",
            method: "GET",
            uri: format!("/2013-04-01/trafficpolicies?trafficpolicyid={long_policy_id}"),
            body: String::new(),
            value: long_policy_id.clone(),
            field: "trafficPolicyIdMarker",
            requirement: over_length(36),
        },
        Row {
            case: "a traffic policy instance id at the DeleteTrafficPolicyInstance label",
            method: "DELETE",
            uri: format!("/2013-04-01/trafficpolicyinstance/{long_policy_id}"),
            body: String::new(),
            value: long_policy_id.clone(),
            field: "resourceId",
            requirement: over_length(36),
        },
        Row {
            case: "a traffic policy instance id at the GetTrafficPolicyInstance label",
            method: "GET",
            uri: format!("/2013-04-01/trafficpolicyinstance/{long_policy_id}"),
            body: String::new(),
            value: long_policy_id.clone(),
            field: "resourceId",
            requirement: over_length(36),
        },
        // `QueryLoggingConfigId` is the one identifier type with a field of its own.
        Row {
            case: "a query logging config id at the DeleteQueryLoggingConfig label",
            method: "DELETE",
            uri: format!("/2013-04-01/queryloggingconfig/{long_policy_id}"),
            body: String::new(),
            value: long_policy_id.clone(),
            field: "queryLoggingConfigId",
            requirement: over_length(36),
        },
        Row {
            case: "a query logging config id at the GetQueryLoggingConfig label",
            method: "GET",
            uri: format!("/2013-04-01/queryloggingconfig/{long_policy_id}"),
            body: String::new(),
            value: long_policy_id.clone(),
            field: "queryLoggingConfigId",
            requirement: over_length(36),
        },
        // The CIDR collection's `UUID` is bounded by a `@pattern` rather than a length, and
        // is stated at `id` — which is the label's own name on one operation and not on the
        // other.
        Row {
            case: "a collection id at the ListCidrLocations label",
            method: "GET",
            uri: format!("/2013-04-01/cidrcollection/{NOT_A_UUID}"),
            body: String::new(),
            value: NOT_A_UUID.to_string(),
            field: "id",
            requirement: pattern_clause(UUID_PATTERN),
        },
        Row {
            case: "a collection id at the ListCidrBlocks label",
            method: "GET",
            uri: format!("/2013-04-01/cidrcollection/{NOT_A_UUID}/cidrblocks"),
            body: String::new(),
            value: NOT_A_UUID.to_string(),
            field: "id",
            requirement: pattern_clause(UUID_PATTERN),
        },
        Row {
            case: "a collection id at the DeleteCidrCollection label",
            method: "DELETE",
            uri: format!("/2013-04-01/cidrcollection/{NOT_A_UUID}"),
            body: String::new(),
            value: NOT_A_UUID.to_string(),
            field: "id",
            requirement: pattern_clause(UUID_PATTERN),
        },
        // The other half of the rule: a member of ANOTHER type keeps the path the framework
        // walked to it, because that path already is the field the API spells.
        Row {
            case: "a health check's own id",
            method: "DELETE",
            uri: format!("/2013-04-01/healthcheck/{long_health_check_id}"),
            body: String::new(),
            value: long_health_check_id.clone(),
            field: "healthCheckId",
            requirement: over_length(64),
        },
        Row {
            case: "a page marker, which names no resource",
            method: "GET",
            uri: format!("/2013-04-01/hostedzone?marker={long_marker}"),
            body: String::new(),
            value: long_marker.clone(),
            field: "marker",
            requirement: over_length(64),
        },
        Row {
            case: "a hosted zone id a listing resumes at, which addresses nothing",
            method: "GET",
            uri: format!("/2013-04-01/hostedzonesbyname?hostedzoneid={long_resource_id}"),
            body: String::new(),
            value: long_resource_id.clone(),
            field: "hostedZoneId",
            requirement: over_length(32),
        },
        Row {
            case: "a change id a listing resumes after, which addresses nothing",
            method: "GET",
            uri: format!(
                "/2013-04-01/hostedzone/Z1/changebatches?startafterchangeid={long_resource_id}"
            ),
            body: String::new(),
            value: long_resource_id.clone(),
            field: "startAfterChangeId",
            requirement: over_length(32),
        },
    ];

    for row in &rows {
        let reply = call(&router, row.method, &row.uri, &row.body).await;
        assert_eq!(
            reply.status, 400,
            "case {:?}: expected 400, got {} with body {}",
            row.case, reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            INVALID_INPUT,
            "case {:?}: expected {INVALID_INPUT}, got body {}",
            row.case,
            reply.body
        );
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: {}",
            row.value, row.field, row.requirement
        );
        assert_eq!(
            reply.first("Error/Message"),
            Some(expected.as_str()),
            "case {:?}: expected {expected:?}, got {:?}",
            row.case,
            reply.first("Error/Message")
        );
    }
}

#[tokio::test]
async fn a_quoted_pattern_carries_no_whole_value_anchors() {
    // The other rule, read off the message rather than compared to a whole sentence: the
    // expression a `@pattern` clause quotes is the one the service publishes, so neither end
    // of it carries the pair the model writes around a whole-value match. Both bindings the
    // collection id arrives in are covered, since the rendering belongs to the requirement
    // rather than to the request.
    let router = router();
    for (case, method, uri) in [
        (
            "the collection read",
            "GET",
            format!("/2013-04-01/cidrcollection/{NOT_A_UUID}"),
        ),
        (
            "the collection's blocks",
            "GET",
            format!("/2013-04-01/cidrcollection/{NOT_A_UUID}/cidrblocks"),
        ),
        (
            "the collection delete",
            "DELETE",
            format!("/2013-04-01/cidrcollection/{NOT_A_UUID}"),
        ),
    ] {
        let reply = call(&router, method, &uri, "").await;
        let message = reply.first("Error/Message").unwrap_or_default();
        let quoted = message
            .split_once("Member must satisfy regular expression pattern: ")
            .map(|(_, expression)| expression)
            .unwrap_or_default();
        assert_eq!(
            quoted, UUID_PATTERN,
            "case {case:?}: expected the published expression {UUID_PATTERN:?}, got \
             {quoted:?} in {message:?}"
        );
        assert!(
            !quoted.starts_with('^') && !quoted.ends_with('$'),
            "case {case:?}: the quoted expression must carry neither anchor, got {quoted:?}"
        );
    }
}
