Issue-Source: trace-sweep-divergence
Issue-Trace: email-email-identity-verification-and-dkim-lifecycle
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: email-email-identity-verification-and-dkim-lifecycle
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2|PutEmailIdentityDkimSigningAttributes|2xx->2xx|$.DkimStatus
Issue-Key: sesv2|GetEmailIdentity|2xx->2xx|$.DkimAttributes.CurrentSigningKeyLength
Issue-Related: 20261029T171854Z-sesv2-email-identity-dkim-and-mail-from-attributes-are.md
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 088114f1af6501e424dc69370c8191f823420109

# SESv2 Easy-DKIM key-length rotation reports the wrong DKIM status and current key length

> _Note: this issue was identified against the code base at commit `088114f1af6501e424dc69370c8191f823420109`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEmailIdentityDkimSigningAttributes

## Description
Two net-new causes on the SESv2 Easy-DKIM signing-attributes path: rotating a domain identity's Easy-DKIM key length reports a DKIM status the verification process is not in, and the subsequent read reports the requested FUTURE key length as the key length currently IN USE. Both are state/serialization defects on the identity's DKIM attributes, not on the HTTP envelope.

Cause 1 of 2: PutEmailIdentityDkimSigningAttributes returns the wrong DkimStatus after an Easy-DKIM key-length change. AWS: Smithy PutEmailIdentityDkimSigningAttributes (PUT /v2/email/identities/{EmailIdentity}/dkim/signing, 200) output member DkimStatus targets DkimStatus, whose modelled values are PENDING | SUCCESS | FAILED | TEMPORARY_FAILURE | NOT_STARTED, documented as: NOT_STARTED - 'the DKIM verification process hasn't been initiated for the domain'; PENDING - 'the verification process was initiated, but Amazon SES hasn't yet detected the DKIM records in the DNS configuration for the domain'. When SigningAttributesOrigin is AWS_SES and the request only changes SigningAttributes.NextSigningKeyLength, a NEW key pair has not been generated and no new DKIM record has been published yet, so the status AWS reports on the rotation response is NOT_STARTED, not PENDING (recorded behavior: the recorded 200 response carries DkimStatus 'NOT_STARTED'). Emulator: the 200 response carries DkimStatus 'PENDING'. Why: a client that drives the documented NOT_STARTED -> PENDING -> SUCCESS progression (publishing the new CNAME records when it sees NOT_STARTED, then polling for SUCCESS) is told detection is already under way for a key pair it has not published records for, so it skips the DNS-publication step and then waits forever for a SUCCESS that cannot arrive. Fix: the PutEmailIdentityDkimSigningAttributes handler and the email-identity DKIM state it mutates - the status it records (and returns) for an Easy-DKIM key-length rotation. Traces: email-email-identity-verification-and-dkim-lifecycle#task#6.

Cause 2 of 2: GetEmailIdentity reports the newly requested key length as CurrentSigningKeyLength. AWS: Smithy DkimAttributes.CurrentSigningKeyLength is documented '[Easy DKIM] The key length of the DKIM key pair in use', and DkimAttributes.NextSigningKeyLength '[Easy DKIM] The key length of the future DKIM key pair to be generated. This can be changed at most once per day.' A PutEmailIdentityDkimSigningAttributes that sets a new key length therefore changes only the FUTURE key length; the key pair in use is unchanged until a new pair is generated, so a read immediately after the rotation still reports the previous key length as CurrentSigningKeyLength (recorded behavior: after rotating to the smaller key length, the recorded GetEmailIdentity reports CurrentSigningKeyLength 'RSA_2048_BIT' - the Easy-DKIM default in effect since creation - while the requested value appears as the next key length). The same read also OMITS VerificationInfo.ErrorType while verification has not failed. Emulator: GetEmailIdentity reports CurrentSigningKeyLength equal to the value just requested ('RSA_1024_BIT' in the recording), and sets VerificationInfo.ErrorType to 'TYPE_NOT_FOUND' although nothing failed. Why: a client cannot distinguish 'the new key length is scheduled' from 'the new key length is live', so it rotates again (hitting the once-per-day limit) or signs with assumptions about a key pair that does not exist; and it sees a verification error on an identity that has not failed verification. Fix: the identity state's DKIM key-length fields (a rotation must write the next key length and leave the current one alone) and the GetEmailIdentity serializer's VerificationInfo construction. Traces: email-email-identity-verification-and-dkim-lifecycle#task#10.

Neither cause's replay key is carried by an open issue. 20261029T171854Z-sesv2-email-identity-dkim-and-mail-from-attributes-are.md covers neighbouring defects on the same fixture (the create-time Status/NextSigningKeyLength/SigningHostedZone, the missing MailFromAttributes, and GetEmailIdentity's NextSigningKeyLength/SigningHostedZone omissions) but carries no key for PutEmailIdentityDkimSigningAttributes' DkimStatus nor for DkimAttributes.CurrentSigningKeyLength, so those two causes are filed here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (81 fixtures replayed, 495 steps, 84.4% passed).

Cause 1 - email-email-identity-verification-and-dkim-lifecycle#task#6, PutEmailIdentityDkimSigningAttributes, status 200 expected and 200 returned:
  $.DkimStatus: value_mismatch (expected 'NOT_STARTED', got 'PENDING')

Cause 2 - email-email-identity-verification-and-dkim-lifecycle#task#10, GetEmailIdentity, status 200 expected and 200 returned:
  $.DkimAttributes.CurrentSigningKeyLength: value_mismatch (expected 'RSA_2048_BIT', got 'RSA_1024_BIT')
  $.VerificationInfo.ErrorType: type_mismatch (expected None, got 'TYPE_NOT_FOUND')

The key-length identifiers above are the enum members of DkimSigningKeyLength as they appear in the recording; the requirement is the relationship (current = the pair in use, next = the pair to be generated), not those particular values.

## Steps to Reproduce
1. Replay fixture email-email-identity-verification-and-dkim-lifecycle and inspect steps task#6 and task#10.
2. Cause 1: CreateEmailIdentity for a domain identity, then call PutEmailIdentityDkimSigningAttributes with SigningAttributesOrigin=AWS_SES and SigningAttributes.NextSigningKeyLength set to a key length different from the one in effect. Compare the 200 response's DkimStatus: AWS reports NOT_STARTED, the emulator reports PENDING.
3. Cause 2: immediately afterwards call GetEmailIdentity on the same domain identity. Compare DkimAttributes.CurrentSigningKeyLength - AWS still reports the key length that was in use before the rotation (the requested one appears only as NextSigningKeyLength), the emulator reports the requested one - and compare VerificationInfo: AWS omits ErrorType while verification has not failed, the emulator returns ErrorType TYPE_NOT_FOUND.
