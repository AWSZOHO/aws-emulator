Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-voice-voice-connector-group-member-lifecycle
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-voice-voice-connector-group-member-lifecycle
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice|ListVoiceConnectorGroups|2xx->2xx|$.VoiceConnectorGroups[Name="sim2real-probe-cvcgrp-d543af49"].VoiceConnectorGroupArn
Issue-Finder-Service: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Trace-Services: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Commit: 387f4388b12712ce55b29010fc629a351a4086dd

# ListVoiceConnectorGroups lists a Region-bearing Voice Connector group ARN

> _Note: this issue was identified against the code base at commit `387f4388b12712ce55b29010fc629a351a4086dd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListVoiceConnectorGroups

## Description
One root cause, on the chime-sdk-voice Voice Connector group discovery route. The replay reports this cluster as owned by NO open issue, so no existing fix gate re-runs this step.

=== Cause 1 of 1: ListVoiceConnectorGroups projects a Voice Connector group ARN whose Region field is populated ===
Fixture chime-sdk-voice-voice-connector-group-member-lifecycle, step task#5.

AWS: Smithy (services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/smithy-model/com-amazonaws-chimesdkvoice-chimesdktelephonyservice.json): ListVoiceConnectorGroups is GET /voice-connector-groups, modelled success 200, output VoiceConnectorGroups: VoiceConnectorGroupList + NextToken: String; input NextToken @httpQuery("next-token") and MaxResults: ResultMax @range(1..100) @httpQuery("max-results"); modelled errors BadRequestException(400), UnauthorizedClientException(401), ForbiddenException(403), ThrottledClientException(429), ServiceFailureException(500), ServiceUnavailableException(503). Smithy: VoiceConnectorGroup$VoiceConnectorGroupArn targets NonEmptyString (pattern \\S) only, so the ARN's internal form is NOT constrained by the model and the rule is recorded behavior only: every projection of a Voice Connector group reports an ARN whose REGION field is EMPTY, i.e. arn:<partition>:chime::<account-id>:vcg/<group-id>. The fixed text is the "arn:<partition>:chime::" prefix (two colons, empty Region field) and the ":vcg/" resource-type segment; the account id comes from the caller's request context and the group id from the emulator's state. This matches the modelled semantics of the resource — VoiceConnectorGroup's own documentation states a group may contain Voice Connectors from different AWS Regions, so the group is not pinned to one Region, unlike a per-connector vc/<id> ARN which does carry its Region.
Emulator: answers 200 and the listed entry's VoiceConnectorGroupArn carries the service's default Region in that field — arn:aws:chime:<region>:<account-id>:vcg/<group-id> — where AWS leaves the field empty. The listed entry is built from the same stored group record the single-resource reads project, so the ARN is minted wrongly once at record-construction time and surfaces on this list route as well. Status, headers and every other member of the listed group matched.
Why: a client that parses or matches a group ARN breaks against the emulator — IAM resource matching on arn:aws:chime::<acct>:vcg/*, a tagging call keyed on the listed ARN, or an equality check against an ARN the client assembles itself from account id plus group id all fail, and the ARN wrongly asserts the group lives in a single Region. Because this is the discovery route (enumerate groups, then act on each ARN), the breakage reaches callers that never issue a Get.
Fix: the Voice Connector group record's ARN derivation in the service's state module — the constructor shared by every projection of a group — so the vcg resource type is minted with an EMPTY Region field while the per-connector vc type keeps its Region. Nothing in the ListVoiceConnectorGroups handler's pagination, filtering or serializer needs to change.
Related but NOT covering it: the open issues "chime-sdk-voice Voice Connector group writes mint a Region-bearing ARN and mishandle CallDistributionType" (20261209T160008Z-chime-sdk-voice-voice-connector-group-writes-mint.md), "chime-sdk-voice ListVoiceConnectorGroups reports a Region-bearing Voice Connector group ARN" (20261211T131126Z-chime-sdk-voice-listvoiceconnectorgroups-reports-a-region-bearing.md), "chime-sdk-voice ListVoiceConnectorGroups projects a Region-bearing Voice Connector group ARN" (20261211T160107Z-chime-sdk-voice-listvoiceconnectorgroups-projects-a-region-bearing.md) and "chime-sdk-voice read routes diverge: Region-bearing vcg ARN on list, and untaggable ARN served instead of refused" (20261212T093046Z-chime-sdk-voice-read-routes-diverge-region-bearing.md) all describe the same ARN fault on this route, but their replay keys embed a previous run's generated group name and no longer match this step's answer, so the replay reports this cluster unowned and their fix gates do not exercise it. The defect is still live in the current checkout.
Traces: chime-sdk-voice-voice-connector-group-member-lifecycle#task#5.

## Evidence
Cause 1 — chime-sdk-voice-voice-connector-group-member-lifecycle#task#5 [verdict mismatch, expected status 200 / actual status 200, affected_count 1, stub_path empty, owned_by empty]
  operation: ListVoiceConnectorGroups (GET /voice-connector-groups)
  divergence_key: service=chime-sdk-voice|ListVoiceConnectorGroups|status=200->200|keys=$.VoiceConnectorGroups[Name="sim2real-probe-cvcgrp-<suffix>"].VoiceConnectorGroupArn
  detail: $.VoiceConnectorGroups[Name="sim2real-probe-cvcgrp-d543af49"].VoiceConnectorGroupArn: value_mismatch
    expected 'arn:aws:chime::000000000000:vcg/1618cab408c3ae9a54afa'
    got      'arn:aws:chime:us-east-1:000000000000:vcg/1618cab408c3ae9a54afa'
  The account id (000000000000), the Region token (us-east-1), the group name suffix (d543af49) and the group id (1618cab408c3ae9a54afa) above are THIS run's values and are not part of the requirement. The requirement is the EMPTY Region field between 'chime:' and ':<account-id>' — fixed text "arn:<partition>:chime::" and ":vcg/" — with the account id taken from the request context and the group id from the emulator's state.
  No status, header or error-code divergence: the fault is confined to the projected ARN value.

Components (may have drifted): services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs (Voice Connector group record ARN derivation) and the ListVoiceConnectorGroups handler under that crate's src/ops/.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Fixture chime-sdk-voice-voice-connector-group-member-lifecycle: CreateVoiceConnector, then CreateVoiceConnectorGroup with that connector as a member, then GET /voice-connector-groups (step task#5).
3. In the 200 answer, find the VoiceConnectorGroups entry whose Name is the group just created and read VoiceConnectorGroupArn.
   AWS: arn:aws:chime::<account-id>:vcg/<group-id> — the Region field is empty.
   Emulator: arn:aws:chime:<region>:<account-id>:vcg/<group-id> — the Region field carries the service's default Region.
4. Step chime-sdk-voice-voice-connector-group-member-lifecycle#task#5 must pass on re-replay before this issue is closed.
