Issue-Source: trace-sweep-divergence
Issue-Trace: eks-create-access-entry-tag-map-count-edge
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eks-create-access-entry-tag-map-count-edge eks-create-capability-tag-count-edge eks-create-pod-identity-association-tag-count-edge node-group-create-tag-count-edge eks-update-addon-resolve-conflicts-enum-edge
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks|CreateAccessEntry|4xx->4xx|$.message
Issue-Key: eks|CreateAccessEntry|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: eks|CreateAccessEntry|4xx->4xx|status
Issue-Key: eks|CreateCapability|4xx->4xx|$.message
Issue-Key: eks|CreateCapability|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: eks|CreateCapability|4xx->4xx|status
Issue-Key: eks|CreatePodIdentityAssociation|4xx->4xx|$.message
Issue-Key: eks|CreatePodIdentityAssociation|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: eks|CreatePodIdentityAssociation|4xx->4xx|status
Issue-Key: eks|CreateNodegroup|4xx->4xx|$.message
Issue-Key: eks|CreateNodegroup|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: eks|CreateNodegroup|4xx->4xx|status
Issue-Key: eks|UpdateAddon|4xx->4xx|$.clusterName
Issue-Key: eks|UpdateAddon|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 942b98dfc0f40e999d61621659ed6f0246a1311c

# eks cluster-scoped writes skip tag-count validation and mis-render ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `942b98dfc0f40e999d61621659ed6f0246a1311c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccessEntry

## Description
Five net-new causes sharing one fault: EKS cluster-scoped write handlers resolve the path cluster before they validate the request body, so a request that violates a request-level constraint against an absent cluster is answered with a 404 cluster-not-found instead of AWS's 400 constraint refusal — and the not-found body they emit is itself not AWS's.

Cause 1 of 5 — CreateAccessEntry with an over-limit tag map (fixture eks-create-access-entry-tag-map-count-edge, step task#1).
AWS: Smithy: CreateAccessEntry.tags targets TagMap with @length {min: 1, max: 50}; modeled error ResourceLimitExceededException (httpError 400). The recording shows AWS refusing the request with HTTP 400 and message 'The resultant tag set must not have more than 50 user tags.' even though the named cluster does not exist — i.e. the tag-count constraint is evaluated before the cluster is resolved. The entire sentence is fixed text; its only variable part is the limit 50, which is the member's modeled @length max.
Emulator: HTTP 404 with x-amzn-errortype 'ResourceNotFoundException' and message 'No cluster found for name: <clusterName>.' — the cluster lookup ran first and the tag map was never inspected.
Why: a client probing its tag budget is told the cluster is missing rather than that it exceeded the 50-user-tag limit; it retries against a cluster it believes absent instead of trimming tags, and retry logic keyed on 400-vs-404 classes treats a permanent request defect as a missing-resource condition. The tag limit is also never enforced on this path at all, so an over-limit tag map on an existing cluster is silently accepted.
Fix: CreateAccessEntry's input validation — evaluate the TagMap @length bound (and emit ResourceLimitExceededException) before resolving clusterName in the handler.
Traces: eks-create-access-entry-tag-map-count-edge#task#1.

Cause 2 of 5 — CreateCapability with an over-limit tag map (fixture eks-create-capability-tag-count-edge, step task#1).
AWS: Smithy: CreateCapability.tags targets TagMap with @length {min: 1, max: 50}; modeled error ResourceLimitExceededException (httpError 400). Recorded: HTTP 400, message 'The resultant tag set must not have more than 50 user tags.' against a cluster that does not exist.
Emulator: HTTP 404, x-amzn-errortype 'ResourceNotFoundException', message 'No cluster found for name: <clusterName>.'
Why: same as Cause 1 — wrong status class, wrong error code, and the tag ceiling is unenforced.
Fix: CreateCapability's input validation, same ordering.
Traces: eks-create-capability-tag-count-edge#task#1.

Cause 3 of 5 — CreatePodIdentityAssociation with an over-limit tag map (fixture eks-create-pod-identity-association-tag-count-edge, step task#1).
AWS: Smithy: CreatePodIdentityAssociation.tags targets TagMap with @length {min: 1, max: 50}; modeled error ResourceLimitExceededException (httpError 400). Recorded: HTTP 400, message 'The resultant tag set must not have more than 50 user tags.'
Emulator: HTTP 404, 'ResourceNotFoundException', 'No cluster found for name: <clusterName>.'
Why: same as Cause 1.
Fix: CreatePodIdentityAssociation's input validation, same ordering.
Traces: eks-create-pod-identity-association-tag-count-edge#task#1.

Cause 4 of 5 — CreateNodegroup with an over-limit tag map (fixture node-group-create-tag-count-edge, step task#1).
AWS: Smithy: CreateNodegroup.tags targets TagMap with @length {min: 1, max: 50}; modeled error ResourceLimitExceededException (httpError 400). Note CreateNodegroup does NOT bind ResourceNotFoundException at all, so a 404 is not even a modeled outcome for this operation. Recorded: HTTP 400, message 'The resultant tag set must not have more than 50 user tags.'
Emulator: HTTP 404, 'ResourceNotFoundException', 'No cluster found for name: <clusterName>.' — an error shape the operation does not model.
Why: a generated SDK client for CreateNodegroup has no ResourceNotFoundException branch to catch, so the refusal deserialises as an unmodeled/unknown error and escapes the caller's handling entirely, on top of the unenforced tag ceiling.
Fix: CreateNodegroup's input validation and its error-shape selection — the operation must not emit ResourceNotFoundException, and must evaluate the TagMap bound before cluster resolution.
Traces: node-group-create-tag-count-edge#task#1.

Cause 5 of 5 — UpdateAddon's not-found body on an absent cluster (fixture eks-update-addon-resolve-conflicts-enum-edge, step task#1).
AWS: Smithy: UpdateAddon models ResourceNotFoundException (httpError 404) whose members are the optional clusterName, nodegroupName, fargateProfileName, addonName, subscriptionId and message. The recording shows HTTP 404 with message 'The requested resource does not exist.' and NO clusterName member populated: on this path AWS emits the generic sentence and leaves the resource-identifying members absent. The whole sentence is fixed text — it interpolates nothing from the request.
Emulator: HTTP 404 (status correct) with message 'No cluster found for name: <clusterName>.' and the clusterName member populated with the requested cluster.
Why: the message is the only thing distinguishing EKS's not-found conditions, and a client matching AWS's sentence does not recognise this one; the extra populated clusterName also makes the emulator's body structurally different from AWS's, so consumers that branch on which identifying member is present (cluster vs nodegroup vs addon scope) mis-attribute the failure. This same wrong sentence is what Causes 1-4 emit, so it is one shared renderer.
Fix: the EKS ResourceNotFoundException serializer/renderer — emit the fixed sentence 'The requested resource does not exist.' and stop populating clusterName on this path.
Traces: eks-update-addon-resolve-conflicts-enum-edge#task#1.

## Evidence
1. CreateAccessEntry (eks-create-access-entry-tag-map-count-edge#task#1): status expected 400, got 404; $.message expected 'The resultant tag set must not have more than 50 user tags.', got 'No cluster found for name: sim2real-probe-eks-absent-c40fd349.'; $headers.x-amzn-errortype got 'ResourceNotFoundException' where AWS returned a 400-class error.
2. CreateCapability (eks-create-capability-tag-count-edge#task#1): status expected 400, got 404; $.message expected 'The resultant tag set must not have more than 50 user tags.', got 'No cluster found for name: sim2real-probe-eks-nocl-820e3096.'; x-amzn-errortype 'ResourceNotFoundException'.
3. CreatePodIdentityAssociation (eks-create-pod-identity-association-tag-count-edge#task#1): status expected 400, got 404; $.message expected 'The resultant tag set must not have more than 50 user tags.', got 'No cluster found for name: sim2real-probe-eks-nocluster-8b8fe72a.'; x-amzn-errortype 'ResourceNotFoundException'.
4. CreateNodegroup (node-group-create-tag-count-edge#task#1): status expected 400, got 404; $.message expected 'The resultant tag set must not have more than 50 user tags.', got 'No cluster found for name: sim2real-probe-eks-missing-72575ecf.'; x-amzn-errortype 'ResourceNotFoundException' — a shape CreateNodegroup does not model.
5. UpdateAddon (eks-update-addon-resolve-conflicts-enum-edge#task#1): status 404 matches; $.message expected 'The requested resource does not exist.', got 'No cluster found for name: sim2real-probe-eks-45f7e779.'; $.clusterName expected absent, got the requested cluster name.

(The cluster names above are per-run probe names from the recordings and are not part of the requirement; the message templates are.)

Model grounding (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model/com-amazonaws-eks-awswesleyfrontend.json): CreateAccessEntry/CreateCapability/CreatePodIdentityAssociation/CreateNodegroup each declare tags: TagMap with @length {min:1,max:50} and bind ResourceLimitExceededException (httpError 400); CreateNodegroup binds no ResourceNotFoundException; ResourceNotFoundException's members are all optional.

## Steps to Reproduce
1. Boot the emulator from this checkout. Do not create any cluster.
2. POST /clusters/<absent-cluster>/access-entries with a principalArn and a tags map of 51 entries -> AWS: 400 'The resultant tag set must not have more than 50 user tags.'; emulator: 404 ResourceNotFoundException 'No cluster found for name: <absent-cluster>.'
3. POST /clusters/<absent-cluster>/capabilities with the required capabilityName/type/roleArn/deletePropagationPolicy and 51 tags -> same divergence.
4. POST /clusters/<absent-cluster>/pod-identity-associations with namespace/serviceAccount/roleArn and 51 tags -> same divergence.
5. POST /clusters/<absent-cluster>/node-groups with nodegroupName/subnets/nodeRole and 51 tags -> same divergence, and note ResourceNotFoundException is unmodeled for this operation.
6. POST /clusters/<absent-cluster>/addons/<addon>/update with resolveConflicts set -> status 404 is right, but the body carries 'No cluster found for name: ...' plus a populated clusterName instead of AWS's bare 'The requested resource does not exist.'
7. Repeat steps 2-5 against an EXISTING cluster with 51 tags to see that the tag ceiling is never enforced.
