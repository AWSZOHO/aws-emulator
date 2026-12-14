Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 3670398f4f5fdd6e702eca922b183af0f249b73e

# A re-onboarding moves an instance's configuration record out of SUCCEEDED while its campaigns still hold it, which no remover of that record is allowed to do

_Filed: 2026-12-14T15:22:03Z_
_Operation: StartInstanceOnboardingJob | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3670398f4f5fdd6e702eca922b183af0f249b73e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate centralises ONE question — "does this instance still own campaigns?" (`configuration_held_by_campaigns`) — and both operations that REMOVE an instance's configuration record ask it before touching the record, because a campaign names the instance whose configuration it was created against. `StartInstanceOnboardingJob` is the sibling WRITER of that very record and never asks it: a repeat call carrying a different `encryptionConfig` restarts the job on the existing record unconditionally (`existing.start_job(..)`), re-deciding its outcome from the KMS key the new config names.

Because every reader resolves an instance through `onboarded_instance`, which filters on `status_at(now) == SUCCEEDED`, restarting the job takes the record out of the resolvable state while the instance's campaigns are still stored against it. The result is exactly the condition the guard's own documentation says must never arise — campaigns "pointing at a configuration no reader can resolve and no cascading delete can reach":

* `GetConnectInstanceConfig` answers 404 and `ListCampaigns` with that `instanceIdFilter` answers 400 `Instance is not onboarded`, while `DescribeCampaign` still returns the campaigns;
* `DeleteConnectInstanceConfig`, the one cascading delete in the crate, answers `NotConfigured` (404) because its FIRST check is `onboarded_instance(..).is_none()` — so `campaignDeletionPolicy=DELETE_ALL` can no longer reach those campaigns at all;
* `DeleteInstanceOnboardingJob`, the other remover, answers `HeldByCampaigns` (409) precisely because the campaigns exist.

So the instance's configuration becomes un-readable and un-removable by either path while its campaigns stand. Nothing in the crate writes this state deliberately: the two removers are written to refuse it, and the writer reaches it by skipping the helper they share.

This is a DIFFERENT defect from the two previously fixed `StartInstanceOnboardingJob` wrong-behavior issues: 20261130T122930Z (a repeat put overwrote `encryptionConfig` but discarded the freshly computed failure code — the fix was to write config, failure code and due instant together in `start_job`, which is the code quoted below) and 20261028T224733Z (the server-fault exits left no audit record). Neither concerns the campaigns the record is held by. Nothing here reverses either fix: `start_job` keeps writing all three together; the missing piece is the campaigns question the sibling removers ask before changing the record.

## Evidence

The rule, stated once in this crate (services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:4101-4111):

    /// Whether campaigns of `connect_instance_id` in `region` still DEPEND on that
    /// instance's configuration record, so a removal of that record which was not told
    /// what to do with them is refused.
    ///
    /// The one place that question is asked, so the two operations that remove the
    /// record through [`RegionStore::remove_instance_configuration`] ... cannot disagree
    /// about whether the record is still held: a campaign names the instance whose
    /// configuration it was created against, and a record taken out from under it would
    /// leave it pointing at a configuration no reader can resolve and no cascading
    /// delete can reach.

Both removers ask it. state.rs:4089-4094 (`delete_instance_onboarding`):

        if record.status_at(now) != ONBOARDING_STATUS_FAILED {
            return DeleteOnboardingOutcome::NotFailed;
        }
        if self.configuration_held_by_campaigns(region, connect_instance_id) {
            return DeleteOnboardingOutcome::HeldByCampaigns;
        }

state.rs:4169-4179 (`delete_instance_config`):

        if self
            .onboarded_instance(region, connect_instance_id, now)
            .is_none()
        {
            return InstanceConfigDeletion::NotConfigured;
        }
        if policy.blocked_by_campaigns()
            && self.configuration_held_by_campaigns(region, connect_instance_id)
        {
            return InstanceConfigDeletion::HeldByCampaigns;
        }

The writer of the same record does NOT ask it. state.rs:4026-4031 (`start_instance_onboarding`):

        if let Some(existing) = store.instance_onboarding.get_mut(connect_instance_id) {
            if !existing.is_on_config(&encryption_config) {
                existing.start_job(encryption_config, failure_code, now);
            }
            return Ok(existing.clone());
        }

and `start_job` re-decides the record's outcome and due instant (state.rs:2584-2593):

    pub fn start_job(&mut self, encryption_config: EncryptionConfig, failure_code: Option<String>, now: std::time::SystemTime) {
        self.encryption_config = encryption_config;
        self.failure_code = failure_code;
        self.settles_at = now + ONBOARDING_JOB_DURATION;
    }

with the failure code supplied by the handler's KMS resolution for the NEW key (src/ops/start_instance_onboarding_job.rs:322-333: `let failure_code = crate::state::onboarding_encryption_failure(&*self.engine, &region, &input.encryption_config);` then `store.start_instance_onboarding(.., failure_code, now)`), and `onboarding_encryption_failure` returning `KMS_KEY_NOT_FOUND` for a key KMS holds nothing under (state.rs:2876-2879).

What that makes unresolvable — state.rs:3916-3924:

    pub fn onboarded_instance(&self, region: &str, connect_instance_id: &str, now: SystemTime) -> Option<&StoredInstanceOnboarding> {
        self.instance_onboarding(region, connect_instance_id)
            .filter(|record| record.status_at(now) == ONBOARDING_STATUS_SUCCEEDED)
    }

and the campaign listing's own refusal for such an instance (src/ops/list_campaigns.rs:218-228): `if !store.is_onboarded(&region, wanted, ..) { return Err(.. ValidationException { message: crate::state::INSTANCE_NOT_ONBOARDED_MESSAGE .. }) }`.

Test coverage of the two halves that disagree: `tests/all/onboarding_record_campaign_dependency.rs` and `tests/all/connect_instance_config_deletion.rs` drive the removers' campaigns guard; `tests/all/instance_onboarding.rs` and `tests/all/onboarding_job_failure.rs` drive a repeat start and a job settling FAILED. No suite drives a repeat start on an instance that already owns a campaign, which is why the gap stands.

## Steps to Reproduce

1. Create an Amazon Connect instance in the Connect registry, and a usable symmetric-encryption KMS key K1 in the same region.
2. StartInstanceOnboardingJob(connectInstanceId=I, encryptionConfig={enabled:true, encryptionType:"KMS", keyArn:K1}); poll GetInstanceOnboardingJobStatus until it reports SUCCEEDED.
3. CreateCampaign(connectInstanceId=I, name="c1", channelSubtypeConfig=<telephony block>) -> 200; note the returned id.
4. StartInstanceOnboardingJob(connectInstanceId=I, encryptionConfig={enabled:true, encryptionType:"KMS", keyArn:<an ARN KMS holds no key under>}) -> 200. The stored record's job is restarted and settles FAILED, although the instance still owns campaign c1.
5. GetConnectInstanceConfig(connectInstanceId=I) -> 404 `ConnectInstanceConfig not found I.`, and ListCampaigns(filters={instanceIdFilter:{operator:"Eq", value:I}}) -> 400 `Instance is not onboarded` — while DescribeCampaign(id=c1) still returns the campaign naming I.
6. DeleteConnectInstanceConfig(connectInstanceId=I, campaignDeletionPolicy="DELETE_ALL") -> 404 `Instance is not onboarded` (delete_instance_config returns NotConfigured before the policy is applied), so the cascading delete cannot reach c1.
7. DeleteInstanceOnboardingJob(connectInstanceId=I) -> 409 `This instance still has campaigns`. Both removers of the record now refuse, leaving c1 attached to a configuration no reader resolves and no cascading delete reaches — the state state.rs:4101-4111 says the shared guard exists to prevent.
