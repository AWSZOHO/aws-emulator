Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53.last-failure-reason-reports-each-checker-refused-by-an-iam-function-url route53.last-failure-reason-rejected-for-calculated-parent-while-its-endpoint-child-is-served route53.test-dns-answer-ip-parameters-over-45-characters-rejected
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53.last-failure-reason-reports-each-checker-refused-by-an-iam-function-url|_poll_refused#12|Timeout|time.sleep(2)
Issue-Key: route53.last-failure-reason-rejected-for-calculated-parent-while-its-endpoint-child-is-served|_child_failures#11|Timeout|time.sleep(2)
Issue-Key: route53.test-dns-answer-ip-parameters-over-45-characters-rejected|_wait_insync#14|AssertionError|raise AssertionError(f"change still {status!r} after {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 4ea038e03054d1ad4b60ad4c00837d4404b58163

# route53: 2 net-new causes — an endpoint health check of a Lambda function URL never reports the endpoint's 403 observation, and a just-submitted change is still PENDING on its only readable GetChange poll

> _Note: this issue was identified against the code base at commit `4ea038e03054d1ad4b60ad4c00837d4404b58163`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHealthCheckLastFailureReason

## Description
Two net-new root causes in the Route 53 emulator, both grounded in failing behavioral checks that are not covered by any open issue. Both must be closed before this issue is submitted.

=== Cause 1 of 2: GetHealthCheckLastFailureReason never reports the endpoint's HTTP-403 refusal for an HTTPS health check whose FullyQualifiedDomainName is a Lambda function URL host ===
Failing checks: route53.last-failure-reason-reports-each-checker-refused-by-an-iam-function-url, route53.last-failure-reason-rejected-for-calculated-parent-while-its-endpoint-child-is-served

AWS: Smithy: GetHealthCheckLastFailureReason (GET /2013-04-01/healthcheck/{HealthCheckId}/lastfailurereason, 200) returns required HealthCheckObservations — "A list that contains one Observation element for each Amazon Route 53 health checker that is reporting a last failure reason". Each HealthCheckObservation carries Region (from the HealthCheckRegion enum: us-east-1, us-west-1, us-west-2, eu-west-1, ap-southeast-1, ap-southeast-2, ap-northeast-1, sa-east-1), IPAddress (the checker's own address, drawn from a block GetCheckerIpRanges publishes) and StatusReport{Status, CheckedTime}. For an HTTP/HTTPS check, HealthCheckConfig$Type documents that Route 53 "tries to establish a TCP connection. If successful, Route 53 submits an HTTP request and waits for an HTTP status code of 200 or greater and less than 400"; an answer outside that range is a failure, and StatusReport$Status is "a description of the status of the health check endpoint as reported by one of the Amazon Route 53 health checkers". For an endpoint that answers 403 the recorded description is the fixed text `Failure: HTTP Status Code 403, Forbidden. Resolved IP: ` followed by one variable part, the address the checker resolved the endpoint to. Fixed text: `Failure: HTTP Status Code `, `, Forbidden`, `. Resolved IP: `. Variable parts: the status code and reason phrase (from the endpoint's answer) and the resolved endpoint address (from the checker's resolution of FullyQualifiedDomainName). Checkers in at least three distinct checker Regions report, each with its own distinct IPAddress, and CheckedTime lies inside the health check's lifetime. A Lambda function URL created with AuthType=AWS_IAM answers an unsigned request 403, which is what makes this the recorded observation.

Emulator: neither check ever reaches a verdict — both are killed at the suite's 60 s cap with no assertion having fired. The asserts that run BEFORE the observation poll all pass, which locates the hang precisely: in last-failure-reason-rejected-for-calculated-parent-while-its-endpoint-child-is-served the CALCULATED parent's InvalidInput refusal is served with exactly the expected sentence (state.rs CALCULATED_HEALTH_CHECK_OBSERVATIONS_MESSAGE), and in last-failure-reason-reports-each-checker-refused-by-an-iam-function-url the health-check id shape and the echoed FullyQualifiedDomainName both pass. Execution therefore dies inside the poll that waits for every observation's StatusReport.Status to be the 403-with-resolved-IP description from at least three checker Regions. The emulator does implement that description (endpoint_probe::rejected_answer_description composes `Failure: HTTP Status Code <code>, <reason>` + `. Resolved IP: ` + the reached address), so the probe is not producing an answered-403 at all: it is either reporting the unreachable class `Failure: Connection timed out` (endpoint_probe::STATUS_CONNECTION_FAILED, the single class the in-process transport collapses every unanswered probe into) or reporting a Success for a function URL that does not enforce AWS_IAM, in which case to_last_failure_observations filters the list to empty and the three-Region condition can never be met. Hypothesis: the probe target is unreachable because the emulator publishes a Lambda function URL as a path-style loopback address rather than AWS's `<id>.lambda-url.<region>.on.aws` form, so urlparse(...).hostname yields a bare loopback literal with the port and path prefix stripped, and endpoint_probe::dialled_authority then dials an authority nothing in the emulator serves. The open issue 20261209T162038Z-lambda-function-urls-are-published-as-a-path.md describes that publication form in the lambda service but does not cover Route 53's health-check probe plane, and no open issue carries either of these two replay keys.

Why: a client that uses Route 53 health checks to observe an endpoint's refusals — DNS failover, an operator diagnosing why a check is unhealthy, or any CALCULATED parent whose child aggregates an endpoint check — is told the endpoint could not be connected to (or is healthy) when in fact the endpoint answered and refused the request. The distinction between "nothing answered" and "the endpoint answered 403" is the entire diagnostic value of GetHealthCheckLastFailureReason, and both readings drive failover the wrong way.

Fix: the health-check probe plane — endpoint_probe::probe_target / dialled_authority / fetch in services/service-com-amazonaws-route53-awsdnsv20130401/src/state/endpoint_probe.rs, and the served-plane register it resolves an endpoint address through — must be able to reach an endpoint this emulator publishes for a Lambda function URL, so an answered non-2xx/3xx is assessed by endpoint_probe::assess and described by rejected_answer_description instead of collapsing to STATUS_CONNECTION_FAILED. The function URL's AWS_IAM authorization must also answer an unsigned probe 403 for the probe to have a refusal to observe.

Traces: route53.last-failure-reason-reports-each-checker-refused-by-an-iam-function-url, route53.last-failure-reason-rejected-for-calculated-parent-while-its-endpoint-child-is-served. Code citations: services/service-com-amazonaws-route53-awsdnsv20130401/src/state/endpoint_probe.rs lines 84-96 (STATUS_CONNECTION_FAILED, the one unreachable class), 341-363 (probe), 472-523 (STATUS_RESOLVED_ADDRESS / rejected_answer_description); services/service-com-amazonaws-route53-awsdnsv20130401/src/state.rs lines 1836-1884 (to_health_check_observations / to_last_failure_observations); services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/get_health_check_last_failure_reason.rs lines 137-189.

=== Cause 2 of 2: a change submitted by ChangeResourceRecordSets is still PENDING on the only GetChange read the check can afford, so TestDNSAnswer's IP-parameter validation is never exercised ===
Failing check: route53.test-dns-answer-ip-parameters-over-45-characters-rejected

AWS: Smithy: GetChange (GET /2013-04-01/change/{Id}, 200) returns required ChangeInfo, whose Status is the ChangeStatus enum. The operation's own model documentation: "PENDING indicates that the changes in this request have not propagated to all Amazon Route 53 DNS servers managing the hosted zone. This is the initial status of all change batch requests. INSYNC indicates that the changes have propagated to all Route 53 DNS servers managing the hosted zone." The model fixes no duration for that transition. The check this blocks then exercises TestDNSAnswer, whose ResolverIP and EDNS0ClientSubnetIP are each @length max 45 with the IPAddress pattern; the recorded refusal is InvalidInput with the fixed envelope `<n> validation error(s) detected: ` and, per violation, `Value '<value>' at '<field>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>` and `Value '<value>' at '<field>' failed to satisfy constraint: Member must have length less than or equal to 45`. Fixed text: the envelope and the two constraint sentences; variable parts: the violation count, the submitted value, and the member name (`resolverIP` / `eDNS0ClientSubnetIP`) taken from the request.

Emulator: GetChange answers Status `PENDING` on the first read after ChangeResourceRecordSets. state.rs mints every change with `insync_at: Instant::now() + CHANGE_PROPAGATION` where CHANGE_PROPAGATION is a hard-coded 500 ms, and its own comment states the span is the emulator's choice and is "NEVER zero". Under the suite's 60 s per-check cap the check's wait budget computes to zero (`min(240.0, left - 60)` with left ≈ 60.0), so exactly one GetChange poll is possible and it lands inside that 500 ms window: the replay reports `AssertionError: change still 'PENDING' after -0s`. The run therefore never reaches a single TestDNSAnswer call, and the whole 45-/46-character ResolverIP and EDNS0ClientSubnetIP validation surface — the control NOERROR answer, the pattern-only refusal, the pattern-and-length refusal, and the unchanged query afterwards — goes unexercised in every replay.

Why: a client that submits a change and immediately polls GetChange once (the common read-your-write pattern, and what AWS's resource_record_sets_changed waiter does on its first tick) is told the change has not propagated when the emulator has in fact already applied it to its own store — the emulator serves no propagation delay behind the status, so the PENDING window reports a propagation that is not happening and blocks any client whose first poll is its only poll. Downstream, the entire TestDNSAnswer address-parameter validation contract is unverified.

Fix: the change ledger's propagation span in the Route 53 state store — CHANGE_PROPAGATION and StoredChange::status in services/service-com-amazonaws-route53-awsdnsv20130401/src/state.rs — should report INSYNC as soon as the change is actually applied to the store it governs, rather than holding an invented fixed window that no served DNS plane is lagging behind.

Traces: route53.test-dns-answer-ip-parameters-over-45-characters-rejected. Code citations: services/service-com-amazonaws-route53-awsdnsv20130401/src/state.rs lines 182-196 (CHANGE_PROPAGATION, STATUS_PENDING, STATUS_INSYNC), 910-931 (StoredChange::status / to_change_info), 3131-3148 (submit_change); services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/get_change.rs lines 134-165.

## Evidence
Cause 1 of 2 — GetHealthCheckLastFailureReason over a Lambda function URL endpoint:

  [mismatch] route53.last-failure-reason-reports-each-checker-refused-by-an-iam-function-url
    Error: Check timed out after 60.0s
  [mismatch] route53.last-failure-reason-rejected-for-calculated-parent-while-its-endpoint-child-is-served
    Error: Check timed out after 60.0s

  Expected (AWS, recorded): GetHealthCheckLastFailureReason on an HTTPS health check
  (Port 443, ResourcePath "/", EnableSNI, RequestInterval 30, FailureThreshold 1) whose
  FullyQualifiedDomainName is an AWS_IAM Lambda function URL host returns one observation per
  checker, from >= 3 distinct HealthCheckRegion values, each with a distinct IPAddress, each
  StatusReport.Status exactly:
       "Failure: HTTP Status Code 403, Forbidden. Resolved IP: <resolved endpoint address>"
  and each CheckedTime inside the health check's lifetime. After DeleteHealthCheck the same
  call is refused 404 NoSuchHealthCheck with Message "A health check with id <id> does not
  exist." (fixed text, with <id> the request's own health-check id).

  Actual (emulator): no verdict at all — the poll that waits for those observations never
  satisfies its condition and both checks are killed at the 60 s cap. Everything asserted
  before that poll passes, including the CALCULATED parent's refusal, which is served exactly
  as recorded:
       400 InvalidInput "Invalid parameter : To get the status of a calculated health check,
       use either the Route 53 console or the CloudWatch console. The GetHealthCheckStatus
       action can't return the health of calculated health checks."
  so the divergence is confined to the observations the endpoint child reports. The emulator's
  own probe plane can only report one of:
       "Failure: Connection timed out"            (endpoint_probe::STATUS_CONNECTION_FAILED)
       "Success: HTTP Status Code 200, OK"        (filtered out of last-failure observations)
  for an endpoint it does not serve, neither of which is the recorded 403-with-resolved-IP
  description, and an empty observation list can never satisfy the >= 3 Region requirement.

Cause 2 of 2 — GetChange PENDING on the first and only affordable poll:

  [mismatch] route53.test-dns-answer-ip-parameters-over-45-characters-rejected
    File "check_route53_test_dns_answer_ip_parameters_over_45_characters_rejected.py", line 94, in run
      _wait_insync(r53, change["ChangeInfo"]["Id"], min(240.0, left - 60) if left else 240.0)
    File "check_route53_test_dns_answer_ip_parameters_over_45_characters_rejected.py", line 61, in _wait_insync
      raise AssertionError(f"change still {status!r} after {budget_s:.0f}s")
    AssertionError: change still 'PENDING' after -0s

  Expected (AWS/model): ChangeInfo.Status moves PENDING -> INSYNC once the change has
  propagated to the DNS servers managing the zone; a client polling GetChange observes INSYNC
  and proceeds.
  Actual (emulator): Status is 'PENDING' for a hard-coded 500 ms window
  (state.rs: `pub const CHANGE_PROPAGATION: Duration = Duration::from_millis(500);`,
  `insync_at: Instant::now() + CHANGE_PROPAGATION`), behind which no DNS propagation is
  actually pending, and the check's wait budget under the 60 s cap is zero, so the single poll
  it can make falls inside that window.
  Consequence: TestDNSAnswer is never called, so none of these recorded refusals is exercised:
       InvalidInput "1 validation error detected: Value '<45-char value>' at 'resolverIP'
       failed to satisfy constraint: Member must satisfy regular expression pattern: <IPAddress pattern>"
       InvalidInput "2 validation errors detected: Value '<46-char value>' at 'eDNS0ClientSubnetIP'
       failed to satisfy constraint: Member must satisfy regular expression pattern: <IPAddress pattern>;
       Value '<46-char value>' at 'eDNS0ClientSubnetIP' failed to satisfy constraint: Member must
       have length less than or equal to 45"
  (fixed envelope and constraint sentences; the count, the value and the member name come from
  the request).

## Steps to Reproduce
Cause 1 of 2:
1. Boot the emulator and create an IAM role trusted by lambda.amazonaws.com, then a Lambda function on it; wait for the function to go Active.
2. CreateFunctionUrlConfig on that function with AuthType=AWS_IAM and take the hostname out of the returned FunctionUrl.
3. route53 CreateHealthCheck with HealthCheckConfig {Type: HTTPS, FullyQualifiedDomainName: <that hostname>, Port: 443, ResourcePath: "/", EnableSNI: true, RequestInterval: 30, FailureThreshold: 1}.
4. Poll GetHealthCheckLastFailureReason on the returned health-check id.
   Expected: one observation per checker from at least three HealthCheckRegion values, each with a distinct IPAddress and StatusReport.Status "Failure: HTTP Status Code 403, Forbidden. Resolved IP: <address>".
   Actual: the condition is never satisfied — the observation list is empty or every Status is "Failure: Connection timed out" — and the check is killed at the 60 s cap.
5. Also create a CALCULATED health check with HealthThreshold 1 and ChildHealthChecks [<the id from step 3>]; GetHealthCheckLastFailureReason on the parent is correctly refused 400 InvalidInput, confirming the hang is in the child's observations and not in the refusal gate.
6. Replay: route53.last-failure-reason-reports-each-checker-refused-by-an-iam-function-url and route53.last-failure-reason-rejected-for-calculated-parent-while-its-endpoint-child-is-served.

Cause 2 of 2:
1. route53 CreateHostedZone with a fresh Name and CallerReference.
2. ChangeResourceRecordSets on the bare zone id with one CREATE of a TXT record set (TTL 60).
3. Immediately call GetChange with the returned ChangeInfo.Id, once, with no sleep.
   Expected: a client's first poll can observe INSYNC once the change is applied.
   Actual: ChangeInfo.Status is 'PENDING' for a fixed 500 ms after submission, so a single-poll client is told the change has not propagated.
4. Because the check's wait budget under the suite's 60 s cap computes to zero, that single poll is all it gets and it aborts there, so no TestDNSAnswer call is ever made and the ResolverIP / EDNS0ClientSubnetIP 45- and 46-character refusals are never exercised.
5. Replay: route53.test-dns-answer-ip-parameters-over-45-characters-rejected.
