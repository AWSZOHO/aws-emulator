// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for the application an `AWS::EMRServerless::Application` declares and what
//! `Fn::GetAtt` reads off it — one concern of [`super`], carried here so that file stays inside
//! the line bound this project holds a file to.
//!
//! "Ref returns the application ID", and `Fn::GetAtt` reads that same `ApplicationId` and the
//! `Arn` built around it. Amazon EMR Serverless MINTS that id — `CreateApplication` takes the
//! application's name, release label and engine type and no identifier at all, and answers the
//! `applicationId` it assigned (`@pattern ^[0-9a-z]+$`) — so the values here are STAND-INS of that
//! same form, which the deployment re-points at what the create really answered
//! ([`crate::state::provisioner::emr_serverless_applications`]).

use super::*;

/// What `Ref` returns for one such application, and what `Fn::GetAtt` reads off it.
///
/// `attributes` is the map the caller is building for the resource, so this row adds to the one
/// map every row of the table adds to.
pub(super) fn application_return_values(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let application_id = derived_digits(
        emr_serverless_applications::EMRSERVERLESS_APPLICATION_ID_SALT,
        name,
        emr_serverless_applications::EMRSERVERLESS_APPLICATION_ID_CHARACTERS,
        Alphabet::Lower,
    );
    let arn = ::emulator_server::emulator_arn(
        emr_serverless_applications::EMRSERVERLESS_SIGNING_NAME,
        region,
        &format!(
            "{}/{application_id}",
            emr_serverless_applications::EMRSERVERLESS_APPLICATION_ARN_PATH
        ),
    );
    attributes.insert(
        emr_serverless_applications::EMRSERVERLESS_APPLICATION_ID_ATTRIBUTE.to_string(),
        application_id.clone(),
    );
    attributes.insert(
        emr_serverless_applications::EMRSERVERLESS_APPLICATION_ARN_ATTRIBUTE.to_string(),
        arn,
    );
    (application_id, attributes)
}
