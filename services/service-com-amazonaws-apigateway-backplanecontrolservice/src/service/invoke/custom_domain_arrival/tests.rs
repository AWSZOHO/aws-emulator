// SPDX-License-Identifier: CC0-1.0

//! What this module's pure readings make of a record and a request: which statement of the
//! record answers it — a routing rule whose conditions it meets, or the base path mapping whose
//! base path its path begins with, as the record's `routingMode` admits — which host addresses
//! a record, and the path within the api a selection makes.
//!
//! The wire behaviour — a request on the address a regional custom domain name publishes,
//! served by the stage its statement names — is driven end to end over a real socket in
//! `tests/all/regional_custom_domain_front_door.rs` and
//! `tests/all/custom_domain_arrival.rs`, and for a record whose routing rules answer in the
//! crate that models them (`rest_custom_domain_routing_rule_invoke.rs`).

use super::*;

use crate::state::custom_domain_routing_rules::{
    RoutingRuleActionEntry, RoutingRuleConditionEntry, RoutingRuleEntry,
    RoutingRuleHeaderMatchEntry, RoutingRuleInvokeApiEntry,
};
use crate::state::{BasePathMappingEntry, DomainNameEntry, NONE_BASE_PATH};

/// One row of the base-path table: the request path, and the api, stage and remaining path
/// it reaches (`None` for a path no mapping answers).
type MatchRow<'a> = (&'a str, Option<(&'a str, Option<&'a str>, &'a str)>);

/// A record carrying one mapping per `(base path, api, stage)` row.
fn record_with(mappings: &[(&str, &str, Option<&str>)]) -> DomainNameEntry {
    let mut record = DomainNameEntry {
        domain_name: "api.example.com".to_string(),
        ..DomainNameEntry::default()
    };
    for (sequence, (base_path, api, stage)) in mappings.iter().enumerate() {
        record.base_path_mappings.insert(
            (*base_path).to_string(),
            BasePathMappingEntry {
                base_path: (*base_path).to_string(),
                rest_api_id: (*api).to_string(),
                stage: stage.map(str::to_string),
                sequence: sequence as u64,
                ..BasePathMappingEntry::default()
            },
        );
    }
    record
}

/// RULE: the longest base path that is a prefix of the request path ON A SEGMENT BOUNDARY
/// serves it, the `(none)` mapping serves every path no other mapping claims, and a path no
/// mapping answers to reaches no api.
#[test]
fn the_longest_base_path_on_a_segment_boundary_serves_the_path() {
    let record = record_with(&[
        ("shop", "api-shop", Some("live")),
        ("shop/admin", "api-admin", Some("beta")),
        ("stageless", "api-stageless", None),
    ]);
    // The rows span what the match generalises over: an exact base path, a path under it, a
    // longer base path winning over a shorter prefix, a segment that merely starts with a
    // base path, a mapping that names no stage, a path carrying a relative segment in either
    // spelling, and a path no mapping claims.
    let cases: &[MatchRow<'_>] = &[
        ("/shop", Some(("api-shop", Some("live"), ""))),
        ("/shop/items/9", Some(("api-shop", Some("live"), "items/9"))),
        ("/shop/admin/users", Some(("api-admin", Some("beta"), "users"))),
        ("/shopping", None),
        ("/stageless/live/x", Some(("api-stageless", None, "live/x"))),
        ("/shop/./items", None),
        ("/shop/../shop/items", None),
        ("/shop/%2e%2e/items", None),
        ("/shop/%2E./items", None),
        ("/", None),
        // A path naming a plane of this emulator rather than one a mapping answers: the
        // reserved data-plane namespace, and this service's own control-plane path space.
        ("/_aws/execute-api/other/live/x", None),
        ("/restapis", None),
    ];
    for (path, expected) in cases {
        let matched = matching_mapping(&record, path).map(|(mapping, remainder)| {
            (
                mapping.rest_api_id.clone(),
                mapping.stage.clone(),
                remainder.to_string(),
            )
        });
        let rendered = matched
            .as_ref()
            .map(|(api, stage, remainder)| (api.as_str(), stage.as_deref(), remainder.as_str()));
        assert_eq!(
            rendered, *expected,
            "case {path:?}: expected {expected:?}, got {rendered:?}"
        );
        assert_eq!(
            reaches_a_statement(&record, path, &::http::HeaderMap::new()),
            expected.is_some(),
            "case {path:?}: the socket's own reading must agree with the plane's"
        );
    }
}

/// RULE: the `(none)` mapping answers every path no other mapping claims, whole.
#[test]
fn the_none_mapping_answers_every_other_path() {
    let record = record_with(&[
        (NONE_BASE_PATH, "api-root", Some("live")),
        ("shop", "api-shop", Some("live")),
    ]);
    let cases: &[(&str, &str, &str)] = &[
        ("/", "api-root", ""),
        ("/pets", "api-root", "pets"),
        ("/pets/9", "api-root", "pets/9"),
        ("/shop/items", "api-shop", "items"),
    ];
    for (path, api, remainder) in cases {
        let matched = matching_mapping(&record, path);
        let rendered =
            matched.map(|(mapping, left)| (mapping.rest_api_id.clone(), left.to_string()));
        assert_eq!(
            rendered
                .as_ref()
                .map(|(api, left)| (api.as_str(), left.as_str())),
            Some((*api, *remainder)),
            "case {path:?}: expected {api} and {remainder:?}, got {rendered:?}"
        );
    }
}

/// RULE: the path a mapping selects within the api is `/{stage}/{path under the base path}`
/// for a mapping that names a stage, and the path under the base path alone for one that
/// names none — where the first segment is the stage, as on the api's own endpoint.
#[test]
fn the_selected_invoke_path_carries_the_stage_the_mapping_names() {
    let record = record_with(&[
        ("shop", "api-shop", Some("live")),
        ("stageless", "api-stageless", None),
    ]);
    // The rows span what the composition generalises over: a mapping with and without a
    // stage, and a remainder that is empty, one segment and several. A path that IS the base
    // path carries the stage alone, which is the path a client of the api's own endpoint
    // sends for a stage's root.
    let cases: &[(&str, &str)] = &[
        ("/shop", "/live"),
        ("/shop/items", "/live/items"),
        ("/shop/items/9", "/live/items/9"),
        ("/stageless", "/"),
        ("/stageless/live/items", "/live/items"),
    ];
    for (path, expected) in cases {
        let (mapping, remainder) = matching_mapping(&record, path)
            .unwrap_or_else(|| panic!("case {path:?}: a mapping must answer it"));
        let composed = invoke_path(&Selected {
            api_id: &mapping.rest_api_id,
            stage: mapping.stage.as_deref(),
            under: remainder,
        });
        assert_eq!(
            composed, *expected,
            "case {path:?}: expected {expected:?}, got {composed:?}"
        );
    }
}

/// RULE: a request addresses a custom domain name record by the NAME itself, however cased
/// and whatever port it states, by the address that record PUBLISHED for a DNS record to
/// target (a regional endpoint's `host:port`, an edge-optimized one's distribution name), or
/// by either of those CARRIED in the reserved data-plane path namespace — which is how a
/// client that resolves none of those hosts addresses one. A host that names none of them
/// addresses no record, and neither spelling reaches a PRIVATE record, which is reached
/// through the VPC endpoints its endpoint configuration names.
#[test]
fn a_record_is_addressed_by_its_name_or_by_the_address_it_published() {
    let mut store = ApiGatewayState::default();
    let mut regional = record_with(&[(NONE_BASE_PATH, "api-root", Some("live"))]);
    regional.domain_name = "shop.example.com".to_string();
    regional.endpoint_configuration = Some(crate::ops::types::EndpointConfiguration {
        types: Some(vec![crate::state::REGIONAL_ENDPOINT_TYPE.to_string()]),
        ..Default::default()
    });
    regional.regional_domain_name = Some("127.0.0.1:34567".to_string());
    store
        .domain_names
        .insert(regional.domain_name.clone(), regional);
    let mut edge = record_with(&[(NONE_BASE_PATH, "api-edge", Some("live"))]);
    edge.domain_name = "edge.example.com".to_string();
    edge.endpoint_configuration = Some(crate::ops::types::EndpointConfiguration {
        types: Some(vec!["EDGE".to_string()]),
        ..Default::default()
    });
    edge.distribution_domain_name = Some("d111111abcdef8.cloudfront.net".to_string());
    store.domain_names.insert(edge.domain_name.clone(), edge);
    let mut private = record_with(&[(NONE_BASE_PATH, "api-private", Some("live"))]);
    private.domain_name = "private.example.com".to_string();
    private.domain_name_id = Some("abcd1234".to_string());
    private.endpoint_configuration = Some(crate::ops::types::EndpointConfiguration {
        types: Some(vec![crate::state::PRIVATE_ENDPOINT_TYPE.to_string()]),
        ..Default::default()
    });
    store
        .domain_names
        .insert("private.example.com+abcd1234".to_string(), private);

    // The rows span what the addressing generalises over: the name, the name upper-cased,
    // the name with a port, the address each endpoint type published, a host naming no
    // record, a private record's own name, and no host at all.
    let cases: &[(&str, Option<&str>, Option<&str>)] = &[
        ("the name itself", Some("shop.example.com"), Some("api-root")),
        ("the name upper-cased", Some("SHOP.Example.COM"), Some("api-root")),
        ("the name with a port", Some("shop.example.com:443"), Some("api-root")),
        ("the published address", Some("127.0.0.1:34567"), Some("api-root")),
        ("a host naming no record", Some("other.example.com"), None),
        ("an edge-optimized record's name", Some("edge.example.com"), Some("api-edge")),
        (
            "the distribution name an edge-optimized record published",
            Some("d111111abcdef8.cloudfront.net"),
            Some("api-edge"),
        ),
        ("a private record's name", Some("private.example.com"), None),
        ("no host at all", None, None),
    ];
    for (case, host, expected) in cases {
        let reached = arrival(&store, *host, "/pets", &::http::HeaderMap::new())
            .map(|arrival| arrival.api_id.to_string());
        assert_eq!(
            reached.as_deref(),
            *expected,
            "case {case:?}: expected {expected:?}, got {reached:?}"
        );
    }

    // And the same hosts CARRIED in the reserved path namespace, by a client that reaches the
    // emulator's own endpoint because it resolves none of them: the host it carried decides
    // the record, and the path left under it is the path a mapping answers.
    let carried: &[(&str, &str, Option<&str>)] = &[
        ("a name carried in the path", "/_aws/shop.example.com/pets", Some("api-root")),
        (
            "a published address carried in the path",
            "/_aws/127.0.0.1:34567/pets",
            Some("api-root"),
        ),
        (
            "an edge-optimized name carried in the path",
            "/_aws/edge.example.com/pets",
            Some("api-edge"),
        ),
        (
            "a carried host naming no record",
            "/_aws/other.example.com/pets",
            None,
        ),
        (
            "a carried private record's name",
            "/_aws/private.example.com/pets",
            None,
        ),
        // The api's own endpoint is spelled in that same namespace, and names no record: it
        // keeps resolving as the endpoint it is, which is `super::resolve`'s own reading.
        ("the api's own endpoint", "/_aws/execute-api/other/live/x", None),
    ];
    for (case, path, expected) in carried {
        // The host a client that carries one states is the emulator's own endpoint, which
        // stands for no record at all.
        let reached = arrival(
            &store,
            Some("127.0.0.1:9297"),
            path,
            &::http::HeaderMap::new(),
        )
        .map(|arrival| arrival.api_id.to_string());
        assert_eq!(
            reached.as_deref(),
            *expected,
            "case {case:?}: expected {expected:?}, got {reached:?}"
        );
    }
}

/// One routing rule conditioned on the single header `(header, value_glob)`, invoking
/// `api`/`stage` at `priority` — the form of rule API Gateway's second control plane writes
/// into a record of this plane.
fn header_rule(
    id: &str,
    priority: i32,
    (header, value_glob): (&str, &str),
    api: &str,
    stage: &str,
) -> RoutingRuleEntry {
    RoutingRuleEntry {
        routing_rule_id: id.to_string(),
        routing_rule_arn: format!(
            "arn:aws:apigateway:us-east-1::/domainnames/api.example.com/routingrules/{id}"
        ),
        priority,
        conditions: vec![RoutingRuleConditionEntry {
            match_base_paths: None,
            match_headers: Some(vec![RoutingRuleHeaderMatchEntry {
                header: header.to_string(),
                value_glob: value_glob.to_string(),
            }]),
        }],
        actions: vec![RoutingRuleActionEntry {
            invoke_api: RoutingRuleInvokeApiEntry {
                api_id: api.to_string(),
                stage: stage.to_string(),
                strip_base_path: Some(false),
            },
        }],
    }
}

/// The fields a row sends.
fn headers(sent: &[(&str, &str)]) -> ::http::HeaderMap {
    let mut headers = ::http::HeaderMap::new();
    for (name, value) in sent {
        headers.append(
            ::http::header::HeaderName::try_from(*name).expect("the row's field name is one"),
            ::http::HeaderValue::from_str(value).expect("the row's field value is one"),
        );
    }
    headers
}

/// One row of the routing-mode table: the mode the record carries, the fields the request
/// sends, and the api and invoke path it reaches (`None` where it reaches no api at all).
struct ModeRow {
    case: &'static str,
    mode: Option<&'static str>,
    sent: &'static [(&'static str, &'static str)],
    reached: Option<(&'static str, &'static str)>,
}

/// RULE: the record's `routingMode` decides which of its statements answer a request — its
/// routing rules, its base path mappings, or the rules and then the mappings — the matching
/// rule of the LOWEST `Priority` value serves on the api stage its action names, a header
/// condition names its field case-insensitively and matches its glob case-sensitively, and a
/// request no rule matches falls through to the mappings only where the mode admits them.
#[test]
fn the_routing_mode_decides_which_statement_answers_a_request() {
    // The rows span what the rule generalises over: the three modes the enum declares and the
    // record that states none, a request both globs match (so the lowest priority value wins),
    // one only the higher priority number matches, the field name in another case, the field
    // VALUE in another case (which the glob does not match), and a request no rule matches.
    let rows = [
        ModeRow {
            case: "rules then mappings, a value both globs match",
            mode: Some("ROUTING_RULE_THEN_BASE_PATH_MAPPING"),
            sent: &[("x-version", "beta")],
            reached: Some(("api-beta", "/live/x")),
        },
        ModeRow {
            case: "rules then mappings, a value only the higher priority number matches",
            mode: Some("ROUTING_RULE_THEN_BASE_PATH_MAPPING"),
            sent: &[("x-version", "alpha")],
            reached: Some(("api-suffix", "/live/x")),
        },
        ModeRow {
            case: "rules then mappings, the field name in another case",
            mode: Some("ROUTING_RULE_THEN_BASE_PATH_MAPPING"),
            sent: &[("X-VERSION", "gamma")],
            reached: Some(("api-suffix", "/live/x")),
        },
        ModeRow {
            case: "rules then mappings, the value in another case, matched case-sensitively",
            mode: Some("ROUTING_RULE_THEN_BASE_PATH_MAPPING"),
            sent: &[("x-version", "Beta")],
            reached: Some(("api-suffix", "/live/x")),
        },
        ModeRow {
            case: "rules then mappings, a request no rule matches",
            mode: Some("ROUTING_RULE_THEN_BASE_PATH_MAPPING"),
            sent: &[("x-version", "bet")],
            reached: Some(("api-root", "/live/x")),
        },
        ModeRow {
            case: "rules then mappings, a request carrying no field at all",
            mode: Some("ROUTING_RULE_THEN_BASE_PATH_MAPPING"),
            sent: &[],
            reached: Some(("api-root", "/live/x")),
        },
        ModeRow {
            case: "rules only, a request a rule matches",
            mode: Some("ROUTING_RULE_ONLY"),
            sent: &[("x-version", "beta")],
            reached: Some(("api-beta", "/live/x")),
        },
        ModeRow {
            case: "rules only, a request no rule matches",
            mode: Some("ROUTING_RULE_ONLY"),
            sent: &[("x-version", "bet")],
            reached: None,
        },
        ModeRow {
            case: "mappings only, a request a rule would match",
            mode: Some("BASE_PATH_MAPPING_ONLY"),
            sent: &[("x-version", "beta")],
            reached: Some(("api-root", "/live/x")),
        },
        ModeRow {
            case: "a record stating no mode at all, which reads its mappings",
            mode: None,
            sent: &[("x-version", "beta")],
            reached: Some(("api-root", "/live/x")),
        },
    ];
    for row in rows {
        let case = row.case;
        let mut record = record_with(&[(NONE_BASE_PATH, "api-root", Some("live"))]);
        record.routing_mode = row.mode.map(str::to_string);
        for rule in [
            header_rule("rule-beta", 100, ("x-version", "beta*"), "api-beta", "live"),
            header_rule("rule-suffix", 200, ("x-version", "*a"), "api-suffix", "live"),
        ] {
            record
                .routing_rules
                .rules
                .insert(rule.routing_rule_id.clone(), rule);
        }
        let sent = headers(row.sent);
        let selected = selected_statement(&record, "/x", &sent);
        let reached = selected
            .as_ref()
            .map(|selected| (selected.api_id, invoke_path(selected)));
        let rendered = reached
            .as_ref()
            .map(|(api, path)| (*api, path.as_str()));
        assert_eq!(
            rendered, row.reached,
            "case {case:?}: expected {:?}, got {rendered:?}",
            row.reached
        );
        // The socket in front of the record asks the SAME question before it relays anything,
        // so one address cannot refuse a request the plane would serve.
        assert_eq!(
            reaches_a_statement(&record, "/x", &sent),
            row.reached.is_some(),
            "case {case:?}: the socket's own reading must agree with the plane's"
        );
    }
}
