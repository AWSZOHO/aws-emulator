Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-configured-table-association-analysis-rule-round-trip
Issue-Step: setup#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-configured-table-association-analysis-rule-round-trip cleanrooms-schema-analysis-rule-batch-get cleanrooms-protected-job-cancel-settles-cancelled cleanrooms-protected-query-listing-by-status
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|CreateConfiguredTableAssociation|2xx->2xx|$.configuredTableAssociation.arn
Issue-Key: cleanrooms|CreateConfiguredTableAssociation|2xx->2xx|$.configuredTableAssociation.id
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: 00f11b6aaa6be788f240e7cc2910e7133f071496

# cleanrooms CreateConfiguredTableAssociation returns an association identity that does not correspond to the association created

> _Note: this issue was identified against the code base at commit `00f11b6aaa6be788f240e7cc2910e7133f071496`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfiguredTableAssociation

## Description
CreateConfiguredTableAssociation answers 200 with a ConfiguredTableAssociation whose own identity (the required `id` and the id segment of the required `arn`) is not the identity of the association the recorded run created at that step, even though every other member of the response — the membership id/ARN, the configured table id/ARN, the role ARN, the name, analysisRuleTypes, childResources and the ARN's resource-path shape — matches. The corpus substitutes this run's generated uuids for the recorded ones before comparing (sibling creates such as CreatePrivacyBudgetTemplate compare equal on their freshly minted uuids in the very same replay), so a surviving uuid difference here means the identity this operation hands back could not be correlated with the association the step created. This issue bundles TWO causes; both must be closed.

Cause 1 of 2: the create response's `id` AND the id segment of its `arn` both diverge from the association the step created.
  AWS: Smithy: CreateConfiguredTableAssociation (POST /memberships/{membershipIdentifier}/configuredTableAssociations) returns a required `configuredTableAssociation`; ConfiguredTableAssociation.id is a required UUID (@length 36..36, pattern ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$) and `arn` is required. Recorded behavior: AWS mints ONE identity per create and uses it consistently — the `id` member, the trailing segment of the membership-scoped ARN (membership/<membershipId>/configuredtableassociation/<id>), and the configuredTableAssociationIdentifier that subsequent GET/UPDATE/analysis-rule calls of that same fixture address — all name the same association, so the create response is the handle to exactly the association it just stored under the requested name and configuredTableIdentifier.
  Emulator: the association identity in the response is not the one bound to the association the recorded step created: `$.configuredTableAssociation.id` and the id segment of `$.configuredTableAssociation.arn` are a different uuid. The membership segment of the ARN and the configured-table members are correct, so only the association's own identity diverges.
  Why: a client that creates several associations under one membership (these fixtures do) and correlates the create response with the association it asked for — by ARN for tagging/ListTagsForResource, by the access-budget or schema resource ARN, or by holding the returned id to drive GetConfiguredTableAssociation / the association analysis-rule calls — is handed a handle that does not identify the association it created, so a follow-up addresses a different association (or none).
  Fix: the CreateConfiguredTableAssociation handler's identity assignment and the record it stores — services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/create_configured_table_association.rs, where the handler mints `let id = st::new_uuid()` and builds the ARN from it before inserting into store.configured_table_associations / configured_table_association_by_name. Hypothesis (not stated by the model or the recording): the identity is minted unconditionally from a fresh random uuid (st::new_uuid() is ::uuid::Uuid::new_v4(), state.rs) with no tie to the requested name/configuredTableIdentifier, so where a membership holds more than one association the response cannot be correlated to the one created; the fixer should verify the returned identity is the identity of the record actually stored under the requested name, and that a repeat create (or a create after delete) under the same alias does not mint a second identity for what the caller addresses as one association.
  Traces: cleanrooms-configured-table-association-analysis-rule-round-trip#setup#10 (cluster also covers cleanrooms-schema-analysis-rule-batch-get#task#10).

Cause 2 of 2: the same create answers an `arn` whose id segment does not correspond to the created association, on the protected-job/protected-query setup path.
  AWS: as cause 1 — the ARN is the membership-scoped form arn:aws:cleanrooms:<region>:<accountId>:membership/<membershipId>/configuredtableassociation/<associationId>, whose trailing segment is the same identity the response's `id` member carries and that later steps address.
  Emulator: the ARN's trailing association segment is a different uuid from the one bound to the created association, while the `arn` prefix (service, region, account, membership segment) and the resource-path shape are correct.
  Why: the ARN is the only handle the ARN-addressed operations take (tagging, ListTagsForResource, the schema/access-budget resource ARNs), so an ARN whose association segment names another association silently retargets those calls.
  Fix: as cause 1 — the identity the handler mints and threads into st::configured_table_association_arn(&region, &membership.id, &id) in create_configured_table_association.rs.
  Traces: cleanrooms-protected-job-cancel-settles-cancelled#setup#14 (cluster also covers cleanrooms-protected-query-listing-by-status#setup#12).

Not covered by the open cleanrooms issues: "cleanrooms success responses omit modeled members and mis-populate derived fields" (20261209T181751Z) and "cleanrooms update paths discard the new value and skip two update-time validations" (20261209T181751Z) carry no CreateConfiguredTableAssociation key, and the privacy-budget-template ARN issues concern the ARN's resource PATH, not an association identity.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Both steps are 200 -> 200 with a diverging body; uuids below are this run's values (the requirement is that the identity returned is the identity of the association created, used consistently in `id` and in the ARN's trailing segment).

1) cleanrooms-configured-table-association-analysis-rule-round-trip#setup#10 CreateConfiguredTableAssociation —
   $.configuredTableAssociation.arn: value_mismatch (expected 'arn:aws:cleanrooms:us-west-2:000000000000:membership/741b0f12-2e5a-4e5d-86ba-f6e7a2da5112/configuredtableassociation/2ffb94ae-1e83-4a4b-8003-e1a3dc8138ee', got 'arn:aws:cleanrooms:us-west-2:000000000000:membership/741b0f12-2e5a-4e5d-86ba-f6e7a2da5112/configuredtableassociation/14ced377-2a79-4f88-ac1b-ffcc8abd7f29')
   $.configuredTableAssociation.id: value_mismatch (expected '2ffb94ae-1e83-4a4b-8003-e1a3dc8138ee', got '14ced377-2a79-4f88-ac1b-ffcc8abd7f29')
   The membership segment (741b0f12-...) matches in both, so the account/region/membership binding is right and only the association's identity diverges. Cluster of 2 steps (also cleanrooms-schema-analysis-rule-batch-get#task#10).

2) cleanrooms-protected-job-cancel-settles-cancelled#setup#14 CreateConfiguredTableAssociation —
   $.configuredTableAssociation.arn: value_mismatch (expected 'arn:aws:cleanrooms:us-west-2:000000000000:membership/5c246f9d-0784-481f-a829-b53ff6e5bbaa/configuredtableassociation/6d7efa0d-f751-4f93-a081-864b2a3ff49c', got 'arn:aws:cleanrooms:us-west-2:000000000000:membership/5c246f9d-0784-481f-a829-b53ff6e5bbaa/configuredtableassociation/8ae3a143-8d42-4786-841e-91c113587684')
   Here only the ARN's trailing association segment diverges. Cluster of 2 steps (also cleanrooms-protected-query-listing-by-status#setup#12).

For contrast, in the same replay the freshly minted privacy-budget-template uuid compares EQUAL (cleanrooms-privacy-budget-template-lifecycle#task#5 reports id '47bbbcfe-43ae-46ab-a963-23aa81ec40eb' as expected and actual, diverging only on the ARN's resource path), which is why the surviving uuid difference above is a correlation failure of this operation's response rather than a per-run value difference.

Code read while triaging: services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/create_configured_table_association.rs (identity minted via st::new_uuid(), ARN built by st::configured_table_association_arn, record inserted into configured_table_associations / configured_table_association_by_name) and src/state.rs (new_uuid() = ::uuid::Uuid::new_v4(); configured_table_association_arn renders membership/<membershipId>/configuredtableassociation/<id>).

## Steps to Reproduce
1. Clone this checkout, boot the emulator and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay cleanrooms-configured-table-association-analysis-rule-round-trip and stop at setup#10 — POST /memberships/{membershipId}/configuredTableAssociations with the fixture's name, configuredTableIdentifier and roleArn after the fixture's earlier associations exist. Compare $.configuredTableAssociation.id and the trailing segment of $.configuredTableAssociation.arn with the association the step created, then GET /memberships/{membershipId}/configuredTableAssociations/{returned id} and check it reads back the association stored under the requested name.
3. Cause 2: replay cleanrooms-protected-job-cancel-settles-cancelled to setup#14 (same create, protected-job setup path) and compare the ARN's trailing association segment with the created association's id.
4. Cross-check: the same replay's CreatePrivacyBudgetTemplate / membership creates correlate their minted uuids correctly, so the divergence is specific to this operation's returned identity.
5. Re-replay both fixtures (and the clustered cleanrooms-schema-analysis-rule-batch-get#task#10 and cleanrooms-protected-query-listing-by-status#setup#12 steps) to confirm the fix.
