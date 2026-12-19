// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the publication metadata the AWS-MANAGED base-image catalogue
//! reports: the `createdAt`/`updatedAt` of a catalogue entry (`ListManagedMicrovmImages`)
//! and of each generation it publishes (`ListManagedMicrovmImageVersions`).
//!
//! RULE: the instants a published catalogue entry reports are the catalogue's OWN
//! metadata, not the clock of the read — an entry carries the instant AWS first published
//! it and the instant AWS last WROTE it, both published metadata of the entry row itself
//! rather than values recomputed from the generations the entry lists (AWS writes the row
//! whenever anything it publishes about that base image changes, not only when a
//! generation ships), each published generation reports its own publication instant
//! (never rewritten after publication, so its `createdAt` and `updatedAt` are that one
//! instant), and none of those values moves between reads, between regions, or because of
//! anything an account does.
//!
//! Two kinds of assertion live here. The consistency and stability suites read their
//! expectation from the catalogue the handlers project (`state::managed_base_image_publication`,
//! `state::managed_base_image_version_published_at`), so they say nothing about any one
//! epoch value; `the_catalogue_reports_the_instants_aws_publishes` and
//! `an_entry_reports_the_pair_aws_publishes_for_it_rather_than_its_generations` instead
//! pin the PUBLISHED instants themselves (`PUBLISHED_INSTANTS`,
//! `PUBLISHED_ENTRY_INSTANTS`), read from the wire, so the catalogue cannot drift to
//! instants this emulator chose. The page walk, the identifier forms and the generation
//! ids themselves are the subject of `managed_base_image_catalogue`,
//! `managed_base_image_versions` and `managed_base_image_generations`.
//!
//! Each test states that rule and exercises it over a SET of inputs; the values any one
//! row happens to carry are examples, not the specification. The wire harness
//! (`emulator`, `call`, `image_body`, …) is the one `microvm_lifecycle` owns.

use serde_json::{json, Value};
use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::{
    managed_base_image_arn, managed_base_image_publication,
    managed_base_image_version_published_at, published_managed_base_image_versions,
    MANAGED_BASE_IMAGE_IDS, MANAGED_BASE_IMAGE_PUBLICATION,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::microvm_lifecycle::{as_uri_value, call, call_in_region, emulator, image_body, REGION};

/// The regions the rows span: a managed base image is an AWS-owned REGIONAL resource, so
/// the catalogue publishes the same entries with the same metadata in every one of them.
const REGIONS: &[&str] = &[REGION, "us-east-1", "eu-central-1"];

/// `GET /2025-09-09/managed-microvm-images`, signed for `region`.
async fn list_managed(router: &MultiServiceRouter, region: &str) -> (u16, Value) {
    call_in_region(
        router,
        region,
        "GET",
        "/2025-09-09/managed-microvm-images",
        None,
    )
    .await
}

/// `GET /2025-09-09/managed-microvm-images/{imageIdentifier}/versions`, signed for
/// `region`.
async fn list_versions(
    router: &MultiServiceRouter,
    region: &str,
    identifier: &str,
) -> (u16, Value) {
    call_in_region(
        router,
        region,
        "GET",
        &format!(
            "/2025-09-09/managed-microvm-images/{}/versions",
            as_uri_value(identifier)
        ),
        None,
    )
    .await
}

/// The `items` of one answer.
fn items(body: &Value, case: &str) -> Vec<Value> {
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: items is a list, got {body}"))
        .clone()
}

/// The row of `body` whose `imageArn` is `image_arn`.
fn row_for(body: &Value, image_arn: &str, case: &str) -> Value {
    items(body, case)
        .into_iter()
        .find(|item| item["imageArn"].as_str() == Some(image_arn))
        .unwrap_or_else(|| panic!("case {case}: expected a row for {image_arn}, got {body}"))
}

/// The row of `body` whose `imageVersion` is `image_version`.
fn version_row(body: &Value, image_version: &str, case: &str) -> Value {
    items(body, case)
        .into_iter()
        .find(|item| item["imageVersion"].as_str() == Some(image_version))
        .unwrap_or_else(|| {
            panic!("case {case}: expected a row for version {image_version}, got {body}")
        })
}

/// One timestamp member of a row, as the epoch-seconds number this protocol writes a
/// timestamp as.
fn instant(item: &Value, member: &str, case: &str) -> f64 {
    item[member]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case}: expected a {member} timestamp, got {item}"))
}

/// The milliseconds one second holds: the unit a published instant is COMPARED in, so a
/// comparison says whether the sub-second part of the instant survived the wire at all
/// rather than only whether the two agree about the whole second.
const MILLISECONDS_PER_SECOND: f64 = 1_000.0;

/// `epoch_seconds` as whole epoch milliseconds.
fn epoch_millis(epoch_seconds: f64) -> i64 {
    (epoch_seconds * MILLISECONDS_PER_SECOND).round() as i64
}

/// The publication instants AWS's managed base-image catalogue publishes, as `(base image
/// id, generation, epoch MILLISECONDS)`.
///
/// Source: the catalogue metadata AWS's own `ListManagedMicrovmImages` and
/// `ListManagedMicrovmImageVersions` answers carry for these generations. The catalogue is
/// AWS-OWNED published data, so each instant is a fixed property of it — the same value on
/// every call and in every region — rather than anything an account or a clock produces,
/// and each carries the millisecond AWS publishes it with. Written out here, rather than
/// read back from the catalogue the handlers project, so this suite fails if the service
/// reports instants of its own choosing.
const PUBLISHED_INSTANTS: &[(&str, &str, i64)] = &[
    ("al2023-1", "0", 1_781_715_610_862),
    ("al2023-1", "1", 1_790_702_978_629),
];

/// The publication metadata AWS's catalogue publishes for each ENTRY of it, as `(base
/// image id, createdAt, updatedAt)` in epoch MILLISECONDS.
///
/// Source: the row AWS's own `ListManagedMicrovmImages` answer carries for that base
/// image. An entry's pair is published metadata of the ENTRY — AWS writes the row
/// whenever anything it publishes about the base image changes, so its `updatedAt` is not
/// the newest generation's publication instant ([`PUBLISHED_INSTANTS`]) and cannot be
/// recomputed from it. Written out here so the service cannot drift to an entry instant
/// of its own choosing.
const PUBLISHED_ENTRY_INSTANTS: &[(&str, i64, i64)] =
    &[("al2023-1", 1_781_715_610_862, 1_796_863_295_588)];

/// The publication instants the catalogue table holds for `image_id`, as the
/// epoch-seconds-with-fraction numbers a listing reports them as.
fn published_pair(image_id: &str) -> (f64, f64) {
    let (created_at, updated_at) = managed_base_image_publication(image_id)
        .unwrap_or_else(|| panic!("the catalogue publishes {image_id}"));
    (created_at.as_secs_f64(), updated_at.as_secs_f64())
}

/// RULE: a catalogue entry reports the publication metadata of the ENTRY — the instant
/// AWS first published it and the instant AWS last wrote it — in every region, because
/// the entry is AWS's own. The row records that the entry exists from its first
/// generation and is written at least whenever a generation ships, so its `createdAt` is
/// the oldest published generation's instant and its `updatedAt` is at or after the
/// newest one's; an entry AWS has written since the newest generation shipped reports an
/// `updatedAt` LATER than that generation's instant, which is why the pair is the entry's
/// own data rather than the extremes of its generations'.
#[tokio::test]
async fn a_catalogue_entry_reports_its_own_publication_metadata() {
    let router = emulator();

    // Rows span the whole published catalogue (`state::MANAGED_BASE_IMAGE_IDS`, the set
    // `CreateMicrovmImage$baseImageArn` resolves against) crossed with the regions a
    // request can be signed for.
    for image_id in MANAGED_BASE_IMAGE_IDS {
        let (expected_created, expected_updated) = published_pair(image_id);
        let generations = published_managed_base_image_versions(image_id);
        let generation_instants: Vec<i64> = generations
            .iter()
            .map(|generation| {
                epoch_millis(
                    managed_base_image_version_published_at(image_id, generation)
                        .unwrap_or_else(|| {
                            panic!("case {image_id:?}: generation {generation} is published")
                        })
                        .as_secs_f64(),
                )
            })
            .collect();
        let oldest_generation = generation_instants.iter().copied().min();
        let newest_generation = generation_instants.iter().copied().max();

        for region in REGIONS {
            let case = format!("{image_id:?} in {region:?}");
            let image_arn = managed_base_image_arn(region, image_id);
            let (status, body) = list_managed(&router, region).await;
            assert_eq!(status, 200, "case {case}: expected 200, got {status} {body}");

            let row = row_for(&body, &image_arn, &case);
            assert_eq!(
                instant(&row, "createdAt", &case),
                expected_created,
                "case {case}: createdAt is the entry's own published instant, got {row}"
            );
            assert_eq!(
                instant(&row, "updatedAt", &case),
                expected_updated,
                "case {case}: updatedAt is the instant the entry was last written, got {row}"
            );

            // The entry exists from its first generation, and is written at least
            // whenever a generation ships.
            let created = epoch_millis(instant(&row, "createdAt", &case));
            let updated = epoch_millis(instant(&row, "updatedAt", &case));
            assert_eq!(
                Some(created),
                oldest_generation,
                "case {case}: the entry was published with its oldest generation, expected \
                 {oldest_generation:?} ms, got {created} ms ({row})"
            );
            assert!(
                newest_generation.is_some_and(|newest| updated >= newest),
                "case {case}: the entry was written no earlier than its newest generation \
                 ({newest_generation:?} ms), got {updated} ms ({row})"
            );
            assert!(
                updated >= created,
                "case {case}: an entry is written no earlier than it was published, got \
                 {updated} ms after {created} ms ({row})"
            );
        }
    }
}

/// RULE: an entry's published pair is catalogue DATA of the entry
/// ([`PUBLISHED_ENTRY_INSTANTS`]), carried whole to the millisecond, and is not the
/// extremes of the generations the entry lists ([`PUBLISHED_INSTANTS`]): the catalogue
/// publishes an entry instant for every base image it publishes, and nothing else.
#[tokio::test]
async fn an_entry_reports_the_pair_aws_publishes_for_it_rather_than_its_generations() {
    let router = emulator();

    // The rows cover the WHOLE published catalogue, so an entry the service publishes
    // without a published pair here fails this suite instead of going unchecked.
    let mut covered: Vec<&str> = PUBLISHED_ENTRY_INSTANTS
        .iter()
        .map(|(image_id, ..)| *image_id)
        .collect();
    covered.sort_unstable();
    let mut carried: Vec<&str> = MANAGED_BASE_IMAGE_PUBLICATION
        .iter()
        .map(|(image_id, ..)| *image_id)
        .collect();
    carried.sort_unstable();
    let mut serves: Vec<&str> = MANAGED_BASE_IMAGE_IDS.to_vec();
    serves.sort_unstable();
    assert_eq!(
        (covered.clone(), carried),
        (serves.clone(), serves),
        "every published base image has an entry pair, and the catalogue carries no other"
    );

    for (image_id, created_millis, updated_millis) in PUBLISHED_ENTRY_INSTANTS {
        let newest_generation = published_managed_base_image_versions(image_id)
            .iter()
            .filter_map(|generation| {
                managed_base_image_version_published_at(image_id, generation)
            })
            .map(|published| epoch_millis(published.as_secs_f64()))
            .max();

        // Rows span the regions a request can be signed for: the entry is AWS's own, so
        // the region changes only the ARN.
        for region in REGIONS {
            let case = format!("{image_id:?} in {region:?}");
            let (status, catalogue) = list_managed(&router, region).await;
            assert_eq!(
                status, 200,
                "case {case}: listing the catalogue got {status} {catalogue}"
            );

            let row = row_for(&catalogue, &managed_base_image_arn(region, image_id), &case);
            for (member, millis) in [
                ("createdAt", *created_millis),
                ("updatedAt", *updated_millis),
            ] {
                let wire = instant(&row, member, &case);
                assert_eq!(
                    epoch_millis(wire),
                    millis,
                    "case {case}: the entry's {member} is the instant AWS publishes for it, \
                     expected {millis} ms, got {wire} ({} ms)",
                    epoch_millis(wire)
                );
            }

            // The entry's own last-written instant, not a projection of the generation
            // rows: this catalogue has been written since its newest generation shipped.
            assert!(
                newest_generation.is_some_and(|newest| *updated_millis > newest),
                "case {case}: the entry was written after its newest generation shipped \
                 ({newest_generation:?} ms), got {updated_millis} ms"
            );
        }
    }
}

/// RULE: each published generation reports its own publication instant, and a published
/// generation is never rewritten (AWS publishes another generation instead), so its
/// `createdAt` and `updatedAt` are that one instant — and the generations a version
/// listing pages newest first carry strictly decreasing instants.
#[tokio::test]
async fn every_published_generation_reports_its_own_publication_instant() {
    let router = emulator();

    // Rows span every published generation of every published image
    // (`state::published_managed_base_image_versions`), addressed by both forms
    // `MicrovmImageIdentifier` accepts, in several regions.
    for image_id in MANAGED_BASE_IMAGE_IDS {
        let generations = published_managed_base_image_versions(image_id);
        assert!(
            !generations.is_empty(),
            "case {image_id:?}: a published base image publishes at least one generation"
        );

        for region in REGIONS {
            let identifiers = [
                ("the catalogue id", (*image_id).to_string()),
                ("the managed ARN", managed_base_image_arn(region, image_id)),
            ];

            for (form, identifier) in &identifiers {
                let case = format!("{form} {identifier:?} in {region:?}");
                let (status, body) = list_versions(&router, region, identifier).await;
                assert_eq!(status, 200, "case {case}: expected 200, got {status} {body}");

                for generation in &generations {
                    let expected = managed_base_image_version_published_at(image_id, generation)
                        .unwrap_or_else(|| {
                            panic!("case {case}: the catalogue publishes generation {generation}")
                        })
                        .as_secs_f64();
                    let row = version_row(&body, generation, &case);
                    assert_eq!(
                        instant(&row, "createdAt", &case),
                        expected,
                        "case {case}: generation {generation} reports the instant it was \
                         published, got {row}"
                    );
                    assert_eq!(
                        instant(&row, "updatedAt", &case),
                        expected,
                        "case {case}: generation {generation} was never rewritten after it was \
                         published, got {row}"
                    );
                }

                // Newest generation first is the order the listing pages, so the instants
                // it reports descend.
                let listed: Vec<f64> = items(&body, &case)
                    .iter()
                    .map(|item| instant(item, "createdAt", &case))
                    .collect();
                assert!(
                    listed.windows(2).all(|pair| pair[0] > pair[1]),
                    "case {case}: a newer generation is published later, got {listed:?}"
                );
            }
        }
    }
}

/// RULE: the catalogue's instants are fixed metadata — reading the catalogue, reading an
/// entry's versions, creating an account image or reading from another region moves
/// nothing, so every answer carries the same values as the first one.
#[tokio::test]
async fn the_published_instants_never_move_under_reads_or_account_activity() {
    let router = emulator();
    let image_id = MANAGED_BASE_IMAGE_IDS[0];

    let (status, first_catalogue) = list_managed(&router, REGION).await;
    assert_eq!(
        status, 200,
        "list the catalogue: got {status} {first_catalogue}"
    );
    let (status, first_versions) = list_versions(&router, REGION, image_id).await;
    assert_eq!(
        status, 200,
        "list the versions: got {status} {first_versions}"
    );

    // Rows differ in what happens between two reads of the catalogue: nothing at all,
    // another read of it, a read of its versions, and an account creating its own image
    // on it.
    let rows: Vec<(&str, Option<Value>)> = vec![
        ("an immediate re-read", None),
        ("after a plain image create", Some(json!({}))),
        (
            "after a tagged image create",
            Some(json!({"description": "mine", "tags": {"team": "platform"}})),
        ),
    ];

    for (index, (case, extra)) in rows.into_iter().enumerate() {
        if let Some(extra) = extra {
            let name = format!("mine-{index}");
            let (status, created) = call(
                &router,
                "POST",
                "/2025-09-09/microvm-images",
                Some(image_body(&name, extra)),
            )
            .await;
            assert_eq!(status, 201, "case {case:?}: create got {status} {created}");
        }

        let (status, catalogue) = list_managed(&router, REGION).await;
        assert_eq!(status, 200, "case {case:?}: re-list got {status} {catalogue}");
        assert_eq!(
            catalogue, first_catalogue,
            "case {case:?}: the published catalogue metadata is fixed, got {catalogue}"
        );

        let (status, versions) = list_versions(&router, REGION, image_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: re-list versions got {status} {versions}"
        );
        assert_eq!(
            versions, first_versions,
            "case {case:?}: a published generation's metadata is fixed, got {versions}"
        );
    }

    // Another region publishes the same instants: only the ARNs carry the region.
    for region in REGIONS {
        let case = format!("the catalogue in {region:?}");
        let (status, body) = list_managed(&router, region).await;
        assert_eq!(status, 200, "case {case}: expected 200, got {status} {body}");
        let row = row_for(&body, &managed_base_image_arn(region, image_id), &case);
        let (expected_created, expected_updated) = published_pair(image_id);
        assert_eq!(
            (
                instant(&row, "createdAt", &case),
                instant(&row, "updatedAt", &case)
            ),
            (expected_created, expected_updated),
            "case {case}: every region publishes the same entry metadata, got {row}"
        );
    }
}

/// RULE: the instants the catalogue reports for its GENERATIONS are the ones AWS
/// PUBLISHES for them ([`PUBLISHED_INSTANTS`]) — AWS-owned metadata the emulator carries
/// rather than instants of its own — and each reaches the wire whole, to the MILLISECOND
/// AWS publishes it with, since every `Timestamp` of this API serializes as
/// epoch-seconds-with-a-fraction. The entry's own pair is the subject of
/// `an_entry_reports_the_pair_aws_publishes_for_it_rather_than_its_generations`.
#[tokio::test]
async fn the_catalogue_reports_the_instants_aws_publishes() {
    let router = emulator();

    // The rows cover the WHOLE published catalogue, so a generation the service publishes
    // without a published instant here fails this suite instead of going unchecked.
    let mut covered: Vec<(&str, &str)> = PUBLISHED_INSTANTS
        .iter()
        .map(|(image_id, generation, _)| (*image_id, *generation))
        .collect();
    covered.sort_unstable();
    let mut serves: Vec<(&str, &str)> = MANAGED_BASE_IMAGE_IDS
        .iter()
        .flat_map(|image_id| {
            published_managed_base_image_versions(image_id)
                .into_iter()
                .map(move |generation| (*image_id, generation))
        })
        .collect();
    serves.sort_unstable();
    assert_eq!(
        covered, serves,
        "every generation the catalogue publishes has a published instant, got {serves:?}"
    );

    for image_id in MANAGED_BASE_IMAGE_IDS {
        let published: Vec<(&str, i64)> = PUBLISHED_INSTANTS
            .iter()
            .filter(|(id, ..)| id == image_id)
            .map(|(_, generation, millis)| (*generation, *millis))
            .collect();

        // Rows span the published generations of the entry crossed with the regions a
        // request can be signed for: the entry is AWS's own, so the region changes only
        // the ARNs.
        for region in REGIONS {
            let case = format!("{image_id:?} in {region:?}");
            let (status, versions) = list_versions(&router, region, image_id).await;
            assert_eq!(
                status, 200,
                "case {case}: listing the generations got {status} {versions}"
            );

            for (generation, millis) in &published {
                let row = version_row(&versions, generation, &case);
                for member in ["createdAt", "updatedAt"] {
                    let wire = instant(&row, member, &case);
                    assert_eq!(
                        epoch_millis(wire),
                        *millis,
                        "case {case}: generation {generation}'s {member} is the instant AWS \
                         published it at, expected {millis} ms, got {wire} ({} ms)",
                        epoch_millis(wire)
                    );
                }
            }
        }
    }
}
