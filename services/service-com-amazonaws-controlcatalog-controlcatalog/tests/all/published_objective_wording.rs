// SPDX-License-Identifier: CC0-1.0

//! An objective is a PUBLICATION keyed to its published ARN: `ListObjectives` serves the
//! library's own `Name` and `Description` for that identifier, byte for byte.
//!
//! `ObjectiveSummary` requires `Arn`, `Name`, `Description`, `Domain`, `CreateTime` and
//! `LastUpdateTime`, and `Arn` is an `ObjectiveArn`
//! (`^arn:(aws(?:[-a-z]*)?):controlcatalog:::objective/[0-9a-z]+$`) documented as "[t]he
//! Amazon Resource Name (ARN) that identifies the objective", beside "[t]he name of the
//! objective" and "[t]he description of the objective"
//! (`smithy_query(query="shape", shape="ObjectiveSummary",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`).
//! None of those members has a request-derived or state-derived part: the catalog is a
//! global, read-only publication, so the identifier FIXES the text. An objective's text is
//! therefore never clipped to its opening clause, re-worded, or replaced by this project's
//! own account of the objective's subject — and the text the library publishes under one
//! identifier is served under that identifier and no other.
//!
//! The table below is the rule's rows, one published objective each. Source: the
//! Control Catalog's own published ontology, as `src/state/published_ontology.rs` serves it
//! and `published_catalog_identity::PUBLISHED_ENTRIES` records it (that module documents
//! the provenance of every identifier and paragraph). The rows span what the rule
//! generalises over: paragraphs of one sentence and of several, five published domains,
//! objectives whose published paragraph is quoted by the step this suite was written for
//! and four that no step named, two objectives published under ONE domain, a name carrying
//! a parenthesised initialism, and one paragraph whose opening clause is itself a complete
//! sentence — the shape a clipped description hides behind.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::control_catalog::{at_path, catalog_kind_arn, drain, Emulator};

/// The resource segment an objective's ARN carries, as the modeled `ObjectiveArn` pattern
/// spells it.
const OBJECTIVE: &str = "objective";
/// The resource segment a domain's ARN carries, as the modeled `DomainArn` pattern spells
/// it.
const DOMAIN: &str = "domain";

/// One objective the Control Catalog publishes, with the identity and the text it
/// publishes for it.
struct PublishedObjective {
    /// The opaque identifier the objective's published ARN carries.
    identifier: &'static str,
    name: &'static str,
    description: &'static str,
    /// The published identifier of the domain the objective belongs to.
    domain_identifier: &'static str,
    domain_name: &'static str,
}

/// The identity and access management domain's published identifier and name.
const IDENTITY_AND_ACCESS_MANAGEMENT: (&str, &str) =
    ("avh1ncrx6oyndrbsv0rfywvat", "Identity and access management");
/// The data protection domain's published identifier and name.
const DATA_PROTECTION: (&str, &str) = ("884eyhr622uy73h6i1mjb9lfb", "Data protection");
/// The asset management domain's published identifier and name.
const ASSET_MANAGEMENT: (&str, &str) = ("d4msesd9vvmzmmuvlv06m92uq", "Asset management");
/// The business continuity and recovery domain's published identifier and name.
const BUSINESS_CONTINUITY: (&str, &str) = (
    "33mjpzadrlwo1by3c1012ai5i",
    "Business continuity and recovery",
);
/// The incident management domain's published identifier and name.
const INCIDENT_MANAGEMENT: (&str, &str) = ("acslzu9jr992jv4hjejegjnf0", "Incident management");

/// The published objectives this suite drives the rule over.
const PUBLISHED_OBJECTIVES: &[PublishedObjective] = &[
    // Authentication and the access restrictions that follow it: one sentence, naming the
    // four subjects the objective covers.
    PublishedObjective {
        identifier: "ed77in07qyp1nr2ccgkcrz7km",
        name: "Authentication and access control",
        description: "This control objective focuses on user and system authentication, \
                      password management policies, privileged account management, and \
                      access controls restrictions.",
        domain_identifier: IDENTITY_AND_ACCESS_MANAGEMENT.0,
        domain_name: IDENTITY_AND_ACCESS_MANAGEMENT.1,
    },
    // The de-identification objective: TWO sentences, the first of which ends in a
    // complete clause, so a description clipped after it still reads as a sentence.
    PublishedObjective {
        identifier: "3azzgv15si1e2ccfnil9nev0p",
        name: "Data anonymization, tokenization, masking, and redaction",
        description: "This control objective focuses on data anonymization, tokenization, \
                      masking, and redaction to protect sensitive data to minimize the \
                      risk of unauthorized access to data, and data loss, corruption, or \
                      compromise. This includes truncating and replacing sensitive \
                      information with realistic data, but fictitious data or tokens to \
                      represent sensitive data for other purposes, such as data analytics.",
        domain_identifier: DATA_PROTECTION.0,
        domain_name: DATA_PROTECTION.1,
    },
    // The management of digital identities: one long sentence enumerating the whole
    // lifecycle of an account, the policies enforced over it and federated identities.
    PublishedObjective {
        identifier: "8z4woj2af765fxhlxc1cn7u4y",
        name: "Identity management",
        description: "This control objective focuses on the management of digital \
                      identities, including the creation, maintenance, verification, and \
                      retirement of user accounts, enforcement of authentication and \
                      authorization policies, and use of federated identities to reduce \
                      the risk of unauthorized access to resources and data.",
        domain_identifier: IDENTITY_AND_ACCESS_MANAGEMENT.0,
        domain_name: IDENTITY_AND_ACCESS_MANAGEMENT.1,
    },
    PublishedObjective {
        identifier: "ad11p1961s8erra9m185wa1nn",
        name: "Asset inventory management",
        description: "This control objective focuses on maintaining an accurate and \
                      up-to-date inventory of assets, including hardware, software, and \
                      data, to protect organization investments from harm or loss.",
        domain_identifier: ASSET_MANAGEMENT.0,
        domain_name: ASSET_MANAGEMENT.1,
    },
    PublishedObjective {
        identifier: "ckq1iu6726fp2eyp3zhbctae4",
        name: "Data classification and handling",
        description: "This control objective focuses on the classification of data based \
                      on its sensitivity and implementation of appropriate controls for \
                      handling and protecting data based on its classification. This \
                      includes data handling procedures, access controls, and data loss \
                      prevention (DLP) solutions to minimize the risk of data loss, \
                      corruption, or compromise.",
        domain_identifier: DATA_PROTECTION.0,
        domain_name: DATA_PROTECTION.1,
    },
    PublishedObjective {
        identifier: "9l3arklghxiyc6ehiknf70gti",
        name: "Business continuity",
        description: "This control objective focuses on developing and maintaining plans, \
                      procedures, and protocols that support an organization's ability to \
                      recover critical business functions in the event of a disruption, \
                      including backup and recovery and business impact analysis.",
        domain_identifier: BUSINESS_CONTINUITY.0,
        domain_name: BUSINESS_CONTINUITY.1,
    },
    // The governance and administration of identities and of the entitlements they hold:
    // one sentence, and a name carrying the library's own parenthesised initialism.
    PublishedObjective {
        identifier: "9ucn0zcov6v75qgybs43bqlb8",
        name: "Identity governance and administration (IGA)",
        description: "This control objective focuses on the policies, procedures, and \
                      technologies used to manage user identities and access entitlements \
                      throughout their lifecycle.",
        domain_identifier: IDENTITY_AND_ACCESS_MANAGEMENT.0,
        domain_name: IDENTITY_AND_ACCESS_MANAGEMENT.1,
    },
    // The planning an organization does before an incident: TWO sentences, the second of
    // which states what the first enables.
    PublishedObjective {
        identifier: "asbzma1bnognuxjbc67dbbbxb",
        name: "Incident response planning",
        description: "This control objective focuses on developing and maintaining incident \
                      response plans, assimilating an incident response team, defining roles \
                      and responsibilities, and conducting incident response training and \
                      exercises. This enables the organization to act quickly and respond \
                      efficiently in the event of a threat.",
        domain_identifier: INCIDENT_MANAGEMENT.0,
        domain_name: INCIDENT_MANAGEMENT.1,
    },
    // The handling of an incident in flight, published as a second objective of the same
    // domain: two objectives of one domain whose subjects are neighbours, so a record
    // served under the other's identifier shows here.
    PublishedObjective {
        identifier: "q5m8ag0ewo2q1gj2egt0oiw6",
        name: "Incident containment and mitigation",
        description: "This control objective focuses on containing and limiting the impact \
                      of security incidents, and mitigating the root cause of an incident to \
                      prevent further damage to the organization and assets.",
        domain_identifier: INCIDENT_MANAGEMENT.0,
        domain_name: INCIDENT_MANAGEMENT.1,
    },
];

/// The page sizes each walk is made with: the listing's own page, one objective per page
/// (so the published text has to survive a resumed walk) and a size that splits the
/// population unevenly.
const PAGE_SIZES: [Option<u32>; 3] = [None, Some(1), Some(7)];

/// The objective served under `arn`, or a panic naming the case.
fn served<'a>(objectives: &'a [Value], arn: &str, case: &str) -> &'a Value {
    objectives
        .iter()
        .find(|objective| at_path(objective, &["Arn"]) == Some(arn))
        .unwrap_or_else(|| {
            let arns: BTreeSet<&str> = objectives
                .iter()
                .filter_map(|objective| at_path(objective, &["Arn"]))
                .collect();
            panic!("case {case}: ListObjectives must serve {arn}, got {arns:?}")
        })
}

/// A member of a served objective, as a string, or a panic naming the case.
fn member<'a>(objective: &'a Value, path: &[&str], case: &str) -> &'a str {
    at_path(objective, path)
        .unwrap_or_else(|| panic!("case {case}: {path:?} is missing or not a string in {objective:?}"))
}

/// Every published objective is served under its published ARN, with the library's own
/// name and paragraph for that identifier and the domain it is published under — at every
/// page size the listing is walked with.
#[tokio::test]
async fn every_published_objective_is_served_with_the_published_text_for_its_arn() {
    let emulator = Emulator::new();

    for page_size in PAGE_SIZES {
        let objectives = drain(&emulator, "/objectives", "Objectives", page_size, "{}").await;

        for row in PUBLISHED_OBJECTIVES {
            let arn = catalog_kind_arn(OBJECTIVE, row.identifier);
            let case = format!("objective {} maxResults={page_size:?}", row.identifier);
            let objective = served(&objectives, &arn, &case);

            assert_eq!(
                member(objective, &["Name"], &case),
                row.name,
                "case {case}: expected the published name {:?}, got {:?}",
                row.name,
                objective["Name"]
            );
            assert_eq!(
                member(objective, &["Description"], &case),
                row.description,
                "case {case}: expected the published paragraph {:?}, got {:?}",
                row.description,
                objective["Description"]
            );
            assert_eq!(
                member(objective, &["Domain", "Arn"], &case),
                catalog_kind_arn(DOMAIN, row.domain_identifier),
                "case {case}: expected the published domain ARN, got {:?}",
                objective["Domain"]
            );
            assert_eq!(
                member(objective, &["Domain", "Name"], &case),
                row.domain_name,
                "case {case}: expected the domain's published name {:?}, got {:?}",
                row.domain_name,
                objective["Domain"]
            );
        }
    }
}

/// A published paragraph is served under the ARN the library publishes it for and under no
/// other objective ARN.
///
/// The other direction of the same rule: a paragraph re-used for a neighbouring entry, or
/// an entry served under a second ARN, is invisible to a per-ARN lookup but hands a client
/// that joins its records on the text two objectives where the library publishes one.
#[tokio::test]
async fn a_published_paragraph_is_served_under_its_own_arn_only() {
    let emulator = Emulator::new();
    let objectives = drain(&emulator, "/objectives", "Objectives", None, "{}").await;

    for row in PUBLISHED_OBJECTIVES {
        let case = format!("objective {}", row.identifier);
        let published = catalog_kind_arn(OBJECTIVE, row.identifier);
        for (member_name, text) in [("Name", row.name), ("Description", row.description)] {
            let carrying: Vec<&str> = objectives
                .iter()
                .filter(|objective| at_path(objective, &[member_name]) == Some(text))
                .filter_map(|objective| at_path(objective, &["Arn"]))
                .collect();
            assert_eq!(
                carrying,
                vec![published.as_str()],
                "case {case}: the published {member_name} must be served under \
                 {published} and nothing else, got {carrying:?}"
            );
        }
    }
}

/// The objective a client reads through its domain's filter is the same record, member for
/// member, as the one the unfiltered page carries.
///
/// A client walks `ListDomains` -> `ListObjectives` narrowed to the domain ARN it
/// harvested, so the filtered page is where it reads the published text in practice.
#[tokio::test]
async fn a_domain_filter_serves_its_objectives_with_the_same_published_text() {
    let emulator = Emulator::new();
    let whole = drain(&emulator, "/objectives", "Objectives", None, "{}").await;

    for row in PUBLISHED_OBJECTIVES {
        let arn = catalog_kind_arn(OBJECTIVE, row.identifier);
        let domain_arn = catalog_kind_arn(DOMAIN, row.domain_identifier);
        let body = format!(r#"{{"ObjectiveFilter":{{"Domains":[{{"Arn":"{domain_arn}"}}]}}}}"#);

        for page_size in PAGE_SIZES {
            let case = format!(
                "objective {} filtered to {domain_arn} maxResults={page_size:?}",
                row.identifier
            );
            let filtered = drain(&emulator, "/objectives", "Objectives", page_size, &body).await;
            let through_filter = served(&filtered, &arn, &case);
            assert_eq!(
                through_filter,
                served(&whole, &arn, &case),
                "case {case}: the filtered and the unfiltered listing must report one \
                 record"
            );
            assert_eq!(
                member(through_filter, &["Description"], &case),
                row.description,
                "case {case}: expected the published paragraph {:?}, got {:?}",
                row.description,
                through_filter["Description"]
            );
        }
    }
}
