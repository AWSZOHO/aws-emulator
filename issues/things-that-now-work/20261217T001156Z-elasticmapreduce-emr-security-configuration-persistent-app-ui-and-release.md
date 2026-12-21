Issue-Source: trace-sweep-divergence
Issue-Trace: emr-security-configuration-name-length-bound
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-security-configuration-name-length-bound emr-security-configuration-name-length-edge emr-create-persistent-app-ui-profiler-type-outside-enum emr-create-persistent-app-ui-target-arn-cluster-id-length-edge emr-delete-security-configuration-name-pattern-edge emr-describe-release-label-max-results-range emr-get-session-id-length-bound emr-list-notebook-executions-id-control-character
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|DescribeSecurityConfiguration|4xx->2xx|$.Message
Issue-Key: elasticmapreduce|DescribeSecurityConfiguration|4xx->2xx|$.__type
Issue-Key: elasticmapreduce|DescribeSecurityConfiguration|4xx->2xx|status
Issue-Key: elasticmapreduce|DeleteSecurityConfiguration|4xx->2xx|$
Issue-Key: elasticmapreduce|DeleteSecurityConfiguration|4xx->2xx|status
Issue-Key: elasticmapreduce|CreatePersistentAppUI|4xx->4xx|$.__type
Issue-Key: elasticmapreduce|CreatePersistentAppUI|4xx->4xx|$.message
Issue-Key: elasticmapreduce|DescribeSecurityConfiguration|4xx->4xx|$.Message
Issue-Key: elasticmapreduce|DescribeReleaseLabel|2xx->2xx|$.Applications[*]
Issue-Key: elasticmapreduce|DescribeReleaseLabel|2xx->2xx|$.Applications[*].Version
Issue-Key: elasticmapreduce|GetSession|4xx->4xx|$.ErrorCode
Issue-Key: elasticmapreduce|GetSession|4xx->4xx|$.Message
Issue-Key: elasticmapreduce|ListNotebookExecutions|2xx->4xx|$.NotebookExecutions
Issue-Key: elasticmapreduce|ListNotebookExecutions|2xx->4xx|status
Issue-Related: 20261217T001156Z-elasticmapreduce-emr-cluster-id-refusals-reword-aws-s-message.md
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 0f2ab5ef8f2dbdad7d1044c17c171e0754898b69

# EMR security-configuration, persistent-app-UI and release-catalog responses diverge in status, error type and payload

> _Note: this issue was identified against the code base at commit `0f2ab5ef8f2dbdad7d1044c17c171e0754898b69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSecurityConfiguration

## Description
This issue bundles 8 net-new root causes in the EMR crate (service token `elasticmapreduce`) on the operations that are NOT plain cluster-id refusals. They share one shape of fault: the emulator's response for these operations does not reproduce AWS's answer -- it returns the wrong HTTP status (accepting what AWS refuses and refusing what AWS accepts), the wrong exception type, a message that is not AWS's for that error class, or a stale response payload. The HTTP status, the error code and the error message are each requirements; every quoted sentence below is given as fixed text plus variable parts taken from the request or from emulator state, never as one recording's literal values.

Note: open issue 20261209T115042Z-elasticmapreduce-emr-accepts-four-inputs-aws-refuses-with-400.md describes the same accept-instead-of-refuse shape on other EMR operations (AddTags, ModifyInstanceFleet, ListNotebookExecutions editor-id length, CreateSecurityConfiguration), and open issue 20261213T031357Z-elasticmapreduce-emr-describereleaselabel-serves-a-stale-short-availableosreleases-catalog.md describes the stale `AvailableOSReleases` list. Neither carries a replay key for any of the eight steps below, so neither covers them.

Cause 1 of 8: DescribeSecurityConfiguration accepts an over-long Name and answers 200 where AWS refuses with 400.
AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) DescribeSecurityConfiguration(Name required, target XmlString @length 0..10280) -> InvalidRequestException (400) {ErrorCode @length 1..256, Message}, InternalServerException (500). Recorded behavior: HTTP 400 with `__type` = `InvalidRequestException` and `Message` = `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 256` -- on the security-configuration plane EMR DOES use this sentence form, with the rejected name echoed from the request and `name` as the member name. The effective bound on this plane is 256, narrower than the shape's 10280.
Emulator: HTTP 200 with no error body at all.
Why: a client that sends a name past the bound is told the configuration exists/was read successfully; code that relies on the 400 to surface a naming-policy violation silently proceeds against a name real EMR would never accept.
Fix: DescribeSecurityConfiguration's input validation in the EMR crate -- enforce the 256-char bound on `Name` and raise `InvalidRequestException`.
Traces: emr-security-configuration-name-length-bound#task#2.

Cause 2 of 8: DeleteSecurityConfiguration accepts an over-long Name and answers 200 where AWS refuses with 400.
AWS: Smithy: DeleteSecurityConfiguration(Name required target XmlString @length 0..10280) -> InvalidRequestException (400), InternalServerException (500). Recorded behavior: HTTP 400, `__type` = `InvalidRequestException`, `Message` = `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 256`.
Emulator: HTTP 200 with an empty body.
Why: a delete that AWS rejects is reported as having succeeded, so a caller believes a configuration it never named is gone.
Fix: DeleteSecurityConfiguration's input validation in the EMR crate.
Traces: emr-security-configuration-name-length-edge#task#3.

Cause 3 of 8: CreatePersistentAppUI refuses an out-of-enum ProfilerType with the wrong exception type and the framework enum sentence.
AWS: Smithy: CreatePersistentAppUI(TargetResourceArn required, ProfilerType target ProfilerType enum values [SHS, TEZUI, YTS]) -> InvalidRequestException (400), InternalServerException (500). Recorded behavior: HTTP 400 with `__type` = `ValidationException` and `message` = `ProfilerType is not valid.` -- the whole message is fixed text; EMR does NOT echo the rejected value or list the accepted set here.
Emulator: HTTP 400 with `__type` = `InvalidRequestException` and `message` = `1 validation error detected: Value '<value>' at 'profilerType' failed to satisfy constraint: Member must satisfy enum value set: [YTS, TEZUI, SHS]`.
Why: a generated SDK dispatching on `__type` takes the wrong error branch, and the emulator leaks both the rejected value and the enum set into a message AWS keeps opaque.
Fix: CreatePersistentAppUI's validation branch and the EMR error serializer.
Traces: emr-create-persistent-app-ui-profiler-type-outside-enum#task#4 (cluster also covers task#5).

Cause 4 of 8: CreatePersistentAppUI's refusal of a malformed TargetResourceArn drops the value entirely.
AWS: Smithy: CreatePersistentAppUI(TargetResourceArn required target ArnType @length 20..2048) -> InvalidRequestException (400). Recorded behavior: HTTP 400 with `message` = `'<targetResourceArn>' is not valid.` -- fixed text is `'` + the FULL ARN as sent + `' is not valid.`; EMR quotes the whole ARN, not the cluster id inside it.
Emulator: HTTP 400 with `message` = `Cluster id is not valid.` -- a different sentence that names a member the request did not set and carries no value at all.
Why: the caller gets no indication of which ARN was rejected, so with more than one in flight it cannot tell which input to fix, and message-matching clients never match.
Fix: CreatePersistentAppUI's validation-message renderer in the EMR crate -- echo the supplied `TargetResourceArn` in the refusal.
Traces: emr-create-persistent-app-ui-target-arn-cluster-id-length-edge#task#2 (cluster also covers task#3, task#4).

Cause 5 of 8: DescribeSecurityConfiguration's not-found message emits a raw control character instead of escaping it.
AWS: Smithy: DescribeSecurityConfiguration(Name required) -> InvalidRequestException (400). Recorded behavior: HTTP 400 whose `Message` is `Security configuration with name "<name>" does not exist.` where any control character in the name is rendered as its ESCAPE SEQUENCE (a horizontal tab appears as the two characters backslash-t), not as the raw byte. Fixed text: `Security configuration with name "` + the escaped name + `" does not exist.`
Emulator: the same sentence but with the raw control byte embedded in the JSON string value.
Why: the response payload carries an un-escaped control character a strict consumer may reject or mangle, and the name as displayed no longer round-trips to the name the client sent.
Fix: the EMR crate's error-message renderer for DescribeSecurityConfiguration -- escape control characters in echoed names.
Traces: emr-delete-security-configuration-name-pattern-edge#task#5.

Cause 6 of 8: DescribeReleaseLabel serves a stale, mis-ordered Applications catalog for a release label.
AWS: Smithy: DescribeReleaseLabel(ReleaseLabel, NextToken, MaxResults @range 1..100) -> output Applications: SimplifiedApplicationList of SimplifiedApplication{Name, Version}. Content is recorded behavior only: the recording returns, for the requested release label, a specific set of application names AND the version each carries in that release.
Emulator: returns a DIFFERENT application set and different versions for the same release label -- several entries are absent (e.g. the recording's Hue, JupyterHub, Pig and Zeppelin entries) while others the recording does not list are present, and the versions of the applications that do match are behind the recorded ones. The membership and ordering of the list are both wrong, not just the version strings.
Why: callers use this catalog to pick a release label that carries the applications and versions they need; a cluster provisioned from the emulator's answer resolves applications real EMR would not supply at that label, and version-gating logic reads a version the release does not have.
Fix: the EMR crate's release-label catalog data and the DescribeReleaseLabel handler that serves `Applications` from it.
Traces: emr-describe-release-label-max-results-range#task#1 (cluster also covers task#2, task#3, task#4).

Cause 7 of 8: GetSession's malformed-cluster-id refusal answers ValidationException and drops ErrorCode/Message entirely.
AWS: Smithy: GetSession(ClusterId required, SessionId required) -> InvalidRequestException (400) whose members are `ErrorCode` (@length 1..256) and `Message`. Recorded behavior: HTTP 400 with `__type` = `InvalidRequestException`, `ErrorCode` = `MalformedClusterId` and `Message` = `Cluster id '<value>' is not valid.` (fixed text `Cluster id '` + the cluster id from the request + `' is not valid.`).
Emulator: HTTP 400 with `__type` = `ValidationException` and NO `ErrorCode` or `Message` member at all (it serializes a lowercase `message` instead).
Why: `ErrorCode` is the only programmatic discriminator for this refusal class, and an unmodelled `ValidationException` is unmatchable by a generated SDK's error dispatcher for this operation; the client gets an error it cannot classify.
Fix: GetSession's refusal branch and the EMR error serializer -- raise `InvalidRequestException` with `ErrorCode`/`Message` populated on this path.
Traces: emr-get-session-id-length-bound#task#3.

Cause 8 of 8: ListNotebookExecutions refuses with 400 a request AWS answers 200 with an empty list.
AWS: Smithy: ListNotebookExecutions(EditorId target XmlStringMaxLen256 @length 0..256 @pattern, Status, From, To, Marker, ExecutionEngineId) -> output NotebookExecutions, Marker. Recorded behavior: HTTP 200 with `NotebookExecutions` present and EMPTY -- a filter that matches nothing is a successful empty page, not a refusal.
Emulator: HTTP 400, and the `NotebookExecutions` member is absent from the response.
Why: a list call that should page through zero results fails outright; pagination and "does anything match" checks treat a normal empty result as a client error and abort.
Fix: ListNotebookExecutions' handler in the EMR crate -- return 200 with an empty `NotebookExecutions` list when the filter matches nothing.
Traces: emr-list-notebook-executions-id-control-character#task#4.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (summary: steps_total 856, steps_passed 772, steps_mismatched 82, score_pct 90.2, emulator_up true, bootstrap_signal false, divergence_count 54). All 8 clusters below are net-new: empty `stub_path`, empty `owned_by`.

1. emr-security-configuration-name-length-bound#task#2 DescribeSecurityConfiguration, expected 400 got 200: `status: expected 400, got 200`, `$.__type: missing (expected 'InvalidRequestException', got None)`, `$.Message: missing (expected "1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 256", got None)`; divergence_key service=elasticmapreduce|DescribeSecurityConfiguration|status=400->200|keys=$.Message,$.__type,status.
2. emr-security-configuration-name-length-edge#task#3 DeleteSecurityConfiguration, expected 400 got 200: `status: expected 400, got 200`, `$: empty_body (expected {'__type': 'InvalidRequestException', 'Message': "1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 256"}, got {})`.
3. emr-create-persistent-app-ui-profiler-type-outside-enum#task#4 CreatePersistentAppUI, 400->400: `$.__type: value_mismatch (expected 'ValidationException', got 'InvalidRequestException')`, `$.message: value_mismatch (expected 'ProfilerType is not valid.', got "1 validation error detected: Value 'SPARKUI' at 'profilerType' failed to satisfy constraint: Member must satisfy enum value set: [YTS, TEZUI, SHS]")`; affected_count 2.
4. emr-create-persistent-app-ui-target-arn-cluster-id-length-edge#task#2 CreatePersistentAppUI, 400->400: `$.message: value_mismatch (expected "'arn:aws:elasticmapreduce:<region>:<account>:cluster/j-KKK...K' is not valid.", got 'Cluster id is not valid.')`; affected_count 3. The region/account/id in the recorded ARN are per-run values; the requirement is that the supplied ARN is echoed.
5. emr-delete-security-configuration-name-pattern-edge#task#5 DescribeSecurityConfiguration, 400->400: `$.Message: value_mismatch (expected 'Security configuration with name "<name>\\t" does not exist.', got 'Security configuration with name "<name>\t" does not exist.')` -- expected two characters backslash+t, actual a raw TAB byte.
6. emr-describe-release-label-max-results-range#task#1 DescribeReleaseLabel, 200->200: 15 diverging keys, e.g. `$.Applications[0].Version: value_mismatch (expected '1.300032.2', got '1.300031.1')`, `$.Applications[4].Version: value_mismatch (expected '3.4.1', got '3.4.0')`, `$.Applications[6]: extra (expected {'Name': 'Hue', 'Version': '4.11.0'}, got {'Name': 'Hudi', 'Version': '0.15.0'})`, `$.Applications[8]: extra (expected {'Name': 'JupyterHub', ...}, got {'Name': 'Iceberg', ...})`, `$.Applications[12]: extra (expected {'Name': 'Pig', ...}, got {'Name': 'MXNet', ...})`, `$.Applications[18]: extra (expected {'Name': 'Zeppelin', ...}, got {'Name': 'Sqoop', ...})`; affected_count 4.
7. emr-get-session-id-length-bound#task#3 GetSession, 400->400: `$.__type: value_mismatch (expected 'InvalidRequestException', got 'ValidationException')`, `$.ErrorCode: missing (expected 'MalformedClusterId', got None)`, `$.Message: missing (expected "Cluster id 'j-SIM2REALUNKN0' is not valid.", got None)`.
8. emr-list-notebook-executions-id-control-character#task#4 ListNotebookExecutions, expected 200 got 400: `status: expected 200, got 400`, `$.NotebookExecutions: missing (expected [], got None)`.

## Steps to Reproduce
Boot the emulator and replay these steps from wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`). All eight must pass before this issue is closed:
1. emr-security-configuration-name-length-bound#task#2 -- DescribeSecurityConfiguration with a Name longer than 256 chars; assert 400, `__type` `InvalidRequestException` and the `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 256` message.
2. emr-security-configuration-name-length-edge#task#3 -- DeleteSecurityConfiguration with the same over-long Name; assert 400 and the same error body, not an empty 200.
3. emr-create-persistent-app-ui-profiler-type-outside-enum#task#4 -- CreatePersistentAppUI with a ProfilerType outside [SHS, TEZUI, YTS]; assert 400, `__type` `ValidationException` and `message` == `ProfilerType is not valid.` exactly (no value echoed, no enum set listed).
4. emr-create-persistent-app-ui-target-arn-cluster-id-length-edge#task#2 -- CreatePersistentAppUI whose TargetResourceArn embeds an over-long cluster id; assert `message` == `'<the full ARN as sent>' is not valid.`
5. emr-delete-security-configuration-name-pattern-edge#task#5 -- DescribeSecurityConfiguration for an absent name containing a tab; assert the `Message` renders the tab as the escape sequence, not a raw control byte.
6. emr-describe-release-label-max-results-range#task#1 -- DescribeReleaseLabel for the fixture's release label; assert the `Applications` list matches the recorded set, order and versions.
7. emr-get-session-id-length-bound#task#3 -- GetSession with a malformed cluster id; assert 400, `__type` `InvalidRequestException`, `ErrorCode` `MalformedClusterId`, `Message` == `Cluster id '<id>' is not valid.`
8. emr-list-notebook-executions-id-control-character#task#4 -- ListNotebookExecutions with a filter that matches nothing; assert 200 and `NotebookExecutions` present as an empty list.
