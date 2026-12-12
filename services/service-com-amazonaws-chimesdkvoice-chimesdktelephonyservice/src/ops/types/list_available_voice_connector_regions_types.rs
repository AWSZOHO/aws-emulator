// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `list_available_voice_connector_regions` operation.
//!
//! Hand-authored: the scaffold op-stub generator declined
//! `ListAvailableVoiceConnectorRegions` because its input is `smithy.api#Unit`, a construct
//! it does not emit yet (it was recorded in `src/ops/SKIPPED_STUBS.md`). Everything here
//! follows the pattern of a rendered sibling `_types` module.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-chimesdkvoice-chimesdktelephonyservice.json");

/// The operation's input: `smithy.api#Unit`, i.e. no members at all. Declared with
/// `structure = "smithy.api#Unit"` for the reason
/// `get_phone_number_settings_types::GetPhoneNumberSettingsInput` documents.
#[smithy_macros::smithy(structure = "smithy.api#Unit")]
#[derive(Debug, Clone, Default)]
pub struct ListAvailableVoiceConnectorRegionsInput {}

/// The operation's output, `ListAvailableVoiceConnectorRegionsResponse`: the list of AWS
/// Regions, whose member targets the enum `VoiceConnectorAwsRegion` and so travels as a
/// string on the wire (`smithy_query(query="shape",
/// shape="ListAvailableVoiceConnectorRegionsResponse,VoiceConnectorAwsRegionList")`).
#[smithy_macros::smithy(
    shape = "com.amazonaws.chimesdkvoice#ListAvailableVoiceConnectorRegionsResponse"
)]
#[derive(Debug, Clone, Default)]
pub struct ListAvailableVoiceConnectorRegionsOutput {
    pub voice_connector_regions: Option<Vec<String>>,
}
