// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the five AWS HealthOmics storage and workflow types and what
//! `Fn::GetAtt` reads off it — one concern of [`super`], carried here so that family's rows live
//! together and that file stays inside the line bound this project holds a file to.
//!
//! Every identifier of this family is that service's to MINT: none of `CreateReferenceStore`,
//! `CreateSequenceStore`, `CreateRunCache`, `CreateWorkflow` or `CreateWorkflowVersion` takes an
//! identifier for the resource, and each answers the one it assigned — a store's `id` (`^[0-9]+$`,
//! `@length 10..36`), a workflow's `id` (`^[0-9]+$`), and the ARN it built for a run cache and for
//! a version. So the values here are STAND-INS of the forms that service's own model fixes, which
//! the deployment re-points at what the create really answered
//! ([`crate::state::provisioner::omics_resources`]).
//!
//! The values no form can be computed for — the instant that service recorded the resource at,
//! the status it brought it up in, the kind of workflow it made, and the S3 access point a
//! sequence store's objects are reached through — are its own, so each stands in
//! ([`service_assigned_document`]) until that service reports it.

use super::*;

use crate::state::provisioner::omics_resources as omics;

/// AWS HealthOmics' ARN namespace, which is the namespace every ARN of this family carries (that
/// model's own `awsService.arnNamespace`).
const OMICS_ARN_NAMESPACE: &str = "omics";

/// The resource paths those ARNs carry before the identifier that service minted, and the segment
/// a workflow VERSION is named under inside its workflow's path.
const RUN_CACHE_PATH: &str = "runCache";
const WORKFLOW_PATH: &str = "workflow";
const VERSION_SEGMENT: &str = "version";

/// What a stand-in identifier of this family is built of: the salt it is derived under, how many
/// characters it carries and the alphabet those characters are drawn from.
///
/// A `SequenceStoreId` and a `ReferenceStoreId` are `^[0-9]+$` with `@length 10..36`, so a stand-in
/// store id carries ten decimal digits; a `WorkflowId` and a `RunCacheId` are `^[0-9]+$` with
/// `@length 1..18`, so theirs carry seven — the same width the run group beside them uses. Both are
/// DECIMAL rather than the hexadecimal most service-assigned identifiers are written over
/// ([`derived_over`](crate::state::template::naming_rules::derived_over) folds the digest into it).
const OMICS_STORE_ID_SALT: &str = "omics/store";
const OMICS_STORE_ID_DIGITS: usize = 10;
const OMICS_WORKFLOW_ID_SALT: &str = "omics/workflow";
const OMICS_RUN_CACHE_ID_SALT: &str = "omics/run-cache";
const OMICS_SHORT_ID_DIGITS: usize = 7;
const OMICS_DECIMAL_ALPHABET: &[u8] = b"0123456789";

/// The attribute names shared across this family's rows, spelled once.
const ARN_ATTRIBUTE: &str = "Arn";
const ID_ATTRIBUTE: &str = "Id";
const CREATION_TIME_ATTRIBUTE: &str = "CreationTime";
const STATUS_ATTRIBUTE: &str = "Status";
const TYPE_ATTRIBUTE: &str = "Type";
const UUID_ATTRIBUTE: &str = "Uuid";

/// What `Ref` returns for a resource of one of these types, and what `Fn::GetAtt` reads off it.
///
/// `attributes` is the map the caller is building for the resource, so a row here adds to the one
/// map every row of the table adds to.
pub(super) fn row(
    resource_type: &str,
    properties: &Value,
    region: &str,
    name: &str,
    scope: &Scope<'_>,
    budget: &mut Budget,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    match resource_type {
        // Both STORES publish the ARN that service built and the instant it recorded the store
        // at beside the id it minted, which is what their `Ref` returns. A SEQUENCE STORE
        // publishes the address of the S3 access point its read set objects are reached at too —
        // the `s3Access` of its own report, which only that service produces.
        omics::OMICS_REFERENCE_STORE | omics::OMICS_SEQUENCE_STORE => {
            let sequence = resource_type == omics::OMICS_SEQUENCE_STORE;
            let id = derived_over(
                OMICS_STORE_ID_SALT,
                name,
                OMICS_STORE_ID_DIGITS,
                OMICS_DECIMAL_ALPHABET,
            );
            let path = match sequence {
                true => format!("sequenceStore/{id}"),
                false => format!("referenceStore/{id}"),
            };
            attributes.insert(
                ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(OMICS_ARN_NAMESPACE, region, &path),
            );
            attributes.insert(
                CREATION_TIME_ATTRIBUTE.to_string(),
                service_assigned_document(name, CREATION_TIME_ATTRIBUTE),
            );
            if sequence {
                attributes.insert("SequenceStoreId".to_string(), id.clone());
                for attribute in ["S3AccessPointArn", "S3Uri"] {
                    attributes.insert(
                        attribute.to_string(),
                        service_assigned_document(name, attribute),
                    );
                }
            } else {
                attributes.insert("ReferenceStoreId".to_string(), id.clone());
            }
            (id, attributes)
        }
        // A RUN CACHE is identified by the ARN that service built around the id it minted, which
        // is what its `Ref` returns, and publishes that id and the status it brought the cache up
        // in beside it.
        omics::OMICS_RUN_CACHE => {
            let id = derived_over(
                OMICS_RUN_CACHE_ID_SALT,
                name,
                OMICS_SHORT_ID_DIGITS,
                OMICS_DECIMAL_ALPHABET,
            );
            let arn = ::emulator_server::emulator_arn(
                OMICS_ARN_NAMESPACE,
                region,
                &format!("{RUN_CACHE_PATH}/{id}"),
            );
            attributes.insert(ARN_ATTRIBUTE.to_string(), arn.clone());
            attributes.insert(ID_ATTRIBUTE.to_string(), id);
            for attribute in [CREATION_TIME_ATTRIBUTE, STATUS_ATTRIBUTE] {
                attributes.insert(
                    attribute.to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (arn, attributes)
        }
        // A WORKFLOW is identified by the `id` that service minted, which is what its `Ref`
        // returns, and publishes the ARN built around that id, the instant it recorded the
        // workflow at, the status it brought it up in and the kind of workflow it made.
        omics::OMICS_WORKFLOW => {
            let id = derived_over(
                OMICS_WORKFLOW_ID_SALT,
                name,
                OMICS_SHORT_ID_DIGITS,
                OMICS_DECIMAL_ALPHABET,
            );
            attributes.insert(
                ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(
                    OMICS_ARN_NAMESPACE,
                    region,
                    &format!("{WORKFLOW_PATH}/{id}"),
                ),
            );
            attributes.insert(ID_ATTRIBUTE.to_string(), id.clone());
            for attribute in [CREATION_TIME_ATTRIBUTE, STATUS_ATTRIBUTE, TYPE_ATTRIBUTE] {
                attributes.insert(
                    attribute.to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (id, attributes)
        }
        // A WORKFLOW VERSION is identified by the ARN that service built, which names the
        // workflow the version belongs to and the version's own name — both of which its own
        // declaration states, the workflow as a reference this has already resolved — so the
        // stand-in ARN is built from the pair rather than from a minted id. It publishes the
        // status that service brought the version up in, the kind of workflow it is and the uuid
        // that service stamped it with.
        omics::OMICS_WORKFLOW_VERSION => {
            let workflow_id = declared_or(properties, "WorkflowId", name, scope, budget);
            let version_name = declared_or(properties, "VersionName", name, scope, budget);
            let arn = ::emulator_server::emulator_arn(
                OMICS_ARN_NAMESPACE,
                region,
                &format!("{WORKFLOW_PATH}/{workflow_id}/{VERSION_SEGMENT}/{version_name}"),
            );
            attributes.insert(ARN_ATTRIBUTE.to_string(), arn.clone());
            attributes.insert(
                UUID_ATTRIBUTE.to_string(),
                generated_uuid(resource_type, name),
            );
            for attribute in [CREATION_TIME_ATTRIBUTE, STATUS_ATTRIBUTE, TYPE_ATTRIBUTE] {
                attributes.insert(
                    attribute.to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (arn, attributes)
        }
        // A type this family holds no row for is named by its own declaration, which is what every
        // type with no entry in the table gets — so a type added under this namespace later cannot
        // quietly inherit a store's identity.
        _ => (name.to_string(), attributes),
    }
}
