Issue-Source: trace-sweep-divergence
Issue-Trace: iam-catalog-get-policy-version
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-catalog-get-policy-version
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetPolicyVersion|2xx->4xx|$.GetPolicyVersionResponse
Issue-Key: iam|GetPolicyVersion|2xx->4xx|status
Issue-Key: iam|GetPolicyVersion|2xx->2xx|$.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.Document
Issue-Key: iam|GetPolicyVersion|2xx->2xx|$.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.CreateDate
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 1244fe985f7d63837d825613aaaa42273a4d28c2

# iam GetPolicyVersion diverges on the managed-policy catalog: missing versions answer 404 and served versions carry wrong documents (4 causes)

> _Note: this issue was identified against the code base at commit `1244fe985f7d63837d825613aaaa42273a4d28c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPolicyVersion

## Description
GetPolicyVersion on AWS-managed policy ARNs diverges in four ways: the version AWS reports as that policy's default does not exist in the emulator's catalog at all (the call is refused 404 instead of returning 200 with the document), and for versions that do exist the Document element carries different policy JSON, different JSON indentation, and a different CreateDate than AWS returns. Four clusters of the iam-catalog-get-policy-version fixture diverge, covering 124 replayed steps in total; they are four causes because each needs a distinct correction (catalog completeness, document content, document formatting, version CreateDate).

AWS (all four causes): GetPolicyVersion returns 200 with a PolicyVersion. Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508): input PolicyArn (arnType, required) and VersionId (policyVersionIdType, required, pattern ^v[1-9][0-9]*(\.[A-Za-z0-9-]*)?$); output member PolicyVersion -> structure PolicyVersion with Document (policyDocumentType, length 1..131072, 'The policy document... returned in this structure is URL-encoded compliant with RFC 3986'), VersionId, IsDefaultVersion (boolean) and CreateDate (dateType timestamp); errors include NoSuchEntityException (awsQueryError NoSuchEntity, HTTP 404) for a policy or version that does not exist. The model does not enumerate the AWS-managed policy catalog, so for which versions exist, each version's document text and its CreateDate this is recorded behavior only — and for an AWS-managed policy those are global constants, identical in every account and run. The requirement is therefore: every version AWS publishes for an AWS-managed policy (up to and including the version AWS marks default) must resolve with 200 and carry byte-for-byte the document AWS serves (same JSON, same indentation, URL-encoded) and that version's real CreateDate; 404 NoSuchEntity is correct only for a version AWS does not publish.

Why (all four causes): the policy document is the authoritative statement of what a managed policy grants. A client that reads a policy's effective permissions (a permissions auditor, a policy simulator front-end, a CDK/Terraform drift check, a console view) either fails outright with NoSuchEntity on the policy's own default version, or silently reads a different, narrower or stale set of statements than AWS would return, or sees a false diff because the JSON is re-indented. Because GetPolicy reports a stale DefaultVersionId for the same policies, the common client sequence GetPolicy -> GetPolicyVersion(DefaultVersionId) never retrieves the document AWS would serve.

Fix (all four causes): the seeded AWS-managed policy catalog behind the GetPolicyVersion handler — the set of versions stored per policy (causes 1), the stored document text for each version (cause 2), the exact serialized form of the stored JSON documents (cause 3), and the per-version CreateDate (causes 2-4) — plus the handler's 404 path, which must only fire for versions AWS genuinely does not publish.

Cause 1 of 4 (fixture iam-catalog-get-policy-version, step task#2; the same cluster covers 85 replayed steps including task#4-#8, task#10-#12, task#15, task#17-#19, task#21, task#31, task#35, task#37, task#41-#43, task#45, task#46, task#48, task#50, task#51): GetPolicyVersion for a version AWS does publish is refused. AWS answers 200 with PolicyVersion { VersionId 'v12', IsDefaultVersion 'true', CreateDate '2026-02-12T17:59:14Z', Document = the URL-encoded JSON allowing all actions except iam:*, organizations:* and account:* plus a named allow-list of account/iam/organizations read actions }. The emulator answers HTTP 404 with no GetPolicyVersionResponse at all (the operation's only 404 is the modeled NoSuchEntityException / awsQueryError NoSuchEntity, i.e. the emulator reports the version as nonexistent). The emulator's catalog simply stops at a lower version than AWS's for these policies — the same staleness GetPolicy exposes as a too-low DefaultVersionId.

Cause 2 of 4 (step task#3; same cluster also at task#9, task#13, task#16, task#20, task#22, task#23, task#24, task#29, task#32, task#33, task#38, task#47, task#77, task#114, task#115 — 16 steps): the version resolves 200 but PolicyVersion.Document is a different policy document than AWS serves. AWS's recorded document for this version is the large read-only action catalog beginning with Sid 'ReadOnlyActionsGroup1' and enumerating a4b:*, access-analyzer:*, account-access:*, account:*, acm-pca:*, acm:*, action-recommendations:*, agent-registry:* and so on; the emulator serves a different action set under the same VersionId. Fix is the stored document text for these versions, not the encoding.

Cause 3 of 4 (step task#14; same cluster also at task#30, task#34, task#36, task#39, task#40, task#44, task#49, task#58, task#63, task#67, task#72, task#81, task#86, task#88, task#89, task#94, task#100, task#108, task#112, task#127, task#128 — 22 steps): the version resolves 200 and grants the same statements, but the document's JSON is serialized with a different whitespace convention, and the version's CreateDate is wrong. AWS serves the document indented with tab characters (URL-encoded %09) — e.g. for the S3 read-only policy, '{\n\t"Version": "2012-10-17",\n\t"Statement": [\n\t\t{...' — while the emulator serves the same JSON indented with two spaces per level (%20%20). Because Document is compared as the exact string AWS returns (the model defines it as the URL-encoded policy document), the re-indented form is a divergence for any client that hashes, diffs or byte-compares the document. The same step's PolicyVersion.CreateDate is expected '2023-08-10T21:31:39Z' and served '2021-08-16T18:19:38Z'.

Cause 4 of 4 (step task#68): the document matches but PolicyVersion.CreateDate is wrong: expected '2018-06-14T21:50:45Z', served '2018-06-14T22:44:49Z'. This is the per-version CreateDate in the catalog, independent of the policy-level CreateDate/UpdateDate.

Traces: iam-catalog-get-policy-version#task#2 (representative), #task#3, #task#14, #task#68. A companion issue filed in this same sweep covers GetPolicy on the same catalog (wrong PolicyId/DefaultVersionId/dates and missing Description).

## Evidence
All four clusters come from fixture iam-catalog-get-policy-version, operation GetPolicyVersion, service iam.

task#2 (cluster of 85 steps): status expected 200, got 404. $.GetPolicyVersionResponse missing — expected {'GetPolicyVersionResult': {'PolicyVersion': {'VersionId': 'v12', 'IsDefaultVersion': 'true', 'Document': '%7B%0A%09%22Version%22%3A%20%222012-10-17%22%2C%0A%09%22Statement%22%3A%20%5B%0A%09%09%7B%0A%09%09%09%22Effect%22%3A%20%22Allow%22%2C%0A%09%09%09%22NotAction%22%3A%20%5B%0A%09%09%09%09%22iam%3A%2A%22%2C%0A%09%09%09%09%22organizations%3A%2A%22%2C%0A%09%09%09%09%22account%3A%2A%22%0A%09%09%09%5D%2C%0A%09%09%09%22Resource%22%3A%20%22%2A%22%0A%09%09%7D%2C ... %7D', 'CreateDate': '2026-02-12T17:59:14Z'}}, 'ResponseMetadata': {'RequestId': '<shaped-not-asserted>'}}, got None. The emulator returned no response body for the version at all.

task#3 (cluster of 16 steps): status 200 vs 200. $.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.Document value_mismatch — AWS's recorded document is the URL-encoded JSON whose first statement is Sid 'ReadOnlyActionsGroup1' with the action list 'a4b:Get*', 'a4b:List*', 'a4b:Search*', 'access-analyzer:CheckAccessNotGranted', ... 'account:ListRegions', 'acm-pca:Describe*', 'acm:Get*', 'action-recommendations:ListRecommendedActions', 'agent-registry:GetDiscoverab...'; the emulator served a different document for the same VersionId.

task#14 (cluster of 22 steps): status 200 vs 200. PolicyVersion.Document value_mismatch — expected '%7B%0A%09%22Version%22%3A%20%222012-10-17%22%2C%0A%09%22Statement%22%3A%20%5B%0A%09%09%7B%0A%09%09%09%22Effect%22%3A%20%22Allow%22%2C%0A%09%09%09%22Action%22%3A%20%5B%0A%09%09%09%09%22s3%3AGet%2A%22%2C ... %7D' (tab-indented), got '%7B%0A%20%20%22Version%22%3A%20%222012-10-17%22%2C%0A%20%20%22Statement%22%3A%20%5B%0A%20%20%20%20%7B%0A%20%20%20%20%20%20%22Effect%22%3A%20%22Allow%22%2C ... %7D' (two-space-indented) — same statements, different serialization. PolicyVersion.CreateDate expected '2023-08-10T21:31:39Z', got '2021-08-16T18:19:38Z'.

task#68: status 200 vs 200. PolicyVersion.CreateDate expected '2018-06-14T21:50:45Z', got '2018-06-14T22:44:49Z'.

None of these are per-run values: for an AWS-managed policy the published version set, each version's document and its CreateDate are global constants of the AWS catalog. Request ids matched (shaped, not asserted) and are not part of this finding.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from that checkout.
2. Replay wire fixture iam-catalog-get-policy-version.
3. Step task#2 calls iam GetPolicyVersion for an arn:aws:iam::aws:policy/... managed policy with VersionId 'v12' (the version AWS marks default): the emulator answers HTTP 404 with no GetPolicyVersionResponse where AWS answers 200 with the document. The same refusal repeats across 85 steps of this fixture for other versions AWS publishes.
4. Step task#3 calls GetPolicyVersion for a version the emulator does have: compare $.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.Document against the recorded response — the URL-decoded action list differs from AWS's.
5. Step task#14: URL-decode both documents — the statements match but AWS indents with tabs and the emulator with two spaces; the same step's PolicyVersion.CreateDate is also wrong.
6. Step task#68: the document matches but PolicyVersion.CreateDate differs from the recorded value.
