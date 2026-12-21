// SPDX-License-Identifier: CC0-1.0

//! What a REFUSED batch of resource record set protections says: how many entries failed, and
//! which ones.
//!
//! The rule under test: a `CreateResourceRecordSetProtections` or
//! `DeleteResourceRecordSetProtections` batch that cannot be processed is refused whole, and
//! the refusal states the NUMBER of entries that failed — "<n> of the requested RRSet
//! protection changes failed", where the count is the only variable part — beside a top-level
//! `Errors` list holding one `ProtectionError` per failing entry: the entry's own name and
//! type, the code that says why it failed, and the sentence that code stands for. The
//! per-entry sentence of a code that has ONE meaning is that code's own fixed text, with
//! nothing of the request interpolated into it, because the entry already names what the
//! request asked for.
//!
//! One refused batch is ONE row of that class, so the table below spans it: a batch refused
//! for entries that already have a protection (409 `ProtectionAlreadyExists`) and one refused
//! for a mix of reasons (400 `InvalidResourceRecordSetProtectionBatch`), one failing entry and
//! several, on the create side and on the delete side.
//!
//! The list element's own name is the one the model gives it
//! (`smithy_query(query="shape",shape="ProtectionErrors")` — its member carries
//! `@xmlName: ProtectionError`), so a client reading `Errors/ProtectionError` finds the
//! entries where its SDK's model says they are.

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_features_envelope::canonical_name as canonical;
use crate::hosted_zone_records::{call, create_zone_ok, router, Reply};

/// The zone every batch below names.
const APEX: &str = "batched.example.com";

/// The per-entry sentence of an entry the zone already holds a protection for.
const ALREADY_EXISTS_SENTENCE: &str = "A protection already exists for this record";

/// The per-entry sentence of an entry the zone holds no protection for.
const NOT_FOUND_SENTENCE: &str = "No protection exists for this record";

/// One entry of a batch: the name and type it names.
type Entry = (&'static str, &'static str);

/// One failing entry a refusal is expected to report.
struct FailedEntry {
    record_name: &'static str,
    record_type: &'static str,
    code: &'static str,
    /// The sentence the entry carries, or the empty string for a code that stands for several
    /// faults, whose sentence is asserted to name the fault instead.
    message: &'static str,
}

/// One refused batch: which call it is, what it asks for, and how it is refused.
struct RefusalRow {
    case: &'static str,
    /// Whether the batch is a DELETE (else a create).
    delete: bool,
    /// The entries the batch asks for.
    entries: &'static [Entry],
    status: u16,
    code: &'static str,
    /// The failing entries, in the order the batch named them.
    failed: &'static [FailedEntry],
}

/// The protections the zone already holds when each row below is submitted.
const HELD: &[Entry] = &[("held.batched.example.com", "TXT"), (APEX, "A")];

const REFUSALS: &[RefusalRow] = &[
    RefusalRow {
        case: "a create naming the one pair the zone already protects",
        delete: false,
        entries: &[("held.batched.example.com", "TXT")],
        status: 409,
        code: "ProtectionAlreadyExists",
        failed: &[FailedEntry {
            record_name: "held.batched.example.com",
            record_type: "TXT",
            code: "ProtectionAlreadyExists",
            message: ALREADY_EXISTS_SENTENCE,
        }],
    },
    RefusalRow {
        case: "a create naming two pairs, both already protected",
        delete: false,
        entries: &[("held.batched.example.com", "TXT"), (APEX, "A")],
        status: 409,
        code: "ProtectionAlreadyExists",
        failed: &[
            FailedEntry {
                record_name: "held.batched.example.com",
                record_type: "TXT",
                code: "ProtectionAlreadyExists",
                message: ALREADY_EXISTS_SENTENCE,
            },
            FailedEntry {
                record_name: APEX,
                record_type: "A",
                code: "ProtectionAlreadyExists",
                message: ALREADY_EXISTS_SENTENCE,
            },
        ],
    },
    RefusalRow {
        case: "a create where one entry would succeed and one already exists",
        delete: false,
        entries: &[
            ("new.batched.example.com", "CNAME"),
            ("held.batched.example.com", "TXT"),
        ],
        status: 400,
        code: "InvalidResourceRecordSetProtectionBatch",
        failed: &[FailedEntry {
            record_name: "held.batched.example.com",
            record_type: "TXT",
            code: "ProtectionAlreadyExists",
            message: ALREADY_EXISTS_SENTENCE,
        }],
    },
    RefusalRow {
        case: "a create naming a name outside the zone beside a usable entry",
        delete: false,
        entries: &[
            ("new.batched.example.com", "CNAME"),
            ("www.example.org", "A"),
        ],
        status: 400,
        code: "InvalidResourceRecordSetProtectionBatch",
        failed: &[FailedEntry {
            record_name: "www.example.org",
            record_type: "A",
            code: "InvalidInput",
            // An entry can be invalid for four reasons, so this code's sentence has to name
            // WHICH one rather than stand for the code; the assertion on it is below.
            message: "",
        }],
    },
    RefusalRow {
        case: "a create carrying an invalid entry beside one that already has a protection",
        delete: false,
        entries: &[
            ("www.example.org", "A"),
            ("held.batched.example.com", "TXT"),
        ],
        status: 400,
        code: "InvalidResourceRecordSetProtectionBatch",
        // "Route 53 checks for invalid entries before it checks for existing protections, so
        // if any entry is invalid, the error lists only the invalid entries."
        failed: &[FailedEntry {
            record_name: "www.example.org",
            record_type: "A",
            code: "InvalidInput",
            message: "",
        }],
    },
    RefusalRow {
        case: "a delete carrying an invalid entry beside one the zone holds no protection for",
        delete: true,
        entries: &[
            ("absent.batched.example.com", "A"),
            ("www.example.org", "TXT"),
        ],
        status: 400,
        code: "InvalidResourceRecordSetProtectionBatch",
        failed: &[FailedEntry {
            record_name: "www.example.org",
            record_type: "TXT",
            code: "InvalidInput",
            message: "",
        }],
    },
    RefusalRow {
        case: "a delete naming one pair the zone holds no protection for",
        delete: true,
        entries: &[("absent.batched.example.com", "A")],
        status: 400,
        code: "InvalidResourceRecordSetProtectionBatch",
        failed: &[FailedEntry {
            record_name: "absent.batched.example.com",
            record_type: "A",
            code: "ProtectionNotFound",
            message: NOT_FOUND_SENTENCE,
        }],
    },
    RefusalRow {
        case: "a delete where one entry is held and two are not",
        delete: true,
        entries: &[
            ("held.batched.example.com", "TXT"),
            ("absent.batched.example.com", "A"),
            ("gone.batched.example.com", "MX"),
        ],
        status: 400,
        code: "InvalidResourceRecordSetProtectionBatch",
        failed: &[
            FailedEntry {
                record_name: "absent.batched.example.com",
                record_type: "A",
                code: "ProtectionNotFound",
                message: NOT_FOUND_SENTENCE,
            },
            FailedEntry {
                record_name: "gone.batched.example.com",
                record_type: "MX",
                code: "ProtectionNotFound",
                message: NOT_FOUND_SENTENCE,
            },
        ],
    },
];

/// `CreateResourceRecordSetProtections` for `entries`.
async fn create_protections(router: &MultiServiceRouter, zone_id: &str, entries: &[Entry]) -> Reply {
    let body: String = entries
        .iter()
        .map(|(name, rr_type)| {
            format!(
                "<ResourceRecordSetProtectionConfig><RecordName>{name}</RecordName>\
                 <RecordType>{rr_type}</RecordType></ResourceRecordSetProtectionConfig>"
            )
        })
        .collect();
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrsetprotection"),
        &format!(
            "<CreateResourceRecordSetProtectionsRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
             <Protections>{body}</Protections></CreateResourceRecordSetProtectionsRequest>"
        ),
    )
    .await
}

/// `DeleteResourceRecordSetProtections` for `entries`.
async fn delete_protections(router: &MultiServiceRouter, zone_id: &str, entries: &[Entry]) -> Reply {
    let body: String = entries
        .iter()
        .map(|(name, rr_type)| {
            format!(
                "<ResourceRecordSetProtectionKey><RecordName>{name}</RecordName>\
                 <RecordType>{rr_type}</RecordType></ResourceRecordSetProtectionKey>"
            )
        })
        .collect();
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrsetprotection/delete"),
        &format!(
            "<DeleteResourceRecordSetProtectionsRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
             <Protections>{body}</Protections></DeleteResourceRecordSetProtectionsRequest>"
        ),
    )
    .await
}

#[tokio::test]
async fn a_refused_protection_batch_counts_the_failures_and_names_each_one() {
    let router = router();
    let zone = create_zone_ok(&router, APEX, "protection-batch-refusals").await;
    let held = create_protections(&router, &zone, HELD).await;
    assert_eq!(
        held.status, 200,
        "the protections every row is judged against must be created, got {} with body {}",
        held.status, held.body
    );

    for row in REFUSALS {
        let reply = match row.delete {
            true => delete_protections(&router, &zone, row.entries).await,
            false => create_protections(&router, &zone, row.entries).await,
        };
        assert_eq!(
            (reply.status, reply.error_code()),
            (row.status, row.code),
            "case {:?}: expected {} {}, got {} {:?}; body {}",
            row.case,
            row.status,
            row.code,
            reply.status,
            reply.error_code(),
            reply.body
        );

        // The count of failing entries is the only variable part of the sentence.
        let expected_message = format!(
            "{} of the requested RRSet protection changes failed",
            row.failed.len()
        );
        assert_eq!(
            reply.first("Error/Message"),
            Some(expected_message.as_str()),
            "case {:?}: expected the message {expected_message:?}, got {:?}; body {}",
            row.case,
            reply.first("Error/Message"),
            reply.body
        );

        // One `ProtectionError` per failing entry, under the element name the model gives
        // the list's member.
        let names = reply.all("Errors/ProtectionError/RecordName");
        let types = reply.all("Errors/ProtectionError/RecordType");
        let codes = reply.all("Errors/ProtectionError/Code");
        let messages = reply.all("Errors/ProtectionError/Message");
        assert_eq!(
            (names.len(), types.len(), codes.len(), messages.len()),
            (
                row.failed.len(),
                row.failed.len(),
                row.failed.len(),
                row.failed.len()
            ),
            "case {:?}: expected {} fully stated ProtectionError entries, got names {names:?}, \
             types {types:?}, codes {codes:?}, messages {messages:?}; body {}",
            row.case,
            row.failed.len(),
            reply.body
        );
        for (at, failed) in row.failed.iter().enumerate() {
            assert_eq!(
                names[at],
                canonical(failed.record_name),
                "case {:?}: entry {at} names the failing record, got {:?}; body {}",
                row.case,
                names[at],
                reply.body
            );
            assert_eq!(
                types[at], failed.record_type,
                "case {:?}: entry {at} names the failing record's type, got {:?}; body {}",
                row.case, types[at], reply.body
            );
            assert_eq!(
                codes[at], failed.code,
                "case {:?}: entry {at} states why it failed, got {:?}; body {}",
                row.case, codes[at], reply.body
            );
            if !failed.message.is_empty() {
                assert_eq!(
                    messages[at], failed.message,
                    "case {:?}: entry {at} carries this code's own sentence, got {:?}; body {}",
                    row.case, messages[at], reply.body
                );
                // Nothing of the request is interpolated into a sentence its code stands
                // for: the entry already names what the request asked for.
                assert!(
                    !messages[at].contains(failed.record_name),
                    "case {:?}: entry {at}'s sentence names no record of the request, got \
                     {:?}; body {}",
                    row.case,
                    messages[at],
                    reply.body
                );
            } else {
                // `InvalidInput` covers four faults at once, so its sentence has to say which
                // of them the entry fell to — here, the zone the entry's name falls outside
                // of.
                assert!(
                    messages[at].contains(APEX),
                    "case {:?}: entry {at}'s sentence says which fault it fell to, naming the \
                     zone, got {:?}; body {}",
                    row.case,
                    messages[at],
                    reply.body
                );
            }
        }
    }

    // Nothing the refused batches asked for was applied: the zone still holds exactly the
    // protections it was given.
    let listing = call(
        &router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone}/rrsetprotection"),
        "",
    )
    .await;
    assert_eq!(
        listing.status, 200,
        "expected 200 from ListResourceRecordSetProtections, got {} with body {}",
        listing.status, listing.body
    );
    let mut listed: Vec<String> = listing
        .all("ResourceRecordSetProtection/RecordName")
        .into_iter()
        .map(str::to_string)
        .collect();
    listed.sort();
    let mut want: Vec<String> = HELD.iter().map(|(name, _)| canonical(name)).collect();
    want.sort();
    assert_eq!(
        listed, want,
        "every refused batch left the zone's protections exactly as they were; body {}",
        listing.body
    );
}
