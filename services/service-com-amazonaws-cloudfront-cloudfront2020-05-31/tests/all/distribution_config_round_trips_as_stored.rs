// SPDX-License-Identifier: CC0-1.0

//! The configuration a create STORES is the one every projection of that distribution
//! reports, and a client may submit it straight back — end to end over HTTP.
//!
//! RULE: a create answers with `Distribution$DistributionConfig`, "The distribution's
//! configuration" (`smithy_query(query="shape",shape="Distribution")`), which is the record the
//! create stored: the caller's members as submitted, in the order submitted, plus the member the
//! service supplies for every optional the request left out — materialised ONCE, when the
//! configuration is stored. One stored record therefore has ONE projection: the create's echo,
//! `GetDistribution`'s `DistributionConfig` and `GetDistributionConfig`'s whole document agree
//! element for element, and the document a read reports is itself a configuration the service
//! admits back, writing the same configuration again rather than a different one. That last half
//! is what makes a read-modify-write converge: a client that stores what the create reported and
//! later submits it through `UpdateDistribution` writes no change it did not ask for.
//!
//! What the rows generalise over is WHICH optionals a request leaves out, and how many origins
//! carry them: one origin naming nothing beyond the required members; two origins under an origin
//! group that states no `SelectionCriteria`, where one origin states the connection members, the
//! timeouts and the SSL protocols and the other states only a custom header and leaves those to
//! the service; and three origins, submitted in an order that is neither the one their ids sort in
//! nor its reverse, each leaving out a different optional. The supplied members asserted per row
//! are the ones `resolve_distribution_config` names (`Origin$OriginPath`, `CustomHeaders`,
//! `ConnectionAttempts`, `ConnectionTimeout`, `OriginShield`, `OriginAccessControlId`,
//! `CustomOriginConfig`'s timeouts and `OriginSslProtocols`, `OriginGroup$SelectionCriteria`,
//! `Aliases` and `DefaultRootObject`), each compared against the value the request stated or the
//! service's own documented one, never against a value this suite invents.
//!
//! Everything shared is reused rather than copied: the wire harness and the parsed answer are
//! [`crate::distribution_lifecycle`]'s, the projection comparator is
//! [`crate::cache_behavior_target_origin::rendered`] and the raw round-trip write is
//! [`crate::stored_config_round_trip::put_distribution_config`], which submits the reported
//! document EXACTLY as the service handed it back. Those two suites each state one half of the
//! rule for one configuration — the projections agreeing, and the reported document being
//! admitted back — `echoed_list_order.rs` states the ORDER half and
//! `distribution_config_defaults.rs` the per-member half; what this suite adds is both halves
//! held over a TABLE of configurations that differ in which optional members the request left
//! out, which is the dimension cause 1 of the report behind it generalises over.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    DEFAULT_CONNECTION_ATTEMPTS, DEFAULT_CONNECTION_TIMEOUT,
    DEFAULT_ORIGIN_GROUP_SELECTION_CRITERIA, DEFAULT_ORIGIN_KEEPALIVE_TIMEOUT,
    DEFAULT_ORIGIN_READ_TIMEOUT, DEFAULT_ORIGIN_SSL_PROTOCOLS,
};

use crate::cache_behavior_target_origin::rendered;
use crate::connection_mode_immutable::get_distribution_config;
use crate::distribution_lifecycle::{
    create_distribution, emulator, get_distribution, Answer, Node, API_VERSION, LEGACY_CACHE_KEY,
};
use crate::stored_config_round_trip::put_distribution_config;

/// The name of the one custom header an origin that carries one states.
const HEADER_NAME: &str = "X-Origin-Role";

/// The id of the origin group the grouped row states.
const GROUP_ID: &str = "origin-group-1";

/// The statuses that row's group fails over on. Both are statuses CloudFront fails over on
/// (`service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::ORIGIN_GROUP_FAILOVER_STATUS_CODES`),
/// so the criteria is one the service admits.
const FAILOVER_STATUS_CODES: [&str; 2] = ["429", "500"];

/// One origin a row submits: its id, and which of the optional members the request states for
/// it. A `None` is the member LEFT OUT, whose reported value is the one the service supplies.
struct OriginSpec {
    id: &'static str,
    /// Whether the origin states one `OriginCustomHeader`.
    header: bool,
    /// `ConnectionAttempts` and `ConnectionTimeout`, stated together or left out together.
    connection: Option<(i32, i32)>,
    /// `CustomOriginConfig`'s `OriginReadTimeout` and `OriginKeepaliveTimeout`.
    timeouts: Option<(i32, i32)>,
    /// `CustomOriginConfig$OriginSslProtocols`, stated as this list or left out.
    ssl_protocols: Option<&'static [&'static str]>,
}

/// One row: the origins a configuration states, in the order it states them, and whether it
/// carries an origin group over the first two of them.
struct Row {
    case: &'static str,
    origins: Vec<OriginSpec>,
    grouped: bool,
}

/// Every row the rule is asserted over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one origin naming nothing beyond the required members",
            origins: vec![OriginSpec {
                id: "only",
                header: false,
                connection: None,
                timeouts: None,
                ssl_protocols: None,
            }],
            grouped: false,
        },
        Row {
            case: "two origins under an origin group: one states the connection members, the \
                   timeouts and the SSL protocols, the other only a custom header",
            origins: vec![
                // Every member it states is one the service would otherwise supply a DIFFERENT
                // value for, so an echoed value cannot be mistaken for a default.
                OriginSpec {
                    id: "secondary",
                    header: false,
                    connection: Some((2, 5)),
                    timeouts: Some((45, 10)),
                    ssl_protocols: Some(&["TLSv1", "TLSv1.2"]),
                },
                OriginSpec {
                    id: "primary",
                    header: true,
                    connection: None,
                    timeouts: None,
                    ssl_protocols: None,
                },
            ],
            grouped: true,
        },
        Row {
            case: "three origins, each leaving out a different optional",
            origins: vec![
                OriginSpec {
                    id: "beta",
                    header: true,
                    connection: None,
                    timeouts: Some((45, 10)),
                    ssl_protocols: None,
                },
                OriginSpec {
                    id: "alpha",
                    header: false,
                    connection: Some((2, 5)),
                    timeouts: None,
                    ssl_protocols: Some(&["TLSv1.1"]),
                },
                OriginSpec {
                    id: "gamma",
                    header: true,
                    connection: Some((1, 1)),
                    timeouts: None,
                    ssl_protocols: None,
                },
            ],
            grouped: false,
        },
    ]
}

/// The `DomainName` an origin is submitted with: one derived from its id, so a member reported
/// against another origin is visible.
fn domain_name(id: &str) -> String {
    format!("{id}.origins.example.com")
}

/// The `Origin` element a client submits for `spec`. The members are emitted in the order
/// `Origin` declares them (`smithy_query(query="shape",shape="Origin")`).
fn origin_xml(spec: &OriginSpec) -> String {
    let id = spec.id;
    let mut out = format!("<Origin><Id>{id}</Id><DomainName>{}</DomainName>", domain_name(id));
    if spec.header {
        out.push_str(&format!(
            "<CustomHeaders><Quantity>1</Quantity><Items><OriginCustomHeader>\
             <HeaderName>{HEADER_NAME}</HeaderName><HeaderValue>{id}</HeaderValue>\
             </OriginCustomHeader></Items></CustomHeaders>"
        ));
    }
    out.push_str(
        "<CustomOriginConfig><HTTPPort>80</HTTPPort><HTTPSPort>443</HTTPSPort>\
         <OriginProtocolPolicy>https-only</OriginProtocolPolicy>",
    );
    if let Some(protocols) = spec.ssl_protocols {
        out.push_str(&format!(
            "<OriginSslProtocols><Quantity>{}</Quantity><Items>",
            protocols.len()
        ));
        for protocol in protocols {
            out.push_str(&format!("<SslProtocol>{protocol}</SslProtocol>"));
        }
        out.push_str("</Items></OriginSslProtocols>");
    }
    if let Some((read, keepalive)) = spec.timeouts {
        out.push_str(&format!(
            "<OriginReadTimeout>{read}</OriginReadTimeout>\
             <OriginKeepaliveTimeout>{keepalive}</OriginKeepaliveTimeout>"
        ));
    }
    out.push_str("</CustomOriginConfig>");
    if let Some((attempts, timeout)) = spec.connection {
        out.push_str(&format!(
            "<ConnectionAttempts>{attempts}</ConnectionAttempts>\
             <ConnectionTimeout>{timeout}</ConnectionTimeout>"
        ));
    }
    out.push_str("</Origin>");
    out
}

/// The `DistributionConfig` document a row submits. The members are emitted in the order
/// `DistributionConfig` declares them
/// (`smithy_query(query="shape",shape="DistributionConfig")`), and every optional this suite is
/// about — the aliases, the default root object, the origin members each row leaves out and the
/// group's selection criteria — is left out of the document on purpose.
fn config_xml(row: &Row, reference: &str) -> String {
    let mut out = format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>{}</Quantity><Items>",
        row.origins.len()
    );
    for spec in &row.origins {
        out.push_str(&origin_xml(spec));
    }
    out.push_str("</Items></Origins>");
    let target = if row.grouped {
        out.push_str(&format!(
            "<OriginGroups><Quantity>1</Quantity><Items><OriginGroup><Id>{GROUP_ID}</Id>\
             <FailoverCriteria><StatusCodes><Quantity>{}</Quantity><Items>",
            FAILOVER_STATUS_CODES.len()
        ));
        for status in FAILOVER_STATUS_CODES {
            out.push_str(&format!("<StatusCode>{status}</StatusCode>"));
        }
        out.push_str(&format!(
            "</Items></StatusCodes></FailoverCriteria><Members><Quantity>{}</Quantity><Items>",
            row.origins.len().min(2)
        ));
        for spec in row.origins.iter().take(2) {
            out.push_str(&format!(
                "<OriginGroupMember><OriginId>{}</OriginId></OriginGroupMember>",
                spec.id
            ));
        }
        out.push_str("</Items></Members></OriginGroup></Items></OriginGroups>");
        GROUP_ID.to_string()
    } else {
        row.origins
            .first()
            .map(|spec| spec.id.to_string())
            .unwrap_or_default()
    };
    out.push_str(&format!(
        "<DefaultCacheBehavior><TargetOriginId>{target}</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <AllowedMethods><Quantity>2</Quantity><Items><Method>GET</Method>\
         <Method>HEAD</Method></Items></AllowedMethods>{LEGACY_CACHE_KEY}\
         </DefaultCacheBehavior>\
         <Comment>{reference}</Comment>\
         <Enabled>true</Enabled>\
         </DistributionConfig>"
    ));
    out
}

/// The `DistributionConfig` element of a `Distribution` payload.
fn config_of(answer: &Answer) -> &Node {
    answer.root().at("DistributionConfig").unwrap_or_else(|| {
        panic!(
            "expected the answer to carry the distribution's configuration, got {}",
            answer.raw
        )
    })
}

/// The text of the element at `path`, which the configuration must REPORT: an absent element
/// fails the case, because the rule is about members the service supplies rather than leaves out.
fn member<'a>(node: &'a Node, path: &str, case: &str, context: &str, raw: &str) -> &'a str {
    node.text_at(path).unwrap_or_else(|| {
        panic!("case {case} ({context}): expected the configuration to report {path}, got {raw}")
    })
}

/// Hold one projection of a stored configuration to the rule: the members the request stated
/// echoed unchanged and in order, and the ones it left out reported with the value the service
/// supplies.
fn assert_reports_the_stored_configuration(row: &Row, context: &str, config: &Node, raw: &str) {
    let case = row.case;
    for (path, expected) in [
        ("Aliases/Quantity", "0".to_string()),
        ("DefaultRootObject", String::new()),
        ("Origins/Quantity", row.origins.len().to_string()),
    ] {
        let answered = member(config, path, case, context, raw);
        assert_eq!(
            answered, expected,
            "case {case} ({context}): expected {path} {expected:?}, got {answered:?} in {raw}"
        );
    }

    let origins: Vec<&Node> = config
        .at("Origins/Items")
        .map(|items| items.children_named("Origin"))
        .unwrap_or_default();
    let reported: Vec<&str> = origins
        .iter()
        .map(|origin| origin.text_at("Id").unwrap_or_default())
        .collect();
    let submitted: Vec<&str> = row.origins.iter().map(|spec| spec.id).collect();
    assert_eq!(
        reported, submitted,
        "case {case} ({context}): expected the origins in the order the request stated them \
         ({submitted:?}), got {reported:?} in {raw}"
    );

    for (spec, origin) in row.origins.iter().zip(origins.iter()) {
        let id = spec.id;
        let (attempts, timeout) = spec
            .connection
            .unwrap_or((DEFAULT_CONNECTION_ATTEMPTS, DEFAULT_CONNECTION_TIMEOUT));
        let (read, keepalive) = spec.timeouts.unwrap_or((
            DEFAULT_ORIGIN_READ_TIMEOUT,
            DEFAULT_ORIGIN_KEEPALIVE_TIMEOUT,
        ));
        let protocols: Vec<&str> = spec
            .ssl_protocols
            .map(<[&str]>::to_vec)
            .unwrap_or_else(|| DEFAULT_ORIGIN_SSL_PROTOCOLS.to_vec());
        for (path, expected) in [
            ("DomainName", domain_name(id)),
            // The members a request may leave out, each reported with the value the request
            // stated or the one the service supplies for it.
            ("OriginPath", String::new()),
            (
                "CustomHeaders/Quantity",
                u8::from(spec.header).to_string(),
            ),
            ("ConnectionAttempts", attempts.to_string()),
            ("ConnectionTimeout", timeout.to_string()),
            ("OriginShield/Enabled", "false".to_string()),
            ("OriginAccessControlId", String::new()),
            ("CustomOriginConfig/OriginReadTimeout", read.to_string()),
            (
                "CustomOriginConfig/OriginKeepaliveTimeout",
                keepalive.to_string(),
            ),
            (
                "CustomOriginConfig/OriginSslProtocols/Quantity",
                protocols.len().to_string(),
            ),
        ] {
            let answered = member(origin, path, case, context, raw);
            assert_eq!(
                answered, expected,
                "case {case} ({context}): expected the origin {id} to report {path} as \
                 {expected:?}, got {answered:?} in {raw}"
            );
        }
        let reported_protocols: Vec<&str> = origin
            .at("CustomOriginConfig/OriginSslProtocols/Items")
            .map(|items| {
                items
                    .children_named("SslProtocol")
                    .into_iter()
                    .map(Node::text)
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            reported_protocols, protocols,
            "case {case} ({context}): expected the origin {id} to report the SSL protocols \
             {protocols:?}, got {reported_protocols:?} in {raw}"
        );
        if spec.header {
            let value = member(
                origin,
                "CustomHeaders/Items/OriginCustomHeader/HeaderValue",
                case,
                context,
                raw,
            );
            assert_eq!(
                value, id,
                "case {case} ({context}): expected the origin {id} to carry its own custom \
                 header value, got {value:?} in {raw}"
            );
        }
    }

    if row.grouped {
        let group = config.at("OriginGroups/Items/OriginGroup").unwrap_or_else(|| {
            panic!("case {case} ({context}): expected the configuration to report its origin group, got {raw}")
        });
        let criteria = member(group, "SelectionCriteria", case, context, raw);
        assert_eq!(
            criteria, DEFAULT_ORIGIN_GROUP_SELECTION_CRITERIA,
            "case {case} ({context}): expected the group that named no selection criteria to \
             report {DEFAULT_ORIGIN_GROUP_SELECTION_CRITERIA:?}, got {criteria:?} in {raw}"
        );
        let statuses: Vec<&str> = group
            .at("FailoverCriteria/StatusCodes/Items")
            .map(|items| {
                items
                    .children_named("StatusCode")
                    .into_iter()
                    .map(Node::text)
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            statuses,
            FAILOVER_STATUS_CODES.to_vec(),
            "case {case} ({context}): expected the failover statuses in the order the criteria \
             stated them ({FAILOVER_STATUS_CODES:?}), got {statuses:?} in {raw}"
        );
        let members: Vec<&str> = group
            .at("Members/Items")
            .map(|items| {
                items
                    .children_named("OriginGroupMember")
                    .into_iter()
                    .map(|entry| entry.text_at("OriginId").unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<&str> = submitted.iter().take(2).copied().collect();
        assert_eq!(
            members, expected,
            "case {case} ({context}): expected the group's members in the order the request \
             stated them ({expected:?}), got {members:?} in {raw}"
        );
    } else {
        let quantity = member(config, "OriginGroups/Quantity", case, context, raw);
        assert_eq!(
            quantity, "0",
            "case {case} ({context}): expected a configuration stating no origin group to \
             report OriginGroups/Quantity 0, got {quantity:?} in {raw}"
        );
    }
}

/// The create's echo, `GetDistribution` and `GetDistributionConfig` are three projections of ONE
/// stored configuration, and the document the last of them hands back is a configuration the
/// service admits BACK unchanged — so a read-modify-write round trip converges.
#[tokio::test]
async fn the_stored_configuration_has_one_projection_and_round_trips() {
    let router = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let reference = format!("one-projection-{index}");
        let created = create_distribution(&router, &config_xml(&row, &reference)).await;
        assert_eq!(
            created.status, 201,
            "case {case}: expected the configuration to be stored, got {} with {}",
            created.status, created.raw
        );
        let id = created.root().text_at("Id").unwrap_or_default().to_string();

        let echoed = config_of(&created);
        assert_reports_the_stored_configuration(&row, "CreateDistribution", echoed, &created.raw);

        let read = get_distribution(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected HTTP 200 from GetDistribution, got {} with {}",
            read.status, read.raw
        );
        let read_config = config_of(&read);
        assert_reports_the_stored_configuration(&row, "GetDistribution", read_config, &read.raw);

        let document = get_distribution_config(&router, &id).await;
        assert_eq!(
            document.status, 200,
            "case {case}: expected HTTP 200 from GetDistributionConfig, got {} with {}",
            document.status, document.raw
        );
        assert_reports_the_stored_configuration(
            &row,
            "GetDistributionConfig",
            document.root(),
            &document.raw,
        );

        // ONE stored record, so the three projections of it are the same document.
        let stored = rendered(Some(echoed));
        for (context, projection) in [
            ("GetDistribution", rendered(Some(read_config))),
            ("GetDistributionConfig", rendered(Some(document.root()))),
        ] {
            assert_eq!(
                projection, stored,
                "case {case}: expected {context} to report the configuration the create stored \
                 ({stored}), got {projection}"
            );
        }

        // And the document a read hands back is one the service admits BACK: submitted EXACTLY
        // as the service wrote it, it stores the same configuration again rather than a
        // different one.
        let resubmitted =
            put_distribution_config(&router, &id, &document.raw, document.header("etag")).await;
        assert_eq!(
            resubmitted.status, 200,
            "case {case}: expected the configuration the service reported to be admitted back, \
             got {} with {}",
            resubmitted.status, resubmitted.raw
        );
        let after = config_of(&resubmitted);
        assert_reports_the_stored_configuration(
            &row,
            "UpdateDistribution of the reported configuration",
            after,
            &resubmitted.raw,
        );
        let rewritten = rendered(Some(after));
        assert_eq!(
            rewritten, stored,
            "case {case}: expected re-submitting the reported configuration to write the same \
             configuration ({stored}), got {rewritten}"
        );
        let read_again = get_distribution(&router, &id).await;
        let settled = rendered(Some(config_of(&read_again)));
        assert_eq!(
            settled, stored,
            "case {case}: expected the distribution to still hold the configuration it was \
             created with ({stored}), got {settled}"
        );
    }
}
