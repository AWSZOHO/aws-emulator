// SPDX-License-Identifier: CC0-1.0

//! The two SENTENCES mediapackagev2 words a refusal about a multiview channel's
//! `AvailableSources` with, each asserted over a table that spans its class.
//!
//! 1. A source channel of a multiview channel has to be of the `CMAF` input type
//!    (`MultiviewConfiguration$AvailableSources`: "must have an `InputType` of `CMAF`"), and
//!    the refusal for one that is not NAMES the offending entry, taken from the request:
//!    with several sources submitted a caller cannot otherwise tell which of them is wrong.
//!    The rows differ in the offending channel's name, its input type, how many sources the
//!    request lists and WHERE in that list the offending one sits — so a sentence that
//!    named the first entry, or none, would differ from this one.
//! 2. A channel another multiview channel of the same group still lists as a source cannot
//!    be deleted, and that refusal is entirely fixed text: it names what has to change
//!    first (the referring channel's `AvailableSources`) and neither the caller's names nor
//!    how many referrers there are. The rows differ in the number of referrers, the number
//!    of sources each referrer lists and the names of all of them.
//!
//! Both rules are asserted on every operation that applies them — `CreateChannel` and
//! `UpdateChannel` for the first — and each table also asserts the other side: a source
//! list the rule admits is written, and a channel nothing names is deleted.
//!
//! The expected sentences are written out here rather than imported from the crate, so this
//! suite pins the WORDING and not merely the code's agreement with itself.

use serde_json::{json, Value};

use crate::channel_lifecycle::{error_type, Emulator};

/// The group the tables operate in.
const GROUP: &str = "mvs-group";

/// A layout value from the model's `MultiviewLayoutType` enum, which every multiview body
/// here carries because `AvailableLayouts` is required with a minimum length of 1.
const LAYOUT: &str = "LAYOUT_2EH";

/// The fixed text of the in-use refusal: the whole message, with nothing interpolated.
const SOURCE_IN_USE: &str = "This channel can't be deleted because it is referenced as a \
    source by a Multiview channel in the same channel group. Remove it from the Multiview \
    channel's AvailableSources.";

/// The `Message` of an error envelope.
fn message(body: &Value) -> &str {
    body.get("Message").and_then(Value::as_str).unwrap_or("")
}

/// The `ValidationExceptionType` of an error envelope.
fn validation_type(body: &Value) -> &str {
    body.get("ValidationExceptionType")
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// The whole sentence a source list naming `source` — a channel that is not of the `CMAF`
/// input type — is refused with.
fn expected_input_type_sentence(source: &str) -> String {
    format!(
        "Validation error encountered at request.multiviewConfiguration.availableSources: \
         The source channel '{source}' must use CMAF as its input type. Every channel in \
         AvailableSources must be a CMAF channel."
    )
}

/// A `MULTIVIEW` channel body offering `sources` as tiles.
fn multiview_body(sources: &[&str]) -> Value {
    json!({
        "InputType": "MULTIVIEW",
        "MultiviewConfiguration": {
            "AvailableSources": sources,
            "AvailableLayouts": [LAYOUT],
        },
    })
}

/// Create [`GROUP`] and one channel per `(name, input type)` pair.
async fn seeded(channels: &[(&str, &str)]) -> Emulator {
    let emulator = Emulator::new();
    let (status, body) = emulator.create_group(GROUP, json!({})).await;
    assert_eq!(status, 200, "setup: CreateChannelGroup got {status} {body}");
    for (name, input_type) in channels {
        let (status, body) = emulator
            .create_channel(GROUP, name, json!({"InputType": input_type}))
            .await;
        assert_eq!(
            status, 200,
            "setup: CreateChannel {name} ({input_type}) got {status} {body}"
        );
    }
    emulator
}

/// One row of the input-type table: the channels to seed, the source list a multiview
/// channel asks for, and the entry the refusal must name.
struct SourceCase {
    label: &'static str,
    /// The channels of the group, as `(name, InputType)`.
    seed: &'static [(&'static str, &'static str)],
    /// The `AvailableSources` the refused write submits.
    sources: &'static [&'static str],
    /// The entry of `sources` the refusal is about.
    offender: &'static str,
}

/// The input types a channel can have are `HLS | CMAF | MULTIVIEW` (model shape
/// `InputType`), so everything except `CMAF` is a source this rule refuses.
const SOURCE_CASES: &[SourceCase] = &[
    SourceCase {
        label: "the only source is an HLS channel",
        seed: &[("hls-only", "HLS")],
        sources: &["hls-only"],
        offender: "hls-only",
    },
    SourceCase {
        label: "the only source is a differently named HLS channel",
        seed: &[("Another_HLS-9", "HLS")],
        sources: &["Another_HLS-9"],
        offender: "Another_HLS-9",
    },
    SourceCase {
        label: "the offending source is the first of three",
        seed: &[("bad-first", "HLS"), ("cmaf-a", "CMAF"), ("cmaf-b", "CMAF")],
        sources: &["bad-first", "cmaf-a", "cmaf-b"],
        offender: "bad-first",
    },
    SourceCase {
        label: "the offending source sits between two CMAF channels",
        seed: &[("cmaf-a", "CMAF"), ("bad-middle", "HLS"), ("cmaf-b", "CMAF")],
        sources: &["cmaf-a", "bad-middle", "cmaf-b"],
        offender: "bad-middle",
    },
    SourceCase {
        label: "the offending source is the last of three",
        seed: &[("cmaf-a", "CMAF"), ("cmaf-b", "CMAF"), ("bad-last", "HLS")],
        sources: &["cmaf-a", "cmaf-b", "bad-last"],
        offender: "bad-last",
    },
    SourceCase {
        label: "the first entry is wrong and a later one is too",
        seed: &[("bad-one", "HLS"), ("bad-two", "HLS")],
        sources: &["bad-one", "bad-two"],
        offender: "bad-one",
    },
];

#[tokio::test]
async fn a_source_that_is_not_cmaf_is_refused_by_name_on_create_and_on_update() {
    for case in SOURCE_CASES {
        let emulator = seeded(case.seed).await;
        // A multiview channel the group already holds, so the same rule can be asserted on
        // the UPDATE path as well. Its own offer is one CMAF channel of this group.
        let (status, body) = emulator
            .create_channel(GROUP, "cmaf-seed", json!({"InputType": "CMAF"}))
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: seeding the CMAF source got {status} {body}",
            case.label
        );
        let (status, body) = emulator
            .create_channel(GROUP, "tiled", multiview_body(&["cmaf-seed"]))
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: seeding the multiview channel got {status} {body}",
            case.label
        );

        let answers = [
            (
                "CreateChannel",
                emulator
                    .create_channel(GROUP, "new-tiled", multiview_body(case.sources))
                    .await,
            ),
            (
                "UpdateChannel",
                emulator
                    .update_channel(GROUP, "tiled", multiview_body(case.sources), &[])
                    .await,
            ),
        ];
        for (operation, (status, body)) in answers {
            let label = format!("{operation}: {}", case.label);
            assert_eq!(
                status, 400,
                "case {label:?}: expected HTTP 400, got {status} {body}"
            );
            assert_eq!(
                error_type(&body),
                "ValidationException",
                "case {label:?}: expected a ValidationException, got {body}"
            );
            assert_eq!(
                validation_type(&body),
                "MULTIVIEW_SOURCE_INVALID_INPUT_TYPE",
                "case {label:?}: expected MULTIVIEW_SOURCE_INVALID_INPUT_TYPE, got {body}"
            );
            let expected = expected_input_type_sentence(case.offender);
            assert_eq!(
                message(&body),
                expected,
                "case {label:?}: expected the message {expected:?}, got {:?}",
                message(&body)
            );
            // The entry the sentence names is the offending one and not merely the first:
            // every other name the request put on the wire stays out of it.
            for other in case.sources.iter().filter(|name| **name != case.offender) {
                assert!(
                    !message(&body).contains(other),
                    "case {label:?}: the message must name {:?} and no other source, got {:?}",
                    case.offender,
                    message(&body)
                );
            }
        }

        // The refused write stored nothing: the multiview channel still offers what it
        // offered, and the name the create asked for is not taken.
        let (status, read) = emulator.get_channel(GROUP, "tiled").await;
        assert_eq!(
            status, 200,
            "case {:?}: GetChannel tiled got {status} {read}",
            case.label
        );
        assert_eq!(
            read["MultiviewConfiguration"]["AvailableSources"],
            json!(["cmaf-seed"]),
            "case {:?}: the refused update must leave the offer alone, got {read}",
            case.label
        );
        let (status, read) = emulator.get_channel(GROUP, "new-tiled").await;
        assert_eq!(
            status, 404,
            "case {:?}: the refused create must have stored nothing, got {status} {read}",
            case.label
        );

        // The other side of the rule: the same lists with every non-CMAF entry dropped are
        // written, so the refusals above are about the input type and nothing else.
        let admitted: Vec<&str> = case
            .sources
            .iter()
            .copied()
            .filter(|name| {
                case.seed
                    .iter()
                    .any(|(seeded, kind)| seeded == name && *kind == "CMAF")
            })
            .chain(std::iter::once("cmaf-seed"))
            .collect();
        let (status, body) = emulator
            .create_channel(GROUP, "accepted-tiled", multiview_body(&admitted))
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: a CMAF-only source list expected 200, got {status} {body}",
            case.label
        );
        assert_eq!(
            body["MultiviewConfiguration"]["AvailableSources"],
            json!(admitted),
            "case {:?}: the accepted create must report the sources it was given, got {body}",
            case.label
        );
    }
}

/// One row of the in-use table: the CMAF channels of the group, the multiview channels that
/// name some of them, and the channel whose delete the referrers block.
struct InUseCase {
    label: &'static str,
    /// The CMAF channels of the group.
    sources: &'static [&'static str],
    /// The multiview channels, each with the sources it offers.
    referrers: &'static [(&'static str, &'static [&'static str])],
    /// The channel the delete addresses.
    target: &'static str,
}

const IN_USE_CASES: &[InUseCase] = &[
    InUseCase {
        label: "one referrer naming one source",
        sources: &["alpha"],
        referrers: &[("tiled", &["alpha"])],
        target: "alpha",
    },
    InUseCase {
        label: "one referrer naming three sources",
        sources: &["alpha", "bravo", "charlie"],
        referrers: &[("tiled", &["alpha", "bravo", "charlie"])],
        target: "bravo",
    },
    InUseCase {
        label: "two referrers naming the target",
        sources: &["alpha", "bravo"],
        referrers: &[("tiled-one", &["alpha", "bravo"]), ("tiled-two", &["alpha"])],
        target: "alpha",
    },
    InUseCase {
        label: "three referrers, differently named",
        sources: &["Source_1", "Source-2"],
        referrers: &[
            ("Tiled_A", &["Source_1"]),
            ("Tiled-B", &["Source_1", "Source-2"]),
            ("TiledC", &["Source_1"]),
        ],
        target: "Source_1",
    },
];

#[tokio::test]
async fn deleting_a_referenced_source_is_refused_with_the_fixed_in_use_sentence() {
    for case in IN_USE_CASES {
        let seed: Vec<(&str, &str)> = case
            .sources
            .iter()
            .map(|name| (*name, "CMAF"))
            .collect::<Vec<_>>();
        let emulator = Emulator::new();
        let (status, body) = emulator.create_group(GROUP, json!({})).await;
        assert_eq!(
            status, 200,
            "case {:?}: CreateChannelGroup got {status} {body}",
            case.label
        );
        for (name, input_type) in &seed {
            let (status, body) = emulator
                .create_channel(GROUP, name, json!({"InputType": input_type}))
                .await;
            assert_eq!(
                status, 200,
                "case {:?}: CreateChannel {name} got {status} {body}",
                case.label
            );
        }
        for (name, sources) in case.referrers {
            let (status, body) = emulator
                .create_channel(GROUP, name, multiview_body(sources))
                .await;
            assert_eq!(
                status, 200,
                "case {:?}: CreateChannel {name} got {status} {body}",
                case.label
            );
        }

        let (status, body) = emulator.delete_channel(GROUP, case.target).await;
        assert_eq!(
            status, 409,
            "case {:?}: expected HTTP 409, got {status} {body}",
            case.label
        );
        assert_eq!(
            error_type(&body),
            "ConflictException",
            "case {:?}: expected a ConflictException, got {body}",
            case.label
        );
        assert_eq!(
            body.get("ConflictExceptionType").and_then(Value::as_str),
            Some("RESOURCE_IN_USE"),
            "case {:?}: expected RESOURCE_IN_USE, got {body}",
            case.label
        );
        assert_eq!(
            message(&body),
            SOURCE_IN_USE,
            "case {:?}: expected the message {SOURCE_IN_USE:?}, got {:?}",
            case.label,
            message(&body)
        );
        // The sentence is fixed: it carries none of the names this row put on the wire and
        // no count of how many referrers there are.
        let mut names: Vec<&str> = vec![GROUP];
        names.extend(case.sources.iter().copied());
        names.extend(case.referrers.iter().map(|(name, _)| *name));
        for name in names {
            assert!(
                !message(&body).contains(name),
                "case {:?}: the message must not echo {name:?}, got {:?}",
                case.label,
                message(&body)
            );
        }

        // The other side: a channel of the same group that nothing names is deleted, so the
        // refusal is about the reference and not about the group or the input type.
        let (status, body) = emulator
            .create_channel(GROUP, "unreferenced", json!({"InputType": "CMAF"}))
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: CreateChannel unreferenced got {status} {body}",
            case.label
        );
        let (status, body) = emulator.delete_channel(GROUP, "unreferenced").await;
        assert_eq!(
            status, 200,
            "case {:?}: deleting an unreferenced channel expected 200, got {status} {body}",
            case.label
        );
    }
}
