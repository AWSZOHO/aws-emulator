Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: accessanalyzer__cloudtrail.start-policy-generation-access-role-without-get-trail-rejected
Issue-Key: accessanalyzer__cloudtrail.start-policy-generation-access-role-without-get-trail-rejected|_refusal#24|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.accessanalyzer#AccessAnalyzer com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# StartPolicyGeneration accepts a CloudTrail access role that cannot call cloudtrail:GetTrail

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartPolicyGeneration

## Description
Cause 1 of 1: StartPolicyGeneration performs no validation of the cloudTrailDetails.accessRole against the trails it names.

AWS: StartPolicyGeneration assumes the supplied accessRole and calls cloudtrail:GetTrail on every ARN in cloudTrailDetails.trails before it starts a job. When the role's identity-based policy does not allow cloudtrail:GetTrail on the named trail, the call is refused with ValidationException (Smithy: StartPolicyGeneration errors include ValidationException, client error, HTTP 400) and no policy generation is created. The message is a fixed template whose variable parts come from the request and from the service's own assumed-role session: "Validation error occurred while calling cloudtrail:GetTrail: User: arn:aws:sts::<account>:assumed-role/<accessRole name>/<session uuid> is not authorized to perform: cloudtrail:GetTrail on resource: <cloudTrailArn> because no identity-based policy allows the cloudtrail:GetTrail action". The fixed text is everything but <account>, <accessRole name>, <session uuid> and <cloudTrailArn>; the session id is a service-generated UUID, so only its shape is a requirement.

Emulator: the call succeeds — HTTP 200 with a jobId body ({'jobId': '<uuid>'}) — and a policy generation is left behind for the principal, so the follow-on ListPolicyGenerations assertion would also see a job AWS never creates.

Why: a client that relies on Access Analyzer rejecting an under-permissioned access role sees a job accepted that can never read the trail. Permission-shape tests and any flow that treats a 200 as proof that the access role is usable are silently wrong.

Fix: the StartPolicyGeneration handler's validation — evaluate the accessRole against the named trails (cloudtrail:GetTrail) before accepting, and return ValidationException/400 with the message above, creating nothing.

Traces: accessanalyzer__cloudtrail.start-policy-generation-access-role-without-get-trail-rejected.

## Evidence
Expected: ClientError ValidationException, message "Validation error occurred while calling cloudtrail:GetTrail: User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: cloudtrail:GetTrail on resource: <trail ARN> because no identity-based policy allows the cloudtrail:GetTrail action"; ListPolicyGenerations then empty.
Actual: 200 OK, body {'jobId': '2cd7c62d-...'} (AssertionError: expected a refusal, the call succeeded).

## Steps to Reproduce
1. Create a CloudTrail trail on a bucket it may write to.
2. Create an IAM role trusted by access-analyzer.amazonaws.com whose inline policy grants the S3 reads but NOT cloudtrail:GetTrail.
3. Call accessanalyzer StartPolicyGeneration with policyGenerationDetails.principalArn = that role and cloudTrailDetails.accessRole = that role, naming the trail ARN.
4. Observe a 200 with a jobId instead of ValidationException.
