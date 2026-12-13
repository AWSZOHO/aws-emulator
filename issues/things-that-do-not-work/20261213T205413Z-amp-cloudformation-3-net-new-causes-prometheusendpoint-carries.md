Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amp__cloudformation.deploy-aps-workspace-round-trip-then-alias-update-and-stack-delete amp__cloudformation.deploy-aps-resource-policy-grants-query-to-policyless-role-denied-without amp__cloudformation.deploy-aps-resource-policy-round-trip-then-child-and-stack-delete amp__cloudformation.deploy-rule-groups-namespace-round-trip-then-child-and-stack-delete
Issue-Key: amp__cloudformation.deploy-aps-workspace-round-trip-then-alias-update-and-stack-delete|run#19|AssertionError|assert out["Endpoint"] == endpoint and endpoint.startswith("https://") and endpoint.endswith(
Issue-Key: amp__cloudformation.deploy-aps-resource-policy-grants-query-to-policyless-role-denied-without|run#17|AssertionError|assert out[f"{key}Endpoint"].endswith(f"/workspaces/{out[key + 'Id']}/"), (
Issue-Key: amp__cloudformation.deploy-aps-resource-policy-round-trip-then-child-and-stack-delete|run#21|AssertionError|assert _REVISION.fullmatch(revision), (
Issue-Key: amp__cloudformation.deploy-rule-groups-namespace-round-trip-then-child-and-stack-delete|run#28|AssertionError|assert got == want, f"DescribeRuleGroupsNamespace read {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.amp#AmazonPrometheusService
Issue-Trace-Services: com.amazonaws.amp#AmazonPrometheusService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e7c2f1f487b5a4eb6e48cb525e98f57fef943e76

# amp__cloudformation: 3 net-new causes — prometheusEndpoint carries a trailing api/v1/ segment, resource-policy revisionId is a UUID, and CloudFormation stamps no aws:cloudformation:* system tags on a provisioned AWS::APS::RuleGroupsNamespace

> _Note: this issue was identified against the code base at commit `e7c2f1f487b5a4eb6e48cb525e98f57fef943e76`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeWorkspace

## Description
Three independent root causes surfaced by the APS CloudFormation deploy checks. They are separate work items and must all be closed before this issue is submitted.

Cause 1 of 3: the published Prometheus endpoint is one path level too deep — it ends in `/workspaces/<workspaceId>/api/v1/` instead of `/workspaces/<workspaceId>/`.
AWS: recorded behavior only for the exact shape. Smithy: `WorkspaceDescription$prometheusEndpoint` is a plain String with no @pattern, documented with the prose example `https://aps-workspaces.<region>.amazonaws.com/workspaces/ws-example1-1234-abcd-5678-ef90abcd1234/api/v1/` — an example, not a constraint. The recordings show the announced value ending at the workspace id with a trailing slash: it is the workspace's BASE url, and the Prometheus HTTP paths are what a client appends to it (the recorded data-plane callers build the query URL as `<prometheusEndpoint>api/v1/query` and the rules URL as `<prometheusEndpoint>api/v1/rules?file[]=<namespace>`). CloudFormation's `Fn::GetAtt <Workspace>.PrometheusEndpoint` returns the same string DescribeWorkspace reports.
Emulator: both DescribeWorkspace and Fn::GetAtt return `<scheme>://<authority>/workspaces/<workspaceId>/api/v1/` — the two agree with each other, so the value is minted once, in amp's `prometheus_endpoint` (service-com-amazonaws-amp-amazonprometheusservice/src/state.rs:1777, path from `workspace_prometheus_path`), which deliberately appends the documented example's `api/v1/`.
Why: a client that composes the Prometheus API URL the way AWS's own clients do (remote_write target, Grafana datasource, the rules/query API) requests `/workspaces/<id>/api/v1/api/v1/query` and never reaches the served route; conversely a client that uses the announced string verbatim as a query endpoint is relying on a path AWS does not publish. The host:port in the observed value is environment-specific and is NOT part of this finding — only the trailing path segment is.
Fix: amp's workspace endpoint derivation (state.rs `prometheus_endpoint` / `workspace_prometheus_path`); the served data-plane routes must remain under `<announced endpoint>api/v1/*` so following the announced URL plus the documented suffix lands on the served route.
Traces: amp__cloudformation.deploy-aps-workspace-round-trip-then-alias-update-and-stack-delete, amp__cloudformation.deploy-aps-resource-policy-grants-query-to-policyless-role-denied-without.

Cause 2 of 3: DescribeResourcePolicy/PutResourcePolicy mint `revisionId` as a UUID instead of a decimal integer string.
AWS: recorded behavior only. Smithy: `DescribeResourcePolicyResponse$revisionId` and `PutResourcePolicyResponse$revisionId` are required `String` with no @pattern, documented "The revision ID of the current resource-based policy."; `PutResourcePolicyRequest$revisionId` documents the sentinel `NO_POLICY` for the first put on a workspace with no policy. The recording shows the server-minted revision as a decimal integer string (matching `[1-9][0-9]*`) — i.e. an ordinal that advances per put, with `NO_POLICY` as the only non-numeric value a caller may name.
Emulator: a 36-character UUID (`mint_revision_id` -> `mint_uuid(b"resource-policy-revision", ..)`, service-com-amazonaws-amp-amazonprometheusservice/src/state.rs:1847).
Why: a client that persists, logs, orders or numerically compares the revision of a workspace's resource-based policy (the normal use of an ordinal revision, e.g. asserting a put advanced it) breaks on a value that is not a number at all, and any client-side validation of the member's recorded form rejects the response.
Fix: amp's resource-policy state — mint the revision as a per-policy decimal counter rendered as a string, and keep the existing `NO_POLICY` / optimistic-lock comparison working against it.
Traces: amp__cloudformation.deploy-aps-resource-policy-round-trip-then-child-and-stack-delete.

Cause 3 of 3: CloudFormation adds none of its three system tags to the AWS::APS::RuleGroupsNamespace it provisions.
AWS: recorded behavior only (CloudFormation's tagging of provisioned resources is not in any Smithy model). AWS CloudFormation stamps every taggable resource it creates with `aws:cloudformation:stack-name` (the stack's name), `aws:cloudformation:stack-id` (the stack's StackId ARN) and `aws:cloudformation:logical-id` (the resource's logical id in the template), in addition to the stack-level tags it propagates and the resource's own template `Tags`. The recording's DescribeRuleGroupsNamespace therefore reports all five keys: the propagated stack tag, the template's own `rules-owner` tag, and the three `aws:cloudformation:*` tags. Those keys are AWS-reserved and are set by the service, not by the caller.
Emulator: DescribeRuleGroupsNamespace reports only the propagated stack tag and the template's `rules-owner` tag; all three `aws:cloudformation:*` keys are absent. Stack-tag propagation works, so the gap is specific to the system-tag set. Note that amp refuses caller-supplied keys with the reserved `aws:` prefix (state.rs `reserved_tag_key` / RESERVED_TAG_KEY_PREFIX), so the provisioner has to set them on the service side the way AWS does, not by passing them through the public tag validation.
Why: a client that finds a namespace's owning stack from its tags, or that selects/filters resources by `aws:cloudformation:stack-name` / `stack-id` (Resource Groups, tag-based cost allocation, drift and cleanup tooling), sees an untagged resource and cannot attribute it to its stack.
Fix: the CloudFormation AWS::APS::RuleGroupsNamespace provisioning handler's tag assembly (and the same system-tag set for every AWS::APS::* type it provisions).
Traces: amp__cloudformation.deploy-rule-groups-namespace-round-trip-then-child-and-stack-delete.

## Evidence
Cause 1 — expected: DescribeWorkspace `prometheusEndpoint` and Fn::GetAtt PrometheusEndpoint end with `/workspaces/<workspaceId>/`.
Actual: AssertionError: GetAtt PrometheusEndpoint 'https://<host>:<port>/workspaces/ws-639014e6-cef4-6bf0-630c-984271446656/api/v1/', described 'https://<host>:<port>/workspaces/ws-639014e6-cef4-6bf0-630c-984271446656/api/v1/' (both carry the extra `api/v1/`); and AssertionError: Shared PrometheusEndpoint does not end in /workspaces/<its id>/.

Cause 2 — expected: DescribeResourcePolicy `revisionId` matches `[1-9][0-9]*`.
Actual: AssertionError: revisionId is not a decimal integer string (36 chars) — a UUID.

Cause 3 — expected DescribeRuleGroupsNamespace tags: {'sim2real': '<stack-name>', 'rules-owner': '<ns-name>', 'aws:cloudformation:stack-name': '<stack-name>', 'aws:cloudformation:stack-id': '<stack-id arn>', 'aws:cloudformation:logical-id': 'Rules'}.
Actual tags: {'sim2real': '<stack-name>', 'rules-owner': '<ns-name>'} — the three aws:cloudformation:* keys are missing (arn, name, data and status all match).

## Steps to Reproduce
Cause 1: CreateStack with an AWS::APS::Workspace and an Output {"Fn::GetAtt": ["Workspace", "PrometheusEndpoint"]}; after CREATE_COMPLETE compare the output and DescribeWorkspace(workspaceId).workspace.prometheusEndpoint against the suffix `/workspaces/<workspaceId>/`. Then sign a GET of `<prometheusEndpoint>api/v1/query?query=vector(5)` and observe it does not address the served route.
Cause 2: CreateStack with an AWS::APS::Workspace plus an AWS::APS::ResourcePolicy; after CREATE_COMPLETE call DescribeResourcePolicy(workspaceId) and inspect `revisionId`.
Cause 3: CreateStack (with a stack-level Tag) whose Resources are an AWS::APS::Workspace and an AWS::APS::RuleGroupsNamespace carrying Tags [{Key: rules-owner, Value: <ns-name>}]; after CREATE_COMPLETE call DescribeRuleGroupsNamespace(workspaceId, name) and inspect `tags`.
