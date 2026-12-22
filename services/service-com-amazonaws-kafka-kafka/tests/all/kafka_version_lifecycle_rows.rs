// SPDX-License-Identifier: CC0-1.0

//! A version's LIFECYCLE ROW: the Apache Kafka version catalog is a sequence of
//! published `{version, status}` rows, each version published exactly ONCE and
//! carrying the lifecycle status the service honours for it — so a client folding
//! the listing into a version -> status map reads every version the way the same
//! service answers a request naming it (which versions it offers, which a create
//! may name, which an upgrade may land on).
//!
//! Driven end to end over the same `MultiServiceRouter` the emulator serves from
//! (the shared harness in `tests/all/kafka_harness.rs`).

use serde_json::Value;

use crate::kafka_harness::{pct, ClusterRequest, Emulator, Reply};

/// The `KafkaVersionStatus` value a version the service still offers is published
/// under (`KafkaVersionStatus` = `ACTIVE | DEPRECATED` in the Smithy model).
const ACTIVE: &str = "ACTIVE";

/// One `ListKafkaVersions` call. `query` is the raw query string, `""` for none.
async fn list_versions(emulator: &Emulator, query: &str) -> Reply {
    emulator
        .call("GET", &format!("/v1/kafka-versions{query}"), None)
        .await
}

/// The published rows a reply reports, as `(version, status)` in reported order.
fn rows(reply: &Reply) -> Vec<(String, String)> {
    assert_eq!(
        reply.status, 200,
        "a version listing must succeed, got {} {}",
        reply.status, reply.body
    );
    reply
        .at("/kafkaVersions")
        .as_array()
        .unwrap_or_else(|| panic!("expected a kafkaVersions list, got {}", reply.body))
        .iter()
        .map(|entry| {
            (
                entry["version"]
                    .as_str()
                    .unwrap_or_else(|| panic!("a row without a version: {entry}"))
                    .to_string(),
                entry["status"]
                    .as_str()
                    .unwrap_or_else(|| panic!("a row without a status: {entry}"))
                    .to_string(),
            )
        })
        .collect()
}

/// The whole published catalog, read in one page.
async fn published_rows(emulator: &Emulator) -> Vec<(String, String)> {
    rows(&list_versions(emulator, "").await)
}

/// The statuses the catalog publishes `version` under, in published order.
fn published_statuses(rows: &[(String, String)], version: &str) -> Vec<String> {
    rows.iter()
        .filter(|(name, _)| name == version)
        .map(|(_, status)| status.clone())
        .collect()
}

/// The versions the catalog publishes, each ONCE, in published order.
fn distinct_versions(rows: &[(String, String)]) -> Vec<String> {
    let mut versions: Vec<String> = Vec::new();
    for (version, _) in rows {
        if !versions.contains(version) {
            versions.push(version.clone());
        }
    }
    versions
}

/// Walk every page of the listing at `page_size` and hand back the rows in the
/// order the pages reported them.
async fn walk(emulator: &Emulator, page_size: usize, pages_allowed: usize) -> Vec<(String, String)> {
    let mut seen: Vec<(String, String)> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        pages += 1;
        assert!(
            pages <= pages_allowed,
            "case maxResults={page_size}: the walk did not end after {pages} pages"
        );
        let query = match &token {
            Some(value) => format!("?maxResults={page_size}&nextToken={}", pct(value)),
            None => format!("?maxResults={page_size}"),
        };
        let reply = list_versions(emulator, &query).await;
        seen.extend(rows(&reply));
        match reply.body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => return seen,
        }
    }
}

/// RULE: the listing publishes one entry per catalog ROW and the catalog publishes
/// each version once, under the status the service honours for it — and a walk of
/// the pages at any page size reproduces that row sequence exactly.
#[tokio::test]
async fn every_published_version_carries_one_lifecycle_row() {
    let emulator = Emulator::new();
    let catalog = published_rows(&emulator).await;

    // Hand-written from the catalog Amazon MSK publishes (the Developer Guide's
    // "Supported Apache Kafka versions" list, and the rows the service itself
    // publishes). The table spans both lifecycle statuses across the version
    // spellings the catalog uses — the plain releases, the `.tiered` storage line,
    // the `.x` patch name and the `.kraft` metadata-mode lines — and includes
    // versions neither this rule nor its report was derived from (`2.3.1`,
    // `2.8.2.tiered`, `3.8.x.kraft`).
    let expected: &[(&str, &[&str])] = &[
        ("2.3.1", &["DEPRECATED"]),
        ("2.8.2.tiered", &["DEPRECATED"]),
        ("3.6.0", &["DEPRECATED"]),
        ("3.7.x.kraft", &["DEPRECATED"]),
        ("3.8.x.kraft", &[ACTIVE]),
        ("3.9.x", &[ACTIVE]),
        ("4.2.x.kraft", &[ACTIVE]),
    ];
    for (version, statuses) in expected {
        let served = published_statuses(&catalog, version);
        assert_eq!(
            served, *statuses,
            "case version={version:?}: expected the published rows {statuses:?}, got {served:?}"
        );
    }

    // No version is published twice, so the row sequence and the version set are
    // the same read and a client folding the page loses nothing.
    let versions = distinct_versions(&catalog);
    assert_eq!(
        catalog.len(),
        versions.len(),
        "the catalog must publish each version once, got {catalog:?}"
    );

    // Paging is over ROWS, so every walk reproduces the row sequence: page sizes
    // smaller than, dividing, equal to and larger than the row count.
    let sizes = [1usize, 2, 3, catalog.len() - 1, catalog.len(), 100];
    for page_size in sizes {
        let seen = walk(&emulator, page_size, catalog.len() + 1).await;
        assert_eq!(
            seen, catalog,
            "case maxResults={page_size}: the pages must reproduce the catalog row for row"
        );
    }
}

/// RULE: a version's published row is what every answer ABOUT that version agrees
/// with: the create gate admits exactly the versions the refusal lists, each named
/// once, and every version the upgrade table names as a target is one the catalog
/// publishes an `ACTIVE` row for. The upgrade table's SOURCES are its OWN
/// publication instead: that answer publishes a table rather than answering about
/// one version, so it may publish a version on several rows or on none
/// (`published_compatibility_matrix_rows.rs`).
#[tokio::test]
async fn the_published_row_is_the_answer_about_the_version() {
    let emulator = Emulator::new();
    let catalog = published_rows(&emulator).await;
    let versions = distinct_versions(&catalog);

    // The upgrade table publishes its own rows, each naming a published version.
    let matrix = emulator
        .call("GET", "/v1/compatible-kafka-versions", None)
        .await;
    assert_eq!(
        matrix.status, 200,
        "the upgrade matrix must succeed, got {} {}",
        matrix.status, matrix.body
    );
    let sources: Vec<String> = matrix
        .at("/compatibleKafkaVersions")
        .as_array()
        .unwrap_or_else(|| panic!("expected a compatibleKafkaVersions list, got {}", matrix.body))
        .iter()
        .map(|entry| {
            entry["sourceVersion"]
                .as_str()
                .unwrap_or_else(|| panic!("an entry without a sourceVersion: {entry}"))
                .to_string()
        })
        .collect();
    let published: Vec<String> = catalog.iter().map(|(version, _)| version.clone()).collect();
    for source in &sources {
        assert!(
            published.contains(source),
            "case source={source:?}: a table source must be a published version, got {published:?}"
        );
    }
    // Each target list names a version once: a second catalog row for a version
    // never doubles it in an answer ABOUT versions.
    for entry in matrix
        .at("/compatibleKafkaVersions")
        .as_array()
        .unwrap_or_else(|| panic!("expected a compatibleKafkaVersions list, got {}", matrix.body))
    {
        let targets: Vec<&str> = entry["targetVersions"]
            .as_array()
            .unwrap_or_else(|| panic!("an entry without targetVersions: {entry}"))
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .unwrap_or_else(|| panic!("a non-string target version: {entry}"))
            })
            .collect();
        for (index, target) in targets.iter().enumerate() {
            assert!(
                !targets[..index].contains(target),
                "case target={target:?}: a target is named once per row, got {targets:?}"
            );
        }
    }

    // The valid-value list a refusal carries is drawn from the published catalog,
    // filtered to the versions the service offers, each named once.
    let refusal = emulator
        .create(&ClusterRequest {
            kafka_version: "9.9.9",
            ..ClusterRequest::named("second-row-refusal")
        })
        .await;
    assert_eq!(
        (refusal.status, refusal.error_code()),
        (400, "BadRequestException"),
        "a create naming an uncatalogued version must be refused, got {} {}",
        refusal.status,
        refusal.body
    );
    let message = refusal.error_message().to_string();
    let listed = message
        .rsplit_once("Valid values: [")
        .and_then(|(_, tail)| tail.strip_suffix(']'))
        .unwrap_or_else(|| panic!("the refusal must carry a valid-value list, got {message:?}"));
    let listed: Vec<&str> = listed.split(", ").collect();
    let offered: Vec<&String> = versions
        .iter()
        .filter(|version| published_statuses(&catalog, version).iter().any(|s| s == ACTIVE))
        .collect();
    // Without this, a refusal that named no version at all would satisfy the loop below by
    // holding nothing to break it.
    assert!(
        !listed.is_empty(),
        "expected the refusal to name the versions a create may use, got {message:?}"
    );
    for (index, version) in listed.iter().enumerate() {
        assert!(
            offered.iter().any(|offered| offered.as_str() == *version),
            "case version={version:?}: the refusal may only name a version the catalog \
             publishes an {ACTIVE} row for, got {message:?}"
        );
        assert!(
            !listed[..index].contains(version),
            "case version={version:?}: the refusal must name each version once, got {message:?}"
        );
    }

    // And a version the catalog publishes as offered is answered about by its row:
    // the one the refusal lists is admitted by the create gate, and the one it does
    // not list is still offered as an upgrade target, which a version read as
    // deprecated never is.
    for version in ["3.9.x", "4.2.x.kraft"] {
        let statuses = published_statuses(&catalog, version);
        assert_eq!(
            statuses,
            vec![ACTIVE.to_string()],
            "case version={version:?}: this case needs a version published as offered, got \
             {statuses:?}"
        );
        let created = emulator
            .create(&ClusterRequest {
                kafka_version: version,
                ..ClusterRequest::named(&format!("two-row-{}", version.replace('.', "-")))
            })
            .await;
        match listed.contains(&version) {
            true => assert_eq!(
                created.status, 200,
                "case version={version:?}: a create naming a version the refusal lists must \
                 succeed, got {} {}",
                created.status, created.body
            ),
            false => assert_eq!(
                (created.status, created.error_code()),
                (400, "BadRequestException"),
                "case version={version:?}: a create naming a version the refusal does not list \
                 must be refused, got {} {}",
                created.status,
                created.body
            ),
        }
        // Whichever of the two it is, a version the published table names as a
        // target is one the service still OFFERS: the table may name a line a
        // standard create does not admit (the refusal's list is narrower), but it
        // names no version the catalog has stopped publishing as offered.
        let offered_as_target = matrix
            .at("/compatibleKafkaVersions")
            .as_array()
            .unwrap_or_else(|| panic!("expected a compatibleKafkaVersions list, got {}", matrix.body))
            .iter()
            .any(|entry| {
                entry["targetVersions"]
                    .as_array()
                    .is_some_and(|targets| targets.iter().any(|target| target == version))
            });
        let still_offered = published_statuses(&catalog, version)
            .iter()
            .any(|status| *status == ACTIVE);
        assert!(
            !offered_as_target || still_offered,
            "case version={version:?}: a version the catalog no longer publishes as offered is \
             no source's target, whatever its rows say, got {}",
            matrix.body
        );
    }

    // A read changes nothing: the catalog a later caller sees is the same one.
    let again = published_rows(&emulator).await;
    assert_eq!(
        again, catalog,
        "the catalog must be unchanged by reads and creates, got {again:?}"
    );
}
