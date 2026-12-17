Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sts.scoped-credentials-refuse-a-session-token-past-its-size-limit
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts.scoped-credentials-refuse-a-session-token-past-its-size-limit|run#25|AssertionError|assert _check_issued(padded, "tagged + padded") == _TOKEN_LIMIT, (
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# sts GetScopedCredentials ignores MinimumSessionTokenSize, and the session token cannot be lengthened from a service crate

> _Split out of `issues/things-that-now-work/20261216T210048Z-sts-getscopedcredentials-refusals-diverge-wrong-error-class-and.md` (its cause 5 of 5), whose other four causes are fixed. This report carries the replay key that does NOT pass, re-filed here so it is not recorded as working. A later fixer starts from here rather than from scratch._

## Operation
GetScopedCredentials

## Description
One cause, and it is BLOCKED on a file the merge gate refuses to let a fix edit rather than
unimplemented.

AWS: a request asking for a minimum session-token size
(`GetScopedCredentialsRequest$MinimumSessionTokenSize`, `minimumSessionTokenSizeType`, range
0..4096 — "STS increases the session token to at least this size, regardless of its actual
content") is vended a session token padded to at least that many bytes, and reports it in
`SessionTokenSize` with `SessionTokenUtilization` as that size's share of the 4,096-byte
maximum. The padded token still authenticates: the credentials it belongs to go on signing
requests.

Emulator: the member is accepted and then has no effect — a request asking for 4,096 bytes is
answered with the unpadded token's own size (712 in the observed runs; 712 is this emulator's
mint length and is not itself the requirement). The relation is the requirement: the size
reported equals the floor that was asked for, measured on the token the response carries.

Why it is BLOCKED, and on what: a session token is credential material, and the only thing in
this emulator that creates credential material is the core credential store, which mints a
token of ONE length and offers no way to ask for a longer one:

* `vendor/server/src/aws_credentials.rs:23` — `const SESSION_TOKEN_LENGTH: usize = 712`, the
  single length `AwsSession::mint` (:56) draws every session token at;
* `vendor/server/src/credential_store.rs:33` — `CredentialStore::create` takes only a
  `&'static dyn CredentialKind` and returns what that kind minted; the trait is SEALED
  (`credential_store.rs:17`, `sealed` being a module private to the core), so no crate under
  `services/` can supply a kind of its own, and the store exposes no update;
* `vendor/server/src/request_authentication.rs:306-319` — `own_session_token_presented`
  compares the presented `x-amz-security-token` to the stored secret EXACTLY, so a token this
  service padded after the mint would be a credential that cannot sign anything; and reporting
  the requested floor while vending 712 bytes would be a size no mint produced.

`services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/src/state.rs`
(`session_token_metrics`) records that reasoning and reports the size the token really has,
which is why every mint of this service is in the same position.

The required core change: a way to mint an `AWS_SESSION` whose `session_token` secret is at
least N bytes — for example a `CredentialStore::create_with_minimum_session_token_size(kind,
min_bytes)`, or a `CredentialKind` opened so the minting service states the size — so that the
token the response carries is the token authentication verifies. After it, every vending path
of this service honours the member through one change at each mint's
`session_token_metrics` call site.

Related open reports of the same family, all waiting on the same core change — one core change
closes all of them:
`issues/things-that-do-not-work/20261127T121249Z-iam-sts-sts-ignores-minimumsessiontokensize-on-assumerole-and-getsessiontoken-the.md`
(which names `AssumeRole` and `GetSessionToken`) and
`issues/things-that-do-not-work/20261209T105135Z-sts-assumerole-discards-minimumsessiontokensize-on-the-wire-so.md`.

Traces: sts.scoped-credentials-refuse-a-session-token-past-its-size-limit.

## Evidence
Check `sts.scoped-credentials-refuse-a-session-token-past-its-size-limit` — AssertionError:
"padding to 4096 gave SessionTokenSize 712". The check scopes a tagged session down asking for
a 4,096-byte minimum session token and reads `SessionTokenSize` off the response.
Expected: the floor it asked for. Actual: the unpadded mint's own size.

Replay after the parent fix: this unit still fails on this key; the parent's other seven units
pass, and `other_causes` was empty, so the parent fix caused nothing here.

## Steps to Reproduce
1. AssumeRole (any role of the account) to get a calling session.
2. Call GetScopedCredentials with that credential, a `Policy`, and
   `MinimumSessionTokenSize=4096`.
3. Read `SessionTokenSize`: the emulator reports the unpadded token's size; AWS reports 4,096
   and vends a token of that size that still signs requests.
4. The same holds for `AssumeRole`, `GetSessionToken`, `GetFederationToken`,
   `AssumeRoleWithSAML`, `AssumeRoleWithWebIdentity` and `AssumeRoot`, which is why the fix
   belongs in the one place that mints a session token.
