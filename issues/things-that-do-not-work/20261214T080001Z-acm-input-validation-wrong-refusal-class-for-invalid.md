Issue-Source: trace-sweep-divergence
Issue-Trace: acm-add-tags-certificate-arn-length-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-add-tags-certificate-arn-length-bounds acm-certificate-domain-validations-arn-length-bounds acm-certificate-error-paths
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|AddTagsToCertificate|4xx->4xx|$.message
Issue-Key: acm|ListCertificateDomainValidations|4xx->4xx|$.message
Issue-Key: acm|ImportCertificate|2xx->4xx|status
Issue-Related: 20261211T115629Z-acm-answers-resourcenotfoundexception-for-arns-aws-refuses-as.md
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 4fde28551e5a1217d87011659b557fad8661bd2f

# ACM input validation: wrong refusal class for invalid ARNs and a refused import (3 causes)

> _Note: this issue was identified against the code base at commit `4fde28551e5a1217d87011659b557fad8661bd2f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddTagsToCertificate

## Description
Three net-new wire divergences in ACM's request-admission stage: two operations answer the WRONG refusal class for a certificate ARN that is syntactically acceptable but not a valid/resolvable ACM ARN, and ImportCertificate REFUSES material the corpus records AWS accepting with HTTP 200. All three are decided before the operation does any useful work, so a client sees the wrong error code (causes 1-2) or no resource at all (cause 3).

Three causes, numbered below. Cause 1 and Cause 2 are the same family as the already-open issue 20261211T115629Z-acm-answers-resourcenotfoundexception-for-arns-aws-refuses-as.md, but the replay reports BOTH clusters as unowned (owned_by empty) while only the UpdateCertificateOptions cluster of that family is owned, so they are still live and are filed here; a fixer should treat that issue as related, not as covering them.

Cause 1 of 3 -- AddTagsToCertificate answers ResourceNotFoundException for an ARN AWS refuses as InvalidArnException.
AWS: Smithy AddTagsToCertificate.CertificateArn -> com.amazonaws.acm#Arn (required, @length 20..2048, @pattern ^arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$); the operation models InvalidArnException (errorKind client, httpError 400, doc: "The requested Amazon Resource Name (ARN) does not refer to an existing resource.") alongside ResourceNotFoundException. An ARN that satisfies @length/@pattern but is not a valid ACM certificate ARN (here: no region segment, an id made of a long run of repeated characters) is refused at the ARN-validity stage, BEFORE any certificate lookup: HTTP 400, __type InvalidArnException, message = the submitted ARN followed by AWS's fixed clause " is not a valid ARN" (fixed text: " is not a valid ARN"; variable part: the ARN exactly as the request submitted it -- the replay detail clips the recorded message at the ARN, and the sibling cluster acm-update-certificate-options-arn-refusals#task#4 shows that full wording for the same error class).
Emulator: HTTP 400 with __type ResourceNotFoundException and its certificate-lookup message -- the ARN-validity check never runs, so the request falls through to a state lookup and is reported as a missing certificate.
Why: a caller that catches InvalidArnException to tell "you sent a malformed identifier" from "the certificate is gone" takes the wrong branch; create-if-absent and retry/propagate logic invert, and a malformed-ARN bug in the caller is silently reported as a deleted resource.
Fix: AddTagsToCertificate's input validation in the ACM service crate -- validate ACM ARN structure (partition/region/account segments and certificate/<id> form) and raise InvalidArnException ahead of the state lookup.
Traces: acm-add-tags-certificate-arn-length-bounds#task#4.

Cause 2 of 3 -- ListCertificateDomainValidations answers ResourceNotFoundException for an ARN AWS refuses as ValidationException.
AWS: Smithy ListCertificateDomainValidations.CertificateArn -> CertificateArn (required, @length 20..2048, @pattern ^arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:certificate/[\w+=,.@-]+). The operation's own error set is AccessDeniedException, InvalidArgsException, ResourceNotFoundException, ThrottlingException -- it does NOT model InvalidArnException -- and the recorded refusal selects the service-common ValidationException (errorKind client, httpError 400, awsQueryError ValidationError). Recorded behavior: HTTP 400, __type ValidationException, message carrying the submitted ARN as its variable part. So the requirement for this operation is ValidationException, not InvalidArnException and not ResourceNotFoundException.
Emulator: HTTP 400 with __type ResourceNotFoundException.
Why: the emulator reports an error the client's own error set does model, so a strict client branches on a plausible-but-wrong code and reads a bad identifier as a vanished certificate; pagination/retry loops that treat ResourceNotFoundException as terminal-but-benign swallow a real input defect.
Fix: ListCertificateDomainValidations' input validation -- classify a certificate ARN that is not a valid ACM certificate ARN as ValidationException before any state lookup.
Traces: acm-certificate-domain-validations-arn-length-bounds#task#5.

Cause 3 of 3 -- ImportCertificate refuses with HTTP 400 an import the corpus records as accepted with HTTP 200, blocking the rest of the fixture.
AWS: Smithy ImportCertificate (Certificate -> CertificateBodyBlob @length 1..32768 required; PrivateKey -> PrivateKeyBlob @length 1..8192 required sensitive; CertificateChain -> CertificateChainBlob @length 1..2097152). The documented guideline list holds the CERTIFICATE BEING IMPORTED to "The current time must be between the Not Before and Not After certificate fields", and holds the chain only to "The certificate, private key, and certificate chain must be PEM-encoded" -- it states no current-validity requirement for chain members. Recorded behavior for this step: HTTP 200 with a CertificateArn body, which the fixture's later steps then exercise.
Emulator: HTTP 400 (the cluster reports only the status divergence: expected 200, got 400), so no certificate is created and the fixture's dependent steps cannot run -- this step is the corpus's one blocked step.
Hypothesis: the ImportCertificate handler now gates imports on a validity window (src/ops/import_certificate.rs documents refusals expired() "The certificate is expired. You can Import a certificate only during its validity period.", not_valid_yet() "The certificate is not valid yet. ..." and chain_outside_window() "A certificate in the chain is expired. ...", all ValidationException/400), and that gate is refusing this import -- most likely via the CHAIN check, which is stricter than the documented guideline list, or by applying the window check to material the recording shows accepted. Whichever arm fires, the requirement is that this request is admitted with HTTP 200 and a CertificateArn.
Why: an over-refusal at import is the worst kind for a client -- an IaC apply or a certificate-rotation pipeline that AWS lets through gets a hard 400 and never obtains an ARN, and every downstream association (ELB/CloudFront/API Gateway) is unreachable. Note the opposite direction is filed separately as 20261214T034324Z-acm-importcertificate-accepts-an-already-expired-certificate-http.md (an expired certificate accepted); the two must not be reconciled by widening or dropping the gate wholesale -- the certificate's own window is held, the chain's members are not.
Fix: ImportCertificate's material validation in the ACM service crate -- the validity-window gate must apply only as the operation documents it (the imported certificate's own Not Before/Not After), and the CertificateChain must be held to being PEM-encoded certificates, not to each member's window.
Traces: acm-certificate-error-paths#setup#1.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 535 steps, 520 passed, 14 mismatched, 1 blocked, score 97.2%, emulator_up true, bootstrap_signal false. The three clusters below carry stub_path "" and owned_by [] (net-new).

1. service=acm|AddTagsToCertificate|status=400->400|keys=$.__type,$.message -- fixture acm-add-tags-certificate-arn-length-bounds step task#4, verdict mismatch, expected_status 400, actual_status 400:
   $.__type: expected 'InvalidArnException', got 'ResourceNotFoundException'
   $.message: expected the submitted ARN 'arn:aws:acm::000000000000:certificate/aaaa...a' (+ AWS's " is not a valid ARN" clause; the detail clips the recorded value), got the emulator's certificate-lookup text.
   affected_count 1.

2. service=acm|ListCertificateDomainValidations|status=400->400|keys=$.__type,$.message -- fixture acm-certificate-domain-validations-arn-length-bounds step task#5, verdict mismatch, expected_status 400, actual_status 400:
   $.__type: expected 'ValidationException', got 'ResourceNotFoundException'
   $.message: expected a body carrying the submitted ARN 'arn:aws:acm::000000000000:certificate/cccc...c'.
   affected_count 1.

3. service=acm|ImportCertificate|status=200->400|keys=status -- fixture acm-certificate-error-paths step setup#1, verdict mismatch: "status: expected 200, got 400". No body keys are reported for this cluster, so the emulator's error code/message for the refusal is not in the replay output; the requirement is the recorded 200 + CertificateArn. This is the corpus's single blocked step's cause (steps_blocked 1).

Smithy citations (services/service-com-amazonaws-acm-certificatemanager/smithy-model/com-amazonaws-acm-certificatemanager.json): InvalidArnException -- client, httpError 400, doc "The requested Amazon Resource Name (ARN) does not refer to an existing resource.", bound to AddTagsToCertificate and ImportCertificate; ValidationException -- client, httpError 400, awsQueryError code ValidationError; ListCertificateDomainValidations errors = AccessDeniedException(403), InvalidArgsException(400), ResourceNotFoundException(400), ThrottlingException(400); Arn @length 20..2048 @pattern ^arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$; ImportCertificate documentation guideline list ("The current time must be between the Not Before and Not After certificate fields"; "The certificate, private key, and certificate chain must be PEM-encoded").
Code pointers for cause 3: services/service-com-amazonaws-acm-certificatemanager/src/ops/import_certificate.rs lines 735-769 (certificate_chain, per-member window check), 785-790 (chain_outside_window), 798-815 (expired/not_valid_yet).

## Steps to Reproduce
1. git_clone() and boot the emulator built from this checkout; point an acm client at it.
2. Cause 1: acm.add_tags_to_certificate(CertificateArn='arn:aws:acm::000000000000:certificate/' + 'a'*900, Tags=[{'Key':'k','Value':'v'}]) -> observe Error.Code 'ResourceNotFoundException'; AWS answers HTTP 400 InvalidArnException with '<arn> is not a valid ARN'.
3. Cause 2: acm.list_certificate_domain_validations(CertificateArn='arn:aws:acm::000000000000:certificate/' + 'c'*900) -> observe Error.Code 'ResourceNotFoundException'; AWS answers HTTP 400 ValidationException whose message carries the submitted ARN.
4. Cause 3: replay acm-certificate-error-paths#setup#1 (ImportCertificate with the fixture's certificate, private key and certificate chain) -> observe HTTP 400; AWS answers HTTP 200 with a CertificateArn, and the fixture's remaining steps then run instead of being blocked.
5. Re-replay all three bindings to confirm the fix: acm-add-tags-certificate-arn-length-bounds#task#4, acm-certificate-domain-validations-arn-length-bounds#task#5, acm-certificate-error-paths#setup#1.
