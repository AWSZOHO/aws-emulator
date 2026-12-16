// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the PUBLIC Amazon FPGA Image catalog of a fresh account, driven over
//! the wire the service actually speaks — `ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness.
//!
//! RULE: "the AFIs available to you … include public AFIs" (`DescribeFpgaImages`), so an
//! account that created no AFI of its own still sees the AFIs published under an owner alias:
//! the catalog is NON-EMPTY, every row of it carries the alias of its publisher, is flagged
//! `Public` and has reached the state of an AFI that is ready for use, each row's id resolves
//! through a specific-resource `FpgaImageIds` lookup, and an `Owners` term narrows the report
//! to the AFIs CARRYING it — `self` selecting none, because the account created none. A read
//! of the catalog changes nothing a later caller sees.
//!
//! Every table row is a distinct input along what the rule generalises over: which owner term
//! narrows (each alias on its own, both at once, `self`, the calling account, no term at all),
//! which published row is read, how many ids a specific-resource lookup names, and which member
//! of the published AFI is read back. What each row expects is derived from the catalog the
//! service publishes ([`ec2::state::published_fpga_image_specs`]) rather than written out here,
//! so the suite is about the rule rather than about one row of one catalog — and a catalog that
//! publishes nothing at all fails it.
//!
//! The AFIs an ACCOUNT's own calls store are the subject of [`super::describe_fpga_images`] and
//! [`super::fpga_image_owner_authorization`]; nothing here creates one.

use std::collections::{BTreeMap, BTreeSet};

use ec2::state::published_fpga_image_specs;
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, indexed};
use super::volume_lifecycle::{p, REGION};

/// The `FpgaImageStateCode` of an AFI that is ready for use: "`available` - The AFI is
/// available for use" (`FpgaImageState$Code`). A published AFI is offered for use, so it is
/// the state every row of the catalog is in.
const STATE_AVAILABLE: &str = "available";

/// The id prefixes a reported AFI's two identifiers carry, from the crate's own definitions.
const FPGA_IMAGE_ID_PREFIX: &str = ec2::state::FPGA_IMAGE_ID_PREFIX;
/// See [`FPGA_IMAGE_ID_PREFIX`].
const FPGA_IMAGE_GLOBAL_ID_PREFIX: &str = ec2::state::FPGA_IMAGE_GLOBAL_ID_PREFIX;

/// One request's form parameters, as the ec2Query harness takes them.
type Params = Vec<(String, String)>;

/// One row of the owner-narrowing table: `(case, the request's form parameters, how many AFIs
/// the narrowing must select)`.
type OwnerRow = (String, Params, usize);

/// One row of the specific-resource lookup table: `(case, the AFI ids the lookup names)`.
type LookupRow = (String, Vec<String>);

/// One `DescribeFpgaImages` call carrying `params`, as its HTTP status and XML body.
async fn describe(router: &MultiServiceRouter, params: &[(String, String)]) -> (u16, String) {
    super::ec2_query::call(router, REGION, "DescribeFpgaImages", params).await
}

/// One reported AFI: the text of each member the response carried directly for it, its state
/// code, and the instance types it reported.
#[derive(Debug, Clone, Default)]
struct ReportedAfi {
    members: BTreeMap<String, String>,
    state_code: Option<String>,
    instance_types: Vec<String>,
}

impl ReportedAfi {
    /// The text of the member `name`, or the empty string when the response reported none.
    fn member(&self, name: &str) -> &str {
        self.members.get(name).map_or("", String::as_str)
    }
}

/// Every AFI the answer `body` reported, in the order it reported them.
///
/// Read through the XML tree rather than by substring, so a member of the AFI is never confused
/// with one of the same name nested inside its state, its PCI identity or a product code.
fn reported_afis(case: &str, body: &str) -> Vec<ReportedAfi> {
    let document = super::wire::document(case, body);
    let mut reported_afis = Vec::new();
    for item in super::wire::set_items(document.root_element(), "fpgaImageSet") {
        let mut reported = ReportedAfi::default();
        for member in item.children().filter(roxmltree::Node::is_element) {
            match member.tag_name().name() {
                "state" => reported.state_code = super::wire::child_text(member, "code"),
                "instanceTypes" => {
                    reported.instance_types = member
                        .children()
                        .filter(roxmltree::Node::is_element)
                        .filter_map(|entry| entry.text().map(str::to_string))
                        .collect();
                }
                name => {
                    if let Some(text) = member.text() {
                        reported.members.insert(name.to_string(), text.to_string());
                    }
                }
            }
        }
        reported_afis.push(reported);
    }
    reported_afis
}

/// The AFIs a successful `DescribeFpgaImages` call carrying `params` reported.
async fn described(
    case: &str,
    router: &MultiServiceRouter,
    params: &[(String, String)],
) -> Vec<ReportedAfi> {
    let (status, body) = describe(router, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeFpgaImages, got {status} with body {body}"
    );
    reported_afis(case, &body)
}

/// The ids of the AFIs a successful call carrying `params` reported, in report order.
async fn described_ids(
    case: &str,
    router: &MultiServiceRouter,
    params: &[(String, String)],
) -> Vec<String> {
    described(case, router, params)
        .await
        .iter()
        .map(|reported| reported.member("fpgaImageId").to_string())
        .collect()
}

/// Every owner alias the published catalog publishes under, in alias order.
fn published_aliases() -> Vec<String> {
    published_fpga_image_specs()
        .iter()
        .map(|spec| spec.owner_alias.to_string())
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect()
}

/// A page size the modelled `DescribeFpgaImagesMaxResults` range admits that is larger than the
/// catalog, so every row below is read in one page rather than in a walk — paging itself is
/// [`super::describe_fpga_images`]'s subject.
fn whole_catalog_page() -> (String, String) {
    p("MaxResults", "1000")
}

/// RULE: a fresh account is served the published catalog — every row public, ready for use and
/// carrying its publisher's alias — while the owner terms that name the ACCOUNT select none.
#[tokio::test]
async fn a_fresh_account_is_served_the_published_public_afi_catalog() {
    let (router, _engine) = super::ec2_query::emulator();
    let catalog = published_fpga_image_specs();
    assert!(
        !catalog.is_empty(),
        "a public AFI catalog with no row in it publishes nothing to any account"
    );
    let aliases = published_aliases();
    assert!(
        aliases.len() > 1,
        "the catalog must publish under more than one alias, so the narrowing below is read \
         against a set it can tell apart, got {aliases:?}"
    );

    // `(case, the owner terms, how many AFIs the term selects)`: each alias on its own, every
    // alias at once, the terms that name the calling account, and no term at all.
    let mut rows: Vec<OwnerRow> = vec![
        (
            "no owner term at all".to_string(),
            Vec::new(),
            catalog.len(),
        ),
        (
            "self, which is the calling account".to_string(),
            indexed("Owner", &["self"]),
            0,
        ),
        (
            "the calling account by id".to_string(),
            indexed("Owner", &[engine::emulator_account_id()]),
            0,
        ),
    ];
    for alias in &aliases {
        let published_under = catalog
            .iter()
            .filter(|spec| spec.owner_alias == alias)
            .count();
        assert!(
            published_under > 0,
            "case {alias:?}: the alias came from the catalog, so it publishes at least one AFI"
        );
        rows.push((
            format!("the {alias} alias"),
            indexed("Owner", &[alias.as_str()]),
            published_under,
        ));
    }
    let every_alias: Vec<&str> = aliases.iter().map(String::as_str).collect();
    rows.push((
        "every publisher alias at once".to_string(),
        indexed("Owner", &every_alias),
        catalog.len(),
    ));

    for (case, params, expected_count) in rows {
        let mut params = params;
        params.push(whole_catalog_page());
        let reported = described(&case, &router, &params).await;
        assert_eq!(
            reported.len(),
            expected_count,
            "case {case:?}: expected {expected_count} AFIs, got {:?}",
            reported
                .iter()
                .map(|afi| afi.member("fpgaImageId").to_string())
                .collect::<Vec<String>>()
        );
        for afi in &reported {
            // The row of the catalog this AFI was published from, matched by the name the
            // catalog publishes it under — so each member below is read against what that row
            // publishes rather than against the first row of the table.
            let name = afi.member("name");
            let spec = catalog
                .iter()
                .find(|spec| spec.name == name)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {name:?} is no AFI the catalog publishes")
                });
            assert_eq!(
                (
                    afi.member("ownerAlias"),
                    afi.member("ownerId"),
                    afi.member("description"),
                    afi.member("shellVersion"),
                    afi.member("dataRetentionSupport"),
                ),
                (
                    spec.owner_alias,
                    spec.owner_id,
                    spec.description,
                    spec.shell_version,
                    if spec.data_retention_support {
                        "true"
                    } else {
                        "false"
                    },
                ),
                "case {case:?}: expected the AFI the catalog publishes as {name:?}, got {:?}",
                afi.members
            );
            // "Indicates whether the AFI is public" (`FpgaImage$Public`): a published AFI is
            // loadable by every account, which is what makes it part of this catalog at all.
            assert_eq!(
                afi.member("public"),
                "true",
                "case {case:?}: a published AFI must be reported public, got {:?}",
                afi.members
            );
            assert_eq!(
                afi.state_code.as_deref(),
                Some(STATE_AVAILABLE),
                "case {case:?}: a published AFI is offered for use, so it must be reported \
                 {STATE_AVAILABLE}, got {:?}",
                afi.state_code
            );
            assert!(
                super::wire::is_long_id(FPGA_IMAGE_ID_PREFIX, afi.member("fpgaImageId")),
                "case {case:?}: expected an AFI id this service minted, got {:?}",
                afi.members
            );
            assert!(
                afi.member("fpgaImageGlobalId")
                    .starts_with(&format!("{FPGA_IMAGE_GLOBAL_ID_PREFIX}-")),
                "case {case:?}: expected a global id this service minted, got {:?}",
                afi.members
            );
            assert!(
                !afi.instance_types.is_empty(),
                "case {case:?}: a published AFI names the instance types it is loadable on, \
                 got {:?}",
                afi.instance_types
            );
            assert!(
                super::ec2_query::as_timestamp(afi.member("createTime")).is_some()
                    && super::ec2_query::as_timestamp(afi.member("updateTime")).is_some(),
                "case {case:?}: expected both timestamps as ISO 8601 instants, got {:?}",
                afi.members
            );
        }
    }
}

/// RULE: an id taken from the catalog resolves through a specific-resource `FpgaImageIds`
/// lookup — which is what makes the catalog usable as a source of AFI ids rather than only as a
/// listing — and the report is a READ: two calls answer the same thing.
#[tokio::test]
async fn an_id_from_the_catalog_resolves_through_a_specific_resource_lookup() {
    let (router, _engine) = super::ec2_query::emulator();
    let whole_catalog =
        described_ids("the whole catalog", &router, &[whole_catalog_page()]).await;
    assert!(
        !whole_catalog.is_empty(),
        "the published catalog must serve at least one AFI id to look up"
    );

    // `(case, the ids the lookup names)`: each published id on its own, and then every one of
    // them at once — so the rule is read for one id and for a list of them.
    let mut lookups: Vec<LookupRow> = whole_catalog
        .iter()
        .map(|fpga_image_id| (format!("the AFI {fpga_image_id}"), vec![fpga_image_id.clone()]))
        .collect();
    lookups.push((
        "every published AFI at once".to_string(),
        whole_catalog.clone(),
    ));

    for (case, ids) in lookups {
        let named: Vec<&str> = ids.iter().map(String::as_str).collect();
        let reported = described(&case, &router, &indexed("FpgaImageId", &named)).await;
        let reported_ids: Vec<String> = reported
            .iter()
            .map(|afi| afi.member("fpgaImageId").to_string())
            .collect();
        assert_eq!(
            reported_ids, ids,
            "case {case:?}: a specific-resource lookup must resolve the ids it names, got \
             {reported_ids:?}"
        );
        for afi in &reported {
            assert_eq!(
                afi.member("public"),
                "true",
                "case {case:?}: the AFI a lookup resolves is the published one, got {:?}",
                afi.members
            );
        }
    }

    // A describe is a read: the second call answers the same catalog as the first, and nothing
    // follows the page.
    let (status, body) = describe(&router, &[whole_catalog_page()]).await;
    assert_eq!(
        status, 200,
        "the repeated read: expected HTTP 200, got {status} with body {body}"
    );
    assert_eq!(
        element(&body, "nextToken"),
        None,
        "a page nothing follows must carry no token, got {body}"
    );
    let again = described_ids("the repeated read", &router, &[whole_catalog_page()]).await;
    assert_eq!(
        again, whole_catalog,
        "a read must not change what a later caller sees, got {whole_catalog:?} then {again:?}"
    );
}
