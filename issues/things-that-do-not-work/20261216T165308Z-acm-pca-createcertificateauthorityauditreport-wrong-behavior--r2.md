Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: a1ccb586c861a9e732678779f89b85426c72327b

# Audit-report interval is checked under one lock and the report recorded under another, so two concurrent calls both produce a report inside the 30-minute interval

_Filed: 2026-12-16T16:53:08Z_
_Operation: CreateCertificateAuthorityAuditReport | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a1ccb586c861a9e732678779f89b85426c72327b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler enforces the documented "one report every 30 minutes" rule in `build_report`, which takes the store guard, checks `record.in_audit_report_interval(now)` and then RELEASES the guard. The report is only recorded much later, after two `.await` points (the bucket lookup and the object deposit), under a SECOND acquisition of the store. That second section deliberately re-checks the other two preconditions it depends on (the CA still being present, and the CA still reaching its audit information) but does NOT re-check the interval, and nothing is reserved in the store in between. Two requests for the same CA that overlap across the deposit await therefore both pass the interval check, both deposit, and both call `record_audit_report`, so the CA ends up with two accepted reports inside the interval and the caller that should have been answered `RequestInProgressException` gets HTTP 200 with a second `AuditReportId`. The handler's own comment claims the opposite: that the refusal happens "before an id is minted and before anything is written", which only holds for strictly serialised calls.

## Evidence

The rule, quoted in the crate: `services/service-com-amazonaws-acmpca-acmprivateca/src/state/audit_reports.rs:34-38` — "/// How long one accepted audit report bars the CA that produced it from producing another: /// \"You can generate a maximum of one report every 30 minutes.\" /// (`CreateCertificateAuthorityAuditReport` docs.) The interval is the DOCUMENTED one, so a /// caller that respects the published limit is never refused and one that does not is."

The check and its claim, `src/ops/create_certificate_authority_audit_report.rs:293-311`: "// \"You can generate a maximum of one report every 30 minutes.\" (this operation's // docs.) ... Refused HERE, before an id is minted and // before anything is written, so a refused call leaves the bucket and the CA's // reports exactly as they were." followed by `if record.in_audit_report_interval(now) { return Err(... RequestInProgressException ...) }` — inside `fn build_report`, whose guard (`let mut state = state.lock();`, line 284) is dropped when it returns.

The guard is released and two awaits follow before anything is recorded: line 192 `let (report_id, deposit) = self.build_report(&arn, &parsed.id, &input, now)?;`, line 199 `if crate::state::bucket_absent(ctx, &region, &deposit.bucket).await`, line 216 `if !crate::state::deposit_audit_report(ctx, &region, &deposit).await`.

The second lock section re-checks everything EXCEPT the interval, `src/ops/create_certificate_authority_audit_report.rs:228-255`: "// The store is taken a second time to record the report, because the deposit above // holds no lock while it calls another service. A CA permanently deleted inside that // window is reported as the absent resource it now is, and a CA that stopped // reaching its audit information inside it is answered the state refusal ..." then `let Some(record) = state.certificate_authority_mut(&arn, now) else { return Err(ca_not_found()); }; if reaches_no_audit_information(record) { return Err(not_in_state_to_have_issued(&arn)); } record.record_audit_report(...)` — no `in_audit_report_interval` here.

Test coverage pins only the serialised case, with no stated reason for allowing an overlapping pair: `tests/all/certificate_authority_audit_reports.rs:750-756` ("THE RULE: \"You can generate a maximum of one report every 30 minutes.\"" / `a_second_report_inside_the_published_interval_is_refused`) and `tests/all/audit_report_key_use.rs:294-319`.

## Steps to Reproduce

1. Create a CA, import its CA certificate so it is ACTIVE, and issue one certificate from it (so `reaches_no_audit_information` is false).
2. Send two `CreateCertificateAuthorityAuditReport` requests for that same CA concurrently (both naming an existing bucket), so the second enters `build_report` while the first is awaiting `deposit_audit_report`.
3. Observe both answer HTTP 200 with two different `AuditReportId` values, and `DescribeCertificateAuthorityAuditReport` resolves both ids on the same CA inside one 30-minute interval.
4. Contrast with sending the same two requests serially: the second is refused with `RequestInProgressException` and the message `crate::state::AUDIT_REPORT_IN_PROGRESS_MESSAGE`.
