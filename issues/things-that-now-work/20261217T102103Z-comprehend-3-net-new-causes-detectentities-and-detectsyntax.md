Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend.detect-entities-offsets-index-spanish-german-and-japanese-text comprehend.detect-syntax-japanese-text-rejected comprehend.pii-redaction-job-replaces-email-and-ssn-with-type-names
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|DetectEntities|UnsupportedLanguageException
Issue-Key: comprehend|DetectSyntax|UnsupportedLanguageException
Issue-Key: comprehend.pii-redaction-job-replaces-email-and-ssn-with-type-names|run#20|AssertionError|assert len(redacted_keys) == 1, (
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: bf855c0d8f3095ae522bc84f4adcaa57b942d9a2

# comprehend: 3 net-new causes — DetectEntities and DetectSyntax refuse every non-English LanguageCode, and an ONLY_REDACTION PII job writes output.tar.gz instead of <input>.out

> _Note: this issue was identified against the code base at commit `bf855c0d8f3095ae522bc84f4adcaa57b942d9a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectEntities, DetectSyntax, StartPiiEntitiesDetectionJob

## Description
Three distinct root causes in the comprehend emulator, all grounded in failing behavioral checks. A fixer must close ALL THREE before submitting.

=== Cause 1 of 3: DetectEntities refuses every LanguageCode other than 'en' ===
Failing check: comprehend.detect-entities-offsets-index-spanish-german-and-japanese-text
AWS: Smithy: DetectEntities.LanguageCode targets the LanguageCode enum, whose value set is [en, es, fr, de, it, pt, ar, hi, ja, ko, zh, zh-TW]; the operation's modeled errors are InternalServerException(500), InvalidRequestException(400), ResourceUnavailableException(404), TextSizeLimitExceededException(400), UnsupportedLanguageException(400). UnsupportedLanguageException is documented as "Amazon Comprehend can't process the language of the input text" — it is for a language OUTSIDE the supported set, not for a member of the LanguageCode enum. For any value of that enum the pre-trained entity recognizer answers 200 with Entities whose BeginOffset/EndOffset index Text in code points.
Emulator: DetectEntities(Text=<Spanish sentence>, LanguageCode="es") is refused 400 UnsupportedLanguageException with the message "Amazon Comprehend can't process the language es: this emulator's entity recognizer has lexical resources for en only." The fixed text of that message is emulator-authored — it names "this emulator" and its lexical resources, wording AWS never emits — and only the language token ('es' here) is taken from the request. The same refusal is expected for the check's 'de' and 'ja' cases, which never run because 'es' is refused first.
Why: a client doing entity recognition on Spanish, German, Japanese or any other modeled language gets a 400 refusal where AWS returns entities, so every non-English entity-recognition path (and any offset handling for multibyte text behind it) is untestable and broken against the emulator.
Fix: the language gate of the DetectEntities handler and the entity recognizer backing it in the comprehend service crate (src/ops/detect_entities.rs and the inference engine it calls) — the accepted language set must be the full LanguageCode enum, and the emulator must not author its own refusal prose for a modeled language.

=== Cause 2 of 3: DetectSyntax refuses 'es', and the out-of-set language refusal is the wrong error ===
Failing check: comprehend.detect-syntax-japanese-text-rejected
AWS: Smithy: DetectSyntax.LanguageCode is required and targets SyntaxLanguageCode, whose value set is [en, es, fr, de, it, pt]. Spanish is IN that set, so DetectSyntax(Text="El perro come pan.", LanguageCode="es") answers 200 with SyntaxTokens whose BeginOffset/EndOffset index the text. A LanguageCode outside the enum (e.g. "ja") is refused by the protocol's enum validation with 400 ValidationException and the message "1 validation error detected: Value at 'languageCode' failed to satisfy constraint: Member must satisfy enum value set: [de, pt, en, it, fr, es]" — all of that is fixed text except the member path ('languageCode') and the enum value set, both of which come from the model/request.
Emulator: DetectSyntax(LanguageCode="es") is refused 400 UnsupportedLanguageException with the message "This emulator's syntax engine cannot process the language 'es'. Supported languages: en." — again emulator-authored prose, and the wrong error class even if the language were unsupported. Because the in-set Spanish call is refused, the check never reaches the out-of-set 'ja' call, so whether the emulator emits the ValidationException enum message for 'ja' is also unverified and must be made to match.
Why: a client tokenizing any of the five non-English syntax languages gets a 400 instead of SyntaxTokens, and a client that submits a genuinely out-of-set language gets UnsupportedLanguageException where AWS gives ValidationException — error-class-sensitive retry/branching logic takes the wrong branch.
Fix: the DetectSyntax handler's language gate and its syntax engine (src/ops/detect_syntax.rs) plus the request validation that enforces the SyntaxLanguageCode enum; a value outside the enum must be rejected as ValidationException with the modeled enum-set message, and the six in-set languages must be served.

=== Cause 3 of 3: an ONLY_REDACTION PII job writes an output.tar.gz archive instead of a plain-text <input>.out ===
Failing check: comprehend.pii-redaction-job-replaces-email-and-ssn-with-type-names
AWS: Smithy: OutputDataConfig.S3Uri documents the job-output contract explicitly — "When the topic detection job is finished, the service creates an output file in a directory specific to the job. The S3Uri field contains the location of the output file, called output.tar.gz" and then "For a PII entity detection job, the output file is plain text, not a compressed archive. The output file name is the same as the input file, with .out appended at the end." So a StartPiiEntitiesDetectionJob with Mode=ONLY_REDACTION and RedactionConfig.MaskMode=REPLACE_WITH_PII_ENTITY_TYPE, over an input object <prefix>/<name>, leaves exactly one object per input document, keyed <output-prefix>/<account>-PII-<jobid>/output/<name>.out, holding the input bytes with each detected PII span replaced by its bracketed type name and every other byte unchanged.
Emulator: after the job reports COMPLETED, the only object under the requested out/ prefix is the analysis-job archive layout 'out/<account>-PII-<jobid>/output/output.tar.gz'; no <name>.out object is written at all, so the redacted copy a client is told to read does not exist. (Reported as: "expected one records.txt.out under 'out/<account>-PII-<jobid>/output/output.tar.gz', found [... output.tar.gz]" — the account, job id and input name are per-run values; the requirement is the .out-per-input-document naming and plain-text body.)
Why: a client that runs a redaction job and then reads <input>.out — the documented artifact — finds nothing, and anything that unpacks the emulator's output.tar.gz gets the wrong artifact shape; the whole redaction data path is unusable.
Fix: the PII job's output writer / job-completion state in the comprehend service crate (the StartPiiEntitiesDetectionJob job runner and the S3 artifact it emits) must branch on PII jobs and write one plain-text <input>.out per input document instead of reusing the analysis-job output.tar.gz writer.
Related but distinct open issue: 20261210T023323Z-comprehend-describe-detectionjob-reports-the-request-s-s3.md covers Describe*DetectionJob reporting the request prefix rather than the job output location; it does not cover the artifact's name or format, which is this cause.

Traces: see trace_ids — one failing check per cause.

## Evidence
Cause 1 — comprehend.detect-entities-offsets-index-spanish-german-and-japanese-text:
  Expected (AWS): HTTP 200, Entities list for LanguageCode 'es' (and 'de', 'ja'), each entity's BeginOffset/EndOffset indexing Text in code points, the named city present as Type=LOCATION.
  Actual (emulator): botocore.errorfactory.UnsupportedLanguageException — "An error occurred (UnsupportedLanguageException) when calling the DetectEntities operation: Amazon Comprehend can't process the language es: this emulator's entity recognizer has lexical resources for en only." (HTTP 400). 'es' is a member of the modeled LanguageCode enum.

Cause 2 — comprehend.detect-syntax-japanese-text-rejected:
  Expected (AWS): DetectSyntax(Text="El perro come pan.", LanguageCode="es") -> 200 with SyntaxTokens containing 'perro'; DetectSyntax(LanguageCode="ja") -> 400 ValidationException, "1 validation error detected: Value at 'languageCode' failed to satisfy constraint: Member must satisfy enum value set: [de, pt, en, it, fr, es]".
  Actual (emulator): botocore.errorfactory.UnsupportedLanguageException — "An error occurred (UnsupportedLanguageException) when calling the DetectSyntax operation: This emulator's syntax engine cannot process the language 'es'. Supported languages: en." (HTTP 400) on the in-set Spanish control call.

Cause 3 — comprehend.pii-redaction-job-replaces-email-and-ssn-with-type-names:
  Expected (AWS): exactly one object ending in '/<input-name>.out' under the job's output prefix, whose plain-text body is the input with the email replaced by [EMAIL] and the SSN by [SSN] and every other byte unchanged (Smithy OutputDataConfig.S3Uri: "For a PII entity detection job, the output file is plain text, not a compressed archive. The output file name is the same as the input file, with .out appended at the end.").
  Actual (emulator): AssertionError at check line 218 — "expected one records.txt.out under 'out/000000000000-PII-<jobid>/output/output.tar.gz', found ['out/000000000000-PII-<jobid>/output/output.tar.gz']": the job wrote a compressed-archive artifact and no per-document .out object.

## Steps to Reproduce
Cause 1: call comprehend DetectEntities with Text="Jane Doe vive en Madrid desde hace muchos anos con su familia." and LanguageCode="es" (then "de" and "ja" with the corresponding texts). Observe a 400 UnsupportedLanguageException instead of a 200 Entities list.

Cause 2: call comprehend DetectSyntax with Text="El perro come pan." and LanguageCode="es". Observe a 400 UnsupportedLanguageException instead of 200 SyntaxTokens. Then call DetectSyntax with LanguageCode="ja" and confirm the refusal is 400 ValidationException with the modeled enum-value-set message.

Cause 3: create a bucket, PutObject in/records.txt with three lines containing an email and an SSN, create a Comprehend-trusted role with read/write on the bucket, then StartPiiEntitiesDetectionJob with InputDataConfig.S3Uri=s3://<bucket>/in/records.txt, InputFormat=ONE_DOC_PER_LINE, OutputDataConfig.S3Uri=s3://<bucket>/out/, Mode=ONLY_REDACTION, RedactionConfig={PiiEntityTypes:[EMAIL,SSN], MaskMode:REPLACE_WITH_PII_ENTITY_TYPE}, LanguageCode=en. Poll DescribePiiEntitiesDetectionJob to COMPLETED, then ListObjectsV2 under the reported output prefix: only output.tar.gz is present, no records.txt.out.
