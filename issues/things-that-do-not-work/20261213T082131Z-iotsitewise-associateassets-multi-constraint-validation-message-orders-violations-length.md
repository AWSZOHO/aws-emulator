Issue-Source: trace-sweep-divergence
Issue-Trace: iotsitewise-windfarm-trajwire-asset-association-mistakes
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotsitewise-windfarm-trajwire-asset-association-mistakes
Issue-Shape-Id: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Key: iotsitewise|AssociateAssets|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Trace-Services: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Commit: ad72410fdb9e07f8167e122cc3da58014a5a4fb6

# AssociateAssets multi-constraint validation message orders violations length-before-pattern instead of AWS's pattern-before-length

> _Note: this issue was identified against the code base at commit `ad72410fdb9e07f8167e122cc3da58014a5a4fb6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateAssets

## Description
One cause.

Cause 1 of 1: when a single input member violates MORE THAN ONE constraint, the emulator serializes the per-member constraint violations in the wrong order inside the aggregated "N validation errors detected" message, so the message text does not match AWS's.

AWS: Smithy (services/service-com-amazonaws-iotsitewise-awsiotsitewise): AssociateAssets input member hierarchyId targets CustomID with @required, @length {min: 13, max: 139} and @pattern "^(?!00000000-0000-0000-0000-000000000000)[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$|^externalId:[a-zA-Z0-9_][a-zA-Z_\\-0-9.:]*[a-zA-Z0-9_]+$"; the operation declares InvalidRequestException (httpError 400). A hierarchyId value that is both too short and non-matching violates both constraints, and AWS answers HTTP 400 InvalidRequestException with ONE aggregated message whose fixed text is "<n> validation errors detected: " followed by one clause per violation joined by "; ", each clause reading "Value at '<member>' failed to satisfy constraint: " plus the constraint sentence ("Member must satisfy regular expression pattern: <pattern>" / "Member must have length greater than or equal to <min>"). The requirement this divergence is about is the ORDER of those clauses: for one member AWS emits the PATTERN violation first and the LENGTH violation second. Fixed text: the count prefix, "validation errors detected:", "Value at", "failed to satisfy constraint:" and the constraint sentences including the pattern literal and the limit, which come from the model. Variable parts: the violation count, the member name (hierarchyId, from the request shape) and the limit/pattern (from the member's traits). The recorded hierarchyId value itself does not appear in this message ("Value at 'hierarchyId'", with no quoted value) — only its member name does.

Emulator: answers the right status (400) and the right clauses, but in the reverse order — length first, pattern second: "2 validation errors detected: Value at 'hierarchyId' failed to satisfy constraint: Member must have length greater than or equal to 13; Value at 'hierarchyId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(?!00000000-0000-0000-0000-000000000000)[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$|^externalId:[a-zA-Z0-9_][a-zA-Z_\\-0-9.:]*[a-zA-Z0-9_]+" where AWS answers "2 validation errors detected: Value at 'hierarchyId' failed to satisfy constraint: Member must satisfy regular expression pattern: ...; Value at 'hierarchyId' failed to satisfy constraint: Member must have length greater than or equal to 13". Hypothesis: the validation layer walks a member's constraint traits in declaration/alphabetical order (length before pattern) and appends clauses as it goes, rather than in AWS's pattern-then-length order.

Why: the error message is part of the contract. A client, SDK test or operator runbook that matches the refusal text (or just reads the first reported violation to tell the user what to fix) is told the id is too short when AWS tells it the id is malformed — a different remediation. Any message-equality assertion on this refusal fails even though status and error code are correct, and the divergence appears on every multi-constraint member in the service, not only hierarchyId.

Fix: the shared iotsitewise request-validation/serialization path that aggregates constraint violations into the "N validation errors detected: ..." InvalidRequestException message — order the clauses for a given member pattern-before-length (and keep the existing per-member grouping and "; " join). This is the same aggregation layer that renders the single-violation form, so the fix must not change that case.

Traces: iotsitewise-windfarm-trajwire-asset-association-mistakes#task#8 (POST /assets/{assetId}/associate with a hierarchyId that is both shorter than 13 characters and not a UUID/externalId).

Related but NOT covering this: open issue 20261029T194801Z-iotsitewise-asset-hierarchy-refusals-answer-the-wrong-error-class.md also concerns AssociateAssets refusals, but it is about the error CLASS and the hand-authored sentences for duplicate/conflict/disassociate/delete preconditions; it says nothing about the ordering of aggregated constraint-violation clauses and does not carry this fixture step as a replay key.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 456 steps, 428 passed, 28 mismatched (score 93.9%). Divergence cluster service=iotsitewise|AssociateAssets|status=400->400|keys=$.message, fixture iotsitewise-windfarm-trajwire-asset-association-mistakes, step task#8, affected_count 1, no stub_path and no owning issue.

Expected status 400, actual status 400 — only $.message diverges:

Expected (recorded AWS): "2 validation errors detected: Value at 'hierarchyId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(?!00000000-0000-0000-0000-000000000000)[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$|^externalId:[a-zA-Z0-9_][a-zA-Z_\\-0-9.:]*[a-zA-Z0-9_]+; Value at 'hierarchyId' failed to satisfy constraint: Member must have length greater than or equal to 13"

Actual (emulator): "2 validation errors detected: Value at 'hierarchyId' failed to satisfy constraint: Member must have length greater than or equal to 13; Value at 'hierarchyId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(?!00000000-0000-0000-0000-000000000000)[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$|^externalId:[a-zA-Z0-9_][a-zA-Z_\\-0-9.:]*[a-zA-Z0-9_]+"

The two clauses are identical in content; only their order differs. Fixed text of the template: "<n> validation errors detected: ", "Value at '<member>' failed to satisfy constraint: ", "Member must satisfy regular expression pattern: <pattern>", "Member must have length greater than or equal to <min>", clauses joined with "; ". Values from the request/model: the member name hierarchyId, the violation count 2, the min 13 and the pattern literal (both from the CustomID member's @length/@pattern traits). No value from the recorded run is part of the requirement.

Model grounding: AssociateAssets POST /assets/{assetId}/associate; hierarchyId @required CustomID, @length min 13 max 139, @pattern as above; declared errors include InvalidRequestException (400).

## Steps to Reproduce
1. Re-replay wire fixture iotsitewise-windfarm-trajwire-asset-association-mistakes, step task#8.
2. Equivalently by hand: create an asset model with a hierarchy and a parent asset, then call AssociateAssets (POST /assets/{assetId}/associate) with a hierarchyId that violates BOTH constraints at once — e.g. a short non-UUID token such as "bad-id" (fewer than 13 characters and matching neither the UUID nor the externalId: alternative) — with a valid assetId and childAssetId.
3. Observe HTTP 400 InvalidRequestException with a message whose first clause is the length violation and whose second is the pattern violation.
4. AWS reports the same two clauses in the opposite order: the regular-expression-pattern clause first, the length clause second.
