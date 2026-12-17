Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 9769e7dc541502f973e8ebf07cfc5283b7fd807c

# CreateCampaign's `type` is the one scalar enum member of this service with no catalog backstop, and the crate's census claims there is none

_Filed: 2026-12-17T10:52:33Z_
_Operation: CreateCampaign | Class: validation_

> _Note: this issue was identified against the code base at commit `9769e7dc541502f973e8ebf07cfc5283b7fd807c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate holds every scalar enum member of its inputs to the model's catalog twice: once at the request boundary (the centralized constraint walk) and once in the handler, through the shared `crate::state::enum_value_violation`. The handler half is deliberate and documented — it is the backstop that keeps each operation's own contract if the boundary walk ever stops covering a member — and five handlers call it (`DeleteCampaignChannelSubtypeConfig`, `DeleteCampaignCommunicationLimits`, `DeleteCampaignCommunicationTime`, `DeleteConnectInstanceConfig`, `StartInstanceOnboardingJob`).

`CreateCampaign` carries a scalar enum member of its own — `type`, targeting `ExternalCampaignType` (`MANAGED | JOURNEY`) — and its `handle` body never reaches `enum_value_violation` for it. It stores `campaign_type: input.r#type` straight into the record, which `DescribeCampaign` and `ListCampaigns` then project as the modelled `type` member. `CreateCampaign` is therefore the only operation of this service that carries such a member and keeps no backstop for it, so the "one rule" the crate states for this class has a call site missing.

The crate's own census of that class asserts the opposite: `tests/all/enum_catalog_is_one_rule.rs` introduces its five-row table as "Every operation of this service that carries a scalar enum member of its own", and that claim is false against the model — `CreateCampaign$type` is such a member and is not in the table, so the suite that exists to hold the whole class to one rule cannot notice that one operation is outside it.

There is no wire-visible divergence today: `type` targets a modelled enum, so the boundary walk refuses an off-catalog value before `handle` runs, exactly as it does for the five members that DO have a backstop (the test module states this explicitly). That is why this is filed LOW: the defect is the missing call site and the false completeness claim, not an invalid value being stored right now. The fix is to call `crate::state::enum_value_violation("type", EXTERNAL_CAMPAIGN_TYPE_VALUES, input.r#type.as_deref())` beside `CreateCampaign`'s other pre-store checks and add the row to `ENUM_MEMBERS`; every response and every existing test stays as it is.

## Evidence

The shared rule and the operations it names — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:577-589:

```
/// Why the SCALAR at `member` is a bad request, or `None` when the request leaves it
/// out or it holds a value the member's own catalog (`allowed`) holds.
///
/// The scalar counterpart of [`enum_map_keys_violation`], and with it the one place
/// this service weighs a value against an enum catalog itself: every operation that
/// keeps its own contract for an enum member — the `channelSubtype` of the
/// channel-subtype-config deletion, the `config` of the communication-limits and
/// communication-time deletions, the `campaignDeletionPolicy` of the instance-config
/// deletion and the encryption type of an onboarding job's encryption config — refuses
/// an off-catalog value through here, so the one rule is worded one way however many
/// operations hold to it, whether the member is required or optional: a member the
/// request never sent is nothing to weigh.
```

The census that claims to cover the whole class — tests/all/enum_catalog_is_one_rule.rs:81-118:

```
/// Every operation of this service that carries a scalar enum member of its own.
const ENUM_MEMBERS: &[EnumMember] = &[
    EnumMember { operation: "DeleteCampaignChannelSubtypeConfig", ... member: "channelSubtype", ... },
    EnumMember { operation: "DeleteCampaignCommunicationLimits", ... member: "config", ... },
    EnumMember { operation: "DeleteCampaignCommunicationTime", ... member: "config", ... },
    EnumMember { operation: "DeleteConnectInstanceConfig", ... member: "campaignDeletionPolicy", ... },
    EnumMember { operation: "StartInstanceOnboardingJob", ... member: "encryptionConfig.encryptionType", ... },
];
```

— and why the handler half exists at all, tests/all/enum_catalog_is_one_rule.rs:419-428:

```
/// Over the wire the boundary walk answers first — every one of these members targets a
/// modelled enum — so the handlers' own check is the backstop that keeps each
/// operation's contract if that walk ever stops covering a member. This case is what
/// holds that backstop to the rule for all five members at once
```

The member the census omits, from the model: `smithy_query(query="shape", shape="ExternalCampaignType")` returns `{"shape_id": "com.amazonaws.connectcampaignsv2#ExternalCampaignType", "type": "string", "values": ["MANAGED", "JOURNEY"], "doc": "The type of campaign externally exposed in APIs."}`, and OPERATIONS.md:29 lists it on this operation's input: "`type` (string, one of: JOURNEY | MANAGED)". The catalog is already generated in the crate — src/ops/types/shared_types.rs:409:

```
pub const EXTERNAL_CAMPAIGN_TYPE_VALUES: &[&str] = &["JOURNEY", "MANAGED"];
```

The handler that skips it — src/ops/create_campaign.rs:187-279 runs five pre-store checks (`channel_subtype_config_violation`, `communication_limits_violation`, `communication_time_violation`, `source_violation`, `tag_keys_violation`/`tag_count_violation`) and none of them is `enum_value_violation`; the value is then stored unweighed at src/ops/create_campaign.rs:366:

```
            campaign_type: input.r#type,
```

Contrast the sibling that does keep the backstop for a body-nested enum member — src/ops/start_instance_onboarding_job.rs:173-184:

```
    // `EncryptionType`'s catalog (`ENCRYPTION_TYPE_VALUES`) holds KMS alone, so any
    // other type is refused whether or not encryption is enabled. The catalog itself is
    // weighed by `crate::state::enum_value_violation`, the one place this service holds
    // a scalar enum member to its catalog ...
    if let Some(message) = crate::state::enum_value_violation(
        "encryptionConfig.encryptionType",
        ENCRYPTION_TYPE_VALUES,
        config.encryption_type.as_deref(),
    ) {
        return refuse(message);
    }
```

Test coverage: `tests/all/enum_catalog_is_one_rule.rs` is the only suite for this class and it drives exactly the five members in `ENUM_MEMBERS` (`drive`, lines 157-224, panics on any other operation: "{other} carries no scalar enum member this suite drives"). `grep -n "EXTERNAL_CAMPAIGN_TYPE_VALUES" services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests` matches only the definition at shared_types.rs:409 — nothing reads it.

## Steps to Reproduce

1. Run `smithy_query(query="operation", operation="CreateCampaign")` (or read OPERATIONS.md:29) and confirm the input carries `type` targeting `ExternalCampaignType`, a modelled string enum whose values are `MANAGED` and `JOURNEY`.
2. Read `services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:577-613` and confirm `enum_value_violation` documents itself as "the one place this service weighs a value against an enum catalog itself", enumerating five members — none of them `CreateCampaign$type`.
3. Run `grep -n "enum_value_violation" services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/*.rs` — five handlers call it (delete_campaign_channel_subtype_config.rs, delete_campaign_communication_limits.rs, delete_campaign_communication_time.rs, delete_connect_instance_config.rs, start_instance_onboarding_job.rs); `create_campaign.rs` does not appear.
4. Read `src/ops/create_campaign.rs:187-279` and confirm no check weighs `input.r#type`; then read line 366 and confirm the value is stored as `campaign_type: input.r#type` and projected by `DescribeCampaign` / `ListCampaigns` through `StoredCampaign::to_campaign` / `to_summary` (src/state.rs:2213, 2234).
5. Read `tests/all/enum_catalog_is_one_rule.rs:81-118` and confirm the comment "Every operation of this service that carries a scalar enum member of its own" sits above a table of five rows that omits `CreateCampaign`, so no test in the crate holds `CreateCampaign$type` to the catalog at the handler layer.
6. Run `grep -rn "EXTERNAL_CAMPAIGN_TYPE_VALUES" services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/` — the generated catalog exists (src/ops/types/shared_types.rs:409) and has no reader, confirming the backstop was never wired for this member.
