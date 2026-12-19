Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Commit: 562468ab965be91896a6ef9a9c570e5b8ffe0838

# A MULTIVIEW channel carrying InputSwitchConfiguration/OutputHeaderConfiguration is refused with the CMAF-only discriminator, not the MULTIVIEW_* one the model declares

_Filed: 2026-12-12T09:36:01Z_
_Operation: CreateChannel | Class: error-response_

> _Note: this issue was identified against the code base at commit `562468ab965be91896a6ef9a9c570e5b8ffe0838`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CHANNEL_INPUT_TYPE_RULES` in `crate::state` is the one table every channel writer resolves an `InputType` restriction through (`CreateChannel` via `input_type_violation`, `UpdateChannel` via `channel_input_type_violation`). Its own doc says it carries "one row per `ValidationExceptionType` that names one" and that "`ValidationExceptionType` carries exactly one discriminator per row", with the rows "read off the model and off the refusal the service itself answers, not guessed".

But the model's `ValidationExceptionType` enum declares FOUR values about these two channel members, not two: `ONLY_CMAF_INPUT_TYPE_ALLOW_MQCS_INPUT_SWITCHING` and `ONLY_CMAF_INPUT_TYPE_ALLOW_MQCS_OUTPUT_CONFIGURATION` *and* `MULTIVIEW_INPUT_SWITCH_NOT_ALLOWED` and `MULTIVIEW_OUTPUT_HEADER_NOT_ALLOWED`. The table has a single row per member, carrying only the `ONLY_CMAF_*` value, so a request that names `InputSwitchConfiguration.MQCSInputSwitching` / `InputSwitchConfiguration.PreferredInput` / `OutputHeaderConfiguration.PublishMQCS` on a channel whose `InputType` is `MULTIVIEW` is answered with the CMAF-only discriminator, and the two `MULTIVIEW_*` values are produced by nothing in the crate at all.

This contradicts how the crate's own SIBLING table one level down treats exactly this shape of restriction: `ORIGIN_ENDPOINT_INPUT_TYPE_RULES` splits the same class — it uses `ONLY_CMAF_INPUT_TYPE_ALLOW_FORCE_ENDPOINT_ERROR_CONFIGURATION` for the member the model gives no multiview-specific value for, and `MULTIVIEW_STARTOVER_WINDOW_NOT_ALLOWED` / `MULTIVIEW_INPUT_TYPE_WITH_LL_HLS_MANIFEST` / `MULTIVIEW_INPUT_TYPE_WITH_ISM_CONTAINER` / `MULTIVIEW_INPUT_TYPE_WITH_SEGMENT_DURATION` / `MULTIVIEW_INPUT_TYPE_WITH_IFRAME_ONLY_STREAMS` / `MULTIVIEW_INPUT_TYPE_WITH_START_TAG` for the members where the model DOES name one. The channel table applies the opposite policy to the same situation, so a client branching on `ValidationExceptionType` cannot tell "this member is CMAF-only" from "this channel is MULTIVIEW" at the channel level, although it can at the endpoint level.

## Evidence

Model (`smithy_query(query="shape", shape="ValidationExceptionType")`) declares all four values:
  "ONLY_CMAF_INPUT_TYPE_ALLOW_MQCS_INPUT_SWITCHING", "ONLY_CMAF_INPUT_TYPE_ALLOW_MQCS_OUTPUT_CONFIGURATION", ... "MULTIVIEW_INPUT_SWITCH_NOT_ALLOWED", "MULTIVIEW_OUTPUT_HEADER_NOT_ALLOWED"

The table's own claim — services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/state.rs:3441-3456:
  "/// Every `InputType` restriction the model states on the PRESENCE of a channel member,
   /// one row per `ValidationExceptionType` that names one. ...
   /// The rows are read off the model and off the refusal the service itself answers, not
   /// guessed. ... `ValidationExceptionType` carries
   /// exactly one discriminator per row."

The rows that break it — state.rs:3468-3475 and state.rs:3484-3491:
  "    ChannelInputTypeRule {
           member: \"inputSwitchConfiguration.mqcsInputSwitching\",
           allowed: &[\"CMAF\"],
           exception_type: \"ONLY_CMAF_INPUT_TYPE_ALLOW_MQCS_INPUT_SWITCHING\","
  "    ChannelInputTypeRule {
           member: \"outputHeaderConfiguration.publishMqcs\",
           allowed: &[\"CMAF\"],
           exception_type: \"ONLY_CMAF_INPUT_TYPE_ALLOW_MQCS_OUTPUT_CONFIGURATION\","
and the selector that hands exactly that one value back for EVERY disallowed input type, MULTIVIEW included — state.rs:3527-3536:
  "    CHANNEL_INPUT_TYPE_RULES
           .iter()
           .find(|rule| (rule.present)(&submitted) && !rule.allowed.contains(&input_type))
           .map(|rule| { validation_failed(rule.member, &input_type_requirement(...), rule.exception_type) })"

The sibling table that DOES split the class — state.rs:3798-3804 (and the rows at 3777-3825):
  "    OriginEndpointInputTypeRule {
           member: \"startoverWindowSeconds\",
           allowed: INPUT_TYPES_EXCEPT_MULTIVIEW,
           exception_type: \"MULTIVIEW_STARTOVER_WINDOW_NOT_ALLOWED\","
with its doc at state.rs:3736-3746 stating the policy: "`ValidationExceptionType` names one value per remaining combination — `ONLY_CMAF_INPUT_TYPE_ALLOW_FORCE_ENDPOINT_ERROR_CONFIGURATION` for the failover settings, and `MULTIVIEW_INPUT_TYPE_WITH_ISM_CONTAINER`, ... `MULTIVIEW_STARTOVER_WINDOW_NOT_ALLOWED`, ... for the settings an endpoint of a channel that composites its tiles from other channels may not carry".

Proof that neither MULTIVIEW_* value is reachable: `grep -r 'MULTIVIEW_INPUT_SWITCH_NOT_ALLOWED|MULTIVIEW_OUTPUT_HEADER_NOT_ALLOWED'` over the crate matches only the generated enum value list at src/ops/types/shared_types.rs:592 (`VALIDATION_EXCEPTION_TYPE_VALUES`) and the raw model JSON — no rule, handler or helper names them.

Existing coverage that pins the current discriminators: tests/all/restricted_channel_members.rs, tests/all/channel_members_by_input_type.rs, src/state/tests.rs:607 (`Some("MULTIVIEW_CONFIGURATION_NOT_ALLOWED")`).

## Steps to Reproduce

1. CreateChannelGroup with ChannelGroupName=g.
2. CreateChannel with ChannelGroupName=g, ChannelName=src, InputType=CMAF (a legal multiview source).
3. CreateChannel with ChannelGroupName=g, ChannelName=mv, InputType=MULTIVIEW, MultiviewConfiguration={AvailableSources:["src"], AvailableLayouts:["LAYOUT_2EH"]} plus InputSwitchConfiguration={MQCSInputSwitching:true}.
4. Observe the 400 ValidationException body: ValidationExceptionType is "ONLY_CMAF_INPUT_TYPE_ALLOW_MQCS_INPUT_SWITCHING", although the channel is MULTIVIEW and the model declares MULTIVIEW_INPUT_SWITCH_NOT_ALLOWED for that combination.
5. Repeat with OutputHeaderConfiguration={PublishMQCS:true} instead: the discriminator is "ONLY_CMAF_INPUT_TYPE_ALLOW_MQCS_OUTPUT_CONFIGURATION" rather than MULTIVIEW_OUTPUT_HEADER_NOT_ALLOWED.
6. Contrast with the endpoint level: CreateOriginEndpoint under the MULTIVIEW channel with StartoverWindowSeconds=60 is refused as MULTIVIEW_STARTOVER_WINDOW_NOT_ALLOWED, i.e. the multiview-specific value is used there.
