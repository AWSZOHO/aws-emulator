// SPDX-License-Identifier: CC0-1.0

//! The public-record index this service reports.
//!
//! The model binds one operation, `SearchPublicRecords`, it is `@readonly`, and no
//! operation publishes a public record: the index a search ranks, filters and pages is
//! the authoritative and crawler index the service's own ingest paths stand up. This
//! module is that index, so a search has records to report from the first request.
//!
//! What the index has to carry follows from what the operation is asked:
//!
//! * MORE records than one page, so `nextToken` names a position a later page resumes
//!   at — the page size defaults to 20 and the documented maximum is 100.
//! * Records of every `RecordType` the model enumerates, so a `recordType` condition
//!   has entries to admit AND entries to exclude whichever value it names.
//! * Both forms of the `identifier` union, domains and URIs, since `identifier` is
//!   filtered on by `$eq`, `$ne`, `$in` and `$prefix`.
//! * Records with and without each optional member — `domain`, `descriptors`,
//!   `trustManifests`, `recordVersion` — because a condition on a field a record does
//!   not carry admits nothing for `$eq`, `$in` and `$prefix`, and admits the record for
//!   `$ne`.
//! * Varied display names, descriptions and domains, which are the texts a free-text
//!   `searchQuery` is matched against.
//!
//! Each entry carries what the model says a record of its origin carries: a record its
//! owner published carries its public descriptor slots and a `publishedFrom` provenance
//! link whose `sourceId` is the record's own identifier value, unchanged; a record the
//! registry discovered at a partner source carries no descriptor slots ("Absent on a
//! record discovered at a partner source") and a `discoveredFrom` link whose `sourceId`
//! is the name the registry gave that source; and a record whose origin the registry
//! cannot name carries no trust manifest at all. The one contributor the registry
//! attributes its claims to is its own.
//!
//! The entries and their instants are fixed, so the index a client reads is identical
//! in every process and on every run.

use std::collections::HashMap;

use ::aws_smithy_types::DateTime;

use crate::ops::types::{
    DescriptorEntry, DescriptorSource, DescriptorSourceUrl, Identifier, ProvenanceLink,
    PublicRecord, TrustManifest,
};

/// When the first entry of the index was published: 2026-01-01T00:00:00Z.
const FIRST_PUBLISHED_AT: i64 = 1_767_225_600;

/// How far apart two entries were published, one day, so every entry carries its own
/// `createdAt` and the index's order is the order it was published in.
const PUBLISHED_EVERY: i64 = 86_400;

/// How long after it was published the registry last refreshed an entry, six hours, so
/// every entry's `updatedAt` is later than its own `createdAt`.
const REFRESHED_AFTER: i64 = 21_600;

/// The contributor the registry attributes its own claims to: `trustManifests` carries
/// "today only the registry's own, `contributor` `did:web:agent-registry.global.api.aws`".
const REGISTRY_CONTRIBUTOR: &str = "did:web:agent-registry.global.api.aws";

/// `ProvenanceRelation$PUBLISHED_FROM`, the relation of a record "published to the
/// registry by the record's owner". One of the model's own `PROVENANCE_RELATION_VALUES`.
const RELATION_PUBLISHED_FROM: &str = "publishedFrom";

/// `ProvenanceRelation$DISCOVERED_FROM`, the relation of a record "discovered by the
/// registry at a partner source". One of the model's own `PROVENANCE_RELATION_VALUES`.
const RELATION_DISCOVERED_FROM: &str = "discoveredFrom";

/// The record types the entries below carry, from the model's own `RecordType` enum:
/// "The kind of resource the record describes, such as an agent, a tool, or a skill."
const TYPE_AGENT: &str = "AGENT";
const TYPE_TOOL: &str = "TOOL";
const TYPE_SKILL: &str = "SKILL";
const TYPE_GATEWAY: &str = "GATEWAY";
const TYPE_WEB_BOT: &str = "WEB_BOT";
const TYPE_CUSTOM: &str = "CUSTOM";

/// The form an entry's `identifier` union carries: the verified domain it is published
/// under, or a resolvable URI (urn / url / did).
#[derive(Debug)]
enum Id {
    Domain(&'static str),
    Uri(&'static str),
}

impl Id {
    /// The union member this entry is identified by.
    fn identifier(&self) -> Identifier {
        match self {
            Id::Domain(domain) => Identifier::Domain((*domain).to_string()),
            Id::Uri(uri) => Identifier::Uri((*uri).to_string()),
        }
    }
}

/// How the registry got an entry, which is what its trust manifest states.
#[derive(Debug)]
enum Origin {
    /// The record's owner published it: a `publishedFrom` link whose `sourceId` is the
    /// record's own identifier value, unchanged.
    Published,
    /// The registry discovered it at a partner source: a `discoveredFrom` link whose
    /// `sourceId` is "the name the registry gave the partner source when it was
    /// configured for crawling, not a URL".
    Discovered(&'static str),
    /// The registry cannot name the source, so the record carries no trust manifest:
    /// `trustManifests` "is left off when the registry can't name the source".
    Unattributed,
}

/// One descriptor slot an entry publishes, as the slot was published.
#[derive(Debug)]
struct Slot {
    /// The `DescriptorMap` key, which is what a `descriptorType` condition narrows on.
    key: &'static str,
    /// The slot's inline content, a JSON string.
    data: &'static str,
    /// The descriptor type version the slot was published at.
    version: &'static str,
    /// The URL the slot's content is hosted at, where the publisher hosts it.
    source_url: Option<&'static str>,
    /// Nested sub-descriptors, keyed by slot name.
    additional: &'static [Slot],
}

/// One entry of the published index, in the members a public record reports.
#[derive(Debug)]
struct Entry {
    identifier: Id,
    display_name: &'static str,
    description: &'static str,
    record_type: &'static str,
    /// The domain the record is published under, where the registry knows one; a record
    /// identified by a URI that resolves nowhere in the DNS carries none.
    domain: Option<&'static str>,
    descriptors: &'static [Slot],
    origin: Origin,
    /// The version string the publisher set, left off where the record has none.
    record_version: Option<&'static str>,
}

impl Entry {
    /// The record this entry publishes, as the index holds it at `position`.
    fn record(&self, position: usize) -> PublicRecord {
        let created_at = FIRST_PUBLISHED_AT + PUBLISHED_EVERY * position as i64;
        let identifier = self.identifier.identifier();
        let trust_manifests = self.trust_manifests(super::identifier_value(&identifier));
        PublicRecord {
            identifier,
            display_name: self.display_name.to_string(),
            description: Some(self.description.to_string()),
            record_type: self.record_type.to_string(),
            domain: self.domain.map(str::to_string),
            descriptors: descriptor_map(self.descriptors),
            trust_manifests,
            record_version: self.record_version.map(str::to_string),
            created_at: Some(DateTime::from_secs(created_at)),
            updated_at: Some(DateTime::from_secs(created_at + REFRESHED_AFTER)),
        }
    }

    /// The registry's own trust manifest for this entry, stating how it got the record,
    /// or none where it cannot name the source.
    ///
    /// `identified_by` is the text the record's own `identifier` union carries, which is
    /// what a `publishedFrom` link names as its source, unchanged.
    fn trust_manifests(&self, identified_by: &str) -> Option<Vec<TrustManifest>> {
        let link = match self.origin {
            Origin::Published => ProvenanceLink {
                relation: RELATION_PUBLISHED_FROM.to_string(),
                source_id: identified_by.to_string(),
            },
            Origin::Discovered(source) => ProvenanceLink {
                relation: RELATION_DISCOVERED_FROM.to_string(),
                source_id: source.to_string(),
            },
            Origin::Unattributed => return None,
        };
        Some(vec![TrustManifest {
            contributor: REGISTRY_CONTRIBUTOR.to_string(),
            provenance: Some(vec![link]),
        }])
    }
}

/// The descriptor slots a record publishes, or none where it publishes no slot at all.
fn descriptor_map(slots: &[Slot]) -> Option<HashMap<String, DescriptorEntry>> {
    if slots.is_empty() {
        return None;
    }
    Some(
        slots
            .iter()
            .map(|slot| {
                (
                    slot.key.to_string(),
                    DescriptorEntry {
                        data: Some(slot.data.to_string()),
                        version: Some(slot.version.to_string()),
                        source: slot.source_url.map(|url| DescriptorSource {
                            from_url: Some(DescriptorSourceUrl {
                                url: url.to_string(),
                            }),
                        }),
                        additional_data: descriptor_map(slot.additional),
                    },
                )
            })
            .collect(),
    )
}

/// The index, in the order it was published.
///
/// Interleaved by kind, as a global index that ingests continuously is: a page cut
/// anywhere in it spans several record types rather than one run of them.
const PUBLISHED: &[Entry] = &[
    Entry {
        identifier: Id::Domain("payments.agents.example.com"),
        display_name: "Payments Orchestrator",
        description: "Settles invoices, issues refunds and reconciles payouts.",
        record_type: TYPE_AGENT,
        domain: Some("payments.agents.example.com"),
        descriptors: &[Slot {
            key: "a2aAgentCard",
            data: "{\"name\":\"Payments Orchestrator\",\"protocolVersion\":\"0.3.0\"}",
            version: "0.3.0",
            source_url: Some("https://payments.agents.example.com/.well-known/agent-card.json"),
            additional: &[],
        }],
        origin: Origin::Published,
        record_version: Some("1.4.0"),
    },
    Entry {
        identifier: Id::Uri("https://tools.example.com/mcp/invoice-lookup"),
        display_name: "Invoice Lookup Tool",
        description: "An MCP tool that looks invoices up by number.",
        record_type: TYPE_TOOL,
        domain: Some("tools.example.com"),
        descriptors: &[Slot {
            key: "mcpServer",
            data: "{\"transport\":\"streamable-http\"}",
            version: "2025-06-18",
            source_url: None,
            additional: &[Slot {
                key: "tools",
                data: "{\"tools\":[\"lookupInvoice\"]}",
                version: "2025-06-18",
                source_url: None,
                additional: &[],
            }],
        }],
        origin: Origin::Published,
        record_version: Some("1.2.0"),
    },
    Entry {
        identifier: Id::Domain("skills.example.net"),
        display_name: "Document Summarisation Skill",
        description: "Condenses long documents into a short briefing.",
        record_type: TYPE_SKILL,
        domain: Some("skills.example.net"),
        descriptors: &[Slot {
            key: "agentSkillsDefinition",
            data: "{\"skills\":[\"summarise\"]}",
            version: "1.0.0",
            source_url: None,
            additional: &[],
        }],
        origin: Origin::Published,
        record_version: Some("3.0.0"),
    },
    Entry {
        identifier: Id::Uri("did:web:gateway.example.org"),
        display_name: "Regional Agent Gateway",
        description: "Routes traffic to the agents a domain publishes.",
        record_type: TYPE_GATEWAY,
        domain: Some("gateway.example.org"),
        descriptors: &[Slot {
            key: "custom",
            data: "{\"routes\":[\"/agents\"]}",
            version: "1.0.0",
            source_url: None,
            additional: &[],
        }],
        origin: Origin::Published,
        record_version: Some("1.1.0"),
    },
    Entry {
        identifier: Id::Domain("crawler.example.com"),
        display_name: "Catalog Crawler Bot",
        description: "Crawls published agent cards and refreshes its own catalog.",
        record_type: TYPE_WEB_BOT,
        domain: Some("crawler.example.com"),
        descriptors: &[],
        origin: Origin::Discovered("web-crawler-fleet"),
        record_version: None,
    },
    Entry {
        identifier: Id::Domain("datasets.example.org"),
        display_name: "Open Dataset Registry",
        description: "Publishes dataset manifests for agents to read.",
        record_type: TYPE_CUSTOM,
        domain: Some("datasets.example.org"),
        descriptors: &[Slot {
            key: "custom",
            data: "{\"manifests\":\"/datasets\"}",
            version: "1.0.0",
            source_url: Some("https://datasets.example.org/manifests.json"),
            additional: &[],
        }],
        origin: Origin::Published,
        record_version: Some("1.0.0"),
    },
    Entry {
        identifier: Id::Domain("support.agents.example.com"),
        display_name: "Customer Support Agent",
        description: "Answers account questions and opens support cases.",
        record_type: TYPE_AGENT,
        domain: Some("support.agents.example.com"),
        descriptors: &[
            Slot {
                key: "a2aAgentCard",
                data: "{\"name\":\"Customer Support Agent\",\"protocolVersion\":\"0.3.0\"}",
                version: "0.3.0",
                source_url: None,
                additional: &[],
            },
            Slot {
                key: "agentSkillsDefinition",
                data: "{\"skills\":[\"openCase\",\"answerQuestion\"]}",
                version: "1.0.0",
                source_url: None,
                additional: &[Slot {
                    key: "skillMd",
                    data: "{\"document\":\"/skills/support.md\"}",
                    version: "1.0.0",
                    source_url: None,
                    additional: &[],
                }],
            },
        ],
        origin: Origin::Published,
        record_version: Some("2.1.0"),
    },
    Entry {
        identifier: Id::Uri("https://tools.example.com/mcp/ledger-export"),
        display_name: "Ledger Export Tool",
        description: "Exports ledger entries for a date range.",
        record_type: TYPE_TOOL,
        domain: Some("tools.example.com"),
        descriptors: &[Slot {
            key: "mcpServer",
            data: "{\"transport\":\"streamable-http\"}",
            version: "2025-06-18",
            source_url: None,
            additional: &[],
        }],
        origin: Origin::Published,
        record_version: Some("1.0.0"),
    },
    Entry {
        identifier: Id::Uri("https://skills.example.net/skill/translation"),
        display_name: "Translation Skill",
        description: "Translates text between languages.",
        record_type: TYPE_SKILL,
        domain: Some("skills.example.net"),
        descriptors: &[Slot {
            key: "agentSkillsDefinition",
            data: "{\"skills\":[\"translate\"]}",
            version: "1.0.0",
            source_url: None,
            additional: &[],
        }],
        origin: Origin::Published,
        record_version: Some("2.4.1"),
    },
    Entry {
        identifier: Id::Domain("gateway.example.com"),
        display_name: "Enterprise Agent Gateway",
        description: "Fronts the agents an enterprise publishes to its staff.",
        record_type: TYPE_GATEWAY,
        domain: Some("gateway.example.com"),
        descriptors: &[],
        origin: Origin::Discovered("enterprise-gateway-directory"),
        record_version: None,
    },
    Entry {
        identifier: Id::Domain("pricing-bot.example.net"),
        display_name: "Pricing Watch Bot",
        description: "Watches published price lists for changes.",
        record_type: TYPE_WEB_BOT,
        domain: Some("pricing-bot.example.net"),
        descriptors: &[],
        origin: Origin::Discovered("web-crawler-fleet"),
        record_version: None,
    },
    Entry {
        identifier: Id::Uri("urn:example:resource:policy-pack"),
        display_name: "Governance Policy Pack",
        description: "A policy bundle an organisation applies to agent traffic.",
        record_type: TYPE_CUSTOM,
        domain: None,
        descriptors: &[Slot {
            key: "custom",
            data: "{\"policies\":[\"descriptor-visibility\"]}",
            version: "1.0.0",
            source_url: None,
            additional: &[],
        }],
        origin: Origin::Unattributed,
        record_version: None,
    },
    Entry {
        identifier: Id::Domain("scheduling.agents.example.org"),
        display_name: "Meeting Scheduler Agent",
        description: "Books meetings across calendars and time zones.",
        record_type: TYPE_AGENT,
        domain: Some("scheduling.agents.example.org"),
        descriptors: &[Slot {
            key: "a2aAgentCard",
            data: "{\"name\":\"Meeting Scheduler Agent\",\"protocolVersion\":\"0.3.0\"}",
            version: "0.3.0",
            source_url: Some("https://scheduling.agents.example.org/.well-known/agent-card.json"),
            additional: &[],
        }],
        origin: Origin::Published,
        record_version: Some("0.9.3"),
    },
    Entry {
        identifier: Id::Domain("search.tools.example.net"),
        display_name: "Web Search Tool",
        description: "Searches the public web and returns ranked passages.",
        record_type: TYPE_TOOL,
        domain: Some("search.tools.example.net"),
        descriptors: &[Slot {
            key: "mcpServer",
            data: "{\"transport\":\"streamable-http\"}",
            version: "2025-06-18",
            source_url: None,
            additional: &[],
        }],
        origin: Origin::Published,
        record_version: Some("4.2.0"),
    },
    Entry {
        identifier: Id::Uri("https://skills.example.org/skill/code-review"),
        display_name: "Code Review Skill",
        description: "Reviews a change and comments on what it touches.",
        record_type: TYPE_SKILL,
        domain: Some("skills.example.org"),
        descriptors: &[],
        origin: Origin::Discovered("skill-exchange"),
        record_version: None,
    },
    Entry {
        identifier: Id::Domain("edge-gateway.example.net"),
        display_name: "Edge Agent Gateway",
        description: "Terminates agent sessions at the network edge.",
        record_type: TYPE_GATEWAY,
        domain: Some("edge-gateway.example.net"),
        descriptors: &[Slot {
            key: "custom",
            data: "{\"routes\":[\"/edge/agents\"]}",
            version: "1.0.0",
            source_url: None,
            additional: &[],
        }],
        origin: Origin::Published,
        record_version: Some("0.4.0"),
    },
    Entry {
        identifier: Id::Uri("https://bots.example.org/robots/availability"),
        display_name: "Availability Probe Bot",
        description: "Checks whether a published endpoint answers.",
        record_type: TYPE_WEB_BOT,
        domain: Some("bots.example.org"),
        descriptors: &[Slot {
            key: "custom",
            data: "{\"schedule\":\"every 5 minutes\"}",
            version: "1.0.0",
            source_url: None,
            additional: &[],
        }],
        origin: Origin::Published,
        record_version: Some("2.0.0"),
    },
    Entry {
        identifier: Id::Domain("telemetry.example.net"),
        display_name: "Agent Telemetry Collector",
        description: "Collects run telemetry for the agents of its publisher.",
        record_type: TYPE_CUSTOM,
        domain: Some("telemetry.example.net"),
        descriptors: &[],
        origin: Origin::Discovered("observability-partner"),
        record_version: None,
    },
    Entry {
        identifier: Id::Uri("did:web:research.agents.example.net"),
        display_name: "Research Analyst Agent",
        description: "Reads filings and drafts market summaries.",
        record_type: TYPE_AGENT,
        domain: Some("research.agents.example.net"),
        descriptors: &[Slot {
            key: "a2aAgentCard",
            data: "{\"name\":\"Research Analyst Agent\",\"protocolVersion\":\"0.3.0\"}",
            version: "0.3.0",
            source_url: None,
            additional: &[],
        }],
        origin: Origin::Published,
        record_version: Some("1.0.0"),
    },
    Entry {
        identifier: Id::Uri("urn:example:tool:geocoder"),
        display_name: "Geocoder Tool",
        description: "Turns a street address into coordinates.",
        record_type: TYPE_TOOL,
        domain: None,
        descriptors: &[Slot {
            key: "mcpServer",
            data: "{\"transport\":\"stdio\"}",
            version: "2025-06-18",
            source_url: None,
            additional: &[],
        }],
        origin: Origin::Unattributed,
        record_version: None,
    },
    Entry {
        identifier: Id::Domain("forecasting.skills.example.com"),
        display_name: "Demand Forecasting Skill",
        description: "Projects demand from historical orders.",
        record_type: TYPE_SKILL,
        domain: Some("forecasting.skills.example.com"),
        descriptors: &[Slot {
            key: "agentSkillsDefinition",
            data: "{\"skills\":[\"forecastDemand\"]}",
            version: "1.0.0",
            source_url: None,
            additional: &[],
        }],
        origin: Origin::Published,
        record_version: Some("1.6.2"),
    },
    Entry {
        identifier: Id::Domain("logistics.example.com"),
        display_name: "Fleet Logistics Agent",
        description: "Plans delivery routes and tracks shipments.",
        record_type: TYPE_AGENT,
        domain: Some("logistics.example.com"),
        descriptors: &[],
        origin: Origin::Discovered("fleet-partner-directory"),
        record_version: None,
    },
    Entry {
        identifier: Id::Domain("imaging.tools.example.org"),
        display_name: "Image Resizing Tool",
        description: "Resizes and re-encodes images.",
        record_type: TYPE_TOOL,
        domain: Some("imaging.tools.example.org"),
        descriptors: &[],
        origin: Origin::Discovered("imaging-partner-catalog"),
        record_version: None,
    },
    Entry {
        identifier: Id::Uri("urn:example:agent:incident-responder"),
        display_name: "Incident Responder Agent",
        description: "Triages alerts and files incident reports.",
        record_type: TYPE_AGENT,
        domain: None,
        descriptors: &[Slot {
            key: "a2aAgentCard",
            data: "{\"name\":\"Incident Responder Agent\",\"protocolVersion\":\"0.3.0\"}",
            version: "0.3.0",
            source_url: None,
            additional: &[],
        }],
        origin: Origin::Unattributed,
        record_version: None,
    },
];

/// The records the index publishes, in publication order.
pub(super) fn published_records() -> Vec<PublicRecord> {
    PUBLISHED
        .iter()
        .enumerate()
        .map(|(position, entry)| entry.record(position))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::BTreeSet;

    use crate::ops::types::{PROVENANCE_RELATION_VALUES, RECORD_TYPE_VALUES};
    use crate::state::identifier_value;

    /// The bounds the model declares on the members a public record carries, each from
    /// the shape that declares it: `PublicRecord` (`displayName` 1-255, `description`
    /// 0-4096, `domain` 1-253, `descriptors` at most 32 slots, `trustManifests` at most
    /// 10, `recordVersion` 1-128), `Identifier` (`uri` 1-2048), `DescriptorMap`
    /// (`descriptorSlotKey` 1-64, at most 32 slots), `DescriptorEntry`
    /// (`descriptorData` 0-131072, `descriptorTypeVersion` 1-64) and `TrustManifest`
    /// (`trustUri` 1-2048, `provenance` at most 20 links).
    const DISPLAY_NAME: (usize, usize) = (1, 255);
    const DESCRIPTION: (usize, usize) = (0, 4096);
    const DOMAIN: (usize, usize) = (1, 253);
    const URI: (usize, usize) = (1, 2048);
    const SLOT_KEY: (usize, usize) = (1, 64);
    const SLOT_DATA: (usize, usize) = (0, 131_072);
    const SLOT_VERSION: (usize, usize) = (1, 64);
    const RECORD_VERSION: (usize, usize) = (1, 128);
    const TRUST_URI: (usize, usize) = (1, 2048);
    const MAX_SLOTS: usize = 32;
    const MAX_MANIFESTS: usize = 10;
    const MAX_PROVENANCE: usize = 20;

    /// The documented default page size, "Max records per page. Default 20, max 100":
    /// an index holding more than this answers a default-size search with a FULL page
    /// and a `nextToken`, which is what a caller paging the directory walks.
    const DEFAULT_PAGE: usize = 20;

    /// Every record the index publishes, keyed by the text its identifier carries.
    fn published() -> Vec<(String, PublicRecord)> {
        published_records()
            .into_iter()
            .map(|record| (identifier_value(&record.identifier).to_string(), record))
            .collect()
    }

    /// Whether `text`'s character count sits inside a documented `(min, max)` bound.
    fn within(text: &str, (min, max): (usize, usize)) -> bool {
        (min..=max).contains(&text.chars().count())
    }

    /// The index carries enough records, of enough kinds, for the search surface to be
    /// exercisable at all: more than one default page, so a page is full and a token is
    /// due, and every `RecordType` the model enumerates, so a condition on that field
    /// has records to admit and records to exclude whichever value it names.
    #[test]
    fn the_index_spans_the_record_types_the_model_enumerates() {
        let published = published();
        assert!(
            published.len() > DEFAULT_PAGE,
            "the index holds {} records, expected more than one default page of {DEFAULT_PAGE}",
            published.len()
        );
        let types: BTreeSet<&str> = published
            .iter()
            .map(|(_, record)| record.record_type.as_str())
            .collect();
        for value in RECORD_TYPE_VALUES {
            assert!(
                types.contains(value),
                "case {value:?}: the index publishes no record of this type, only {types:?}"
            );
        }
        assert!(
            types.iter().all(|held| RECORD_TYPE_VALUES.contains(held)),
            "the index publishes a record type the model does not enumerate: {types:?}"
        );
    }

    /// An index holds one record per identifier — which is what makes paging it report
    /// each record exactly once — and identifies its records by both members of the
    /// `Identifier` union, a verified domain and a resolvable URI.
    #[test]
    fn every_record_is_identified_once_and_by_either_union_member() {
        let published = published();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for (identifier, _) in &published {
            assert!(
                seen.insert(identifier.as_str()),
                "case {identifier:?}: the index publishes two records under one identifier"
            );
        }
        let domains = published
            .iter()
            .filter(|(_, record)| matches!(record.identifier, Identifier::Domain(_)))
            .count();
        let uris = published.len() - domains;
        assert!(
            domains > 0 && uris > 0,
            "expected records identified by domain and by URI, got {domains} and {uris}"
        );
    }

    /// Every published member sits inside the bound the model declares for it, so no
    /// record the index stands up is one the surface could not have accepted.
    #[test]
    fn every_published_member_is_within_its_modelled_bound() {
        for (identifier, record) in published() {
            let case = identifier.as_str();
            match &record.identifier {
                // A domain identifier is bounded as a domain name; a URI identifier as
                // an `identifierUri`.
                Identifier::Domain(domain) => assert!(
                    within(domain, DOMAIN),
                    "case {case:?}: the identifier domain is outside {DOMAIN:?}"
                ),
                Identifier::Uri(uri) => assert!(
                    within(uri, URI),
                    "case {case:?}: the identifier URI is outside {URI:?}"
                ),
            }
            assert!(
                within(&record.display_name, DISPLAY_NAME),
                "case {case:?}: the display name is outside {DISPLAY_NAME:?}"
            );
            assert!(
                record
                    .description
                    .as_deref()
                    .is_none_or(|text| within(text, DESCRIPTION)),
                "case {case:?}: the description is outside {DESCRIPTION:?}"
            );
            assert!(
                record
                    .domain
                    .as_deref()
                    .is_none_or(|domain| within(domain, DOMAIN) && is_domain_name(domain)),
                "case {case:?}: expected a domain name within {DOMAIN:?}, got {:?}",
                record.domain
            );
            assert!(
                record
                    .record_version
                    .as_deref()
                    .is_none_or(|version| within(version, RECORD_VERSION)),
                "case {case:?}: the record version is outside {RECORD_VERSION:?}"
            );
            if let Some(slots) = &record.descriptors {
                check_slots(case, slots);
            }
            let manifests = record.trust_manifests.as_deref().unwrap_or_default();
            assert!(
                manifests.len() <= MAX_MANIFESTS,
                "case {case:?}: {} trust manifests, more than the {MAX_MANIFESTS} the model admits",
                manifests.len()
            );
            for manifest in manifests {
                assert!(
                    within(&manifest.contributor, TRUST_URI),
                    "case {case:?}: the contributor is outside {TRUST_URI:?}"
                );
                let provenance = manifest.provenance.as_deref().unwrap_or_default();
                assert!(
                    provenance.len() <= MAX_PROVENANCE,
                    "case {case:?}: {} provenance links, more than {MAX_PROVENANCE}",
                    provenance.len()
                );
                for link in provenance {
                    assert!(
                        within(&link.source_id, TRUST_URI),
                        "case {case:?}: the provenance source is outside {TRUST_URI:?}"
                    );
                }
            }
        }
    }

    /// Every descriptor slot, and every sub-descriptor under it, within the bounds
    /// `DescriptorMap` and `DescriptorEntry` declare.
    fn check_slots(case: &str, slots: &HashMap<String, DescriptorEntry>) {
        assert!(
            slots.len() <= MAX_SLOTS,
            "case {case:?}: {} descriptor slots, more than the {MAX_SLOTS} the model admits",
            slots.len()
        );
        for (key, entry) in slots {
            assert!(
                within(key, SLOT_KEY),
                "case {case:?}: the slot key {key:?} is outside {SLOT_KEY:?}"
            );
            assert!(
                entry
                    .data
                    .as_deref()
                    .is_none_or(|data| within(data, SLOT_DATA)),
                "case {case:?}: the data of slot {key:?} is outside {SLOT_DATA:?}"
            );
            assert!(
                entry
                    .version
                    .as_deref()
                    .is_none_or(|version| within(version, SLOT_VERSION)),
                "case {case:?}: the version of slot {key:?} is outside {SLOT_VERSION:?}"
            );
            if let Some(nested) = &entry.additional_data {
                check_slots(case, nested);
            }
        }
    }

    /// A domain name as `DomainName`'s own pattern states it: dot-separated labels of
    /// letters, digits and hyphens that neither start nor end a label, under a
    /// top-level label of 2 to 63 letters.
    fn is_domain_name(domain: &str) -> bool {
        let labels: Vec<&str> = domain.split('.').collect();
        let Some((top, under)) = labels.split_last() else {
            return false;
        };
        let labelled = |label: &&str| {
            (1..=63).contains(&label.len())
                && label
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        };
        !under.is_empty()
            && under.iter().all(labelled)
            && (2..=63).contains(&top.len())
            && top.chars().all(|character| character.is_ascii_alphabetic())
    }

    /// Each record states its own origin the way the model says the registry states it:
    /// a record its owner published names its own identifier as the source and carries
    /// the descriptor slots it was published with; a record discovered at a partner
    /// source names that source and carries no descriptor slots at all; and a record
    /// whose origin the registry cannot name carries no trust manifest.
    #[test]
    fn every_record_states_the_origin_its_published_members_follow_from() {
        for (identifier, record) in published() {
            let case = identifier.as_str();
            let manifests = record.trust_manifests.as_deref().unwrap_or_default();
            let Some(manifest) = manifests.first() else {
                assert!(
                    record.record_version.is_none(),
                    "case {case:?}: a record the registry cannot attribute carries no version"
                );
                continue;
            };
            assert_eq!(
                manifest.contributor, REGISTRY_CONTRIBUTOR,
                "case {case:?}: expected the registry's own contributor, got {:?}",
                manifest.contributor
            );
            let links = manifest.provenance.as_deref().unwrap_or_default();
            assert_eq!(
                links.len(),
                1,
                "case {case:?}: the registry's manifest states one provenance link, got {}",
                links.len()
            );
            let link = &links[0];
            assert!(
                PROVENANCE_RELATION_VALUES.contains(&link.relation.as_str()),
                "case {case:?}: {:?} is not one of the model's {PROVENANCE_RELATION_VALUES:?}",
                link.relation
            );
            match link.relation.as_str() {
                RELATION_PUBLISHED_FROM => assert_eq!(
                    link.source_id, identifier,
                    "case {case:?}: a published record names its own identifier as the source, got {:?}",
                    link.source_id
                ),
                RELATION_DISCOVERED_FROM => {
                    assert!(
                        record.descriptors.is_none(),
                        "case {case:?}: a record discovered at a partner source publishes no descriptor slots, got {:?}",
                        record.descriptors
                    );
                    assert!(
                        !link.source_id.contains("://"),
                        "case {case:?}: a discovered record names the partner source, not a URL, got {:?}",
                        link.source_id
                    );
                }
                other => panic!("case {case:?}: the registry states no {other:?} link"),
            }
        }
    }

    /// Every record carries its own instants, later the further into the index it sits,
    /// and each was updated after it was created — so a client reading `createdAt` and
    /// `updatedAt` reads the record's own publication, not one instant shared by all.
    #[test]
    fn every_record_carries_its_own_instants() {
        let mut previous: Option<i64> = None;
        for (identifier, record) in published() {
            let case = identifier.as_str();
            let created = record
                .created_at
                .map(|at| at.secs())
                .unwrap_or_else(|| panic!("case {case:?}: a published record carries createdAt"));
            let updated = record
                .updated_at
                .map(|at| at.secs())
                .unwrap_or_else(|| panic!("case {case:?}: a published record carries updatedAt"));
            assert!(
                updated > created,
                "case {case:?}: expected updatedAt after createdAt, got {updated} and {created}"
            );
            if let Some(previous) = previous {
                assert!(
                    created > previous,
                    "case {case:?}: expected a later createdAt than the record before it, got {created} after {previous}"
                );
            }
            previous = Some(created);
        }
    }
}
