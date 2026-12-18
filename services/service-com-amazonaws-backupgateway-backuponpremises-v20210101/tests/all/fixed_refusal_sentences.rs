// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two refusal SENTENCES of the property-mappings plane, the ones
//! `crate::state` delegates to this suite: the one `GetHypervisorPropertyMappings` states
//! for a hypervisor carrying no property mappings, and the one
//! `StartVirtualMachinesMetadataSync` states for a `HypervisorArn` whose property mappings
//! are not configured.
//!
//! They are TWO OF the sentences this service states as fixed text, not all of them:
//! `crate::state` words further refusal sentences as `pub const … _MESSAGE: &str`, each
//! documented as the sentence AWS states for its condition — the missing-resource, invalid
//! identifier, invalid-parameter, activation-key, outdated-gateway and pagination-token ones
//! — and each pinned by the suite that drives its own condition. That census is not counted
//! by hand here: the last test derives it from `src/state.rs` and holds it against where each
//! sentence is pinned, so no claim about it can go stale.
//!
//! Every wire case drives a real `POST /` awsJson1_0 request through the
//! `MultiServiceRouter`, reusing the harness of `gateway_lifecycle` and the workflow helpers
//! of `hypervisor_property_mappings` and `metadata_sync_over_the_wire`, so what is asserted
//! is the wire behaviour.
//!
//! The rule under test: where the sentence AWS states for a refusal class is entirely FIXED
//! text, this service states that one sentence verbatim for every request reaching the
//! class — no part of it is taken from the request, and it does not vary with which
//! resource the request names (or whether the ARN names one at all), with how far along the
//! workflow the record was taken, or with what earlier calls did.
//!
//! The two sentences are written out HERE as literals rather than read off the constants
//! the handlers quote (`backup_gateway::state::MAPPINGS_NOT_FOUND_MESSAGE`,
//! `MAPPINGS_NOT_CONFIGURED_MESSAGE`), because a sentence is only pinned by a test that
//! does not get it from the code under test: re-wording either constant has to fail here.
//! Neither sentence is published by the model —
//! `smithy_query(query="shape",shape="ResourceNotFoundException")` and
//! `smithy_query(query="shape",shape="AccessDeniedException")` document only the required
//! `ErrorCode` member ("A description of which resource wasn't found", "A description of why
//! you have insufficient permissions") and carry no `Message` wording — so each is the
//! sentence AWS is recorded stating for its condition, pinned by the recorded units of
//! `issues/things-that-now-work/20261029T195704Z-backup-gateway-two-backup-gateway-refusal-sentences-are-the-crate.md`.
//!
//! The tables below span each class rather than one request: records differing in host
//! form, in how far along the documented workflow they were taken, in whether a refused
//! `PutHypervisorPropertyMappings` preceded the read and in whether mappings were ever
//! held; and ARNs differing in resource type, partition, id and length, including each
//! published bound of `ServerArn`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{
    StoredPropertyMappings, GATEWAY_OUT_OF_DATE_MESSAGE, HYPERVISOR_NOT_FOUND,
    HYPERVISOR_NOT_FOUND_MESSAGE, MAPPINGS_NOT_CONFIGURED, MAPPINGS_NOT_CONFIGURED_STATUS,
    MAPPINGS_NOT_FOUND,
};

use crate::gateway_lifecycle::{build_engine, build_router, call, create, Reply};
use crate::hypervisor_property_mappings::{
    arn_of_length, get_mappings, hypervisor_arn_in, import, mapping, set_mappings,
};
use crate::metadata_sync_over_the_wire::{associate_gateway, role_arn, start_sync};
use crate::metadata_sync_requires_property_mappings::refusal;

/// The sentence AWS states when the hypervisor property mappings asked for are not found —
/// entirely fixed text, its number disagreement ("mappings is") included, with no part
/// taken from the request.
const MAPPINGS_NOT_FOUND_SENTENCE: &str = "The hypervisor property mappings is not found.";

/// The sentence AWS states when a metadata sync is asked for a hypervisor whose property
/// mappings are not configured — entirely fixed text, with no trailing period and no part
/// taken from the request.
const MAPPINGS_NOT_CONFIGURED_SENTENCE: &str =
    "HypervisorPropertyMappings is not configured for the Hypervisor";

/// A sentence that is fixed text carries NOTHING of the request: none of `request_values`
/// (the ARN asked for, its id segment, the record's name and host) appears in it.
fn assert_nothing_of_the_request_reached(case: &str, reply: &Reply, request_values: &[&str]) {
    let message = reply.str_at("/Message").unwrap_or_default();
    for value in request_values {
        assert!(
            !value.is_empty() && !message.contains(value),
            "case {case:?}: a fixed sentence must carry no part of the request, but \
             {message:?} contains {value:?}"
        );
    }
}

/// The id segment of `arn` — the part a message that echoed the resource would most likely
/// carry.
fn arn_id(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// `GetHypervisorPropertyMappings` states ONE fixed sentence for every hypervisor it holds
/// no property mappings for, whatever the record carries beside them and whatever earlier
/// calls did to it — and that sentence names the hypervisor property mappings, so it is not
/// the sentence the service states for a missing hypervisor.
#[tokio::test]
async fn the_missing_property_mappings_refusal_states_one_fixed_sentence() {
    let engine = build_engine();
    let router = build_router(&engine);

    // (case, Name, Host, whether a gateway is created for it, whether a refused put
    // precedes the read, whether mappings were held and then cleared). The rows differ in
    // what the record carries beside its mappings and in what happened to it before the
    // read — the refusal keys on none of it.
    let rows: [(&str, &str, &str, bool, bool, bool); 5] = [
        (
            "freshly imported, an IPv4 host",
            "hv-sentence-0",
            "198.51.100.60",
            false,
            false,
            false,
        ),
        (
            "freshly imported, an FQDN host",
            "hv-sentence-1",
            "hv-sentence-1.example.org",
            false,
            false,
            false,
        ),
        (
            "read after a put that was refused as an out-of-date gateway",
            "hv-sentence-2",
            "198.51.100.61",
            false,
            true,
            false,
        ),
        (
            "a gateway of its own exists but serves no hypervisor",
            "hv-sentence-3",
            "198.51.100.62",
            true,
            false,
            false,
        ),
        (
            "mappings were held and then cleared",
            "hv-sentence-4",
            "198.51.100.63",
            false,
            false,
            true,
        ),
    ];

    let mut sentences: BTreeSet<String> = BTreeSet::new();

    for (case, name, host, own_gateway, refused_put, cleared) in rows {
        let arn = import(&router, name, host).await;
        if own_gateway {
            create(&router, &format!("gw-{name}")).await;
        }
        if refused_put {
            // A put for a hypervisor no gateway serves is refused, so this leg reaches the
            // read with a rejected write behind it — exactly as the recorded unit does.
            let put = call(
                &router,
                "PutHypervisorPropertyMappings",
                &json!({
                    "HypervisorArn": arn,
                    "IamRoleArn": role_arn("aws", "sentence-refused"),
                    "VmwareToAwsTagMappings": [],
                }),
            )
            .await;
            assert_eq!(
                (put.status, put.str_at("/Message")),
                (400, Some(GATEWAY_OUT_OF_DATE_MESSAGE)),
                "case {case:?}: the put must be refused as an out-of-date gateway, got {} {:?}",
                put.status,
                put.body
            );
        }
        if cleared {
            set_mappings(
                &engine,
                &arn,
                Some(StoredPropertyMappings {
                    iam_role_arn: role_arn("aws", "sentence-cleared"),
                    vmware_to_aws_tag_mappings: vec![mapping("tier", "gold", "Tier", "Gold")],
                }),
            );
            set_mappings(&engine, &arn, None);
        }

        let reply = get_mappings(&router, &arn).await;
        assert_eq!(
            refusal(&reply),
            (
                400,
                Some("ResourceNotFoundException"),
                Some(MAPPINGS_NOT_FOUND),
                Some(MAPPINGS_NOT_FOUND_SENTENCE),
            ),
            "case {case:?}: a hypervisor with no mappings must be refused with the fixed \
             sentence {MAPPINGS_NOT_FOUND_SENTENCE:?}, got {} {:?}",
            reply.status,
            reply.body
        );
        assert_nothing_of_the_request_reached(case, &reply, &[&arn, arn_id(&arn), name, host]);
        sentences.insert(reply.str_at("/Message").unwrap_or_default().to_string());

        // Repeating the read states the very same sentence: it is fixed text, not something
        // the first answer settled.
        let again = get_mappings(&router, &arn).await;
        assert_eq!(
            again.str_at("/Message"),
            Some(MAPPINGS_NOT_FOUND_SENTENCE),
            "case {case:?}: a repeated read must state the same sentence, got {:?}",
            again.body
        );
    }

    assert_eq!(
        sentences.len(),
        1,
        "every row of the class must state one sentence, got {sentences:?}"
    );

    // The two conditions this operation refuses are named APART: an ARN naming no record at
    // all takes the missing-hypervisor sentence, which is not the one above, so the
    // mappings sentence names the mappings rather than an unqualified resource.
    let ghost = hypervisor_arn_in("aws", "hv-ffffffffffffff30");
    let missing = get_mappings(&router, &ghost).await;
    assert_eq!(
        refusal(&missing),
        (
            400,
            Some("ResourceNotFoundException"),
            Some(HYPERVISOR_NOT_FOUND),
            Some(HYPERVISOR_NOT_FOUND_MESSAGE),
        ),
        "an ARN naming no record must be refused as a missing hypervisor, got {} {:?}",
        missing.status,
        missing.body
    );
    assert_ne!(
        MAPPINGS_NOT_FOUND_SENTENCE, HYPERVISOR_NOT_FOUND_MESSAGE,
        "the missing-mappings sentence must not be the missing-hypervisor one"
    );
    assert!(
        MAPPINGS_NOT_FOUND_SENTENCE.contains("hypervisor property mappings"),
        "the missing-mappings sentence must name the hypervisor property mappings, got \
         {MAPPINGS_NOT_FOUND_SENTENCE:?}"
    );
}

/// `StartVirtualMachinesMetadataSync` states ONE fixed sentence for every `HypervisorArn`
/// whose property mappings are not configured — a record the store holds and a well-formed
/// hypervisor ARN naming nothing alike, in every partition the modelled `ServerArn` accepts
/// — and that sentence says the mappings are not configured rather than restating the
/// shape's generic permissions wording. An ARN naming another KIND of resource is not of
/// that class at all: it identifies no hypervisor, so it is refused as the invalid resource
/// ARN it is.
#[tokio::test]
async fn the_mappings_not_configured_refusal_states_one_fixed_sentence() {
    let engine = build_engine();
    let router = build_router(&engine);

    // Records that really exist, so a refusal below is about the mappings the sync needs
    // and not about an empty store.
    let live_gateway = create(&router, "gw-sentence-live").await;
    let imported_only = import(&router, "hv-sync-sentence-bare", "198.51.100.70").await;
    let served_only = import(&router, "hv-sync-sentence-served", "198.51.100.71").await;
    associate_gateway(&router, "gw-hv-sync-sentence-served", &served_only).await;

    let rows: Vec<(&str, String)> = vec![
        (
            "a hypervisor that was only imported, so no mappings were put",
            imported_only,
        ),
        (
            "a hypervisor a gateway serves, with no mappings put",
            served_only,
        ),
        ("a gateway ARN that really names a gateway", live_gateway),
        (
            "a hypervisor ARN that was never imported",
            hypervisor_arn_in("aws", "hv-ffffffffffffff31"),
        ),
        (
            "a never-imported ARN in the aws-cn partition",
            hypervisor_arn_in("aws-cn", "hv-ffffffffffffff32"),
        ),
        (
            "a never-imported ARN in the aws-us-gov partition",
            hypervisor_arn_in("aws-us-gov", "hv-ffffffffffffff33"),
        ),
        (
            "the 50-character minimum of the modelled ServerArn",
            arn_of_length(50),
        ),
        (
            "the 500-character maximum of the modelled ServerArn",
            arn_of_length(500),
        ),
    ];

    let mut sentences: BTreeSet<String> = BTreeSet::new();

    for (case, arn) in &rows {
        let reply = start_sync(&router, arn).await;
        if !arn.contains(":hypervisor/") {
            // Not a `HypervisorArn` of this service at all: the ARN names another KIND of
            // resource, so it identifies no hypervisor whose mappings could be configured
            // and takes this service's one invalid-resource-ARN answer instead, before the
            // precondition is asked (`region_scope_is_an_arn_validation_fault`). The
            // modelled 50-character minimum is too short to spell `hypervisor/`, so both
            // length rows are of that class.
            assert_eq!(
                refusal(&reply),
                (
                    400,
                    Some("ValidationException"),
                    Some("InvalidResourceARN"),
                    Some("The resource does not have the expected type."),
                ),
                "case {case:?}: an ARN naming another kind of resource must be refused as \
                 the invalid resource ARN it is, got {} {:?}",
                reply.status,
                reply.body
            );
            continue;
        }
        assert_eq!(
            refusal(&reply),
            (
                MAPPINGS_NOT_CONFIGURED_STATUS,
                Some("AccessDeniedException"),
                Some(MAPPINGS_NOT_CONFIGURED),
                Some(MAPPINGS_NOT_CONFIGURED_SENTENCE),
            ),
            "case {case:?}: a sync for an ARN with no configured mappings must be refused \
             with the fixed sentence {MAPPINGS_NOT_CONFIGURED_SENTENCE:?}, got {} {:?}",
            reply.status,
            reply.body
        );
        assert_nothing_of_the_request_reached(case, &reply, &[arn, arn_id(arn)]);
        sentences.insert(reply.str_at("/Message").unwrap_or_default().to_string());
    }

    assert_eq!(
        sentences.len(),
        1,
        "every row of the class must state one sentence, got {sentences:?}"
    );

    // The sentence tells the caller WHY the sync was denied — the hypervisor's property
    // mappings — and not that it holds insufficient permissions, which is the remediation
    // the other reading would send it to.
    let sentence = sentences
        .iter()
        .next()
        .expect("one sentence was collected above");
    assert!(
        sentence.contains("HypervisorPropertyMappings") && sentence.contains("not configured"),
        "the refusal must name the property mappings as not configured, got {sentence:?}"
    );
    assert!(
        !sentence.ends_with('.'),
        "the recorded sentence carries no trailing period, got {sentence:?}"
    );
}

/// Where this crate words the refusal sentences its handlers quote: one module, so a
/// condition several operations answer is worded once.
fn state_source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/state.rs")
}

/// The directory holding this crate's own test suites, one file per suite.
fn suites_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/all")
}

/// One `pub const` of [`state_source`]: its name, the doc comment above it read as one run of
/// words (so what the doc STATES is what is asked, wherever its lines wrap), and the sentence
/// it words when it is a `&str`.
struct StatedConstant {
    name: String,
    doc: String,
    sentence: Option<String>,
}

/// The sentence a `pub const … : &str` statement words, read off the source rather than off
/// the compiled constant: the one string literal behind its `=`.
///
/// The only escape this crate's sentences carry is a LINE CONTINUATION, which drops the
/// newline and the indentation behind it the way rustc does; anything else would be read
/// wrong, so it fails here instead.
fn string_literal(statement: &str) -> Option<String> {
    let after_equals = statement.split_once('=')?.1;
    let mut characters = after_equals.chars().skip_while(|c| *c != '"').peekable();
    characters.next()?;
    let mut sentence = String::new();
    while let Some(character) = characters.next() {
        match character {
            '"' => return Some(sentence),
            '\\' => {
                assert_eq!(
                    characters.peek(),
                    Some(&'\n'),
                    "case {statement:?}: a sentence of this crate carries no escape but a \
                     line continuation"
                );
                while characters.peek().is_some_and(|c| c.is_whitespace()) {
                    characters.next();
                }
            }
            _ => sentence.push(character),
        }
    }
    None
}

/// Every `pub const` [`state_source`] declares, in the order it declares them — walked rather
/// than written out, so a constant this crate gains is read here without being listed.
fn stated_constants() -> Vec<StatedConstant> {
    let path = state_source();
    let text = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "the module wording this service's refusals must be readable at {}, got {error}",
            path.display()
        )
    });
    let lines: Vec<&str> = text.lines().collect();
    let mut constants = Vec::new();
    let mut doc: Vec<&str> = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        let line = lines[index];
        if let Some(comment) = line.trim_start().strip_prefix("///") {
            doc.extend(comment.split_whitespace());
            index += 1;
            continue;
        }
        let Some(declaration) = line.strip_prefix("pub const ") else {
            // Anything else ends the run of doc lines: a doc comment documents what follows
            // it immediately.
            doc.clear();
            index += 1;
            continue;
        };
        // A declaration may wrap: the statement runs to the line ending it.
        let mut statement = String::new();
        while index < lines.len() {
            statement.push_str(lines[index]);
            index += 1;
            if statement.trim_end().ends_with(';') {
                break;
            }
            statement.push('\n');
        }
        let (name, typed) = declaration
            .split_once(':')
            .unwrap_or_else(|| panic!("case {declaration:?}: a constant declares its type"));
        constants.push(StatedConstant {
            name: name.trim().to_string(),
            doc: doc.join(" "),
            sentence: typed
                .trim_start()
                .starts_with("&str")
                .then(|| string_literal(&statement))
                .flatten(),
        });
        doc.clear();
    }
    constants
}

/// The constant whose doc a `See [`…`]` opening defers to — the crate's own way of saying
/// "the condition is documented over there", so what that doc states about the sentence
/// counts for this one too.
fn deferred_to(doc: &str) -> Option<&str> {
    doc.strip_prefix("See [`")?.split("`]").next()
}

/// Whether a doc says the sentence under it is this crate's EXAMPLE rather than the sentence
/// AWS states — worded for one sentence and for several — which is what marks a sentence
/// whose wording is the crate's choice and therefore NOT a fixed requirement.
fn is_an_example(doc: &str) -> bool {
    doc.contains("is an example") || doc.contains("are examples")
}

/// The census the header of this suite is about: every sentence `crate::state` words as a
/// `pub const … _MESSAGE: &str` and documents as the sentence AWS states for its condition
/// — derived from the source, so the census is whatever the crate really holds.
fn fixed_sentences() -> Vec<StatedConstant> {
    let constants = stated_constants();
    let docs: BTreeMap<&str, &str> = constants
        .iter()
        .map(|constant| (constant.name.as_str(), constant.doc.as_str()))
        .collect();
    constants
        .iter()
        .filter(|constant| constant.name.ends_with("_MESSAGE") && constant.sentence.is_some())
        .filter(|constant| {
            let deferred = deferred_to(&constant.doc)
                .and_then(|name| docs.get(name).copied())
                .unwrap_or_default();
            !is_an_example(&constant.doc) && !is_an_example(deferred)
        })
        .map(|constant| StatedConstant {
            name: constant.name.clone(),
            doc: constant.doc.clone(),
            sentence: constant.sentence.clone(),
        })
        .collect()
}

/// The suites of this crate that PIN `sentence`: the ones writing it out as a literal, on a
/// line of code rather than in a doc comment, so re-wording the constant fails there.
fn suites_pinning(sentence: &str) -> BTreeSet<String> {
    let written_out = format!("\"{sentence}\"");
    let mut pinning = BTreeSet::new();
    let entries = fs::read_dir(suites_dir()).expect("the suite directory must be readable");
    for entry in entries {
        let path = entry.expect("a suite directory entry must be readable").path();
        let Some(suite) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !suite.ends_with(".rs") {
            continue;
        }
        let text = fs::read_to_string(&path).expect("a suite file must be readable");
        if text.lines().any(|line| {
            !line.trim_start().starts_with("//") && line.contains(written_out.as_str())
        }) {
            pinning.insert(suite.to_string());
        }
    }
    pinning
}

/// RULE: a sentence this service states as fixed text is a requirement of its error class, so
/// it is pinned by a test that writes it out rather than reading it off the constant the
/// handlers quote — and the two sentences THIS suite pins are two of a census `crate::state`
/// holds a dozen of, not the whole of it.
///
/// Derived from the source on both sides instead of counted by hand: the census is every
/// message constant that module documents as the sentence AWS states, and where a constant's
/// own doc delegates the pinning to a named suite, that suite is held to it. A sentence this
/// crate gains, re-words or stops pinning fails here rather than leaving a claim about the
/// service's refusal sentences stale.
#[test]
fn every_fixed_refusal_sentence_is_pinned_written_out_by_a_suite() {
    let census = fixed_sentences();
    let sentences: BTreeMap<&str, &str> = census
        .iter()
        .map(|constant| {
            (
                constant.name.as_str(),
                constant
                    .sentence
                    .as_deref()
                    .expect("the census holds the constants that word a sentence"),
            )
        })
        .collect();

    // The two this suite is delegated are part of that census, worded exactly as the
    // literals above pin them.
    for (constant, pinned) in [
        ("MAPPINGS_NOT_FOUND_MESSAGE", MAPPINGS_NOT_FOUND_SENTENCE),
        (
            "MAPPINGS_NOT_CONFIGURED_MESSAGE",
            MAPPINGS_NOT_CONFIGURED_SENTENCE,
        ),
    ] {
        assert_eq!(
            sentences.get(constant).copied(),
            Some(pinned),
            "case {constant:?}: the sentence this suite pins must be the one the crate states \
             as fixed text, got the census {sentences:?}"
        );
    }

    // And they are not the whole census: this service states further refusal sentences as
    // fixed text, so no claim here may count them at two.
    assert!(
        sentences.len() > 2,
        "case the census: this service states more fixed refusal sentences than the two this \
         suite pins, got {sentences:?}"
    );

    for constant in &census {
        let sentence = constant
            .sentence
            .as_deref()
            .expect("the census holds the constants that word a sentence");
        let pinning = suites_pinning(sentence);
        assert!(
            !pinning.is_empty(),
            "case {:?}: the sentence {sentence:?} is stated as fixed text, so some suite must \
             pin it written out rather than read it off the constant",
            constant.name
        );

        // Where the constant's own doc names the suite that pins it, that suite is the one
        // held to it — the delegation `crate::state` makes is what this suite answers for.
        let delegated: Vec<&str> = constant
            .doc
            .split_whitespace()
            .filter_map(|word| {
                word.trim_matches(|c: char| !c.is_ascii_alphanumeric())
                    .strip_prefix("tests/all/")
            })
            .collect();
        for suite in delegated {
            assert!(
                pinning.contains(suite),
                "case {:?}: its doc delegates the pinning of {sentence:?} to {suite:?}, so that \
                 suite must write the sentence out, got {pinning:?}",
                constant.name
            );
        }
    }
}
