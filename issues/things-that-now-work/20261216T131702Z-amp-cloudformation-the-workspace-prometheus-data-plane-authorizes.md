Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amp__cloudformation.deploy-aps-resource-policy-grants-query-to-policyless-role-denied-without
Issue-Key: amp__cloudformation.deploy-aps-resource-policy-grants-query-to-policyless-role-denied-without|run#27|AssertionError|assert code == 403, f"the policyless workspace answered HTTP {code}: {body!r}"
Issue-Finder-Service: com.amazonaws.amp#AmazonPrometheusService
Issue-Trace-Services: com.amazonaws.amp#AmazonPrometheusService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 82404e1700124a734314b1ceff342116097b8974

# amp__cloudformation: the workspace Prometheus data plane authorizes nothing — a role with no identity policy and no resource-policy grant is answered 200 on an instant query instead of 403 AccessDeniedException

> _Note: this issue was identified against the code base at commit `82404e1700124a734314b1ceff342116097b8974`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
QueryMetrics

## Description
Cause 1 of 1: the aps data plane (`GET|POST <prometheusEndpoint>api/v1/query`) verifies the SigV4 signature and then serves every caller, without ever evaluating whether the signing principal is authorized to perform `aps:QueryMetrics` on the addressed workspace. Failing check: amp__cloudformation.deploy-aps-resource-policy-grants-query-to-policyless-role-denied-without.

AWS: Amazon Managed Service for Prometheus authorizes its data plane. A principal may query a workspace only when an identity-based policy allows `aps:QueryMetrics` on that workspace's ARN, or the workspace's resource-based policy (Smithy: `PutResourcePolicy` PUT /workspaces/{workspaceId}/policy, `DescribeResourcePolicy`, `DeleteResourcePolicy` — "Creates or updates a resource-based policy for an Amazon Managed Service for Prometheus workspace") names that principal with that action on that resource. A signed request from a principal that neither path allows is REFUSED with HTTP 403 and an `AccessDeniedException` body (the service's `common_errors` carry `AccessDeniedException`), whose `Message` is the standard IAM denial sentence: fixed text `User: ` + `<caller ARN>` + ` is not authorized to perform: ` + `<action>` + ` on resource: ` + `<resource ARN>` + ` because no identity-based policy allows the ` + `<action>` + ` action`. The variable parts come from the request and the emulator's state: the caller ARN is the assumed-role ARN of the signing credentials (`arn:<partition>:sts::<account>:assumed-role/<role-name>/<session-name>`), the action is `aps:QueryMetrics`, and the resource is the addressed workspace's ARN (`arn:<partition>:aps:<region>:<account>:workspace/<workspace-id>`). Nothing in a single recording's values — a particular role name, workspace id or account — is part of that template. The resource-policy half is recorded behavior: a workspace whose policy Allows `aps:QueryMetrics` to a role ARN answers that role 200, and the sibling workspace in the same account that carries no policy refuses the identical request.

Emulator: both workspaces answer 200. The check deploys one CloudFormation stack holding two `AWS::APS::Workspace` resources plus one `AWS::APS::ResourcePolicy` that grants `aps:QueryMetrics` on the FIRST workspace only, assumes a freshly created IAM role that carries no identity-based policy at all, and queries both endpoints with those credentials. The granted workspace answers 200 (as it should), and the POLICYLESS sibling also answers HTTP 200 with a full result body `{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[<ts>,"5"]}]}}` instead of 403 `AccessDeniedException`. `src/service/prometheus_plane.rs` states the plane's auth position explicitly — it declares `DATA_PLANE_AUTH_SCHEMES = ["aws.auth#sigv4"]` so the router verifies the signature — and then `run` dispatches straight to `instant_query` / `remote_write` / `rules` with no authorization step; the stored `ResourcePolicy` (`src/state.rs`) is only ever read back by `DescribeResourcePolicy`.

Why: a client relying on AWS's behavior gets two wrong answers from one defect. (1) Isolation is gone: any principal that can sign for the account reads every workspace's metrics, so a test or tool that asserts a cross-account/cross-role read is denied, or that a least-privilege role cannot reach a sensitive workspace, passes against the emulator and fails against AWS. (2) A grant is unobservable: because every query succeeds, the 200 on the granted workspace proves nothing about the resource policy actually being in force, so the whole PutResourcePolicy / AWS::APS::ResourcePolicy feature cannot be exercised end to end. A client written against the emulator also never sees, and therefore never handles, the 403 `AccessDeniedException` AWS returns.

Fix: the aps data-plane operation's authorization — `PrometheusDataPlane::run` in `services/service-com-amazonaws-amp-amazonprometheusservice/src/service/prometheus_plane.rs`, which must, after the router's SigV4 authentication and before dispatching the endpoint, decide `aps:QueryMetrics` (and the write/read actions of the other legs) for the signing principal against the addressed workspace, consulting the workspace's stored `ResourcePolicy` in `src/state.rs`, and refuse a principal neither an identity-based policy nor that resource policy allows with 403 `AccessDeniedException` carrying the denial sentence above.

Traces: amp__cloudformation.deploy-aps-resource-policy-grants-query-to-policyless-role-denied-without (the policyless sibling answered HTTP 200; assertion `code == 403` at line 302 of the check).

## Evidence
Expected (AWS): the identical signed instant query against the workspace with NO resource policy, made by a role with no identity-based policy, is refused HTTP 403 with an `AccessDeniedException` body whose `Message` is `User: arn:<partition>:sts::<account>:assumed-role/<role-name>/<session-name> is not authorized to perform: aps:QueryMetrics on resource: arn:<partition>:aps:<region>:<account>:workspace/<workspace-id> because no identity-based policy allows the aps:QueryMetrics action` — fixed text as quoted, with the caller ARN, region, account and workspace id taken from the request and state.

Actual (emulator): HTTP 200 with body `{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1797426870.034,"5"]}]}}` (the per-run timestamp is incidental). Replay output:

  AssertionError: the policyless workspace answered HTTP 200: '{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1797426870.034,"5"]}]}}'
  check_amp__cloudformation_deploy_aps_resource_policy_grants_query_to_policyless_role_denied_without.py, line 277/302: assert code == 403

Code evidence: `src/service/prometheus_plane.rs` declares SigV4 for the plane (`DATA_PLANE_AUTH_SCHEMES`, ~line 85) and `ErasedOperation::run` (~lines 160-179) dispatches `RemoteWrite`/`Query`/`Rules` with no authorization decision anywhere between authentication and the handler. The workspace's `ResourcePolicy` record in `src/state.rs` (~lines 742-769, 856-859) is written by `PutResourcePolicy` and read only by `DescribeResourcePolicy`/`DeleteResourcePolicy`.

## Steps to Reproduce
1. Create an IAM role with a trust policy allowing the account root and NO identity-based permissions policy; assume it (sts:AssumeRole) to get session credentials.
2. Create a CloudFormation stack with two `AWS::APS::Workspace` resources (`Shared`, `Private`) and one `AWS::APS::ResourcePolicy` whose `WorkspaceArn` is `Fn::GetAtt [Shared, Arn]` and whose `PolicyDocument` Allows `aps:QueryMetrics` on that ARN to the role's ARN. Wait for CREATE_COMPLETE and read both workspaces' `PrometheusEndpoint` outputs.
3. With the assumed-role credentials, send a SigV4-signed (service `aps`) `GET <SharedEndpoint>api/v1/query?query=vector(5)` — it answers 200 (correct).
4. Send the identical signed request to `<PrivateEndpoint>api/v1/query?query=vector(5)` — the workspace that carries no resource policy.
   Expected: HTTP 403, `AccessDeniedException`, `Message` = `User: arn:<partition>:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: aps:QueryMetrics on resource: arn:<partition>:aps:<region>:<account>:workspace/<private-workspace-id> because no identity-based policy allows the aps:QueryMetrics action`.
   Actual: HTTP 200 with a successful Prometheus vector result.
