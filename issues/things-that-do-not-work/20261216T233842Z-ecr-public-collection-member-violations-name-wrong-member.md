Issue-Source: trace-sweep-divergence
Issue-Trace: describe-repositories-name-member-length-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: describe-repositories-name-member-length-bounds ecr-public-layer-availability-digest-element-length-bound ecr-public-layer-availability-registry-id-length-bounds ecr-public-put-premium-repository-products-product-id-pattern ecr-public-describe-images-image-tag-length-bounds ecr-public-entitled-images-image-tag-length-bounds ecr-public-entitled-images-registry-alias-length-bound ecr-public-entitled-images-without-marketplace-entitlement create-premium-repository-name-namespace-separators ecr-public-premium-repository-product-id-length-bound ecr-public-premium-repository-product-id-pattern
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public|DescribeRepositories|4xx->4xx|$.message
Issue-Key: ecr-public|BatchCheckLayerAvailability|4xx->4xx|$.message
Issue-Key: ecr-public|PutPremiumRepositoryProducts|4xx->4xx|$.message
Issue-Key: ecr-public|DescribeImages|4xx->4xx|$.message
Issue-Key: ecr-public|DescribeEntitledImages|4xx->4xx|$.message
Issue-Key: ecr-public|CreatePremiumRepository|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ECR Public collection member violations name wrong member and constraint

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRepositories

## Description
Wire replay of simparity-wire-aws-v1 against this checkout (score 67.3%, emulator_up=true, bootstrap_signal=false; ecr-public IS bootstrapped). This issue bundles SIX net-new causes that share ONE fault: when the offending value is an ELEMENT of a list input member (or a member of a structure inside a list), the emulator mis-describes the refusal — it names an indexed or singular member path instead of the list member AWS names, reports only the single constraint it happened to evaluate instead of AWS's aggregated member-constraint list, or appends a second violation AWS does not report. Status 400 and code InvalidParameterException are correct everywhere below; only $.message diverges. A fixer MUST close all SIX causes.

AWS's aggregated form for a list element is: "Invalid parameter at '<listMember>' failed to satisfy constraint: 'Member must satisfy constraint: [<clause>, <clause>, ...]'" — fixed text "Invalid parameter at '", "' failed to satisfy constraint: 'Member must satisfy constraint: [", the ", " separators and the closing "]'"; variable parts are the list input member's own name and the element shape's FULL set of modelled constraints rendered as clauses (max-length, then min-length, then pattern), independent of which one the value actually broke. Recorded names/values only fill that template.

=== Cause 1 of 6: DescribeRepositories names the singular member and one constraint for a repositoryNames element (fixture describe-repositories-name-member-length-bounds, step task#3) ===
AWS: Smithy DescribeRepositories input member repositoryNames -> RepositoryNameList (@length 1..100), element RepositoryName (@length 2..205, @pattern ^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$); errors include InvalidParameterException (client, httpError 400). An over-long element is refused 400 InvalidParameterException with "Invalid parameter at 'repositoryNames' failed to satisfy constraint: 'Member must satisfy constraint: [Member must have length less than or equal to 205, Member must have length greater than or equal to 2, Member must satisfy regular expression pattern: <unanchored element pattern>]'".
Emulator: "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'Member must have length less than or equal to 205'" — singular member name, and only the violated clause.
Why: a client parsing the refusal cannot see which input member it must fix (the list, not a scalar named repositoryName) and sees a constraint summary AWS never emits.
Fix: the list-element branch of the ecr-public input-validation renderer must attribute the failure to the list input member and emit the element shape's whole constraint set in AWS's bracketed order.
Traces: describe-repositories-name-member-length-bounds#task#3, describe-repositories-name-member-length-bounds#task#4.

=== Cause 2 of 6: BatchCheckLayerAvailability names an indexed path for a layerDigests element (fixture ecr-public-layer-availability-digest-element-length-bound, step task#3) ===
AWS: Smithy BatchCheckLayerAvailability input member layerDigests -> BatchedOperationLayerDigestList, required, @length 1..100, element BatchedOperationLayerDigest @length 0..1000; InvalidParameterException (client, 400). An over-long element is refused with "Invalid parameter at 'layerDigests' failed to satisfy constraint: 'Member must satisfy constraint: [Member must have length less than or equal to 1000, Member must have length greater than or equal to 0]'".
Emulator: "Invalid parameter at 'layerDigests.1.member' failed to satisfy constraint: 'Member must have length less than or equal to 1000'" — an internal index path AWS does not expose, and a single clause.
Why / Fix: as cause 1; the "<list>.<n>.member" path form must never reach the wire.
Traces: ecr-public-layer-availability-digest-element-length-bound#task#3, ecr-public-layer-availability-registry-id-length-bounds#task#2, ecr-public-layer-availability-registry-id-length-bounds#task#3.

=== Cause 3 of 6: PutPremiumRepositoryProducts names an indexed path and quotes the pattern for a marketplaceProducts element (fixture ecr-public-put-premium-repository-products-product-id-pattern, step task#1) ===
AWS: Smithy PutPremiumRepositoryProducts input member marketplaceProducts -> MarketplaceProductIdList, required, @length 1..5, element MarketplaceProductId @length 1..255 + @pattern ^[A-Za-z0-9_-]+$; InvalidParameterException (client, 400). An element breaking the pattern is refused with "Invalid parameter at 'marketplaceProducts' failed to satisfy constraint: 'Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [A-Za-z0-9_-]+]'".
Emulator: "Invalid parameter at 'marketplaceProducts.1.member' failed to satisfy constraint: 'must satisfy regular expression '[A-Za-z0-9_-]+''" — indexed path, one clause, and the pattern quoted.
Why / Fix: as cause 1, plus the @pattern clause wording.
Traces: ecr-public-put-premium-repository-products-product-id-pattern#task#1, ecr-public-put-premium-repository-products-product-id-pattern#task#2.

=== Cause 4 of 6: DescribeImages reports the wrong constraint for an imageIds[].imageTag (fixture ecr-public-describe-images-image-tag-length-bounds, step task#4) ===
AWS: Smithy DescribeImages input member imageIds -> ImageIdentifierList (@length 1..100), element ImageIdentifier with member imageTag -> ImageTag @length 1..300; InvalidParameterException (client, 400). Recorded behavior only for the rule enforced: AWS refuses an imageTag containing characters outside the tag grammar with "Invalid parameter at 'imageTag' failed to satisfy constraint: 'must satisfy regular expression '[a-zA-Z0-9-_.]+''" — it attributes the failure to the structure member name 'imageTag' and reports a PATTERN rule the Smithy model does not carry (the model states only @length 1..300).
Emulator: "Invalid parameter at 'imageIds.1.member.imageTag' failed to satisfy constraint: 'Member must have length greater than or equal to 1'" — an internal index path, and a length rule instead of the tag-grammar rule, so it reports a different reason for the refusal than the one AWS applies.
Why: a client cannot learn that the tag's CHARACTER SET is what AWS rejects; it is told the tag is too short, which for a non-empty tag is simply wrong.
Fix: ecr-public image-tag validation (the imageIds element validation in front of DescribeImages) must enforce and report the tag grammar, attributed to 'imageTag'.
Traces: ecr-public-describe-images-image-tag-length-bounds#task#4.

=== Cause 5 of 6: DescribeEntitledImages reports the wrong constraint for an imageIds[].imageTag (fixture ecr-public-entitled-images-image-tag-length-bounds, step task#3) ===
AWS: Smithy DescribeEntitledImages input member imageIds -> ImageIdentifierList, element ImageIdentifier.imageTag -> ImageTag @length 1..300; InvalidParameterException (client, 400). Same recorded refusal as cause 4: "Invalid parameter at 'imageTag' failed to satisfy constraint: 'must satisfy regular expression '[a-zA-Z0-9-_.]+''".
Emulator: "Invalid parameter at 'imageIds.1.member.imageTag' failed to satisfy constraint: 'Member must have length greater than or equal to 1'".
Why / Fix: as cause 4 — the same tag validation reached from this operation; this cause is listed separately because it is a distinct fixture/step and the shared fix must be confirmed on both.
Traces: ecr-public-entitled-images-image-tag-length-bounds#task#3, ecr-public-entitled-images-registry-alias-length-bound#task#4, ecr-public-entitled-images-without-marketplace-entitlement#task#3.

=== Cause 6 of 6: CreatePremiumRepository appends a second violation AWS does not report (fixture create-premium-repository-name-namespace-separators, step task#1) ===
AWS: Smithy CreatePremiumRepository input members repositoryName -> RepositoryName (required, @length 2..205, @pattern) and marketplaceProducts -> MarketplaceProductIdList (required, @length 1..5); errors include InvalidParameterException (client, 400) and ValidationException. For a request whose repositoryName breaks the name grammar, AWS reports exactly ONE violation: "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must satisfy regular expression '<unanchored name pattern>''" and nothing more.
Emulator: emits that clause and then concatenates, after "; ", a second clause "Invalid parameter at 'marketplaceProducts' failed to satisfy constraint: 'Member must have length greater than or equal to 1'", reporting every member it found faulty in one message.
Why: the message is the contract for which parameter to fix. A client that reads the message end-to-end, or compares it for equality, is told about a member AWS did not complain about; a suite keyed on AWS's single-violation message fails even when the primary refusal is right.
Fix: the ecr-public validation layer must surface a single violation per InvalidParameterException for this operation, in AWS's precedence order (the required name member first), instead of joining all collected violations with "; ".
Traces: create-premium-repository-name-namespace-separators#task#1, ecr-public-premium-repository-product-id-length-bound#task#2, ecr-public-premium-repository-product-id-pattern#task#1, ecr-public-premium-repository-product-id-pattern#task#3.

## Evidence
Replay simparity-wire-aws-v1: 425 steps, 286 passed, 139 mismatched, score 67.3%, 28 divergence clusters, all service=ecr-public (7 owned by open issues, excluded). All six causes: verdict=mismatch, expected_status 400, actual_status 400, diverging key $.message.

Cause 1 [mismatch] describe-repositories-name-member-length-bounds#task#3 (DescribeRepositories), 2 steps:
  expected "Invalid parameter at 'repositoryNames' failed to satisfy constraint: 'Member must satisfy constraint: [Member must have length less than or equal to 205, Member must have length greater than or equal to 2, Member must satisfy regular expression pattern: [a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*]'"
  actual   "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'Member must have length less than or equal to 205'"
Cause 2 [mismatch] ecr-public-layer-availability-digest-element-length-bound#task#3 (BatchCheckLayerAvailability), 3 steps:
  expected "Invalid parameter at 'layerDigests' failed to satisfy constraint: 'Member must satisfy constraint: [Member must have length less than or equal to 1000, Member must have length greater than or equal to 0]'"
  actual   "Invalid parameter at 'layerDigests.1.member' failed to satisfy constraint: 'Member must have length less than or equal to 1000'"
Cause 3 [mismatch] ecr-public-put-premium-repository-products-product-id-pattern#task#1 (PutPremiumRepositoryProducts), 2 steps:
  expected "Invalid parameter at 'marketplaceProducts' failed to satisfy constraint: 'Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [A-Za-z0-9_-]+]'"
  actual   "Invalid parameter at 'marketplaceProducts.1.member' failed to satisfy constraint: 'must satisfy regular expression '[A-Za-z0-9_-]+''"
Cause 4 [mismatch] ecr-public-describe-images-image-tag-length-bounds#task#4 (DescribeImages):
  expected "Invalid parameter at 'imageTag' failed to satisfy constraint: 'must satisfy regular expression '[a-zA-Z0-9-_.]+''"
  actual   "Invalid parameter at 'imageIds.1.member.imageTag' failed to satisfy constraint: 'Member must have length greater than or equal to 1'"
Cause 5 [mismatch] ecr-public-entitled-images-image-tag-length-bounds#task#3 (DescribeEntitledImages), 3 steps: same expected/actual pair as cause 4.
Cause 6 [mismatch] create-premium-repository-name-namespace-separators#task#1 (CreatePremiumRepository), 4 steps:
  expected "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must satisfy regular expression '[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*''"
  actual   the same clause followed by "; Invalid parameter at 'marketplaceProducts' failed to satisfy constraint: 'Member must have length greater than or equal to 1'"

Model corroboration (smithy_query on services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json): RepositoryNameList @length 1..100 of RepositoryName (@length 2..205 + @pattern); BatchedOperationLayerDigestList @length 1..100 of BatchedOperationLayerDigest (@length 0..1000); MarketplaceProductIdList @length 1..5 of MarketplaceProductId (@length 1..255 + @pattern ^[A-Za-z0-9_-]+$); ImageIdentifier.imageTag -> ImageTag @length 1..300 with NO modelled pattern (so the tag grammar in causes 4/5 is recorded behavior only); CreatePremiumRepository models InvalidParameterException (client, 400).

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Cause 1: replay describe-repositories-name-member-length-bounds step task#3 — DescribeRepositories with a repositoryNames element longer than 205 characters. Assert 400 / InvalidParameterException and that the message names 'repositoryNames' and carries the bracketed list of ALL three element constraints in AWS's order.
3. Cause 2: replay ecr-public-layer-availability-digest-element-length-bound step task#3 — BatchCheckLayerAvailability with a layerDigests element longer than 1000 characters. Assert the message names 'layerDigests' with the bracketed [max 1000, min 0] list and contains no ".1.member" path.
4. Cause 3: replay ecr-public-put-premium-repository-products-product-id-pattern step task#1 — PutPremiumRepositoryProducts with a marketplaceProducts element containing characters outside [A-Za-z0-9_-]. Assert the aggregated three-clause list on 'marketplaceProducts'.
5. Cause 4: replay ecr-public-describe-images-image-tag-length-bounds step task#4 — DescribeImages with an imageIds entry whose imageTag contains characters outside [a-zA-Z0-9-_.]. Assert the message names 'imageTag' and reports the regular-expression rule, not a length rule.
6. Cause 5: replay ecr-public-entitled-images-image-tag-length-bounds step task#3 and assert the same message as step 5 for DescribeEntitledImages.
7. Cause 6: replay create-premium-repository-name-namespace-separators step task#1 — CreatePremiumRepository with a repositoryName that breaks the name grammar. Assert the message reports ONLY the repositoryName violation, with no "; Invalid parameter at 'marketplaceProducts' ..." appended.
8. Regression guard: all currently passing validation steps in these fixtures must keep their statuses and codes; only message bodies change.
