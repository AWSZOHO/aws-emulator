// SPDX-License-Identifier: CC0-1.0

//! The PROVISIONED PRODUCT a project launches: the Service Catalog product a
//! `CreateProject` names, provisioned through that service's own API, and the status it
//! reports back.
//!
//! `CreateProject$ServiceCatalogProvisioningDetails` is "the product ID and provisioning
//! artifact ID to provision a service catalog", and `DescribeProject` reports
//! `ServiceCatalogProvisionedProductDetails` — "details of a provisioned service catalog
//! product" — so a project created from a product HAS a provisioned product, and that
//! provisioned product is Service Catalog's resource rather than this service's: it is
//! created with `servicecatalog:ProvisionProduct`, addressed by the id that service mints,
//! read back with `DescribeProvisionedProduct` and torn down with
//! `TerminateProvisionedProduct`.
//!
//! So the launch happens THERE, through that service's own API over the in-process callback
//! ([`super::project_template`] reaches CloudFormation the same way), and the id and the
//! status a reader reports are the ones Service Catalog answers from its own read. A value
//! composed here would address nothing — and a project whose product Service Catalog would
//! not provision did not get the infrastructure it was created for, so its creation failed
//! ([`ProvisioningProgress`]).
//!
//! The one thing this service resolves for itself is the member AWS documents it defaults:
//! "the provisioning artifact ID will default to the latest provisioning artifact ID of the
//! product, if you don't provide the provisioning artifact ID"
//! ([`latest_provisioning_artifact`]), which is read out of the product's own versions.

use super::*;

/// The `ProvisionedProductName` the project `project_name` launches its product under: the
/// project's name and the id SageMaker minted for it.
///
/// A provisioned product is addressed by a name unique in the account
/// (`ProvisionProduct$ProvisionedProductName`, which Service Catalog refuses a duplicate
/// of), and the project's own id is what makes this instance of this project distinct from
/// any earlier project of the same name. `ProjectEntityName` is `length 1..32` over
/// alphanumerics and hyphens and `ProjectId` is `length 1..20`, so the composed name stays
/// inside `ProvisionedProductName`'s `^[a-zA-Z0-9][a-zA-Z0-9._-]*$` and well inside its 128
/// characters.
pub fn project_provisioned_product_name(project_name: &str, project_id: &str) -> String {
    format!("{project_name}-{project_id}")
}

/// `ProvisionedProductStatus`'s members this service reads a launch's outcome from, as
/// Service Catalog's own model documents them (and as
/// `ServiceCatalogProvisionedProductDetails$ProvisionedProductStatusMessage` repeats):
/// `AVAILABLE` is the "stable state" of a launch whose "most recent operation succeeded and
/// completed".
const PRODUCT_AVAILABLE: &str = "AVAILABLE";
/// `TAINTED` — "the stack has completed the requested operation but is not exactly what was
/// requested", so the project did not get what it asked for.
const PRODUCT_TAINTED: &str = "TAINTED";
/// `ERROR` — "an unexpected error occurred. The provisioned product exists but the stack is
/// not running".
const PRODUCT_ERROR: &str = "ERROR";

/// One provisioned product of a project, as this record keeps the handle to it: the id
/// Service Catalog minted, which is what every later read of that product uses.
#[derive(Debug, Clone)]
pub struct ProvisionedProduct {
    pub id: String,
}

/// What Service Catalog answered about a project's provisioned product.
#[derive(Debug, Clone)]
pub struct ProductReport {
    /// The `ProvisionedProductStatus` Service Catalog reports for it, which is what
    /// `ServiceCatalogProvisionedProductDetails$ProvisionedProductStatusMessage` carries:
    /// that member's doc enumerates exactly those statuses as "the current status of the
    /// product".
    pub status: String,
}

/// How far along a project's provisioned product is: `AVAILABLE` is a launch that
/// succeeded, `TAINTED` and `ERROR` are launches that did not leave what was asked for, and
/// every other status — including a product nothing answered about — is a launch still in
/// flight.
pub fn product_progress(report: Option<&ProductReport>) -> ProvisioningProgress {
    match report.map(|report| report.status.as_str()) {
        Some(PRODUCT_AVAILABLE) => ProvisioningProgress::Ready,
        Some(PRODUCT_TAINTED) | Some(PRODUCT_ERROR) => ProvisioningProgress::Failed,
        _ => ProvisioningProgress::InFlight,
    }
}

/// Launch the product the project `project_name` names, and answer the handle Service
/// Catalog minted for it — or why it did not.
///
/// `artifact_id` is the product version to launch: the one the request named, or the latest
/// this service resolved for a request that named none ([`latest_provisioning_artifact`]).
/// The provisioning parameters are relayed as the request carried them, because they are the
/// product template's own parameters rather than anything this service reads.
///
/// The project's id is the idempotency token of the launch: `ProvisionToken` "ensures
/// idempotency", and this launch is made once for this project, so a retry of the same
/// project's provisioning is that same launch rather than a second one.
///
/// Call it with NO state guard held — it awaits.
pub async fn provision_project_product(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    project_name: &str,
    project_id: &str,
    details: &crate::ops::types::ServiceCatalogProvisioningDetails,
    artifact_id: Option<&str>,
) -> Result<ProvisionedProduct, String> {
    let client = servicecatalog(ctx, region).ok_or_else(|| NO_SERVICE_CATALOG.to_string())?;
    let mut request = client
        .provision_product()
        .provisioned_product_name(project_provisioned_product_name(project_name, project_id))
        .provision_token(project_id)
        .product_id(&details.product_id)
        .set_provisioning_artifact_id(artifact_id.map(str::to_string))
        // "The path identifier of the product. This value is optional if the product has a
        // default path, and required if the product has more than one path": passed on when
        // the request named one, and left to Service Catalog otherwise.
        .set_path_id(details.path_id.clone());
    for parameter in details.provisioning_parameters.iter().flatten() {
        request = request.provisioning_parameters(
            ::aws_sdk_servicecatalog::types::ProvisioningParameter::builder()
                .set_key(parameter.key.clone())
                .set_value(parameter.value.clone())
                .build(),
        );
    }
    let provisioned = request.send().await.map_err(product_failure_text)?;
    provisioned
        .record_detail
        .and_then(|record| record.provisioned_product_id)
        .map(|id| ProvisionedProduct { id })
        .ok_or_else(|| {
            format!("Service Catalog provisioned no product for the project {project_name}.")
        })
}

/// The id of the LATEST provisioning artifact of the product `product_id`, i.e. the product
/// version `CreateProject` launches when the request names none — "the provisioning artifact
/// ID will default to the latest provisioning artifact ID of the product, if you don't
/// provide the provisioning artifact ID".
///
/// Read out of the product's own versions, so the default is the catalogue's answer rather
/// than a value guessed here: the latest is the one created last, and the last in the order
/// Service Catalog lists them for versions created in the same instant. `None` where Service
/// Catalog answered nothing, or holds no version for the product — there is no default to
/// resolve, and the launch then carries no artifact, which Service Catalog itself refuses.
///
/// Call it with NO state guard held — it awaits.
pub async fn latest_provisioning_artifact(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    product_id: &str,
) -> Option<String> {
    let client = servicecatalog(ctx, region)?;
    let listed = client
        .list_provisioning_artifacts()
        .product_id(product_id)
        .send()
        .await
        .ok()?;
    let mut versions = listed.provisioning_artifact_details.unwrap_or_default();
    versions.sort_by_key(|version| version.created_time);
    versions.pop().and_then(|version| version.id)
}

/// What Service Catalog answers about the provisioned product `product`, or `None` for a
/// project that has none and for one Service Catalog would not answer about — nothing is
/// known about such a product, which is not the same as a launch that failed.
///
/// A pure read of the service that OWNS the provisioned product: it is what makes the
/// `ServiceCatalogProvisionedProductDetails` a project reports, and the status it settles
/// into, that service's own. Call it with NO state guard held — it awaits.
pub async fn product_report(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    product: Option<&ProvisionedProduct>,
) -> Option<ProductReport> {
    let product = product?;
    let client = servicecatalog(ctx, region)?;
    let described = match client
        .describe_provisioned_product()
        .id(&product.id)
        .send()
        .await
    {
        Ok(described) => described,
        Err(error) => {
            // At `debug`: a provisioned product Service Catalog will not answer about is
            // reported as the absence of a detail rather than as a failure of the read.
            ::tracing::debug!(
                provisioned_product = product.id,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the provisioned product of this project could not be read"
            );
            return None;
        }
    };
    let detail = described.provisioned_product_detail?;
    Some(ProductReport {
        status: detail.status?.as_str().to_string(),
    })
}

/// Why no product was launched when this emulator has no Service Catalog to submit to:
/// carried for the log, like every other reason a provisioning did not happen.
const NO_SERVICE_CATALOG: &str =
    "no Service Catalog is mounted beside this service to provision the project's product";

/// One failed call about a provisioned product as a sentence for the log: the exception
/// Service Catalog answered, as the SDK layer that made the call renders one.
fn product_failure_text<E, R>(error: ::aws_sdk_servicecatalog::error::SdkError<E, R>) -> String
where
    ::aws_sdk_servicecatalog::error::SdkError<E, R>: std::error::Error,
{
    ::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string()
}

/// An AWS SDK client for Service Catalog over the in-process callback into this same
/// emulator, built the way this crate builds the client for every other service it asks
/// ([`super::project_template`], [`super::home_efs`]).
///
/// `region` is the request's own signing region, so a project's product is provisioned where
/// the project lives. The endpoint URL is only the address the callback's transport routes
/// on IN PROCESS: no socket is opened, no name is resolved and nothing leaves this process.
/// The credentials are the callback's, which sign this in-process hop and never appear in a
/// response; the Region is read as a Region LABEL first, so no caller-supplied text reaches
/// an endpoint authority.
fn servicecatalog(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Option<::aws_sdk_servicecatalog::Client> {
    let region = ::service_common::arn::region_label(region)?;
    let config = ::aws_sdk_servicecatalog::Config::builder()
        .behavior_version(::aws_sdk_servicecatalog::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_servicecatalog::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://servicecatalog.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_servicecatalog::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_servicecatalog::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_servicecatalog::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_servicecatalog::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    Some(::aws_sdk_servicecatalog::Client::from_conf(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a launch is ready only once Service Catalog reports the provisioned product
    /// `AVAILABLE`, failed for a status that did not leave what was asked for, and in flight
    /// for every transitive status and for a product nothing answered about.
    ///
    /// The statuses are `ProvisionedProductStatus`'s own members
    /// (`smithy_query(query="shape",shape="ProvisionedProductDetail",member="Status")`),
    /// including the transitive ones the issue did not cite.
    #[test]
    fn a_launch_is_ready_only_when_the_product_is_available() {
        let cases: [(&str, Option<&str>, ProvisioningProgress); 6] = [
            ("available", Some(PRODUCT_AVAILABLE), ProvisioningProgress::Ready),
            (
                "under change",
                Some("UNDER_CHANGE"),
                ProvisioningProgress::InFlight,
            ),
            (
                "planning",
                Some("PLAN_IN_PROGRESS"),
                ProvisioningProgress::InFlight,
            ),
            ("unknown", None, ProvisioningProgress::InFlight),
            ("tainted", Some(PRODUCT_TAINTED), ProvisioningProgress::Failed),
            ("in error", Some(PRODUCT_ERROR), ProvisioningProgress::Failed),
        ];
        for (case, status, expected) in cases {
            let report = status.map(|status| ProductReport {
                status: status.to_string(),
            });
            let answered = product_progress(report.as_ref());
            assert!(
                answered == expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// RULE: the provisioned product of one project is named by that project and its id, so
    /// it is stable per project, distinct between projects of the same name, and inside
    /// `ProvisionedProductName`'s modelled pattern
    /// (`^[a-zA-Z0-9][a-zA-Z0-9._-]*$`, `length 1..128`) for every name and id the two
    /// members admit.
    #[test]
    fn one_project_names_one_provisioned_product() {
        let cases = [
            ("short", "proj", "p-0123456789ab"),
            ("digit-led project", "9proj", "p-0123456789ab"),
            ("hyphens", "my-project-name", "p-abcdef012345"),
            (
                "at the ceiling",
                "a23456789012345678901234567890ab",
                "p-fedcba987654",
            ),
        ];
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for (case, project_name, project_id) in cases {
            let name = project_provisioned_product_name(project_name, project_id);
            assert!(
                name == project_provisioned_product_name(project_name, project_id),
                "case {case:?}: the name is not stable, got {name:?}"
            );
            assert!(
                name.contains(project_name) && name.contains(project_id),
                "case {case:?}: expected a name carrying {project_name:?} and {project_id:?}, \
                 got {name:?}"
            );
            assert!(
                !name.is_empty()
                    && name.len() <= 128
                    && name.starts_with(|c: char| c.is_ascii_alphanumeric())
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-'),
                "case {case:?}: expected a name the modelled pattern admits, got {name:?}"
            );
            assert!(
                seen.insert(name.clone()),
                "case {case:?}: expected a name no other project takes, got {name:?}"
            );
        }
    }
}
