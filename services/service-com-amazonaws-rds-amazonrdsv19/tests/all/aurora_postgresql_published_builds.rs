// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the BUILDS the Aurora PostgreSQL families are offered in, and for the
//! DB cluster a create on one of them stands up.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper
//! this test target has, as a real awsQuery form POST carrying the SigV4 credential scope the
//! router keys on. The assertions read the XML the emulator answered with, so a handler that
//! computed nothing could not pass them.
//!
//! The rules under test:
//!
//! * an Aurora PostgreSQL major-version family packages the community PostgreSQL releases of
//!   its line, so the newest build the report offers for a family is at or past the newest
//!   release of that same line this service offers for RDS for PostgreSQL — both engines take
//!   their minors from the one community line — and every build a family is offered in is one
//!   `CreateDBCluster` may name and is provisioned on;
//! * a DB cluster a create stored is reported by `DescribeDBClusters` from that moment on,
//!   `creating` first and then `available` once the clock settles the create, never the
//!   `DBClusterNotFoundFault` the model declares for an identifier that names no cluster;
//! * a version no family of the engine publishes names nothing to provision, so the create is
//!   refused `InvalidParameterCombination` with `Cannot find version <version> for <engine>`
//!   and stores nothing — the identifier is still reported not found afterwards.
//!
//! The tables below span what those rules generalise over: every major-version family the
//! report offers for the engine (not only the one an issue cited), the newest build of each,
//! and four forms of a version that names no build — one past the newest the family offers,
//! one of a line the engine never published, one carrying a component no community release
//! does, and a bare major version the engine does not publish.

use std::collections::BTreeMap;

use smithy_server_runtime::MultiServiceRouter;

use crate::db_clusters::the_cluster;
use crate::db_engine_versions::all_versions_of;
use crate::db_instances::{call, emulator, expect_error, expect_ok, text};
use crate::lifecycle_poll_loops::poll_until;

/// The cluster engine whose families package the community PostgreSQL releases.
const ENGINE: &str = "aurora-postgresql";

/// The INSTANCE engine of the same community lines: RDS for PostgreSQL publishes the
/// community releases of each PostgreSQL line, which is where an Aurora PostgreSQL family's
/// minors come from as well, so its rows are what an Aurora family's newest build is read
/// against.
const COMMUNITY_LINE_ENGINE: &str = "postgres";

/// The status the report carries for a version a create may name.
const OFFERED: &str = "available";

/// The status a DB cluster reports while its create is still owed, and the one it settles on.
const CREATING: &str = "creating";
const AVAILABLE: &str = "available";

/// The MINOR of `version` within the family `family`: the number right after the family's own
/// prefix, or `None` for a version of another family or a build whose minor is not a number.
fn minor_in_family(version: &str, family: &str) -> Option<u64> {
    let rest = version.strip_prefix(family)?.strip_prefix('.')?;
    rest.split(['.', '-']).next()?.parse().ok()
}

/// The builds `engine` is OFFERED in per `MajorEngineVersion` family, ascending by minor: the
/// versions a create of that engine may name.
async fn offered_builds(
    router: &MultiServiceRouter,
    engine: &str,
) -> BTreeMap<String, Vec<(u64, String)>> {
    let mut families: BTreeMap<String, Vec<(u64, String)>> = BTreeMap::new();
    for version in all_versions_of(router, engine).await {
        if version.status != OFFERED {
            continue;
        }
        let Some(minor) = minor_in_family(&version.engine_version, &version.major_engine_version)
        else {
            continue;
        };
        families
            .entry(version.major_engine_version.clone())
            .or_default()
            .push((minor, version.engine_version.clone()));
    }
    for builds in families.values_mut() {
        builds.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)));
    }
    families
}

/// The newest build of each family, the one the family has moved to.
fn newest_per_family(
    families: &BTreeMap<String, Vec<(u64, String)>>,
) -> BTreeMap<String, (u64, String)> {
    families
        .iter()
        .filter_map(|(family, builds)| {
            builds
                .last()
                .map(|newest| (family.clone(), (newest.0, newest.1.clone())))
        })
        .collect()
}

#[tokio::test]
async fn every_offered_family_reaches_the_community_release_its_line_has_moved_to() {
    let router = emulator();
    let aurora = newest_per_family(&offered_builds(&router, ENGINE).await);
    let community = newest_per_family(&offered_builds(&router, COMMUNITY_LINE_ENGINE).await);
    assert!(
        aurora.len() >= 2,
        "the report must offer several families of {ENGINE}, got {aurora:?}"
    );

    let mut compared = 0usize;
    for (family, (aurora_minor, aurora_version)) in &aurora {
        // A line the community engine no longer offers at all says nothing about the Aurora
        // family's newest build, so only the lines BOTH engines are offered in are compared.
        let Some((community_minor, community_version)) = community.get(family) else {
            continue;
        };
        compared += 1;
        assert!(
            aurora_minor >= community_minor,
            "case {ENGINE} {family}.x: expected a newest offered build at or past the \
             community release {community_version} the {COMMUNITY_LINE_ENGINE} {family} line \
             has moved to, got {aurora_version} (minor {aurora_minor})"
        );
    }
    assert!(
        compared >= 2,
        "case {ENGINE}: the two engines must share several lines to compare, compared \
         {compared} of {aurora:?} against {community:?}"
    );
}

/// `CreateDBCluster` for `identifier` on `version`, with the members an Aurora create carries.
async fn create_cluster(
    router: &MultiServiceRouter,
    identifier: &str,
    version: &str,
) -> (u16, String) {
    call(
        router,
        "CreateDBCluster",
        &[
            ("DBClusterIdentifier", identifier.to_string()),
            ("Engine", ENGINE.to_string()),
            ("EngineVersion", version.to_string()),
            ("MasterUsername", "emuadmin".to_string()),
            ("MasterUserPassword", "a-strong-password".to_string()),
        ],
    )
    .await
}

/// `DescribeDBClusters` narrowed to one identifier.
async fn describe_cluster(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBClusters",
        &[("DBClusterIdentifier", identifier.to_string())],
    )
    .await
}

#[tokio::test]
async fn a_create_on_each_familys_newest_build_is_reported_until_it_settles_available() {
    let router = emulator();
    let newest = newest_per_family(&offered_builds(&router, ENGINE).await);
    assert!(
        newest.len() >= 2,
        "the report must offer several families of {ENGINE}, got {newest:?}"
    );

    // Every family is created FIRST, so the spans the clock owes them run together rather than
    // one after another, and each is then polled for the condition it must reach.
    let mut created: Vec<(String, String, String)> = Vec::new();
    for (family, (_minor, version)) in &newest {
        let case = format!("{ENGINE} {family} created on {version}");
        let identifier = format!("emu-apg-build-{family}");
        let body = expect_ok(&case, create_cluster(&router, &identifier, version).await);
        assert_eq!(
            text(&body, "EngineVersion"),
            *version,
            "case {case:?}: the cluster must be provisioned on the build the request named, \
             got {body}"
        );
        assert_eq!(
            text(&body, "Status"),
            CREATING,
            "case {case:?}: a create that has not settled yet reports the transient status, \
             got {body}"
        );
        created.push((case, identifier, version.clone()));
    }

    for (case, identifier, version) in created {
        // The read-back is answered from the moment the create stored the cluster: the poll is
        // for the STATUS it settles on, so an answer that is not a 200 carrying the cluster
        // fails the case rather than being waited out.
        let (body, _polls) = poll_until(
            &case,
            "the cluster reaches `available`",
            || describe_cluster(&router, &identifier),
            |status, body| status == 200 && text(body, "Status") == AVAILABLE,
        )
        .await;
        let cluster = the_cluster(&case, &body);
        assert_eq!(
            text(&cluster, "DBClusterIdentifier"),
            identifier,
            "case {case:?}: the report must carry the cluster the create stored, got {cluster}"
        );
        assert_eq!(
            text(&cluster, "EngineVersion"),
            version,
            "case {case:?}: the settled cluster must still run the build it was created on, \
             got {cluster}"
        );
    }
}

#[tokio::test]
async fn a_version_no_family_publishes_is_refused_and_stores_no_cluster() {
    let router = emulator();
    let newest = newest_per_family(&offered_builds(&router, ENGINE).await);
    let (family, (minor, _version)) = newest
        .iter()
        .next_back()
        .expect("the report offers families of the engine");
    let past_the_newest = format!("{family}.{}", minor + 7);
    let third_component = format!("{family}.{minor}.1");

    // (case, the version the create names)
    let rows: Vec<(&str, String)> = vec![
        ("a minor past the newest the family offers", past_the_newest),
        (
            "a minor of a line this engine does not publish",
            "9.6.24".to_string(),
        ),
        (
            "a third component no community release carries",
            third_component,
        ),
        (
            "a major version this engine does not publish",
            "99".to_string(),
        ),
    ];

    for (case, version) in rows {
        let identifier = "emu-apg-refused";
        let refused = expect_error(
            case,
            create_cluster(&router, identifier, &version).await,
            400,
            "InvalidParameterCombination",
        );
        assert_eq!(
            text(&refused, "Message"),
            format!("Cannot find version {version} for {ENGINE}"),
            "case {case:?}: expected the sentence naming the version and the engine, got \
             {refused}"
        );
        // And the refusal stored nothing: the identifier names no cluster, which is what the
        // engine's one modelled read error reports.
        let not_found = expect_error(
            case,
            describe_cluster(&router, identifier).await,
            404,
            "DBClusterNotFoundFault",
        );
        assert_eq!(
            text(&not_found, "Message"),
            format!("DBCluster {identifier} not found."),
            "case {case:?}: expected the fault naming the identifier the request carried, got \
             {not_found}"
        );
    }
}
