// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the Clean Rooms / Clean Rooms ML ESTATE's resources and what
//! `Fn::GetAtt` reads off it: the collaboration an `AWS::CleanRooms::Collaboration` declares,
//! the membership an `AWS::CleanRooms::Membership` declares, and the training dataset,
//! configured model algorithm and algorithm association Clean Rooms ML's own types declare. One
//! concern of [`super`], carried here so that family's rows live together and the table they came
//! out of stays inside the line bound this project holds a file to — the rows of the four
//! COLLABORATION-CONTENT types are in the file beside this one
//! ([`super::cleanrooms_tables`]), each file mirroring the provisioner module whose types it
//! names.
//!
//! Source for each row: the AWS CloudFormation resource and property type reference's own
//! "Return values" section for the type, read against each owning service's model for the FORM of
//! each identifier and ARN. Every value here is a STAND-IN: each of those services MINTS the
//! identity its create answers, so what a reference is resolved against until the create has
//! answered is computed here and [`crate::state::provisioning`] then re-points it — and the
//! values built around it — at what the create really answered.

use super::*;

/// What `Ref` returns for a resource of one of these five types, and what `Fn::GetAtt` reads off
/// it.
///
/// `attributes` is the map the caller is building for the resource, so this adds to the one map
/// every row of the table adds to.
pub(super) fn cleanrooms_estate_return_values(
    resource_type: &str,
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    match resource_type {
        // Clean Rooms ML's own control plane: the training dataset an
        // `AWS::CleanRoomsML::TrainingDataset` declares. "Ref returns the training dataset ARN"
        // (the type's primary identifier); Fn::GetAtt reads `TrainingDatasetArn`. That service
        // MINTS the ARN — `CreateTrainingDataset` takes no identifier for the dataset and
        // answers the `trainingDatasetArn` it assigned, whose resource path carries an
        // identifier of its own (`TrainingDatasetArn`:
        // `^arn:aws[-a-z]*:cleanrooms-ml:[-a-z0-9]+:[0-9]{12}:training-dataset/[-a-zA-Z0-9_/.]+$`)
        // — so the value here is a STAND-IN of that form, which `super::provisioning` re-points
        // at the ARN the create really answered
        // ([`crate::state::provisioner::Provisioner::CleanRoomsMlTrainingDataset`]).
        CLEANROOMSML_TRAINING_DATASET => {
            let arn = ::emulator_server::emulator_arn(
                CLEANROOMSML_ARN_NAMESPACE,
                region,
                &format!(
                    "{CLEANROOMSML_TRAINING_DATASET_PATH}/{}",
                    generated_uuid(resource_type, name)
                ),
            );
            attributes.insert(
                CLEANROOMSML_TRAINING_DATASET_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            (arn, attributes)
        }
        // Clean Rooms' own control plane: the collaboration an `AWS::CleanRooms::Collaboration`
        // declares and the membership an `AWS::CleanRooms::Membership` declares. "Ref returns
        // the collaboration identifier" / "the membership identifier" (either type's primary
        // identifier); Fn::GetAtt reads that identifier and the ARN built around it, and a
        // membership's collaboration too. That service MINTS the `id` — neither create takes
        // one, and each answers the uuid it assigned (`UUID`:
        // `^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`) — so the values
        // here are STAND-INS of that form, which `super::provisioning` re-points at what the
        // create really answered
        // ([`crate::state::provisioner::Provisioner::CleanRoomsCollaboration`]).
        cleanrooms_estate::CLEANROOMS_COLLABORATION | cleanrooms_estate::CLEANROOMS_MEMBERSHIP => {
            let path = if resource_type == cleanrooms_estate::CLEANROOMS_COLLABORATION {
                cleanrooms_estate::CLEANROOMS_COLLABORATION_PATH
            } else {
                cleanrooms_estate::CLEANROOMS_MEMBERSHIP_PATH
            };
            let id = generated_uuid(resource_type, name);
            let identifier_attribute =
                if resource_type == cleanrooms_estate::CLEANROOMS_COLLABORATION {
                    cleanrooms_estate::COLLABORATION_IDENTIFIER_ATTRIBUTE
                } else {
                    cleanrooms_estate::MEMBERSHIP_IDENTIFIER_ATTRIBUTE
                };
            attributes.insert(
                cleanrooms_estate::ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(
                    cleanrooms_estate::CLEANROOMS_ARN_NAMESPACE,
                    region,
                    &format!("{path}/{id}"),
                ),
            );
            attributes.insert(identifier_attribute.to_string(), id.clone());
            // Every other published value of a membership is the COLLABORATION's, which only
            // Clean Rooms can resolve, so it stands in until the create has reported it.
            for attribute in published_attribute_names(resource_type)
                .iter()
                .filter(|attribute| {
                    **attribute != cleanrooms_estate::ARN_ATTRIBUTE
                        && **attribute != identifier_attribute
                })
            {
                attributes.insert(
                    (*attribute).to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (id, attributes)
        }
        // Clean Rooms ML's own control plane: the configured model algorithm an
        // `AWS::CleanRoomsML::ConfiguredModelAlgorithm` declares and the association an
        // `AWS::CleanRoomsML::ConfiguredModelAlgorithmAssociation` declares. `Ref` returns the
        // ARN that service minted (either type's primary identifier); Fn::GetAtt reads that
        // ARN, and an association's membership and collaboration beside it. Neither create
        // takes an identifier, and each answers the ARN it assigned, whose resource path
        // carries an identifier of its own (`ConfiguredModelAlgorithmArn`:
        // `^arn:aws[-a-z]*:cleanrooms-ml:[-a-z0-9]+:[0-9]{12}:configured-model-algorithm/[-a-zA-Z0-9_/.]+$`,
        // and an association's the same under `membership/<uuid>/`) — so the values here are
        // STAND-INS of that form, which `super::provisioning` re-points at what the create
        // really answered.
        cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM => {
            let arn = ::emulator_server::emulator_arn(
                CLEANROOMSML_ARN_NAMESPACE,
                region,
                &format!(
                    "{}/{}",
                    cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM_PATH,
                    generated_uuid(resource_type, name)
                ),
            );
            attributes.insert(
                cleanrooms_estate::CONFIGURED_MODEL_ALGORITHM_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            (arn, attributes)
        }
        cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM_ASSOCIATION => {
            let id = generated_uuid(resource_type, name);
            let arn = ::emulator_server::emulator_arn(
                CLEANROOMSML_ARN_NAMESPACE,
                region,
                &format!(
                    "{}/{id}/{}/{id}",
                    cleanrooms_estate::CLEANROOMS_MEMBERSHIP_PATH,
                    cleanrooms_estate::CLEANROOMSML_ASSOCIATION_PATH,
                ),
            );
            attributes.insert(
                cleanrooms_estate::CONFIGURED_MODEL_ALGORITHM_ASSOCIATION_ARN_ATTRIBUTE
                    .to_string(),
                arn.clone(),
            );
            // The membership it is made under and the collaboration Clean Rooms ML resolves
            // from that membership are that service's to report, so both stand in until the
            // create has reported them.
            for attribute in [
                cleanrooms_estate::COLLABORATION_IDENTIFIER_ATTRIBUTE,
                cleanrooms_estate::MEMBERSHIP_IDENTIFIER_ATTRIBUTE,
            ] {
                attributes.insert(
                    attribute.to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (arn, attributes)
        }
        // A type this family holds no row for is named by the declaration, which is what every
        // type with no entry in the table gets: a type added under either namespace later cannot
        // quietly inherit another's ARN path.
        _ => (name.to_string(), attributes),
    }
}
