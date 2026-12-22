// SPDX-License-Identifier: CC0-1.0

//! The cloud providers the PUBLISHED document catalogue runs against, as a client discovers
//! them through `ListDocuments`.
//!
//! `CloudProviders` is "the cloud providers that the default version of the document can run
//! against" (`DocumentIdentifier$CloudProviders`, a `CloudProviderList` of `@length(min: 1,
//! max: 10)` carrying `CloudProvider` values —
//! `smithy_query(query="shape", shape="CloudProvider")`: `AWS | Azure | GCP`). Nobody in an
//! account creates a document Systems Manager publishes, so there is no request to read the
//! member off: for a published entry it is the catalogue's own metadata, the way the type,
//! the target type and the publication date are. The rules under test:
//!
//! 1. The member is PER ENTRY, never one constant shared by the whole catalogue: the hybrid
//!    families — the runbooks that install the agent on, or a Distributor package onto, a
//!    node another cloud provider runs — report the provider their own entry names, while
//!    every other published entry reports Amazon Web Services.
//! 2. The catalogue's membership covers each of those families WHOLE: the root runbook and
//!    every child runbook it runs resolve without a create.
//! 3. The listing, the describe and the version listing all project the one record, so no
//!    two reads of one published document can disagree, and the member is never absent or
//!    empty — the model bounds the list at one value from below.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — so nothing reaches into the state struct.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, router};

/// The catalogue the service serves (`crate::state::PUBLISHED_DOCUMENTS`), so the suites
/// below span every entry of it rather than the few a recorded unit happened to report.
const CATALOGUE: &[service_com_amazonaws_ssm_amazonssm::state::PublishedDocument] =
    service_com_amazonaws_ssm_amazonssm::state::PUBLISHED_DOCUMENTS;

/// The provider a document that acts on THIS cloud's resources runs against, which is every
/// published entry outside the hybrid families.
const AWS: &str = "AWS";

/// The provider of a node Microsoft Azure runs.
const AZURE: &str = "Azure";

/// The provider of a node Google Cloud runs.
const GCP: &str = "GCP";

/// The published floor of `CloudProviderList`
/// (`smithy_query(query="shape", shape="CloudProviderList")`: `length 1..10`), so a reported
/// list is never empty.
const PROVIDERS_MIN: usize = 1;

/// The published ceiling of the same list.
const PROVIDERS_MAX: usize = 10;

/// The HYBRID entries of the catalogue and the provider each runs against: one family per
/// provider, each a root runbook beside the child runbooks it runs. The provider is the one
/// the entry's own family acts on — the agent, or the Distributor package, is installed onto
/// a node that provider runs — as a `CloudProvider` value the model's enum declares.
const MULTI_CLOUD: &[(&str, &[&str])] = &[
    ("AWS-InstallDistributorPackageOnAzure", &[AZURE]),
    ("AWS-InstallSSMAgentOnAzure", &[AZURE]),
    ("AWS-InstallDistributorPackageOnGcp", &[GCP]),
    (
        "AWS-InstallDistributorPackageOnGcp-VerifyInstallation",
        &[GCP],
    ),
    ("AWS-InstallSSMAgentOnGCP", &[GCP]),
    ("AWS-InstallSSMAgentOnGCP-ApplyOSPolicy", &[GCP]),
    ("AWS-InstallSSMAgentOnGCP-SetupAndActivation", &[GCP]),
    ("AWS-InstallSSMAgentOnGCP-VerifyVMStatus", &[GCP]),
];

/// The upper bound of the modelled `MaxResults` of a document listing
/// (`ListDocumentsRequest$MaxResults`, range 1..50).
const MAX_PAGE_SIZE: i64 = 50;

/// How many pages a walk may take before the test calls the resume token broken: the
/// catalogue is hundreds of documents and a page holds up to [`MAX_PAGE_SIZE`], so this is
/// generous.
const MAX_PAGES: usize = 200;

/// Every `DocumentIdentifier` the listing narrowed by `body` reports, keyed by name, walked
/// page by page — so a catalogue larger than one page is still reported whole.
async fn listed(router: &MultiServiceRouter, case: &str, body: &Value) -> BTreeMap<String, Value> {
    let mut reported: BTreeMap<String, Value> = BTreeMap::new();
    let mut token: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut page_body = body.clone();
        page_body["MaxResults"] = json!(MAX_PAGE_SIZE);
        if let Some(token) = &token {
            page_body["NextToken"] = json!(token);
        }
        let (status, page) = call(router, "ListDocuments", &page_body).await;
        assert_eq!(
            status, 200,
            "case {case}: ListDocuments {page_body} must succeed, got {status} {page}"
        );
        for identifier in page["DocumentIdentifiers"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let name = identifier["Name"].as_str().unwrap_or_default().to_string();
            assert!(
                reported.insert(name.clone(), identifier).is_none(),
                "case {case}: {name} must be reported once by the walk"
            );
        }
        token = page["NextToken"]
            .as_str()
            .filter(|token| !token.is_empty())
            .map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    assert!(
        token.is_none(),
        "case {case}: the walk must end within {MAX_PAGES} pages, got a token after {} \
         documents",
        reported.len()
    );
    reported
}

/// The `CloudProviders` a report carries, as owned strings — EMPTY for a report that omits
/// the member, which the rules below refuse.
fn providers(report: &Value) -> Vec<String> {
    report["CloudProviders"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .map(|value| value.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The row's providers as owned strings.
fn expected(row: &[&str]) -> Vec<String> {
    row.iter().map(|value| (*value).to_string()).collect()
}

/// RULE 2: every name the hybrid table holds is a name the catalogue publishes, so a family
/// is carried whole rather than by its root alone.
#[test]
fn the_catalogue_holds_every_entry_of_the_hybrid_families() {
    for (name, _) in MULTI_CLOUD {
        assert!(
            CATALOGUE.iter().any(|entry| entry.name == *name),
            "case {name:?}: the catalogue must publish this document"
        );
    }
}

/// RULE 1 and 3: each hybrid entry reports the provider its own entry names, and the
/// listing, the describe and the version listing agree on it.
#[tokio::test]
async fn each_hybrid_entry_runs_against_the_provider_its_family_acts_on() {
    let router = router();
    let reported = listed(&router, "the whole catalogue", &json!({})).await;

    for (name, row) in MULTI_CLOUD {
        let case = *name;
        let want = expected(row);
        let identifier = reported
            .get(case)
            .unwrap_or_else(|| panic!("case {case}: the listing must report {case}"));
        assert_eq!(
            providers(identifier),
            want,
            "case {case}: expected the listing to report CloudProviders {want:?}, got \
             {identifier}"
        );

        let (status, response) = call(&router, "DescribeDocument", &json!({ "Name": case })).await;
        assert_eq!(
            status, 200,
            "case {case}: DescribeDocument must resolve the entry without a create, got \
             {status} {response}"
        );
        let document = response["Document"].clone();
        assert_eq!(
            providers(&document),
            want,
            "case {case}: expected the describe to report {want:?}, got {document}"
        );

        let (status, response) =
            call(&router, "ListDocumentVersions", &json!({ "Name": case })).await;
        assert_eq!(
            status, 200,
            "case {case}: ListDocumentVersions must succeed, got {status} {response}"
        );
        for version in response["DocumentVersions"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            assert_eq!(
                providers(&version),
                want,
                "case {case}: expected every published version to report {want:?}, got \
                 {version}"
            );
        }
    }
}

/// RULE 1 and 3: the member is per entry across the WHOLE catalogue — the hybrid entries
/// report their own provider and every other published document reports Amazon Web Services
/// — and no entry reports a list outside the modelled bounds or a value outside the enum.
#[tokio::test]
async fn every_other_published_document_runs_against_this_cloud() {
    let router = router();
    let reported = listed(&router, "the whole catalogue", &json!({})).await;

    for entry in CATALOGUE {
        let case = entry.name;
        let want = MULTI_CLOUD
            .iter()
            .find(|(name, _)| *name == case)
            .map_or_else(|| expected(&[AWS]), |(_, row)| expected(row));
        let identifier = reported
            .get(case)
            .unwrap_or_else(|| panic!("case {case}: the listing must report {case}"));
        let held = providers(identifier);
        assert_eq!(
            held, want,
            "case {case}: expected CloudProviders {want:?}, got {identifier}"
        );
        assert!(
            (PROVIDERS_MIN..=PROVIDERS_MAX).contains(&held.len()),
            "case {case}: a CloudProviderList holds {PROVIDERS_MIN} to {PROVIDERS_MAX} \
             values, got {held:?}"
        );
        for provider in &held {
            assert!(
                [AWS, AZURE, GCP].contains(&provider.as_str()),
                "case {case}: {provider:?} is not a CloudProvider the enum declares"
            );
        }
    }

    // The catalogue reports more than one provider across its entries, so the member cannot
    // be one constant the whole catalogue shares.
    let distinct: std::collections::BTreeSet<String> = reported
        .values()
        .flat_map(providers)
        .collect();
    assert!(
        distinct.len() > 1,
        "the catalogue must report per-entry providers, got only {distinct:?}"
    );
}
