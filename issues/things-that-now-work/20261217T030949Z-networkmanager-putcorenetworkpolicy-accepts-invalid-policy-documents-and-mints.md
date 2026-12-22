Issue-Source: trace-sweep-divergence
Issue-Trace: core-network-policy-document-refusals-store-no-version
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: core-network-policy-document-refusals-store-no-version
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager|PutCoreNetworkPolicy|4xx->2xx|$.Errors
Issue-Key: networkmanager|PutCoreNetworkPolicy|4xx->2xx|$.Message
Issue-Key: networkmanager|PutCoreNetworkPolicy|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|PutCoreNetworkPolicy|4xx->2xx|status
Issue-Key: networkmanager|ListCoreNetworkPolicyVersions|2xx->2xx|$.CoreNetworkPolicyVersions[*]
Issue-Key: networkmanager|PutCoreNetworkPolicy|2xx->2xx|$.CoreNetworkPolicy.PolicyVersionId
Issue-Key: networkmanager|ListCoreNetworkPolicyVersions|2xx->2xx|$.CoreNetworkPolicyVersions[*].Alias
Issue-Key: networkmanager|ListCoreNetworkPolicyVersions|2xx->2xx|$.CoreNetworkPolicyVersions[*].Description
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# networkmanager PutCoreNetworkPolicy accepts invalid policy documents and mints a version for each, corrupting version numbering and the LATEST alias

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutCoreNetworkPolicy

## Description
Four net-new root causes from the wire replay, all on the core-network policy store. They share one fault: a policy document AWS refuses is instead accepted and stored as a policy version, so every later version number, alias and description is wrong. All four must be closed before this issue is submitted. No open networkmanager issue covers any of them (the open ones are the ListCoreNetworks scaffold stub, a behavioral bundle about attachments/registrations, a cloudformation bundle, and an AssociateTransitGatewayConnectPeer issue).

Cause 1 of 4: a policy document that defines the same segment twice is accepted with 200 instead of being refused.
AWS: Smithy: PutCoreNetworkPolicy (POST /core-networks/{CoreNetworkId}/core-network-policy) models CoreNetworkPolicyException (HTTP 400), whose shape carries required Message and a list of CoreNetworkPolicyError {ErrorCode, Message, Path}. Recorded behavior: a document whose segments list repeats a segment definition is refused 400 CoreNetworkPolicyException with Message "Incorrect policy." and one Errors entry with ErrorCode "NON_UNIQUE_SEGMENT_DEFINITION", Message "$.segments[1]: segment already defined at $.segments[0]" and Path "$.segments[1]", plus an x-amzn-errortype header naming the error. Fixed text: "Incorrect policy.", the ErrorCode token, and the " : segment already defined at " shape of the per-error message; the variable parts are the JSON paths of the duplicate definition and of the first definition, taken from the submitted document.
Emulator: answers HTTP 200 and returns a CoreNetworkPolicy; the response has no Message, no Errors and no x-amzn-errortype at all.
Why: an invalid Cloud WAN policy is reported as valid, so a client (CloudFormation, CDK, the console) proceeds to execute a change set built from a document AWS would never have taken, and never surfaces the per-path diagnostics callers rely on to fix the document.
Fix: the PutCoreNetworkPolicy handler's policy-document validation — the document validator must raise the modeled CoreNetworkPolicyException (with the Errors list) before anything is written.
Traces: core-network-policy-document-refusals-store-no-version#task#4 (cluster also covers task#5).

Cause 2 of 4: a refused document still creates a policy version, so ListCoreNetworkPolicyVersions reports versions AWS never created.
AWS: Smithy: ListCoreNetworkPolicyVersions (GET /core-networks/{CoreNetworkId}/core-network-policy-versions) returns CoreNetworkPolicyVersions of CoreNetworkPolicyVersion {CoreNetworkId, PolicyVersionId, Alias, Description, CreatedAt, ChangeSetState}. Recorded behavior: after the refused submissions the listing is EMPTY — a document that fails validation stores no version.
Emulator: the listing carries two extra entries, PolicyVersionId 1 and 2 (the second aliased LATEST) with ChangeSetState PENDING_GENERATION, one per refused document.
Why: a client enumerating policy versions to pick the live one, or to roll back, sees phantom versions that correspond to documents the service rejected.
Fix: the core-network policy version allocator in the service state — a version id must be minted only for a document that passed validation.
Traces: core-network-policy-document-refusals-store-no-version#task#6.

Cause 3 of 4: the first ACCEPTED document is assigned PolicyVersionId 3 instead of 1, because the refused ones consumed version numbers.
AWS: Recorded behavior: the first document that validates is version 1 — refused submissions do not advance the counter. Smithy: CoreNetworkPolicy.PolicyVersionId is an Integer assigned by the service.
Emulator: returns PolicyVersionId 3.
Why: callers address policy versions by id (GetCoreNetworkPolicy, RestoreCoreNetworkPolicyVersion, ExecuteCoreNetworkChangeSet all take a PolicyVersionId); a client that stores the id AWS would have assigned, or that assumes the first successful put is version 1, addresses the wrong document or a non-existent one.
Fix: same version allocator as cause 2 — the counter must advance only on a stored version.
Traces: core-network-policy-document-refusals-store-no-version#task#7.

Cause 4 of 4: the stored version carries neither the LATEST alias nor the submitted Description, and the phantom versions remain listed.
AWS: Recorded behavior: after the corrected document is accepted, the listing holds exactly one entry whose Alias is "LATEST" and whose Description is the Description submitted with the put (here the string the request carried), with the change set in READY_TO_EXECUTE.
Emulator: entry 0 has no Alias and no Description, and two extra entries (PolicyVersionId 2 and 3) are still listed, with the LATEST alias and the description landing on the last of them.
Why: a client resolving "the latest policy" by alias, or displaying the description a user supplied, reads the wrong version or nothing at all.
Fix: the PutCoreNetworkPolicy handler must carry Description onto the version it stores and move the LATEST alias to it, and (per causes 2-3) no other versions must exist.
Traces: core-network-policy-document-refusals-store-no-version#task#8.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, fixture core-network-policy-document-refusals-store-no-version:

Cause 1 — task#4 (also task#5): status expected 400, got 200. $.Message missing (expected 'Incorrect policy.'); $.Errors missing (expected [{'ErrorCode': 'NON_UNIQUE_SEGMENT_DEFINITION', 'Message': '$.segments[1]: segment already defined at $.segments[0]', 'Path': '$.segments[1]'}]); $headers.x-amzn-errortype missing.

Cause 2 — task#6 (ListCoreNetworkPolicyVersions, 200/200): $.CoreNetworkPolicyVersions[0] extra (expected None, got {'PolicyVersionId': 1, 'ChangeSetState': 'PENDING_GENERATION', ...}); [1] extra (got {'PolicyVersionId': 2, 'Alias': 'LATEST', 'ChangeSetState': 'PENDING_GENERATION', ...}).

Cause 3 — task#7 (PutCoreNetworkPolicy, 200/200): $.CoreNetworkPolicy.PolicyVersionId expected 1, got 3.

Cause 4 — task#8 (ListCoreNetworkPolicyVersions, 200/200): $.CoreNetworkPolicyVersions[0].Alias missing (expected 'LATEST'); [0].Description missing (expected the description submitted with the accepted put); [1] and [2] extra (PolicyVersionId 2 and 3, READY_TO_EXECUTE).

(Core-network ids, timestamps and the description string are that run's values and are not part of the requirement.)

## Steps to Reproduce
1. Replay the simparity-wire-aws-v1 fixture core-network-policy-document-refusals-store-no-version against the emulator; the four steps above diverge.
2. By hand: create a core network, then PutCoreNetworkPolicy with a document whose `segments` list defines the same segment name twice — expect 400 CoreNetworkPolicyException, Message "Incorrect policy.", Errors[0].ErrorCode "NON_UNIQUE_SEGMENT_DEFINITION" with the duplicate's JSON path.
3. Call ListCoreNetworkPolicyVersions on that core network — expect an empty list (no version was created by the refused put).
4. PutCoreNetworkPolicy with a valid document and a Description — expect PolicyVersionId 1.
5. ListCoreNetworkPolicyVersions again — expect exactly one entry, Alias "LATEST", Description equal to the one submitted.
