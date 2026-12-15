Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-voice-voice-connector-group-member-lifecycle
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-voice-voice-connector-group-member-lifecycle chime-sdk-voice-voice-connector-tag-listing
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice|ListVoiceConnectorGroups|2xx->2xx|$.VoiceConnectorGroups[Name="sim2real-probe-cvcgrp-1f81981a"].VoiceConnectorGroupArn
Issue-Key: chime-sdk-voice|ListTagsForResource|4xx->2xx|$
Issue-Related: 20261209T160008Z-chime-sdk-voice-tagging-routes-accept-an-arn.md
Issue-Finder-Service: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Trace-Services: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Commit: 1b34c2c7e79c353d431989a94fd55892badf8808

# chime-sdk-voice read routes diverge: Region-bearing vcg ARN on list, and untaggable ARN served instead of refused

> _Note: this issue was identified against the code base at commit `1b34c2c7e79c353d431989a94fd55892badf8808`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListVoiceConnectorGroups

## Description
Two root causes on chime-sdk-voice GET read routes, both unowned by any open issue's replay key. They are numbered; BOTH must be closed before this issue is submitted.

=== Cause 1 of 2: ListVoiceConnectorGroups projects a Voice Connector group ARN with a populated Region field ===
Fixture chime-sdk-voice-voice-connector-group-member-lifecycle, step task#5.
AWS: Smithy (com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService): ListVoiceConnectorGroups is GET /voice-connector-groups, modelled success 200, output VoiceConnectorGroups: VoiceConnectorGroupList + NextToken: String; input MaxResults: ResultMax @range(1..100) @httpQuery("max-results"). VoiceConnectorGroup$VoiceConnectorGroupArn is only a NonEmptyString, so the ARN's internal form is not constrained by the model and the rule is recorded behavior only: every projection of a group reports an ARN whose REGION field is EMPTY, i.e. arn:<partition>:chime::<account-id>:vcg/<group-id>. Fixed text is the "arn:<partition>:chime::" prefix and the ":vcg/" resource-type segment; the account id and the group id are values taken from the caller's account and the emulator's state (a group is not pinned to one Region, unlike a per-connector vc/<id> ARN, which does carry its Region).
Emulator: answers 200 but the listed entry's VoiceConnectorGroupArn carries the service's default Region in that field - arn:aws:chime:<region>:<account-id>:vcg/<group-id> where AWS has an empty Region field. The listed entry is built from the same stored group record as the single-resource reads, so the ARN is minted wrongly once at record-construction time and surfaces on this list route too.
Why: a client that parses or matches a group ARN - IAM resource matching, a tagging call keyed on the listed ARN, or an equality check against an ARN the client assembles itself from account id plus group id - fails against the emulator, and the ARN wrongly asserts the group lives in a single Region. Because this is the discovery route (enumerate groups, then act on each ARN), the breakage hits callers that never issue a Get.
Fix: the group record's ARN derivation in the service's state module (the constructor shared by every projection), so the vcg resource type is minted with an empty Region field while vc keeps its Region. Nothing in the ListVoiceConnectorGroups handler's pagination or filtering needs to change.
Related but NOT covering it: the open issues "chime-sdk-voice Voice Connector group writes mint a Region-bearing ARN and mishandle CallDistributionType" (20261209T160008Z-...-voice-connector-group-writes-mint.md), "chime-sdk-voice ListVoiceConnectorGroups reports a Region-bearing Voice Connector group ARN" (20261211T131126Z-...) and "...projects a Region-bearing..." (20261211T160107Z-...) describe the same ARN fault, but the replay reports this cluster as owned by none of them, so no existing fix gate re-runs this step.
Traces: chime-sdk-voice-voice-connector-group-member-lifecycle#task#5.

=== Cause 2 of 2: ListTagsForResource serves a tag listing for an ARN that names no taggable resource ===
Fixture chime-sdk-voice-voice-connector-tag-listing, step task#10.
AWS: Smithy: ListTagsForResource is GET /tags, modelled success 200, input @required ResourceARN bound @httpQuery("arn"), target Arn @length(1..1024) pattern ^arn[\/\:\-\_\.a-zA-Z0-9]+$ (sensitive); modelled errors include BadRequestException @httpError 400 (Code + Message) and NotFoundException @httpError 404. The pattern admits any ARN-shaped string, so the rule is recorded behavior only: an ARN that satisfies the pattern but addresses no resource of a type this service can tag is a malformed-request refusal, not a lookup miss - HTTP 400 with Code "BadRequest" and Message "Invalid resource" (the whole sentence is fixed text; it carries no value from the request or state), plus the RequestId member and the x-amzn-errortype header every 400 of this service carries. Nothing is listed.
Emulator: answers HTTP 200 with an empty body for that ARN (this replay: status 400 expected, 200 served; $ empty_body, x-amzn-errortype header absent). The taggable-ARN decision the handler consults treats the ARN as addressable, so the handler falls through to the tag lookup and reports success; the only refusal that code path can raise for an unknown ARN is a 404 NotFoundException, never the modelled 400.
Why: a client that passes an ARN of the wrong resource type (a typo, another service's ARN, a group ARN where a connector ARN is required) is told the resource has no tags instead of being told the request is invalid, so tag-reconciliation logic cannot distinguish "genuinely untagged" from "untaggable target" and silently treats the latter as the former.
Fix: validate the ResourceARN's resource type in the ListTagsForResource handler's validation step (via the shared taggable-ARN rule the state module delegates to) and refuse an ARN addressing no taggable resource type of this service with the modelled BadRequestException - Code "BadRequest", Message "Invalid resource" - keeping the existing 404 for an ARN of the RIGHT type whose resource is gone.
Related but NOT covering it: the open issue "chime-sdk-voice tagging routes accept an ARN AWS refuses as Invalid resource" (20261209T160008Z-chime-sdk-voice-tagging-routes-accept-an-arn.md) describes this same route, but the replay reports this cluster as owned by NO open issue (that issue's replay keys no longer match the step's current answer, which is now a bare 200 with no Tags member), so its fix gate does not exercise this step.
Traces: chime-sdk-voice-voice-connector-tag-listing#task#10.

## Evidence
Cause 1 - chime-sdk-voice-voice-connector-group-member-lifecycle#task#5 [mismatch, expected 200 / actual 200, affected_count 1]
  operation: ListVoiceConnectorGroups (GET /voice-connector-groups)
  detail: $.VoiceConnectorGroups[Name="sim2real-probe-cvcgrp-<suffix>"].VoiceConnectorGroupArn: value_mismatch
    expected 'arn:aws:chime::000000000000:vcg/1618cab408c3ae9a54afa'
    got      'arn:aws:chime:us-east-1:000000000000:vcg/1618cab408c3ae9a54afa'
  The account id, the Region token, the group name suffix and the group id above are this run's values; the requirement is the EMPTY Region field between 'chime:' and ':<account-id>', with account id and group id taken from the request context and the emulator's state. Status, headers and every other member of the listed group matched.

Cause 2 - chime-sdk-voice-voice-connector-tag-listing#task#10 [mismatch, expected 400 / actual 200, affected_count 1]
  operation: ListTagsForResource (GET /tags?arn=<ARN naming no taggable resource>)
  detail: status: expected 400, got 200
          $: empty_body (expected {'Code': 'BadRequest', 'Message': 'Invalid resource', 'RequestId': '<shaped-not-asserted>'}, got {})
          $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)
  Expected (AWS): HTTP 400, body Code "BadRequest" / Message "Invalid resource" (both fixed text) / RequestId (a per-run value, not asserted), with an x-amzn-errortype header.
  Actual (emulator): HTTP 200, empty body, no error headers.

Components (may have drifted): services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs (group record ARN derivation; taggable() delegating to service_common::chime_tags::addresses_taggable_resource) and src/ops/list_tags_for_resource.rs (the ARN-form refusal that is missing).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: fixture chime-sdk-voice-voice-connector-group-member-lifecycle - CreateVoiceConnector, CreateVoiceConnectorGroup, then GET /voice-connector-groups (step task#5). In the 200 answer find the entry whose Name is the group just created and read VoiceConnectorGroupArn. AWS: arn:aws:chime::<account-id>:vcg/<group-id> (empty Region field). Emulator: arn:aws:chime:<region>:<account-id>:vcg/<group-id>.
3. Cause 2: fixture chime-sdk-voice-voice-connector-tag-listing - GET /tags?arn=<ARN that satisfies the modelled Arn pattern but addresses no taggable resource of this service> (step task#10). AWS: HTTP 400 with Code "BadRequest" and Message "Invalid resource" plus an x-amzn-errortype header. Emulator: HTTP 200 with an empty body.
4. Both steps must pass on re-replay before the issue is closed.
