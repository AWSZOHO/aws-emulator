// SPDX-License-Identifier: CC0-1.0

//! THE PUBLIC SYSTEMS MANAGER PARAMETER NAME A PUBLISHED AMI REPORTS — end to end over the
//! ec2Query wire through the crate's shared [`super::ec2_query`] harness.
//!
//! The rule under test: an image reports its public parameter as the name lies in the public
//! namespace — "the name of the public Systems Manager parameter that resolves to this AMI,
//! UNDER THE `aws/service/` namespace" (`Image$PublicSsmParameterName`,
//! `smithy_query(query="doc", shape="Image", member="PublicSsmParameterName")`), so the
//! `aws/service/` prefix with NO leading separator — and where Amazon publishes one AMI under
//! more than one public name, the name it reports is the family's version-independent one,
//! the name that goes on resolving to the family's current build whichever kernel that build
//! is on. Every name an AMI is published under still resolves to it, and the
//! `public-ssm-parameter-name` filter selects it by any of them ("the name of a public
//! Systems Manager parameter ASSOCIATED WITH the AMI",
//! `smithy_query(query="doc", shape="DescribeImagesRequest", member="Filters")`).
//!
//! The rows span what the rule generalises over rather than the one family an issue cites:
//! the first test reads EVERY published image of the catalog that reports a name — the Amazon
//! Linux and Windows alias hierarchies, the metadata hierarchies and the sample AMIs
//! published beside them — and the second takes the published pairs themselves out of the
//! crate, so every family Amazon publishes a second name for is exercised.

use std::collections::BTreeMap;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, PUBLIC_SSM_PARAMETER_ALIASES,
    public_ssm_parameter_name_of,
};

use super::ec2_query::{call, filters, indexed};
use super::wire::{child, child_text, document};

/// The Region every call of this suite is signed for; the image catalog is per account.
const REGION: &str = "us-west-2";

/// The namespace every public parameter name a published image reports lies in, as the member
/// spells it: written out here rather than taken from the crate, the LITERAL being the
/// requirement.
const PUBLIC_NAMESPACE: &str = "aws/service/";

/// Every image a `DescribeImages` body reports, as `(imageId, publicSsmParameterName)`.
fn reported(case: &str, body: &str) -> Vec<(String, Option<String>)> {
    let parsed = document(case, body);
    parsed
        .descendants()
        .filter(|node| node.is_element() && child(*node, "imageId").is_some())
        .map(|node| {
            (
                child_text(node, "imageId").unwrap_or_default(),
                child_text(node, "publicSsmParameterName"),
            )
        })
        .collect()
}

/// One `DescribeImages` call that must be served, as the images it reported.
async fn described(
    case: &str,
    router: &MultiServiceRouter,
    params: &[(String, String)],
) -> Vec<(String, Option<String>)> {
    let (status, body) = call(router, REGION, "DescribeImages", params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeImages, got {status} with body {body}"
    );
    reported(case, &body)
}

/// Every public parameter name this account resolves, and the id of the AMI it names — read
/// out of the store the handlers read, so the names below are the service's own catalog
/// rather than a copy of it.
fn catalog(engine: &engine::InMemoryEngine) -> BTreeMap<String, String> {
    engine
        .state::<Ec2State>()
        .lock()
        .public_ssm_parameter_image_ids(engine::emulator_account_id())
}

/// RULE: every published image that reports a public parameter reports it as the name lies in
/// the `aws/service/` namespace — that prefix, and no leading separator — and that name is one
/// the published catalog resolves back to this very image.
#[tokio::test]
async fn a_published_image_reports_its_parameter_under_the_public_namespace() {
    let (router, engine) = super::ec2_query::emulator();
    let resolved = catalog(&engine);

    let catalog_images = described(
        "the published catalog",
        &router,
        &indexed("Owner", &["amazon"]),
    )
    .await;
    let named: Vec<(String, String)> = catalog_images
        .into_iter()
        .filter_map(|(image_id, parameter)| parameter.map(|parameter| (image_id, parameter)))
        .collect();
    assert!(
        named.len() > 1,
        "the catalog must publish more than one image under a public parameter, got {named:?}"
    );

    for (image_id, parameter) in &named {
        let case = format!("{image_id} published as {parameter}");
        assert!(
            parameter.starts_with(PUBLIC_NAMESPACE),
            "case {case:?}: expected a name under {PUBLIC_NAMESPACE}, got {parameter:?}"
        );
        assert!(
            !parameter.starts_with('/'),
            "case {case:?}: expected no leading separator, got {parameter:?}"
        );
        // The name read back as the parameter it names: the catalog resolves it, and to this
        // image — so the member is a name a client can take to Parameter Store.
        let name = public_ssm_parameter_name_of(parameter);
        assert_eq!(
            resolved.get(&name).map(String::as_str),
            Some(image_id.as_str()),
            "case {case:?}: expected {name} to resolve to this image, got {:?}",
            resolved.get(&name)
        );
    }
}

/// RULE: an AMI Amazon publishes under two public names reports the version-independent one,
/// while BOTH names resolve to it and the `public-ssm-parameter-name` filter selects it by
/// either.
///
/// The rows are the published pairs themselves (`ec2::state::PUBLIC_SSM_PARAMETER_ALIASES`),
/// so every family Amazon publishes a second name for is exercised.
#[tokio::test]
async fn an_ami_published_under_two_names_reports_the_version_independent_one() {
    let (router, engine) = super::ec2_query::emulator();
    let resolved = catalog(&engine);

    assert!(
        !PUBLIC_SSM_PARAMETER_ALIASES.is_empty(),
        "the published catalog must name at least one pair to span"
    );
    for (version_independent, published_as) in PUBLIC_SSM_PARAMETER_ALIASES {
        let case = format!("{published_as} published beside {version_independent}");
        let image_id = resolved.get(*version_independent).unwrap_or_else(|| {
            panic!("case {case:?}: the catalog must resolve {version_independent}")
        });
        assert_eq!(
            resolved.get(*published_as).map(String::as_str),
            Some(image_id.as_str()),
            "case {case:?}: both names of a pair name one AMI, got {:?}",
            resolved.get(*published_as)
        );

        // The member: the version-independent name of the pair, under the public namespace.
        let described_by_id = described(&case, &router, &indexed("ImageId", &[image_id])).await;
        let (_, parameter) = described_by_id.first().cloned().unwrap_or_else(|| {
            panic!("case {case:?}: DescribeImages must report {image_id}")
        });
        let wanted = version_independent.trim_start_matches('/').to_string();
        assert_eq!(
            parameter.as_deref(),
            Some(wanted.as_str()),
            "case {case:?}: expected the version-independent name {wanted:?}, got {parameter:?}"
        );

        // The filter: either name of the pair selects the image, since both are associated
        // with it.
        for name in [version_independent, published_as] {
            let value = name.trim_start_matches('/').to_string();
            let row = format!("{case}: the filter value {value:?}");
            let selected = described(
                &row,
                &router,
                &filters(&[("public-ssm-parameter-name", &[value.as_str()])]),
            )
            .await;
            assert!(
                selected
                    .iter()
                    .any(|(reported_id, _)| reported_id == image_id),
                "case {row:?}: expected the filter to select {image_id}, got {selected:?}"
            );
        }
    }
}
