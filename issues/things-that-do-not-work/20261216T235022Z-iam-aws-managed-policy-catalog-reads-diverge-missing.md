Issue-Source: trace-sweep-divergence
Issue-Trace: iam-aws-managed-policies-read-attachable-and-attach-to-own-role
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-aws-managed-policies-read-attachable-and-attach-to-own-role iam-catalog-get-policy iam-catalog-get-policy-version
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetPolicy|2xx->4xx|$.GetPolicyResponse
Issue-Key: iam|GetPolicy|2xx->4xx|status
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.Description
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.PolicyId
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.DefaultVersionId
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.UpdateDate
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.CreateDate
Issue-Key: iam|GetPolicyVersion|2xx->2xx|$.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.Document
Issue-Key: iam|GetPolicyVersion|2xx->4xx|$.GetPolicyVersionResponse
Issue-Key: iam|GetPolicyVersion|2xx->4xx|status
Issue-Key: iam|GetPolicyVersion|2xx->2xx|$.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.CreateDate
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 138ddd8cba22faca337dae9e1d28bf7095887a3f

# iam AWS-managed policy catalog reads diverge: missing entries, absent Description, minted ids and re-serialized documents

> _Note: this issue was identified against the code base at commit `138ddd8cba22faca337dae9e1d28bf7095887a3f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPolicy

## Description
The emulator answers reads of AWS-managed policies (arn:aws:iam::aws:policy/*) out of a synthesized catalog instead of mirroring AWS's: whole policies are absent, Policy.Description is never populated, PolicyId/DefaultVersionId/CreateDate/UpdateDate are minted locally, and the policy document is re-serialized in compact JSON rather than served as AWS stores it. 10 causes, all on GetPolicy/GetPolicyVersion for arn:aws:iam::aws:policy/* resources.

Cause 1 of 10: GetPolicy for an AWS-managed policy the catalog does not contain answers 404 instead of 200.
AWS: Smithy: GetPolicy input PolicyArn @required (arnType @length 20..2048); output Policy; modeled errors InvalidInputException (InvalidInput/400), NoSuchEntityException (NoSuchEntity/404), ServiceFailureException. The recording shows AWS answering HTTP 200 with GetPolicyResult.Policy for arn:aws:iam::aws:policy/CloudWatchLambdaInsightsExecutionRolePolicy (Path '/', IsAttachable 'true', PolicyName 'CloudWatchLambdaInsightsExecutionRolePolicy', Description 'Policy required for the Lambda Insights Extension'). Every policy AWS publishes in the managed catalog is readable by any account.
Emulator: HTTP 404 and no GetPolicyResponse body at all.
Why: a client that attaches or inspects an AWS-managed policy by ARN cannot read it; every managed policy outside the emulator's short table looks deleted, and attach-then-read flows fail at the read.
Fix: the GetPolicy handler's managed-policy catalog lookup and the seeded managed-policy catalog in IAM state.
Traces: iam-aws-managed-policies-read-attachable-and-attach-to-own-role#task#2 (cluster also covers task#3, task#5).

Cause 2 of 10: GetPolicy omits Policy.Description and mints a different Policy.PolicyId for the full-access AWS-managed policy.
AWS: Smithy: Policy.Description targets policyDescriptionType @length 0..1000 and its doc states the element IS included in the GetPolicy response; Policy.PolicyId is idType @length 16..128 @pattern ^[\w]+$ and is AWS's stable identifier for the policy. The recording shows Description 'Provides full access to AWS services and resources.' and a stable ANPA… PolicyId.
Emulator: Description is absent from GetPolicyResult.Policy entirely, and PolicyId is a locally generated ANPA… value that does not match the catalog's stable id.
Why: a client that renders or matches managed-policy metadata (console-like listings, policy pickers, drift checks keyed on PolicyId) sees an undescribed policy with an unstable identity.
Fix: the managed-policy catalog entries behind the GetPolicy serializer (Description must be stored and emitted; PolicyId must come from the catalog, not be minted).
Traces: iam-catalog-get-policy#task#1 (cluster also covers task#13, task#22).

Cause 3 of 10: GetPolicy serves stale UpdateDate/DefaultVersionId plus a minted PolicyId and no Description for the read-only AWS-managed policy.
AWS: Smithy: Policy.UpdateDate/CreateDate are dateType timestamps, DefaultVersionId is policyVersionIdType @pattern ^v[1-9][0-9]*(\.[A-Za-z0-9-]*)?$, Description as above. Recorded behavior: the catalog entry carries the current revision's version id and update instant and Description 'Provides read-only access to AWS services and resources.'
Emulator: UpdateDate and DefaultVersionId are those of a much older revision of the policy, PolicyId is minted, Description is missing.
Why: clients that pin or compare a managed policy's default version (to fetch the right document) resolve the wrong version id.
Fix: same managed-policy catalog data behind the GetPolicy handler.
Traces: iam-catalog-get-policy#task#2 (cluster also covers task#3, task#7, task#9, task#14).

Cause 4 of 10: GetPolicy serves a stale UpdateDate and minted PolicyId with no Description for the S3 console full-access AWS-managed policy.
AWS: same modeled members as cause 3; the recording shows Description 'Provides full access to all buckets via the AWS Management Console.' and the catalog's own UpdateDate/PolicyId.
Emulator: UpdateDate is an earlier instant, PolicyId is minted, Description missing.
Why: as cause 3 — managed-policy metadata is not trustworthy for any client that reads it.
Fix: managed-policy catalog data behind GetPolicy.
Traces: iam-catalog-get-policy#task#4 (cluster also covers task#5, task#8, task#21).

Cause 5 of 10: GetPolicy serves stale CreateDate, UpdateDate and DefaultVersionId with a minted PolicyId and no Description for the SSM managed-instance core policy.
AWS: Policy.CreateDate/UpdateDate (dateType), DefaultVersionId, Description as modeled above; the recording shows DefaultVersionId 'v2', a CreateDate distinct from UpdateDate, and Description 'The policy for Amazon EC2 Role to enable AWS Systems Manager service core functionality.'
Emulator: CreateDate equals UpdateDate (a single seeded instant), DefaultVersionId is the first version, PolicyId is minted, Description missing.
Why: a client cannot tell that the policy has been revised, and GetPolicyVersion on the default version returns a different document than AWS's current default.
Fix: managed-policy catalog data behind GetPolicy (per-policy create/update instants and default version).
Traces: iam-catalog-get-policy#task#6 (cluster also covers task#11, task#15, task#16, task#17, task#18, task#19).

Cause 6 of 10: GetPolicy serves off-by-minutes CreateDate/UpdateDate and a minted PolicyId with no Description for the ECR read-only policy.
AWS: as modeled above; the recording shows the catalog's own CreateDate/UpdateDate instants and Description 'Provides read-only access to Amazon EC2 Container Registry repositories.'
Emulator: both timestamps differ from the catalog's, PolicyId is minted, Description missing.
Why: timestamp-based comparisons against the published catalog never agree.
Fix: managed-policy catalog data behind GetPolicy.
Traces: iam-catalog-get-policy#task#10 (cluster also covers task#12).

Cause 7 of 10: GetPolicy omits Policy.Description for the CloudWatch Logs write policy (all other members agree).
AWS: Smithy: Policy.Description is returned by GetPolicy; the recording shows 'Provides write permissions to CloudWatch Logs.'
Emulator: the Description member is absent from the response.
Why: the member is simply never serialized for catalog policies, so no client can read a managed policy's description.
Fix: the GetPolicy serializer / catalog entry for Description.
Traces: iam-catalog-get-policy#task#20.

Cause 8 of 10: GetPolicyVersion re-serializes the policy document instead of returning AWS's stored text.
AWS: Smithy: PolicyVersion.Document (policyDocumentType @length 1..131072) documents that the document is returned URL-encoded per RFC 3986; AWS returns the stored document byte-for-byte, i.e. the catalog's pretty-printed JSON (two-space indentation and newlines, URL-encoded as %0A/%20).
Emulator: the same statement re-serialized as compact JSON with no whitespace (no %0A/%20 sequences at all).
Why: a client that hashes, diffs or displays the policy document (document-equality checks against the published managed policy) never matches AWS, even though the parsed JSON is equivalent.
Fix: the GetPolicyVersion handler must store and return the catalog document text verbatim rather than round-tripping it through a JSON serializer.
Traces: iam-catalog-get-policy-version#task#1 (cluster also covers task#9, task#16, task#20, task#22-27, task#32, task#47, task#57, task#114, task#115).

Cause 9 of 10: GetPolicyVersion answers 404 for AWS-managed policies missing from the catalog — the single largest cluster (89 affected steps).
AWS: Smithy: GetPolicyVersion input PolicyArn @required, VersionId @required @pattern ^v[1-9][0-9]*(\.[A-Za-z0-9-]*)?$; errors NoSuchEntityException (NoSuchEntity/404). The recording shows AWS answering 200 with GetPolicyVersionResult.PolicyVersion (VersionId, IsDefaultVersion, the URL-encoded Document and CreateDate) for the requested managed policy ARN and version.
Emulator: HTTP 404 with no GetPolicyVersionResponse body.
Why: the document of most AWS-managed policies cannot be fetched at all, so any client resolving a managed policy's permissions (policy simulators, least-privilege tooling, attach-then-inspect flows) fails.
Fix: the seeded managed-policy catalog and the GetPolicyVersion handler's lookup.
Traces: iam-catalog-get-policy-version#task#2 (cluster covers 89 steps of that fixture).

Cause 10 of 10: GetPolicyVersion returns a compact document AND a stale CreateDate for the S3 full-access policy version.
AWS: PolicyVersion.Document (stored pretty-printed, URL-encoded) and PolicyVersion.CreateDate (dateType) come from the catalog entry for that version.
Emulator: document re-serialized compactly (see cause 8) and CreateDate set to a different, earlier instant than the catalog version's.
Why: both the document text and the version's creation instant disagree with AWS for the same version id.
Fix: managed-policy catalog version records behind GetPolicyVersion.
Traces: iam-catalog-get-policy-version#task#13 (cluster also covers task#14, task#28-30, task#33, task#34, task#36, task#38-40, task#44, task#49, task#58, task#63, task#67, task#68, task#72, task#81, task#88, task#94, task#100, task#108, task#112, task#127).

Related open issues that do NOT cover these steps: 20261211T194948Z-iam-aws-managed-policy-catalog-and-service-last-accessed.md carries replay keys only for ListPolicies and GetServiceLastAccessedDetails, and 20261215T164639Z-iam-listpolicies-serves-stale-metadata-for-the-service.md only for ListPolicies; the GetPolicy/GetPolicyVersion clusters above are reported unowned by the replay.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (emulator_up=true, 3019 steps, 209 mismatched):

Cause 1 — iam-aws-managed-policies-read-attachable-and-attach-to-own-role#task#2, GetPolicy: status expected 200, got 404; $.GetPolicyResponse missing (expected GetPolicyResult.Policy with PolicyName 'CloudWatchLambdaInsightsExecutionRolePolicy', Arn 'arn:aws:iam::aws:policy/CloudWatchLambdaInsightsExecutionRolePolicy', Path '/', IsAttachable 'true', Description 'Policy required for the Lambda Insights Extension').
Cause 2 — iam-catalog-get-policy#task#1: $.GetPolicyResponse.GetPolicyResult.Policy.PolicyId expected 'ANPAIWMBCKSKIEE64ZLYK', got 'ANPAKD6NWQJZT4YPMLRVC'; .Description expected 'Provides full access to AWS services and resources.', got None.
Cause 3 — iam-catalog-get-policy#task#2: UpdateDate expected '2026-12-09T14:47:06Z', got '2025-11-03T18:12:44Z'; DefaultVersionId expected 'v193', got 'v116'; PolicyId expected 'ANPAILL3HVNFSB6DCOWYQ', got 'ANPAMT7QZJWKP4VNHLYRB'; Description expected 'Provides read-only access to AWS services and resources.', got None.
Cause 4 — iam-catalog-get-policy#task#4: UpdateDate expected '2021-09-27T20:16:37Z', got '2021-08-16T18:14:00Z'; PolicyId expected 'ANPAIFIR6V6BVTRAHWINE', got 'ANPAPL7VQZKMW3TJNHBDY'; Description expected 'Provides full access to all buckets via the AWS Management Console.', got None.
Cause 5 — iam-catalog-get-policy#task#6: UpdateDate expected '2019-05-23T16:54:21Z', got '2017-08-14T19:32:43Z'; DefaultVersionId expected 'v2', got 'v1'; CreateDate expected '2019-03-15T17:22:12Z', got '2017-08-14T19:32:43Z'; PolicyId expected 'ANPAIXSHM2BNB2D3AXXRU', got 'ANPAWT3JQZMKV5PNHLRBD'; Description expected 'The policy for Amazon EC2 Role to enable AWS Systems Manager service core functionality.', got None.
Cause 6 — iam-catalog-get-policy#task#10: UpdateDate expected '2019-12-10T20:56:32Z', got '2019-12-10T20:51:32Z'; CreateDate expected '2015-12-21T17:04:15Z', got '2015-12-21T17:06:46Z'; PolicyId expected 'ANPAIFYZPA37OOHVIH7KQ', got 'ANPAJ4ZMKQWT7VPNHLRDB'; Description expected 'Provides read-only access to Amazon EC2 Container Registry repositories.', got None.
Cause 7 — iam-catalog-get-policy#task#20: Description expected 'Provides write permissions to CloudWatch Logs.', got None.
Cause 8 — iam-catalog-get-policy-version#task#1: PolicyVersion.Document expected '%7B%0A%20%20%22Version%22%3A%20%222012-10-17%22%2C%0A%20%20%22Statement%22%3A%20%5B%0A…%7D' (pretty-printed, %0A newlines and %20 indentation), got '%7B%22Version%22%3A%222012-10-17%22%2C%22Statement%22%3A%5B%7B%22Effect%22%3A%22Allow%22%2C%22Action%22%3A%22%2A%22%2C%22Resource%22%3A%22%2A%22%7D%5D%7D' (compact).
Cause 9 — iam-catalog-get-policy-version#task#2: status expected 200, got 404; $.GetPolicyVersionResponse missing (expected PolicyVersion with VersionId 'v12', IsDefaultVersion 'true', the URL-encoded document and CreateDate); affected_count 89.
Cause 10 — iam-catalog-get-policy-version#task#13: Document expected pretty-printed form, got compact form; PolicyVersion.CreateDate expected '2021-09-27T20:16:37Z', got '2021-08-16T18:14:00Z'.

(Dates, ids and generated values above are the recorded examples of each divergence class, not the requirement; the requirement is that the member comes from AWS's managed-policy catalog entry and that the document text is returned as stored.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture iam-aws-managed-policies-read-attachable-and-attach-to-own-role, step task#2 — GetPolicy with PolicyArn arn:aws:iam::aws:policy/CloudWatchLambdaInsightsExecutionRolePolicy; AWS answers 200 with the policy, the emulator answers 404.
3. Causes 2-7: replay fixture iam-catalog-get-policy, steps task#1, task#2, task#4, task#6, task#10, task#20 — GetPolicy on AWS-managed policy ARNs; compare Policy.Description (absent), Policy.PolicyId, Policy.DefaultVersionId, Policy.CreateDate and Policy.UpdateDate with the recorded response.
4. Causes 8 and 10: replay fixture iam-catalog-get-policy-version, steps task#1 and task#13 — GetPolicyVersion on an AWS-managed policy's default version; compare PolicyVersion.Document (compact vs stored pretty-printed, URL-encoded) and PolicyVersion.CreateDate.
5. Cause 9: replay fixture iam-catalog-get-policy-version, step task#2 — GetPolicyVersion on an AWS-managed policy ARN absent from the emulator's catalog; AWS answers 200, the emulator answers 404 (89 steps of that fixture behave this way).
