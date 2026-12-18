Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfigdata.appconfigdata-concurrent-token-reuse-all-succeed-idempotent appconfigdata.appconfigdata-invalid-configuration-token-rejected appconfigdata.early-poll-rejected-when-minimum-interval-requested appconfigdata.poll-token-rotates-on-every-response appconfigdata.session-token-scoped-to-configuration-profile
Issue-Shape-Id: com.amazonaws.appconfigdata#AppConfigData
Issue-Key: appconfigdata.appconfigdata-concurrent-token-reuse-all-succeed-idempotent|run#10|AssertionError|assert len(failures) == 0, f"expected no rejections on token reuse, got: {failures}"
Issue-Key: appconfigdata|GetLatestConfiguration|BadRequestException
Issue-Finder-Service: com.amazonaws.appconfigdata#AppConfigData
Issue-Trace-Services: com.amazonaws.appconfigdata#AppConfigData
Issue-Commit: 6805e52302c476b74f8ca5b5ddf763f07cd17618

# GetLatestConfiguration spends the presented ConfigurationToken, so re-presenting a token the session minted is refused 400 BadRequestException "Token expired" instead of being served again

> _Note: this issue was identified against the code base at commit `6805e52302c476b74f8ca5b5ddf763f07cd17618`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLatestConfiguration

## Description
Cause 1 of 1: GetLatestConfiguration treats a ConfigurationToken as single-use. The handler records the poll against the presented token (`spend_token`) and the store's own verdict function then answers that token `TokenLookup::Expired` for every later poll, so any second presentation of the SAME token — sequentially, or concurrently from several threads — is refused instead of served. Five behavioral checks fail on exactly this one call pattern.

AWS: Smithy model — GetLatestConfiguration is `@readonly`, input member `GetLatestConfigurationRequest$ConfigurationToken` targets `Token` (`@pattern ^\S{1,8192}$`, `@required`, `@httpQuery(configuration_token)`), and the only modeled refusals are BadRequestException (400), ResourceNotFoundException (404), ThrottlingException (429), InternalServerException (500). The operation's own documentation prose says "Each configuration token is only valid for one call to GetLatestConfiguration", but the RECORDED behavior of the real service contradicts that prose and is what the suite replays: a token the service minted keeps resolving for the session's lifetime (24h), and re-presenting it is answered 200 with the configuration bytes, a `Content-Type` header, a `Next-Poll-Interval-In-Seconds` header and a FRESH `Next-Poll-Configuration-Token` header. Recorded behavior only, for the reuse case: the real service's "should always replace the token" guidance is advisory, not an enforced rejection — the `@readonly` trait says the call changes no state the next call's answer depends on. The recorded refusals of this operation that DO exist are for a token the service never minted (400 BadRequestException, `Message: "Token not valid"`, `Reason: "InvalidParameters"`, `Details.InvalidParameters.ConfigurationToken.Problem: "Corrupted"`) and for polling before a negotiated minimum interval (`Message: "Request too early"`, `Problem: "PollIntervalNotSatisfied"`), both of which the emulator already answers correctly.

Emulator: the second and every later poll of one token is refused HTTP 400 BadRequestException with `Message: "Token expired"`, `Reason: "InvalidParameters"`, `Details.InvalidParameters.ConfigurationToken.Problem: "Expired"`. In the message, `"Token expired"` is fixed text the service pairs with the `Expired` problem and carries nothing from the request — the defect is not the wording but that this refusal class is reached at all for a live token; the request-derived part of a correct answer here is the configuration payload, its content type and a newly minted successor token. Concretely: the 6-way concurrent replay of one initial token serves 1 poll and refuses 5 with BadRequestException; a sequential second poll of the initial token is refused; re-presenting the initial token of a rate-gated session (which must still be served, because the interval binds the successor token and not the session) is refused; and after chaining four polls, none of the superseded tokens of the chain resolves any more.

Why: a client relying on AWS's behavior breaks in three ways. (1) Any client that retries a poll — an SDK retry on a dropped response, a client that persists its token across a restart, the AppConfig agent's own re-read — gets a hard 400 for a token that is still valid for 24 hours, and because it cannot tell a spent token from a corrupted one it must restart the whole configuration session. (2) Concurrency is broken: two threads or processes sharing one session token cannot both be served, so a client fans out and 5 of 6 polls fail. (3) A rate-gated session's initial token becomes unusable after one poll, turning `RequiredMinimumPollIntervalInSeconds` into a session-wide lock instead of a floor on the successor token's cadence.

Fix: in the GetLatestConfiguration handler's rotation step — drop the spend of the presented token so a token's usability is bounded by its own lifetime (and by the session's withdrawal) and nothing else, and keep minting a successor on every served poll; the store's token-verdict function must then stop reporting a previously-served token as `Expired`, and the cap/eviction ordering that keys off "has served a poll" needs a replacement ordering that does not imply unusability.

Traces: the five failing checks listed under `### appconfigdata` in the behavioral report (see trace_ids). Code citations: services/service-com-amazonaws-appconfigdata-appconfigdata/src/ops/get_latest_configuration.rs:603-606 (`state.spend_token(&token, rotation_at);` with the comment "The presented token has now served the one call it authorises, so it is spent"), :413-421 (STEP 1 mapping `TokenLookup::Expired` to `bad_configuration_token("Expired")`), :594-602 (the same mapping in the rotation re-check), :225-229 (`TOKEN_PROBLEM_MESSAGES`, `("Expired", "Token expired")`); services/service-com-amazonaws-appconfigdata-appconfigdata/src/state.rs:826-837 (`spend_token` writing `last_used_at`, documented from the model's "only valid for one call" prose) and :790-800 (`lookup_token`). This is distinct from the open issues 20261213T181533Z-appconfigdata-getlatestconfiguration-wrong-behavior--r5 and 20261215T065853Z-appconfigdata-getlatestconfiguration-error-response--r6, which concern WHICH problem a refusal names and the withdrawal deadline, not whether a reused live token is refused at all; it is also distinct from the fixed issues 20261209T155005Z and 20261209T172925Z, which changed the verdict for tokens swept or expired mid-call and left the deliberate single-use spend in place.

## Evidence
Check appconfigdata.appconfigdata-concurrent-token-reuse-all-succeed-idempotent — six threads poll one InitialConfigurationToken.
  Expected (recorded AWS): all 6 polls answered 200, every one carrying the identical payload b'{"race": true}' and a NextPollConfigurationToken.
  Actual (emulator): AssertionError: expected no rejections on token reuse, got: [('error', 'BadRequestException'), ('error', 'BadRequestException'), ('error', 'BadRequestException'), ('error', 'BadRequestException'), ('error', 'BadRequestException')] — 1 served, 5 refused.

Check appconfigdata.appconfigdata-invalid-configuration-token-rejected — poll the initial token, then poll it again.
  Expected: the second poll answers 200 with the deployed content and a NextPollConfigurationToken ("a ConfigurationToken is not single-use").
  Actual: botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the GetLatestConfiguration operation: Token expired (HTTP 400, Reason InvalidParameters, Details.InvalidParameters.ConfigurationToken.Problem = "Expired").

Check appconfigdata.early-poll-rejected-when-minimum-interval-requested — with RequiredMinimumPollIntervalInSeconds=60, the early poll of the SUCCESSOR token is correctly refused 400 "Request too early"/PollIntervalNotSatisfied (those assertions pass); the check then re-presents the INITIAL token, which AWS still serves because "the poll interval is not a session-wide lock".
  Expected: 200 with the deployed payload.
  Actual: BadRequestException ... : Token expired.

Check appconfigdata.poll-token-rotates-on-every-response — four chained polls, then the initial and every superseded token of the chain are re-presented, all of which AWS still resolves.
  Expected: each still resolves to the session's configuration.
  Actual: BadRequestException ... : Token expired.

Check appconfigdata.session-token-scoped-to-configuration-profile — two profiles A and B in one application/environment, each polled once, then each initial token re-presented in the reverse order to prove the profile binding lives in the token.
  Expected: B serves b'{"profile":"bravo","flag":true}' and A serves b'{"profile":"alpha","flag":false}'.
  Actual: BadRequestException ... : Token expired on the re-presentation.

Emulator source showing the cause — src/ops/get_latest_configuration.rs:603-606:
    // The presented token has now served the one call it authorises, so it is spent:
    // the successor minted below is the token the next poll of this session presents.
    state.spend_token(&token, rotation_at);
and src/state.rs:833-837:
    pub fn spend_token(&mut self, token: &str, now: SystemTime) {
        if let Some(session) = self.sessions.get_mut(token) {
            session.last_used_at = Some(now);
        }
    }
which makes `lookup_token` answer `TokenLookup::Expired`, mapped at get_latest_configuration.rs:415-417 to `bad_configuration_token("Expired")` -> `Message: "Token expired"` (TOKEN_PROBLEM_MESSAGES, line 227).

Smithy (model_path services/service-com-amazonaws-appconfigdata-appconfigdata/smithy-model/com-amazonaws-appconfigdata-appconfigdata.json): GetLatestConfiguration is `readonly: true`, http GET /configuration, success 200; output members NextPollConfigurationToken (@httpHeader Next-Poll-Configuration-Token), NextPollIntervalInSeconds, ContentType, Configuration (@httpPayload), VersionLabel; errors BadRequestException(400), ResourceNotFoundException(404), ThrottlingException(429), InternalServerException(500).

## Steps to Reproduce
1. Boot the emulator with AppConfigData and the AppConfig control plane over one shared engine.
2. Create an application, environment, configuration profile (LocationUri=hosted) and deployment strategy (duration 0, growth 100, bake 0, ReplicateTo=NONE); create a hosted configuration version with content b'{"single": "use"}' and ContentType application/json; StartDeployment and poll GetDeployment until State == COMPLETE.
3. acd.start_configuration_session(ApplicationIdentifier=app, EnvironmentIdentifier=env, ConfigurationProfileIdentifier=cp) and keep InitialConfigurationToken T.
4. acd.get_latest_configuration(ConfigurationToken=T) — observed 200 with the deployed bytes and a NextPollConfigurationToken (correct).
5. acd.get_latest_configuration(ConfigurationToken=T) again — observed HTTP 400 BadRequestException, Message "Token expired", Reason "InvalidParameters", Details.InvalidParameters.ConfigurationToken.Problem "Expired". Expected per the recording: 200 with the same bytes and a fresh NextPollConfigurationToken.
6. Concurrency variant: dispatch 6 simultaneous get_latest_configuration calls with the same T from a thread pool — observed 1 success and 5 BadRequestException. Expected: all 6 served with the identical payload.
7. Chain variant: poll T, then its successor, then the next, four times; re-present T and every superseded token — observed each refused "Token expired". Expected: each still resolves to the session's configuration.
8. Rate-gate variant: StartConfigurationSession with RequiredMinimumPollIntervalInSeconds=60, poll the initial token once, confirm the successor is refused "Request too early"/PollIntervalNotSatisfied, then re-present the INITIAL token — observed "Token expired". Expected: 200 with the payload, because the interval binds the successor token, not the session.
