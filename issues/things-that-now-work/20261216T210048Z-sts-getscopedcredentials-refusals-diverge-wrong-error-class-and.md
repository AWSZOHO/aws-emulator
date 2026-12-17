Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sts.scoped-credentials-fourth-scope-down-layer-rejected sts.scoped-credentials-without-policy-or-duration-rejected sts.scoped-credentials-cannot-outlive-the-calling-session sts.scoped-credentials-duration-seconds-range-rejected sts.scoped-credentials-policy-length-and-duration-range-edges sts.scoped-session-description-outside-latin1-printables-rejected sts.scoped-session-description-rejects-the-gap-between-tilde-and-inverted-exclamation sts.scoped-credentials-refuse-a-session-token-past-its-size-limit
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts.scoped-credentials-fourth-scope-down-layer-rejected|run#23|AssertionError|assert got == want, f"a fourth layer gave {got!r}, expected {want!r}"
Issue-Key: sts.scoped-credentials-without-policy-or-duration-rejected|run#22|AssertionError|assert got == want, f"a request with neither member gave {got!r}, expected {want!r}"
Issue-Key: sts.scoped-credentials-cannot-outlive-the-calling-session|run#23|AssertionError|assert stated.isdigit(), f"{code!r}: {message!r} names no remaining lifetime"
Issue-Key: sts.scoped-credentials-duration-seconds-range-rejected|run#32|AssertionError|assert stated.isdigit(), f"DurationSeconds {_CEILING}: {code!r} {message!r} states no remaining lifetime"
Issue-Key: sts.scoped-credentials-policy-length-and-duration-range-edges|run#30|AssertionError|assert remaining.isdigit() and 0 < int(remaining) <= 3600, f"{code!r}: {message!r}"
Issue-Key: sts.scoped-session-description-outside-latin1-printables-rejected|run#19|AssertionError|assert got == expected, f"description {bad!r} answered {got!r}, expected {expected!r}"
Issue-Key: sts.scoped-session-description-rejects-the-gap-between-tilde-and-inverted-exclamation|run#20|AssertionError|assert got == want, f"a description holding {label} gave {got!r}, expected {want!r}"
Issue-Key: sts.scoped-credentials-refuse-a-session-token-past-its-size-limit|run#25|AssertionError|assert _check_issued(padded, "tagged + padded") == _TOKEN_LIMIT, (
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# sts GetScopedCredentials refusals diverge: wrong error class and status for a fourth layer and for a request with neither member, InsufficientSessionLifetime states no remaining lifetime, the description-pattern message echoes the raw control character, and the size floor is ignored (5 causes)

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetScopedCredentials

## Description
Five net-new causes on the GetScopedCredentials refusal surface. All are message/class-level requirements: an HTTP status, an error code and an error message are requirements, and each fixed sentence below is quoted as AWS words it, with the variable parts named.

Cause 1 of 5 — the fourth scope-down layer is refused as the wrong error, at the wrong status.
AWS: a session may be scoped down at most three times; the fourth GetScopedCredentials on that chain is refused with ValidationError at HTTP 400 and the message "Credentials have reached the maximum scope down limit and cannot be scoped down further." (fixed text, no variable parts).
Emulator: ('AccessDenied', 'A maximum of 3 scope down policy layers are allowed per session.', 403) — a different code, a different class of refusal (403 authorization instead of 400 validation) and the emulator's own wording.
Why: a client retries or re-authenticates on 403 AccessDenied but surfaces a 400 ValidationError to the caller, so the layer limit is mistaken for a permissions problem.
Fix: the sts GetScopedCredentials handler — the scope-down depth check and its error mapping.
Traces: sts.scoped-credentials-fourth-scope-down-layer-rejected

Cause 2 of 5 — a request with neither Policy nor DurationSeconds is refused as the wrong error with the wrong sentence.
AWS: ValidationError, "At least one of the Policy or DurationSeconds parameters must be specified." (fixed text).
Emulator: ('ValidationException', 'A request must provide at least one of Policy or DurationSeconds.').
Why: the error code a client matches on (ValidationError) never appears, and the message is reworded.
Fix: GetScopedCredentials input validation and its error mapping.
Traces: sts.scoped-credentials-without-policy-or-duration-rejected

Cause 3 of 5 — the InsufficientSessionLifetime refusal does not state the remaining lifetime.
AWS: when the requested DurationSeconds exceeds what is left of the calling session, the refusal names the remaining lifetime it is measured against, so the caller can pick a duration that fits.
Emulator: ('InsufficientSessionLifetime', 'The requested DurationSeconds exceeds the remaining lifetime of the calling session.') — the sentence names no remaining lifetime at all, for every such refusal (the plain over-long duration, the duration-range edges and the combined policy-length/duration-edge case).
Why: a client cannot compute a duration that would be accepted from the refusal, so the only recovery is to guess.
Fix: the GetScopedCredentials duration check — include the calling session's remaining lifetime in the message.
Traces: sts.scoped-credentials-cannot-outlive-the-calling-session, sts.scoped-credentials-duration-seconds-range-rejected, sts.scoped-credentials-policy-length-and-duration-range-edges

Cause 4 of 5 — the scopedSessionDescription pattern violation echoes the raw control character instead of the replacement character.
AWS: the validation message quotes the offending value with each character outside the permitted set rendered as U+FFFD, i.e. "1 validation error detected: Value 'nightly\ufffdexport' at 'scopedSessionDescription' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0009\\u000A\\u000D\\u0020-\\u007E\\u00A1-\\u00FF]*" — the member name, the pattern and the sentence structure are fixed; the quoted value comes from the request, with the unprintable characters replaced.
Emulator: emits the raw byte: "Value 'nightly\x7fexport' at 'scopedSessionDescription' ..." (same for a description holding U+007F).
Why: the message is not safely renderable/loggable and differs from AWS's for the same violation; a client comparing the echoed value sees a different string.
Fix: the sts input-validation message formatter — sanitize the echoed value when quoting a pattern violation.
Traces: sts.scoped-session-description-outside-latin1-printables-rejected, sts.scoped-session-description-rejects-the-gap-between-tilde-and-inverted-exclamation

Cause 5 of 5 — MinimumSessionTokenSize is ignored by GetScopedCredentials, so the token is never padded to the requested floor.
AWS: a request asking for a minimum session-token size returns a token padded to at least that many bytes and reports it in SessionTokenSize.
Emulator: padding to 4096 gives SessionTokenSize 712 — the floor has no effect. This is the GetScopedCredentials face of the already-open 20261127T121249Z-iam-sts-sts-ignores-minimumsessiontokensize-on-assumerole-and-getsessiontoken-the.md and 20261209T105135Z-sts-assumerole-discards-minimumsessiontokensize-on-the-wire-so.md (those name AssumeRole/GetSessionToken); this check is not listed on either.
Why: a client that sizes its credential store from the requested floor receives a token far below it and cannot test the size limit at all.
Fix: the GetScopedCredentials token minting path — honour MinimumSessionTokenSize and report the padded size.
Traces: sts.scoped-credentials-refuse-a-session-token-past-its-size-limit

## Evidence
- sts.scoped-credentials-fourth-scope-down-layer-rejected: a fourth layer gave ('AccessDenied', 'A maximum of 3 scope down policy layers are allowed per session.', 403), expected ('ValidationError', 'Credentials have reached the maximum scope down limit and cannot be scoped down further.', 400)
- sts.scoped-credentials-without-policy-or-duration-rejected: a request with neither member gave ('ValidationException', 'A request must provide at least one of Policy or DurationSeconds.'), expected ('ValidationError', 'At least one of the Policy or DurationSeconds parameters must be specified.')
- sts.scoped-credentials-cannot-outlive-the-calling-session: 'InsufficientSessionLifetime': 'The requested DurationSeconds exceeds the remaining lifetime of the calling session.' names no remaining lifetime
- sts.scoped-credentials-duration-seconds-range-rejected: DurationSeconds 129600: 'InsufficientSessionLifetime' ... states no remaining lifetime
- sts.scoped-credentials-policy-length-and-duration-range-edges: same InsufficientSessionLifetime sentence
- sts.scoped-session-description-outside-latin1-printables-rejected / ...rejects-the-gap-between-tilde-and-inverted-exclamation: answered "Value 'nightly\x7fexport' at 'scopedSessionDescription' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0009\\u000A\\u000D\\u0020-\\u007E\\u00A1-\\u00FF]*", expected the same sentence with the value rendered 'nightly\ufffdexport'
- sts.scoped-credentials-refuse-a-session-token-past-its-size-limit: padding to 4096 gave SessionTokenSize 712

## Steps to Reproduce
1. AssumeRole, then call GetScopedCredentials three times in a chain and a fourth time — read code/message/status.
2. Call GetScopedCredentials with neither Policy nor DurationSeconds — read code/message.
3. Call GetScopedCredentials with DurationSeconds beyond the calling session's remaining lifetime (e.g. 129600) — read the InsufficientSessionLifetime message.
4. Call GetScopedCredentials with scopedSessionDescription='nightly\x7fexport' — read the echoed value in the pattern-violation message.
5. Call GetScopedCredentials asking for a 4096-byte minimum session token — read SessionTokenSize.
