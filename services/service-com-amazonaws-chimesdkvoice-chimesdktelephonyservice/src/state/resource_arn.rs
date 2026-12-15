// SPDX-License-Identifier: CC0-1.0

//! The ARN every resource this service mints carries: the ONE place the Region field of an
//! ARN is decided, for both resource types.
//!
//! An ARN's Region field names the Region the resource it addresses lives in, so a resource
//! that is NOT pinned to one Region leaves that field empty. The two resource types this
//! service mints fall on either side of that rule:
//!
//! * a Voice Connector IS created in one Region — `CreateVoiceConnectorRequest$AwsRegion`
//!   names it and `VoiceConnector$AwsRegion` reports it back
//!   (`smithy_query(query="shape", shape="VoiceConnector")`) — so its ARN carries that
//!   Region;
//! * a Voice Connector GROUP has no Region member at all and spans Regions — "You can
//!   include Voice Connectors from different AWS Regions in a group"
//!   (`smithy_query(query="shape", shape="VoiceConnectorGroup")`) — so its ARN names NO
//!   Region: the field between the namespace and the account id is EMPTY.
//!
//! Both forms are derived HERE, from the minted id (and, for a connector, the Region it was
//! created in) through the shared ARN builder (`::engine::emulator_arn`), and the result is
//! stored on the record ([`super::VoiceConnectorRecord`], [`super::VoiceConnectorGroupRecord`]).
//! Every projection of a resource — a create's answer, a read, an update and each element of
//! a LISTING's page — re-serializes that one stored value, so no two operations can report
//! one resource's ARN differently.

/// The `arnNamespace` this service's ARNs carry (`OPERATIONS.md`, `## Wire protocol`).
pub const ARN_NAMESPACE: &str = "chime";

/// The Region field of an ARN whose resource is pinned to NO Region: empty, which is the
/// value the shared ARN builder writes an empty Region field from
/// (`::engine::emulator_arn`). Named here so the resources that span Regions read as what
/// they are rather than as a missing Region.
pub const REGIONLESS: &str = "";

/// The resource TYPE of a Voice Connector's ARN: `arn:aws:chime:<region>:<account>:vc/<id>`,
/// as [`voice_connector_arn_for`] derives it. It is the one resource type this service
/// mints AND tags, so it is the one an ARN has to carry for this store to say whether the
/// resource exists.
pub const VOICE_CONNECTOR_RESOURCE_TYPE: &str = "vc";

/// The resource TYPE of a Voice Connector GROUP's ARN:
/// `arn:aws:chime::<account>:vcg/<id>`, as [`voice_connector_group_arn_for`] derives it —
/// the group counterpart of [`VOICE_CONNECTOR_RESOURCE_TYPE`].
pub const VOICE_CONNECTOR_GROUP_RESOURCE_TYPE: &str = "vcg";

/// The ARN of the Voice Connector `voice_connector_id` created in `aws_region`: the Region
/// field carries that Region, because the resource it addresses is pinned to it.
#[must_use]
pub fn voice_connector_arn_for(aws_region: &str, voice_connector_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        aws_region,
        &format!("{VOICE_CONNECTOR_RESOURCE_TYPE}/{voice_connector_id}"),
    )
}

/// The ARN of the Voice Connector GROUP `voice_connector_group_id`: the Region field is
/// EMPTY, because the resource it addresses is pinned to no Region.
#[must_use]
pub fn voice_connector_group_arn_for(voice_connector_group_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        REGIONLESS,
        &format!("{VOICE_CONNECTOR_GROUP_RESOURCE_TYPE}/{voice_connector_group_id}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{
        timestamp, ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState, VoiceConnectorGroupRecord,
        VoiceConnectorRecord, VOICE_CONNECTOR_AWS_REGIONS,
    };

    /// The six fields an ARN is written in: `arn`, the partition, the service namespace, the
    /// Region, the account id and the resource.
    const ARN_FIELDS: usize = 6;

    /// The index of the Region field inside those six.
    const REGION_FIELD: usize = 3;

    /// Ids of every form the two resource types admit, so the derivation is pinned over a
    /// SET of ids rather than one: a minted connector id and a minted group id (the forms
    /// this store hands out), the UUID alternative `VoiceConnectorId`'s pattern allows
    /// (`smithy_query(query="shape", shape="NonEmptyString128,VoiceConnectorId")`), the
    /// 22-character alternative, and the single character `NonEmptyString` admits for a
    /// group id.
    fn ids() -> Vec<(String, String)> {
        vec![
            ("a minted connector id".to_string(), minted_connector_id()),
            ("a minted group id".to_string(), minted_group_id()),
            (
                "a UUID-form id".to_string(),
                "123a4567-b89c-12d3-e456-426614174000".to_string(),
            ),
            (
                "a 22-character id".to_string(),
                "abcdefghij0123456789kl".to_string(),
            ),
            ("a single-character id".to_string(), "x".to_string()),
        ]
    }

    /// The id this store mints for a connector, read out of the store itself rather than
    /// written out again here.
    fn minted_connector_id() -> String {
        ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState::default().mint_voice_connector_id()
    }

    /// The id this store mints for a group, read out of the store itself.
    fn minted_group_id() -> String {
        ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState::default()
            .mint_voice_connector_group_id()
    }

    /// Split `arn` into its fields, asserting it is written in the six an ARN has.
    fn fields_of<'a>(case: &str, arn: &'a str) -> Vec<&'a str> {
        let fields: Vec<&str> = arn.splitn(ARN_FIELDS, ':').collect();
        assert_eq!(
            fields.len(),
            ARN_FIELDS,
            "case {case:?}: expected {ARN_FIELDS} ARN fields, got {arn:?}"
        );
        fields
    }

    /// RULE: a Voice Connector GROUP is pinned to no Region, so its ARN's Region field is
    /// EMPTY — and every projection of the group, the listing's elements included, reports
    /// that one stored value.
    #[test]
    fn a_group_arn_leaves_the_region_field_empty() {
        let account = ::engine::emulator_account_id();
        let created = timestamp(::std::time::UNIX_EPOCH);
        for (case, id) in ids() {
            let derived = voice_connector_group_arn_for(&id);
            let want = format!("arn:aws:{ARN_NAMESPACE}::{account}:vcg/{id}");
            assert_eq!(
                derived, want,
                "case {case:?}: expected the Region-less group ARN {want:?}, got {derived:?}"
            );

            let fields = fields_of(&case, &derived);
            assert_eq!(
                fields[REGION_FIELD], REGIONLESS,
                "case {case:?}: expected an empty Region field in {derived:?}, got {:?}",
                fields[REGION_FIELD]
            );

            // The record stores that value and its wire projection re-serializes it, which
            // is what a create, a read, an update and a listing element all report.
            let record = VoiceConnectorGroupRecord::new(
                id.clone(),
                "a group".to_string(),
                None,
                Vec::new(),
                created,
            );
            assert_eq!(
                record.voice_connector_group_arn, derived,
                "case {case:?}: expected the stored ARN to be the derived one, got {:?}",
                record.voice_connector_group_arn
            );
            assert_eq!(
                record.to_shape().voice_connector_group_arn.as_deref(),
                Some(derived.as_str()),
                "case {case:?}: expected the projection to report {derived:?}, got {:?}",
                record.to_shape().voice_connector_group_arn
            );
        }
    }

    /// RULE (the contrast): a Voice Connector IS pinned to one Region, so its ARN carries the
    /// Region it was created in — the field a group's ARN leaves empty. Driven over EVERY
    /// Region the model admits, so no Region is a special case.
    #[test]
    fn a_connector_arn_carries_the_region_it_was_created_in() {
        let account = ::engine::emulator_account_id();
        let created = timestamp(::std::time::UNIX_EPOCH);
        for region in VOICE_CONNECTOR_AWS_REGIONS {
            for (id_case, id) in ids() {
                let case = format!("{id_case} created in {region}");
                let derived = voice_connector_arn_for(region, &id);
                let want = format!("arn:aws:{ARN_NAMESPACE}:{region}:{account}:vc/{id}");
                assert_eq!(
                    derived, want,
                    "case {case:?}: expected the Region-bearing connector ARN {want:?}, got \
                     {derived:?}"
                );

                let fields = fields_of(&case, &derived);
                assert_eq!(
                    fields[REGION_FIELD], *region,
                    "case {case:?}: expected the Region field to name {region:?} in {derived:?}, \
                     got {:?}",
                    fields[REGION_FIELD]
                );

                let record = VoiceConnectorRecord::new(
                    id.clone(),
                    "a connector".to_string(),
                    (*region).to_string(),
                    true,
                    None,
                    "localhost".to_string(),
                    created,
                );
                assert_eq!(
                    record.voice_connector_arn, derived,
                    "case {case:?}: expected the stored ARN to be the derived one, got {:?}",
                    record.voice_connector_arn
                );
                assert_eq!(
                    record.to_shape().voice_connector_arn.as_deref(),
                    Some(derived.as_str()),
                    "case {case:?}: expected the projection to report {derived:?}, got {:?}",
                    record.to_shape().voice_connector_arn
                );
            }
        }
    }
}
