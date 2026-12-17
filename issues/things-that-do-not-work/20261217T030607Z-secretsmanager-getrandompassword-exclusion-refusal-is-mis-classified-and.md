Issue-Source: trace-sweep-divergence
Issue-Trace: secretsmanager-random-password-space-only-pool-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: secretsmanager-random-password-space-only-pool-refused secretsmanager-get-random-password-refusal-precedence-and-punctuation-set
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager|GetRandomPassword|4xx->2xx|$.Message
Issue-Key: secretsmanager|GetRandomPassword|4xx->2xx|$.__type
Issue-Key: secretsmanager|GetRandomPassword|4xx->2xx|status
Issue-Key: secretsmanager|GetRandomPassword|2xx->4xx|$.RandomPassword
Issue-Key: secretsmanager|GetRandomPassword|2xx->4xx|status
Issue-Key: secretsmanager|GetRandomPassword|4xx->4xx|$.Message
Issue-Key: secretsmanager|GetRandomPassword|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07

# secretsmanager GetRandomPassword: exclusion refusal is mis-classified and raised on the wrong character pools

> _Note: this issue was identified against the code base at commit `cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRandomPassword

## Description
Three net-new root causes in GetRandomPassword's character-pool handling. None was marked ALREADY FILED or OWNED.

Cause 1 of 3: a fully excluded character pool is not refused.
AWS: Smithy GetRandomPassword declares InvalidRequestException (client, HTTP 400) and InvalidParameterException (service-common), and takes the Exclude*/IncludeSpace booleans plus ExcludeCharacters (@length 0..4096). When the Exclude flags and ExcludeCharacters together leave no character to draw from, the call is refused HTTP 400 with {"__type": "InvalidRequestException", "Message": "All characters have been excluded from selection."} — entirely fixed text. No password is returned.
Emulator: the call answers HTTP 200 with neither error member, serving a password from a pool AWS considers empty.
Why: a client that over-excludes gets a password in the emulator and a hard refusal in production, and the generated value can violate the very policy the exclusions encode.
Fix: the character-pool computation and its emptiness check in the GetRandomPassword handler.
Traces: secretsmanager-random-password-space-only-pool-refused#task#1.

Cause 2 of 3: a pool AWS can draw from is refused.
AWS: when the exclusions still leave at least one usable character, GetRandomPassword answers HTTP 200 with a RandomPassword of the requested PasswordLength drawn from that pool.
Emulator: the call answers HTTP 400 and no RandomPassword is returned.
Why: the complementary error to Cause 1 — a legitimate narrow-pool request (the usual way to satisfy a restrictive password policy) cannot be served at all.
Fix: same component as Cause 1 — the pool composition in GetRandomPassword, in particular how IncludeSpace and ExcludeCharacters combine.
Traces: secretsmanager-random-password-space-only-pool-refused#task#3.

Cause 3 of 3: the exclusion refusal is mis-classified and re-worded.
AWS: the empty-pool refusal is __type InvalidRequestException with "All characters have been excluded from selection."
Emulator: __type InvalidParameterException with "All characters of the desired type have been excluded."
Why: both the error class and the sentence differ, so an SDK handler keyed on InvalidRequestException does not catch it and message-matching clients do not recognise it.
Fix: the refusal construction in the GetRandomPassword handler — raise the modeled InvalidRequestException with AWS's sentence.
Traces: secretsmanager-get-random-password-refusal-precedence-and-punctuation-set#task#4.

## Evidence
Cause 1 (secretsmanager-random-password-space-only-pool-refused#task#1): expected HTTP 400 with {"__type": "InvalidRequestException", "Message": "All characters have been excluded from selection."}; got HTTP 200 with neither member.
Cause 2 (#task#3): expected HTTP 200 with $.RandomPassword of the requested length; got HTTP 400 and no RandomPassword.
Cause 3 (secretsmanager-get-random-password-refusal-precedence-and-punctuation-set#task#4): $.__type expected "InvalidRequestException", got "InvalidParameterException"; $.Message expected "All characters have been excluded from selection.", got "All characters of the desired type have been excluded."

## Steps to Reproduce
Cause 1: GetRandomPassword with every character class excluded (ExcludeNumbers/ExcludePunctuation/ExcludeUppercase/ExcludeLowercase all true) and IncludeSpace set so only the space would remain, plus ExcludeCharacters covering the rest — answers 200 instead of InvalidRequestException.
Cause 2: GetRandomPassword with exclusions that still leave a usable pool (e.g. IncludeSpace=true with a short PasswordLength) — refused 400 instead of returning a password.
Cause 3: GetRandomPassword with all classes excluded and no space included — the refusal is InvalidParameterException with the emulator's sentence.
