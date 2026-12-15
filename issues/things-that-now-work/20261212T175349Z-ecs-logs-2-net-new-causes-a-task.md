Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs.deep-ecs-guest-identity-task-role-is-the-guests-credential-source-and-identity ecs__logs.deep-ecs-guest-identity-awsvpc-task-reachable-on-its-eni-ip-only-while-its-sg-allows-it
Issue-Key: ecs__logs.deep-ecs-guest-identity-task-role-is-the-guests-credential-source-and-identity|_body#3|AssertionError|assert not errs, f"the guest program raised: {errs[0][:3000]}"
Issue-Key: ecs__logs.deep-ecs-guest-identity-awsvpc-task-reachable-on-its-eni-ip-only-while-its-sg-allows-it|_poll#3|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 6613fb9f1318c868e6f07043b4120e5568cf1d8f

# ecs__logs: 2 net-new causes — a task with taskRoleArn gets no container credentials endpoint (boto3's default chain resolves nothing inside the guest), and the awsvpc ENI-address/security-group reachability scenario still reaches no verdict

> _Note: this issue was identified against the code base at commit `6613fb9f1318c868e6f07043b4120e5568cf1d8f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Two net-new root causes in the ECS task runtime, both surfaced by the `guest-identity` behavioural group. Neither is marked owned by the replay report. The open issue 20261104T062603Z-ecs-logs-the-awslogs-driver-never-delivers-awsvpc.md lists these two check ids among its trace ids, but its recorded replay keys no longer match (those keys were `_poll#3|Timeout` and `_body#3|KeyError|srv_ip = _eni_details(srv_task)["privateIPv4Address"]`); the failures have changed shape — the awslogs driver now DOES deliver the guest's own stdout and the ENI detail no longer KeyErrors — so what remains is described here as the current defect. The fixed issue 20261208T075404Z-ecs-awsvpc-task-attachments-omit-the-privateipv4address-eni.md did land its part: `privateIPv4Address` is now present. Neither cause below is a refusal, so neither reopens a fixed issue.

=== Cause 1 of 2: a task whose task definition carries taskRoleArn has no task-role credential source inside its containers ===

AWS: a container in a task registered with `taskRoleArn` is given the task role as its credential source. The agent injects a container-credentials variable into every container of the task — `AWS_CONTAINER_CREDENTIALS_RELATIVE_URI` (a path such as `/v2/credentials/<uuid>`), with `AWS_CONTAINER_CREDENTIALS_FULL_URI` used on Fargate platform 1.4+ — and a GET of `http://169.254.170.2<relative-uri>` answers HTTP 200 with a JSON document carrying `RoleArn`, `AccessKeyId`, `SecretAccessKey`, `Token` and `Expiration`. Static `AWS_ACCESS_KEY_ID`/`AWS_SECRET_ACCESS_KEY` are NOT injected. Consequently an AWS SDK's default provider chain inside the guest resolves credentials through its container-role provider (botocore reports `Credentials.method == "container-role"`) and the access key it resolves is the one that endpoint served. `sts:GetCallerIdentity` made with those credentials answers `Arn` = `arn:aws:sts::<account-id>:assumed-role/<task-role-name>/<task-id>` — the fixed text is the `arn:aws:sts::`, `:assumed-role/` and `/` separators; the account id, task-role name and task id are values from the request and from the emulator's own state. The EC2 instance metadata service at 169.254.169.254 is not served to a Fargate task. An action granted only to the task definition's `executionRoleArn` and not to its `taskRoleArn` is refused to the guest with `AccessDeniedException`. Smithy: com.amazonaws.ecs#TaskDefinition$taskRoleArn — "The short name or full Amazon Resource Name (ARN) of the Identity and Access Management role that grants containers in the task permission to call Amazon Web Services APIs on your behalf."

Emulator: the guest container runs and its stdout is delivered to the configured awslogs group (so container execution and the log driver work), but the guest's own report is a traceback instead of its JSON record. The guest reads `AWS_CONTAINER_CREDENTIALS_RELATIVE_URI`, finds it unset (so it never calls 169.254.170.2 — a set-but-unreachable endpoint would have raised at the urlopen two statements earlier), then builds a boto3 Session and asks it for credentials; `Session.get_credentials()` returns `None`, so reading `.method` on it raises. The delivered log line is `TRERR Traceback (most recent call last): |   File "<string>", line 28, in <module> | AttributeError: 'NoneType' object has no attribute 'method' |`. No credential variable is injected and no container credentials endpoint is served, so none of the identity contract above is reachable: not the endpoint's `RoleArn`, not `chain_method == "container-role"`, not the assumed-role `GetCallerIdentity` ARN, and not the execution-role-only `AccessDeniedException` refusal.

Why: customer code in a task is written to pick up the task role implicitly from the SDK's default provider chain — that is the whole point of `taskRoleArn`. Against this emulator every such container has no credentials at all, so every in-task AWS call fails to sign rather than being authorized (or denied) as the task role. Code that depends on in-task least privilege — and any test asserting that an action granted only to the execution role is denied to the application — cannot run, and an application that works on AWS cannot start here.

Fix: the ECS task runtime's container credential provider — injection of `AWS_CONTAINER_CREDENTIALS_RELATIVE_URI`/`AWS_CONTAINER_CREDENTIALS_FULL_URI` into each container of a task whose definition carries `taskRoleArn`, the credentials endpoint served at 169.254.170.2 for that path, and the identity/authorization resolution that must treat a caller presenting those credentials as the task role (assumed-role ARN in STS, task-role-scoped authorization in every other service) while leaving IMDS unserved for Fargate.

Traces: ecs__logs.deep-ecs-guest-identity-task-role-is-the-guests-credential-source-and-identity.

=== Cause 2 of 2: the awsvpc ENI-address data plane and its security-group gating are never observable ===

AWS: an `awsvpc` task answers on the private IPv4 address of its own ENI, which `DescribeTasks` reports in the ElasticNetworkInterface attachment's details (Smithy: com.amazonaws.ecs#Attachment$details — "For elastic network interfaces, this includes the network interface ID, the MAC address, the subnet ID, and the private IPv4 address"), and the task metadata v4 endpoint reports that same address in its `Networks[].IPv4Addresses`. Each task gets a distinct address. The server task's security group alone decides who reaches it: with ingress authorized from two client security groups both clients fetch the served body and the server observes each client's own ENI address as the request source; revoking one client's ingress rule makes that client's connections time out (a security group silently drops the SYN — it does not refuse the connection, so the failure is a timeout, never a connection-refused), while the still-authorized client keeps getting through unaffected; re-authorizing restores delivery. These effects become visible within seconds-to-minutes of the EC2 authorize/revoke call.

Emulator: the scenario reaches no step of that contract. The check is cut at the harness cap with `Error: Check timed out after 60.0s`, having launched the server and two client tasks and begun polling for the server's metadata line, the clients' successful fetches, and then the revoke/re-authorize effects. Nothing in the walk settles inside a polling client's budget, so neither the positive reachability (each client fetching the body on the server's ENI address, the server seeing both client addresses and no others) nor the negative control (the revoked client timing out while the untouched one still succeeds) can be observed. Hypothesis: no pod-to-pod data path exists between awsvpc task ENIs and no security-group rule is applied to it, so the probe traffic never flows in either direction regardless of the rules.

Why: a client cannot verify VPC network isolation for awsvpc tasks against this emulator. Security-group-based segmentation between tasks is unobservable, so a configuration that would be blocked on AWS and one that would be allowed are indistinguishable here — exactly the property such a test exists to prove.

Fix: the ECS awsvpc task data plane — reachability of a task on its attachment's privateIPv4Address (and the metadata-v4 `Networks` it reports), plus enforcement of the task's security groups on ingress to that address, including the drop-the-SYN semantics that make a denied connection time out rather than be refused.

Traces: ecs__logs.deep-ecs-guest-identity-awsvpc-task-reachable-on-its-eni-ip-only-while-its-sg-allows-it.

## Evidence
Cause 1 — ecs__logs.deep-ecs-guest-identity-task-role-is-the-guests-credential-source-and-identity, verdict [mismatch]:
  AssertionError: the guest program raised: TRERR Traceback (most recent call last): |   File "<string>", line 28, in <module> | AttributeError: 'NoneType' object has no attribute 'method' |
  Line 28 of the guest program is `out["chain_method"] = creds.method`, immediately after `creds = boto3.Session().get_credentials()` — so the default provider chain returned None. The two preceding statements show `AWS_CONTAINER_CREDENTIALS_RELATIVE_URI` was absent: had it been set, `urllib.request.urlopen("http://169.254.170.2" + rel)` would have raised first.
  Expected (AWS): the guest's single `TRJSON {...}` line with relative_uri_present=true; AWS_CONTAINER_CREDENTIALS_RELATIVE_URI present in the container environment and no AWS_ACCESS_KEY_ID/AWS_SECRET_ACCESS_KEY; endpoint_role_arn equal to the task definition's taskRoleArn; endpoint_has_token true; chain_method "container-role"; chain_akid_sha equal to endpoint_akid_sha; imds not "served:*"; caller.Arn = arn:aws:sts::<account>:assumed-role/<task-role-name>/<task-id>; ecs:DescribeTasks allowed; ecr:GetAuthorizationToken (granted only to the execution role) refused AccessDeniedException.
  Actual: no credentials of any kind inside the task; the guest dies before producing any of it. Note the guest's stdout DID reach the awslogs stream ecs/guest/<task-id>, so the log driver and container execution are not the defect here.

Cause 2 — ecs__logs.deep-ecs-guest-identity-awsvpc-task-reachable-on-its-eni-ip-only-while-its-sg-allows-it, verdict [mismatch]:
  Error: Check timed out after 60.0s
  Expected (AWS): the server guest logs `SRVMETA [{... "IPv4Addresses": [<server ENI private IP>] ...}]`; both client streams log `PROBE <n> OK <nonce>`; the server logs `SRVHIT <client ENI IP>` for each of the two clients and for no other address; after revoke_security_group_ingress for client A's group, client A's subsequent probes become `PROBE <n> FAIL timeout` (three in a row) with no non-timeout failure, while client B's next probes stay `PROBE <n> OK <nonce>`; after re-authorizing, client A logs `PROBE <n> OK <nonce>` again.
  Actual: none of those lines is produced; the walk is still polling when the harness cap fires. The ENI attachment detail `privateIPv4Address` itself is now present (it previously KeyErrored), so the remaining gap is the data path and the security-group enforcement on it, not the attachment record.

## Steps to Reproduce
Cause 1:
1. Create a log group; create an execution role granting logs:CreateLogStream, logs:PutLogEvents and ecr:GetAuthorizationToken, and a separate task role granting only ecs:DescribeTasks.
2. RegisterTaskDefinition (Fargate, cpu 256 / memory 512) with that executionRoleArn AND that taskRoleArn, one container on an image that ships an AWS SDK, an awslogs logConfiguration, and an entryPoint that: prints the names of its AWS_* environment variables; GETs http://169.254.170.2$AWS_CONTAINER_CREDENTIALS_RELATIVE_URI; asks the SDK's default provider chain for credentials and prints its resolution method; calls sts:GetCallerIdentity; calls ecs:DescribeTasks on its own task; and calls ecr:GetAuthorizationToken.
3. RunTask it in an awsvpc network configuration and read the awslogs stream ecs/<container>/<task-id>.
   -> The stream carries a traceback: AWS_CONTAINER_CREDENTIALS_RELATIVE_URI is unset and the SDK's default chain returns no credentials. On AWS the stream carries the full report, with method "container-role", the task role's assumed-role ARN from GetCallerIdentity, DescribeTasks allowed and GetAuthorizationToken refused AccessDeniedException.

Cause 2:
1. Build a VPC with one public subnet and three security groups: srv, a, b. Authorize tcp/8080 ingress on srv from a and from b.
2. RegisterTaskDefinition a server container that reports its metadata-v4 Networks, serves a per-run nonce on 8080 and logs each request's source address; and a client container that fetches http://$SERVER_IP:8080/ every 2 s and logs OK/FAIL.
3. RunTask the server with security group srv in awsvpc mode; read its privateIPv4Address from the DescribeTasks ENI attachment; RunTask one client with group a and one with group b, passing that address as SERVER_IP.
   -> No SRVMETA, no PROBE OK and no SRVHIT line ever appears; the walk never gets as far as the revoke step.
4. revoke_security_group_ingress for group a on srv, then re-authorize it.
   -> Unobservable: on AWS client A's probes turn into timeouts while client B keeps succeeding, and A recovers after re-authorization.
