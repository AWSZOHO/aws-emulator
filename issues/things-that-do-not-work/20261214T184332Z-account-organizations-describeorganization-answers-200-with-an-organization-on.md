Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: account.start-primary-email-update-self-target-denied
Issue-Shape-Id: com.amazonaws.account#Account
Issue-Key: account.start-primary-email-update-self-target-denied|_require_no_organization#1|RuntimeError|raise RuntimeError(
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Trace-Services: com.amazonaws.account#Account
Issue-Commit: 3ae91e7f9591c368cb9830e75272e852e0215773

# Organizations DescribeOrganization answers 200 with an Organization on a store where no organization was ever created, instead of 404 AWSOrganizationsNotInUseException

> _Note: this issue was identified against the code base at commit `3ae91e7f9591c368cb9830e75272e852e0215773`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeOrganization

## Description
One cause.

Cause 1 of 1: the emulator reports the served account as a member of an AWS Organization although no organization was ever created in its state, so every standalone-identity path keys off the wrong answer. Failing check id: account.start-primary-email-update-self-target-denied.

AWS:      Organizations DescribeOrganization takes no input and returns the organization the caller belongs to. When the caller neither created an organization nor was invited into one, AWS refuses the call: Smithy (com-amazonaws-organizations-awsorganizationsv20161128) models DescribeOrganization errors = AccessDeniedException (403), AWSOrganizationsNotInUseException (httpError 404, client), ConcurrentModificationException (409), ServiceException (500), TooManyRequestsException (429). AWSOrganizationsNotInUseException is the modeled answer for exactly this state, and AWS words it as all-fixed text with no variable parts taken from the request or from state: "Your account is not a member of an organization." (error code AWSOrganizationsNotInUseException, HTTP 404). An account becomes a member only through CreateOrganization, or by accepting an invitation; nothing in this check, and no step preceding it, performs either.

Emulator: DescribeOrganization returns HTTP 200 with an Organization body on a store in which no organization was ever created. The replay shows this from the consumer side: the check calls organizations.DescribeOrganization expecting the ClientError code AWSOrganizationsNotInUseException and gets a successful response instead, so its standalone-account guard concludes "the caller belongs to an organization" and the check dies with RuntimeError: precondition: the caller belongs to an organization; this check runs only in an account that belongs to none.

Why:      Organization membership is a branch point, not a cosmetic field. A client (and every org-aware SDK/CLI/IaC path) uses the AWSOrganizationsNotInUseException refusal as the canonical "this account is standalone" signal before choosing between account-local and organization-wide code paths — enabling a service for an organization vs. a single account, resolving a management account, listing accounts, applying SCPs. Against this emulator that probe always answers "member", so the client takes the organization-wide path for an account that has no organization, and every follow-up organization call either invents state or refuses inconsistently. The derived damage is visible here too: because the guard never clears, the account-service behavior the check exists to verify — StartPrimaryEmailUpdate targeting the caller's own AccountId being rejected AccessDeniedException while leaving no update behind for GetPrimaryEmailUpdateStatus to read (Smithy: StartPrimaryEmailUpdate models AccessDeniedException 403 and GetPrimaryEmailUpdateStatus models ValidationException 400) — is never exercised at all, so that whole rejection path is unverified.

Fix:      the organizations DescribeOrganization handler and the organization state it reads. The organization store must start EMPTY rather than pre-seeded, and DescribeOrganization must refuse with 404 / AWSOrganizationsNotInUseException / "Your account is not a member of an organization." whenever the served account is in no organization, returning the Organization body only after CreateOrganization (or an accepted invitation) has put it in one. This mirrors the already-open seeded-state class in this repo (see 20261208T184514Z-mgn-account-initialization-gate-never-refuses-the-served--r2.md, where a gate never refuses because the served account is seeded past it); that issue is a different service and does not cover this one.

Traces:   account.start-primary-email-update-self-target-denied.

## Evidence
Expected (real AWS, account in no organization):
  organizations.DescribeOrganization -> HTTP 404
    Error.Code    = "AWSOrganizationsNotInUseException"
    Error.Message = "Your account is not a member of an organization."   (entirely fixed text; no request- or state-derived parts)

Actual (emulator, same fresh state, no CreateOrganization ever called):
  organizations.DescribeOrganization -> HTTP 200, body carries an Organization

Replay output for check account.start-primary-email-update-self-target-denied:
  File "check_account_start_primary_email_update_self_target_denied.py", line 20, in run
    _require_no_organization(ctx.client("organizations"))
  File "check_account_start_primary_email_update_self_target_denied.py", line 63, in _require_no_organization
    raise RuntimeError(
  RuntimeError: precondition: the caller belongs to an organization; this check runs only in an account that belongs to none

The guard returns cleanly only when DescribeOrganization raises ClientError with Error.Code == "AWSOrganizationsNotInUseException"; it reaches the RuntimeError only on a SUCCESSFUL DescribeOrganization. The emulator therefore answered 200.

Consequence, not a separate cause: the account-service assertions behind the guard never ran, so these remain unverified for this emulator —
  account.StartPrimaryEmailUpdate(AccountId=<own account id>, PrimaryEmail=<any>) -> 403 AccessDeniedException
  account.GetPrimaryEmailUpdateStatus() with no update pending     -> 400 ValidationException
  account.GetAccountInformation() still returns the same AccountId (positive control)

## Steps to Reproduce
1. Boot the emulator from a clean state; perform NO organizations.CreateOrganization and accept no invitation.
2. Call organizations.DescribeOrganization with the emulator's ambient credentials (no input members).
   Observed: HTTP 200 with an Organization body.
   Expected: HTTP 404, Error.Code "AWSOrganizationsNotInUseException", Error.Message "Your account is not a member of an organization."
3. Equivalently, replay the behavioral check account.start-primary-email-update-self-target-denied: its standalone-account precondition guard calls DescribeOrganization, sees a success instead of the AWSOrganizationsNotInUseException refusal, and aborts with "precondition: the caller belongs to an organization" before any account-service assertion executes.
4. After the fix, DescribeOrganization must keep refusing 404/AWSOrganizationsNotInUseException until CreateOrganization succeeds, and only then return the Organization.
