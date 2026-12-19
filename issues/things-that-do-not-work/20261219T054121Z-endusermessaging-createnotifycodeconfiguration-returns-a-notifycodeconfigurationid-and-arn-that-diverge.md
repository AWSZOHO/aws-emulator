Issue-Source: trace-sweep-divergence
Issue-Trace: endusermessaging-notify-code-configuration-channels-and-tags
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: endusermessaging-notify-code-configuration-channels-and-tags endusermessaging-notify-code-configuration-validation-and-idempotency endusermessaging-notify-code-configuration-lifecycle
Issue-Shape-Id: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Key: endusermessaging|CreateNotifyCodeConfiguration|2xx->2xx|$.notifyCodeConfiguration.notifyCodeConfigurationArn
Issue-Key: endusermessaging|CreateNotifyCodeConfiguration|2xx->2xx|$.notifyCodeConfiguration.notifyCodeConfigurationId
Issue-Finder-Service: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Trace-Services: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Commit: f7a365e78d5192f8aaaaa0e3f8e7b048c0416c15

# CreateNotifyCodeConfiguration returns a notifyCodeConfigurationId and ARN that diverge from the recorded identifier form

> _Note: this issue was identified against the code base at commit `f7a365e78d5192f8aaaaa0e3f8e7b048c0416c15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNotifyCodeConfiguration

## Description
Replaying simparity-wire-aws-v1 against the emulator leaves 3 steps diverging, in 2 clusters, and every one of them is a CreateNotifyCodeConfiguration 200 response whose system-generated identifier members do not match the form the recorded AWS responses carry. The status is right (200 -> 200) and every other member of the resource matches; what diverges is the shape of the generated `notifyCodeConfiguration.notifyCodeConfigurationId` and of the `notifyCodeConfigurationArn` built around it. The replay harness does not assert these as literals (the expected side is reported as '<shaped-not-asserted>', i.e. asserted by form rather than by value), so this is NOT a per-run value difference: a correctly shaped generated id passes that assertion, and these fail it.

There are TWO causes to close here, one per diverging cluster. Both are served by the same minting path, but each must be re-replayed before this issue is closed.

Cause 1 of 4 is not applicable; the bundle has exactly two causes, numbered below.

Cause 1 of 2: the generated identifier (and the ARN derived from it) returned by CreateNotifyCodeConfiguration on the tagged/multi-channel create path. Fixture endusermessaging-notify-code-configuration-channels-and-tags, step task#1 (same cluster, same cause: endusermessaging-notify-code-configuration-validation-and-idempotency step task#2, the repeat-clientToken create).
  AWS: Smithy model com.amazonaws.endusermessaging: CreateNotifyCodeConfiguration (POST /v1/notify-code-configurations, success 200) returns the required member `notifyCodeConfiguration` (NotifyCodeConfiguration), whose `notifyCodeConfigurationId` (NotifyCodeConfigurationId, @length 1..64, @pattern ^[A-Za-z0-9_-]+$) and `notifyCodeConfigurationArn` (AmazonResourceName, @length 20..256, @pattern ^arn:[A-Za-z0-9_:/-]+$) are both @required. NotifyCodeConfigurationIdOrArn documents the identifier as opaque ("Treat identifiers as opaque values and don't assume a length or format"), so the model does not pin the width; beyond the modeled constraints this is recorded behavior only — the recorded AWS responses for this operation carry an identifier of a specific generated form, and that recorded form is what the fixture's shape assertion encodes. The same recorded corpus accepts this service's brand-profile identifiers as the emulator mints them, so the divergence is specific to the notify-code-configuration identifier, not to the emulator's id minting in general.
  Emulator: it answers 200 with `notifyCodeConfigurationId` of the form literal prefix "ncc", a hyphen, and a body of 17 characters drawn only from the lowercase hexadecimal digits (replayed value 'ncc-f6f8cbd9b44b135c5'), and `notifyCodeConfigurationArn` = arn:aws:end-user-messaging:<region>:<account>:notify-code-configuration/<that id> (replayed value 'arn:aws:end-user-messaging:us-west-2:000000000000:notify-code-configuration/ncc-f6f8cbd9b44b135c5'). The replay reports both members as value_mismatch against the fixture's shaped expectation. Hypothesis: the body width is wrong — services/service-com-amazonaws-endusermessaging-endusermessaging/src/state.rs defines MINTED_ID_BODY_LENGTH as an alias of BRAND_PROFILE_ID_BODY_LENGTH (17) and applies that single width to EVERY resource this service mints, justifying it with a claim that the CreateNotifyCodeConfiguration example writes `ncc-abc12345678901234`; if the notify-code-configuration identifier is not the brand-profile width, every create on this resource diverges and so does the ARN that embeds it. The hypothesis is the explanation, not the finding: the finding is that the returned identifier and ARN do not match the recorded form.
  Why: a client that round-trips the create response — storing the id, or parsing/constructing the ARN for IAM, tagging (ListTagsForResource/TagResource take a resourceArn), or cross-service references — gets an identifier of a different shape than AWS issues. Anything that was recorded, asserted or length-bounded against a real AWS identifier (a fixture, a schema check, a DB column, an ARN parser) fails against the emulator even though the call "succeeded".
  Fix: the identifier minting for this resource in the service's state — mint_notify_code_configuration_id / minted_id / MINTED_ID_BODY_LENGTH — and, consequentially, notify_code_configuration_arn, which embeds the minted id. The create handler itself needs no change: it already reports from the stored record.
  Traces: endusermessaging-notify-code-configuration-channels-and-tags#task#1 (representative), endusermessaging-notify-code-configuration-validation-and-idempotency#task#2.

Cause 2 of 2: the same identifier on the plain lifecycle create path, where only the id member is shape-asserted. Fixture endusermessaging-notify-code-configuration-lifecycle, step task#1.
  AWS: same modeled contract as above — CreateNotifyCodeConfiguration 200 with the required `notifyCodeConfiguration.notifyCodeConfigurationId` (NotifyCodeConfigurationId, @length 1..64, @pattern ^[A-Za-z0-9_-]+$); the recorded response carries the generated identifier in AWS's form (recorded behavior only for the form itself).
  Emulator: 200 with 'ncc-e9e4c6d42f272304e' — again prefix "ncc" plus a 17-character lowercase-hex body — reported as value_mismatch against the fixture's shaped expectation. The subsequent Get/Update/Delete steps of this fixture pass because they are correlated against whatever the create returned, so the defect surfaces only at the create step while silently poisoning the id every later step uses.
  Why: as above — the identifier the lifecycle hands a client is not of the form AWS issues, so a client that persists or re-parses it diverges from a real run.
  Fix: same component as cause 1 (the service state's notify-code-configuration id minting); this cause exists separately only because it is a separate recorded cluster that must be re-replayed to confirm the fix.
  Traces: endusermessaging-notify-code-configuration-lifecycle#task#1.

No open issue covers this. The only other open endusermessaging issue is 'endusermessaging CreateBrandProfile attributesCreated undercounts the service default attribute template', which is about a different operation and a different member and does not carry either replay key above.

## Evidence
Replay summary (trace_set_id simparity-wire-aws-v1): emulator_up true, 113 steps, 108 passed, 5 mismatched, 3 diverged in 2 net-new clusters, score 95.6%.

Cluster 1 — service=endusermessaging|CreateNotifyCodeConfiguration|status=200->200|keys=$.notifyCodeConfiguration.notifyCodeConfigurationArn,$.notifyCodeConfiguration.notifyCodeConfigurationId
  fixture endusermessaging-notify-code-configuration-channels-and-tags step task#1 (verdict mismatch, expected_status 200, actual_status 200), affected 2:
    endusermessaging-notify-code-configuration-channels-and-tags#task#1
    endusermessaging-notify-code-configuration-validation-and-idempotency#task#2
  detail:
    $.notifyCodeConfiguration.notifyCodeConfigurationId: value_mismatch (expected '<shaped-not-asserted>', got 'ncc-f6f8cbd9b44b135c5')
    $.notifyCodeConfiguration.notifyCodeConfigurationArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:end-user-messaging:us-west-2:000000000000:notify-code-configuration/ncc-f6f8cbd9b44b135c5')

Cluster 2 — service=endusermessaging|CreateNotifyCodeConfiguration|status=200->200|keys=$.notifyCodeConfiguration.notifyCodeConfigurationId
  fixture endusermessaging-notify-code-configuration-lifecycle step task#1 (verdict mismatch, expected_status 200, actual_status 200), affected 1:
    endusermessaging-notify-code-configuration-lifecycle#task#1
  detail:
    $.notifyCodeConfiguration.notifyCodeConfigurationId: value_mismatch (expected '<shaped-not-asserted>', got 'ncc-e9e4c6d42f272304e')

Expected (AWS): a 200 whose required notifyCodeConfiguration.notifyCodeConfigurationId is a generated identifier of the form the recorded AWS responses carry (inside NotifyCodeConfigurationId's @length 1..64 / ^[A-Za-z0-9_-]+$), with notifyCodeConfigurationArn an AmazonResourceName (@length 20..256, ^arn:[A-Za-z0-9_:/-]+$) naming notify-code-configuration/<that same identifier>.
Actual (emulator): a 200 whose identifier is always "ncc-" + 17 lowercase-hex characters, the brand-profile body width this service applies to every resource it mints (services/service-com-amazonaws-endusermessaging-endusermessaging/src/state.rs: MINTED_ID_DIGITS = b"0123456789abcdef", MINTED_ID_BODY_LENGTH = BRAND_PROFILE_ID_BODY_LENGTH = 17, minted_id(), mint_notify_code_configuration_id(), notify_code_configuration_arn()); NOTIFY_CODE_CONFIGURATION_ID_PREFIX = "ncc" in src/state/notify_code_configuration_ids.rs. Only CreateNotifyCodeConfiguration steps diverge; the fixture's later Get/Update/Delete steps pass because they are correlated against the create's own value. No status, error code or error message diverges anywhere in this corpus.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture endusermessaging-notify-code-configuration-channels-and-tags, step task#1: POST /v1/notify-code-configurations with a notifyCodeConfigurationName, channelParameters and tags. The response is 200, but $.notifyCodeConfiguration.notifyCodeConfigurationId and $.notifyCodeConfiguration.notifyCodeConfigurationArn fail the fixture's shaped assertion (got 'ncc-<17 lowercase-hex chars>' and 'arn:aws:end-user-messaging:<region>:<account>:notify-code-configuration/ncc-<17 lowercase-hex chars>').
3. Replay endusermessaging-notify-code-configuration-validation-and-idempotency step task#2 (same cluster, the repeat-clientToken create) for the same two members.
4. Replay endusermessaging-notify-code-configuration-lifecycle step task#1: the plain create. The response is 200 and $.notifyCodeConfiguration.notifyCodeConfigurationId fails the same shaped assertion.
5. Re-replay all three steps after changing the minting so the returned identifier matches the recorded form; the ARN member must come back in step with it, since it embeds the same id.
