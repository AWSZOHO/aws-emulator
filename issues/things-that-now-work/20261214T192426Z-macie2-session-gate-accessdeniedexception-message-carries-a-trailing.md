Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: macie2.get-member-refused-while-macie-off
Issue-Shape-Id: com.amazonaws.macie2#Macie2
Issue-Key: macie2.get-member-refused-while-macie-off|run#5|AssertionError|assert session == _OFF, f"GetMacieSession answered {session!r}, expected {_OFF!r}"
Issue-Finder-Service: com.amazonaws.macie2#Macie2
Issue-Trace-Services: com.amazonaws.macie2#Macie2
Issue-Commit: 51e3fe6283add6ba0b8125ef32fd54694e81ba48

# macie2 session-gate AccessDeniedException message carries a trailing period AWS does not send ("Macie is not enabled." vs "Macie is not enabled")

> _Note: this issue was identified against the code base at commit `51e3fe6283add6ba0b8125ef32fd54694e81ba48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMacieSession

## Description
ONE cause, in macie2.

Cause 1 of 1: every macie2 operation that refuses a call because the caller's account has no Macie session in the addressed region answers the correct HTTP status (403) and the correct error code (AccessDeniedException), but a message whose fixed text ends in a full stop AWS does not emit. Failing check: macie2.get-member-refused-while-macie-off.

  AWS: Smithy (services/service-com-amazonaws-macie2-macie2/smithy-model/com-amazonaws-macie2-macie2.json): GetMacieSession GET /macie and GetMember GET /members/{id} both model AccessDeniedException with httpError 403, and that shape carries a single `message` member; the model pins no wording, so recorded behavior only for the text. The recorded refusal of a session-gated call from an account with Macie off is HTTP 403, code AccessDeniedException, message exactly `Macie is not enabled` — no trailing period. The entire message is fixed text: it interpolates no id, account, name or value, so there is no request- or state-derived variable part, and the one character of difference is the whole divergence.

  Emulator: the same calls answer HTTP 403 / AccessDeniedException with message `Macie is not enabled.` (trailing period). The replay shows GetMacieSession answering (403, 'AccessDeniedException', 'Macie is not enabled.') where the check expects (403, 'AccessDeniedException', 'Macie is not enabled'). The wording comes from one shared constant that every session gate stringifies into the exception's `message`, so GetMember, DisassociateMember, GetAllowList, ListAllowLists, DeleteAllowList and every other gated handler serve the same extra period.

  Why: for this error class the message is the only distinguishing payload besides the status and the code, and it is a requirement. A client, SDK error matcher, golden file or test suite that compares the refusal message against AWS's never matches; code that keys its "Macie is not enabled, call EnableMacie first" remediation branch off the exact message string falls through to the unknown-error branch against the emulator even though status and code are right. Because one constant feeds every gated operation, every session-gated refusal in the service diverges identically, not only the one the check exercised.

  Fix: the shared session-gate refusal text in macie2's state module — the constant the handlers' "no session for this region" branch builds AccessDeniedException from — must render AWS's wording without the trailing period; every handler that reuses it then agrees. Wording only: status 403 and code AccessDeniedException are already correct and must not change.

  Traces: macie2.get-member-refused-while-macie-off (the assertion on GetMacieSession's refusal triple; the same check's later assertions on GetMember(id=<caller account>) and on the follow-up GetMacieSession compare against the same un-periodded text and diverge the same way once the first clears).

Note on already-open issues, none of which the replay report marks as owning this check: 20261214T062232Z-macie2-session-gate-accessdeniedexception-message-has-a-trailing.md describes this same trailing-period cause and is grounded in the same check, but it does not carry this check's replay key, so the failure is still live in the suite and is re-filed here rather than dropped — a fixer may close the two together. 20261211T113206Z-macie2-never-validates-http-bound-request-members-malformed.md owns four other macie2 failures and quotes `Macie is not enabled.` only as the OBSERVED message of calls that should instead have been refused 400 ValidationException; fixing validation ordering leaves this text unchanged for calls that legitimately are session-refused. 20261209T131901Z-macie2-request-validation-and-deserialization-errors-use-non.md concerns messages produced in the shared pre-handler validation/deserialization pipeline; this message is produced inside the handlers after deserialization and validation succeed.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 21/29 passed (72.4%); all 8 failures are in macie2 — 3 blocked by already-filed scaffold stubs (ListInvitations x2, TestCustomDataIdentifier), 4 OWNED by 20261211T113206Z-macie2-never-validates-http-bound-request-members-malformed.md. This is the one remaining failure.

[mismatch] macie2.get-member-refused-while-macie-off, check_macie2_get_member_refused_while_macie_off.py line 47:
  AssertionError: GetMacieSession answered (403, 'AccessDeniedException', 'Macie is not enabled.'), expected (403, 'AccessDeniedException', 'Macie is not enabled')

The check's expected triple is its module constant _OFF = (403, "AccessDeniedException", "Macie is not enabled"); status and code match exactly, only the message differs, by the trailing '.'. The same check compares GetMember(id=<caller account>) and a follow-up GetMacieSession against that identical triple. The sibling check macie2.disassociate-member-refused-while-macie-off declares the same _OFF triple and would hit the same mismatch; it is not grounded here because it errors earlier on the already-filed ListInvitations stub. GetInvitationsCount, the check's first call, answered correctly.

Code evidence: services/service-com-amazonaws-macie2-macie2/src/state.rs:203-206 — `pub const MACIE_NOT_ENABLED_MESSAGE: &str = "Macie is not enabled.";`, documented as "How a reporting operation states that this account has no Macie session in the region the request addressed". The session-gated handlers (get_member.rs, get_macie_session.rs, get_allow_list.rs, list_allow_lists.rs, delete_allow_list.rs) build their AccessDeniedException message from that one constant.

Model evidence: smithy_query(operation="GetMacieSession,GetMember") shows AccessDeniedException as a modeled error with httpError 403 on both, and its only member is `message`; the model fixes no text, so the recorded refusal is the authority for the wording.

## Steps to Reproduce
1. Boot the emulator from this checkout with no Macie session enabled for the caller's account/region (the default state — do not call EnableMacie).
2. Call GetMacieSession (GET /macie). Expect HTTP 403, Error.Code 'AccessDeniedException', Error.Message exactly 'Macie is not enabled'; observe 'Macie is not enabled.' with a trailing period.
3. Call GetMember with the caller's own 12-digit account id (GET /members/<account>). Expect the same triple (403, AccessDeniedException, 'Macie is not enabled'); observe the trailing period again.
4. Repeat with any other session-gated operation (DisassociateMember, GetAllowList, ListAllowLists) to confirm the wording is served from one shared constant and diverges identically everywhere.
5. Replay macie2.get-member-refused-while-macie-off: it must pass once the gate message drops the trailing period, with status 403 and code AccessDeniedException unchanged.
