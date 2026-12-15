Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 7fd952b2523edf37f7011d20eaf35de9a7cf69f6

# The CommunicationTimeConfig channel-window member table is written twice in state.rs, although the crate states the identical mapping for ChannelSubtypeConfig exactly once

_Filed: 2026-12-15T00:13:28Z_
_Operation: DeleteCampaignCommunicationTime | Class: maintainability_

> _Note: this issue was identified against the code base at commit `7fd952b2523edf37f7011d20eaf35de9a7cf69f6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` encodes the rule "which member of `CommunicationTimeConfig` carries which channel's time window" TWICE, in two separate functions of the same module:

* `communication_time_violation` (state.rs:583-609) enumerates the four per-channel windows (`telephony`, `sms`, `email`, `whats_app`) to walk each one's `openHours.dailyHours` keys — the check `CreateCampaign` and `UpdateCampaignCommunicationTime` are the only first line of defence for, since a map KEY never reaches the boundary walk.
* `StoredCampaign::clear_communication_time_window` (state.rs:2042-2061) maps the same four channels again, this time from the `CommunicationTimeConfigType` catalog value a `DeleteCampaignCommunicationTime` request carries (`"EMAIL" => &mut config.email`, …) to the same four members, with its own `_ => return` fallback arm.

The two copies can drift. If `CommunicationTimeConfig` ever gains a per-channel window and `COMMUNICATION_TIME_CONFIG_TYPE_VALUES` the catalog value that names it (both functions already carry fallback arms documented for exactly that case — "A catalog value with no window on `CommunicationTimeConfig` is a channel this emulator cannot be configured for"), updating one table and not the other makes `UpdateCampaignCommunicationTime` store a window whose `dailyHours` keys were never weighed against the `DayOfWeek` catalog (copy 1 missed), or makes `DeleteCampaignCommunicationTime` answer 200 having removed nothing for a channel `DescribeCampaign` keeps projecting a window for (copy 2 missed).

The crate already treats this exact kind of per-channel member table as a one-place rule for the structurally identical `ChannelSubtypeConfig`: the `channel_subtype_blocks!` macro (state.rs:1394-1456) names each member ONCE and derives the presence test, the emptiness test and the take-one-out operation from that single table, with its doc stating that "naming each member here ONCE is what keeps them answering about the same set of channels: a block the structure gains, or a catalog value that comes to name one, is a row added here and all three follow it." `CommunicationTimeConfig` has the same shape — four optional per-channel members keyed by the same four catalog values — and gets no such table.

A fix states that member table once (a single catalog-value → window accessor that both functions read, with the refusal path deriving the member-name path segment from the same table) and changes no response: every status, body and message stays byte-for-byte as it is, and every existing suite below keeps passing unchanged.

## Evidence

Copy 1 — the window enumeration the dailyHours-key check walks, services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:583-607:
```
pub fn communication_time_violation(
    member: &str,
    config: &CommunicationTimeConfig,
) -> Option<String> {
    // Every per-channel window `CommunicationTimeConfig` carries, under the member
    // name a refusal reports it as.
    let windows: [(&str, Option<&TimeWindow>); 4] = [
        ("telephony", config.telephony.as_ref()),
        ("sms", config.sms.as_ref()),
        ("email", config.email.as_ref()),
        ("whatsApp", config.whats_app.as_ref()),
    ];
    for (channel, window) in windows {
```

Copy 2 — the same four channels mapped to the same four members a second time, src/state.rs:2042-2055:
```
    pub fn clear_communication_time_window(&mut self, config_type: &str, now: SystemTime) {
        let Some(config) = self.communication_time_config.as_mut() else {
            return;
        };
        let window = match config_type {
            "EMAIL" => &mut config.email,
            "SMS" => &mut config.sms,
            "TELEPHONY" => &mut config.telephony,
            "WHATSAPP" => &mut config.whats_app,
            // A catalog value with no window on `CommunicationTimeConfig` is a
            // channel this emulator cannot be configured for, so it holds nothing to
            // remove.
            _ => return,
        };
```

The crate's own statement that a table of exactly this kind lives in ONE place — the sibling structure's macro, src/state.rs:1394-1406:
```
/// State, once, which member of `ChannelSubtypeConfig` carries the block of which
/// `ChannelSubtype` catalog value, and derive from that one table everything this
/// service decides about a channel's block.
///
/// Three things are asked of the structure — whether it holds a given channel's block
/// ([`StoredCampaign::channel_subtypes`], which `ListCampaigns` reports a campaign's
/// configuration by and `PutOutboundRequestBatch` weighs a request's channel against),
/// whether it holds no block at all ([`OptionalMembersOnly::holds_no_member`], the one
/// emptiness test every writer and the removal of a block decide by), and taking one
/// block out ([`StoredCampaign::clear_channel_subtype_config`]) — and naming each
/// member here ONCE is what keeps them answering about the same set of channels: a block
/// the structure gains, or a catalog value that comes to name one, is a row added here
/// and all three follow it.
```
and the single table it resolves to, src/state.rs:1451-1456:
```
channel_subtype_blocks! {
    "EMAIL" => email,
    "SMS" => sms,
    "TELEPHONY" => telephony,
    "WHATSAPP" => whats_app,
}
```

The two callers of the two copies:
* src/ops/update_campaign_communication_time.rs:185-188 — `crate::state::communication_time_violation("communicationTimeConfig", &input.communication_time_config)` (copy 1), and src/ops/create_campaign.rs:231-236 reaches the same helper.
* src/ops/delete_campaign_communication_time.rs:269 — `campaign.clear_communication_time_window(&input.config, now);` (copy 2).

Test coverage that must stay unchanged: `tests/all/campaign_communication_time_update.rs::a_day_outside_the_modelled_catalog_is_refused` (line 467) and `::an_update_replaces_the_whole_communication_time_config` (line 252) drive copy 1 over the catalog; `tests/all/campaign_communication_time_deletion.rs::deleting_one_channel_leaves_every_other_part_of_the_config` (line 188), `::deleting_from_a_campaign_with_no_config_stores_nothing` (line 282) and `::a_config_outside_the_catalog_is_refused` (line 387) drive copy 2 over the same catalog; `tests/all/communication_time_window_constraints.rs` pins the leaves behind the `OpenHours`/`RestrictedPeriods` unions. The precedent suite for the centralized sibling table is `tests/all/channel_subtype_blocks_are_one_table.rs::a_removed_channel_is_a_channel_no_reader_reports_and_no_batch_dials` (line 154) and `::the_last_block_is_kept_whichever_channel_it_is` (line 258).

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:583-607 and note the four-entry `windows` array naming each per-channel member of `CommunicationTimeConfig` that the `dailyHours` key check walks.
2. Read src/state.rs:2042-2055 and note the same four channels mapped to the same four members a second time, this time keyed by the `CommunicationTimeConfigType` catalog value, with its own fallback arm.
3. Grep state.rs for `whats_app`: the only occurrences for `CommunicationTimeConfig` are line 593 (copy 1) and line 2050 (copy 2) — there is no shared accessor between them, unlike line 1455, which is the single `channel_subtype_blocks!` row for the sibling structure.
4. Read src/state.rs:1394-1406 and 1451-1456: the crate states that the identical per-channel member table for `ChannelSubtypeConfig` is written ONCE and that all three things asked of the structure are derived from that one table.
5. Confirm the drift surface: add a hypothetical fifth channel member to `CommunicationTimeConfig` plus its catalog value in `COMMUNICATION_TIME_CONFIG_TYPE_VALUES` and update only src/state.rs:2046-2055 — `UpdateCampaignCommunicationTime` then stores a window for that channel whose `dailyHours` keys were never weighed, because src/state.rs:589-594 never saw the new member; update only src/state.rs:589-594 instead and `DeleteCampaignCommunicationTime` answers 200 having removed nothing for a channel `DescribeCampaign` keeps projecting.
