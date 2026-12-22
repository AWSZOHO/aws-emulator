Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.lifecycle-preview-higher-priority-rule-shields-its-images-from-a-lower-rule
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.lifecycle-preview-higher-priority-rule-shields-its-images-from-a-lower-rule|_preview#8|AssertionError|raise AssertionError(f"preview still {status!r} after {budget:.0f}s")
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# ECR lifecycle policy preview never settles: GetLifecyclePolicyPreview stays IN_PROGRESS and serves no previewResults/appliedRulePriority

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLifecyclePolicyPreview

## Description
One net-new cause, in ECR's lifecycle-policy-preview read path.

Cause 1 of 1: a lifecycle policy preview started with StartLifecyclePolicyPreview is never evaluated — GetLifecyclePolicyPreview answers status IN_PROGRESS and carries no previewResults, so the priority semantics of a lifecycle policy can never be read back.

AWS: Smithy: StartLifecyclePolicyPreview returns {registryId, repositoryName, lifecyclePolicyText, status: LifecyclePolicyPreviewStatus}; GetLifecyclePolicyPreview (paginated on previewResults/nextToken) returns {status, previewResults: LifecyclePolicyPreviewResult[], summary: LifecyclePolicyPreviewSummary}. LifecyclePolicyPreviewStatus is the enum IN_PROGRESS|COMPLETE|EXPIRED|FAILED, i.e. a started preview is a job that reaches a terminal state; each LifecyclePolicyPreviewResult carries imageDigest, imageTags, imagePushedAt, action.type (ImageActionType, EXPIRE for an expire rule) and appliedRulePriority (LifecyclePolicyRulePriority, @range min 1) — "the priority of the applied rule". AWS evaluates the rules in priority order and an image whose tags match a HIGHER-priority rule's tagPatternList is never expired by a lower-priority rule, so swapping two rules' rulePriority values changes both which digests appear in previewResults and the appliedRulePriority reported for them (documented at AmazonECR/latest/userguide/LifecyclePolicies.html and lifecycle_policy_examples.html). A preview of a three-image repository settles within seconds on AWS.

Emulator: GetLifecyclePolicyPreview answers status 'IN_PROGRESS' for a repository whose preview was just started over a policy of two tagged imageCountMoreThan/expire rules, and returns no previewResults, so the check cannot read a single appliedRulePriority. Replayed assertion: "preview still 'IN_PROGRESS' after -3s" — the emulator's answer to the first (and in this replay the only) GetLifecyclePolicyPreview page was IN_PROGRESS with an empty previewResults list. Caveat to be honest about the evidence: this replay's poll window computed to zero (the check reserves the last 60s of the run budget, so `budget` came out negative and no further poll was made), so what is recorded is one IN_PROGRESS answer rather than an observed timeout. Hypothesis: consistent with the already-open 20261024T014332Z-ecr-asynchronous-effects-never-occur-and-several-enforcement.md (that issue does NOT cover lifecycle preview — it lists no lifecycle-preview check), the preview is registered but never evaluated, so it never leaves IN_PROGRESS. The sibling open issue 20261217T001232Z-ecr-control-plane-refusals-are-emulator-worded-or.md covers only the echo/refusal wording of StartLifecyclePolicyPreview, not the job ever completing. A fixer should confirm by polling GetLifecyclePolicyPreview for longer than the harness window.

Why: a client that uses a lifecycle preview as the dry-run before putting a lifecycle policy — exactly what the preview exists for — can never obtain a verdict: it polls a status that never becomes COMPLETE, gets no expiring digests and no appliedRulePriority, and therefore cannot tell whether a rule ordering would delete the images it means to keep. Any tooling that gates PutLifecyclePolicy on a preview hangs until its own timeout.

Fix: the lifecycle-preview evaluation behind StartLifecyclePolicyPreview and the GetLifecyclePolicyPreview handler — the preview job must evaluate the submitted (or stored) policy against the repository's images in rulePriority order, record per-image action.type and appliedRulePriority, populate summary.expiringImageTotalCount, and move status to COMPLETE (or FAILED); the preview must not expire real images.

Traces: ecr.lifecycle-preview-higher-priority-rule-shields-its-images-from-a-lower-rule.

## Evidence
Cause 1 — check ecr.lifecycle-preview-higher-priority-rule-shields-its-images-from-a-lower-rule, mismatch:
  File "check_ecr_lifecycle_preview_higher_priority_rule_shields_its_images_from_a_lower_rule.py", line 147, in run
    gold_first = _preview(ctx, ecr, repo, [_rule(1, "gold*"), _rule(2, "alpha*")])
  File "...", line 107, in _preview
    raise AssertionError(f"preview still {status!r} after {budget:.0f}s")
  AssertionError: preview still 'IN_PROGRESS' after -3s
The paginated GetLifecyclePolicyPreview answer used by the poll reported status='IN_PROGRESS' with previewResults empty.
Expected (AWS): status reaches 'COMPLETE' and previewResults names, for rules [{rulePriority:1, tagPatternList:["gold*"]}, {rulePriority:2, tagPatternList:["alpha*"]}] over three images tagged (gold-1,alpha-1), (gold-2,alpha-2), (alpha-3) with countType imageCountMoreThan/countNumber 1 and action expire, exactly the oldest gold image with appliedRulePriority 1 and action.type 'EXPIRE'; with the two priorities swapped the same preview names the two oldest alpha-matching images, both with appliedRulePriority 1. The digests, tags and repository name above are this run's values filling that template — the requirement is the priority-ordered selection and the terminal status, not those literals.

## Steps to Reproduce
1. ecr.create_repository(repositoryName=R).
2. Push three single-layer OCI images via initiate_layer_upload / upload_layer_part / complete_layer_upload / put_image, tagged (gold-1, alpha-1), (gold-2, alpha-2) and (alpha-3), oldest first.
3. ecr.start_lifecycle_policy_preview(repositoryName=R, lifecyclePolicyText=json with rules [{rulePriority:1, selection:{tagStatus:'tagged', tagPatternList:['gold*'], countType:'imageCountMoreThan', countNumber:1}, action:{type:'expire'}}, {rulePriority:2, ... tagPatternList:['alpha*'] ...}]).
4. Poll ecr.get_paginator('get_lifecycle_policy_preview').paginate(repositoryName=R) for well over the 60s harness window and inspect page['status'] and page['previewResults'].
Observed: status stays 'IN_PROGRESS' with no previewResults. Expected: status 'COMPLETE' with one result per expiring image, each carrying action.type 'EXPIRE' and appliedRulePriority.
5. Repeat step 3 with the two rulePriority values swapped and confirm the expiring set and appliedRulePriority change accordingly, and that describe_images still lists all three images (a preview must expire nothing).
