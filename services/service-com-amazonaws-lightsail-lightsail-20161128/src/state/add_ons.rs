// SPDX-License-Identifier: CC0-1.0

//! What the operations that work on an add-on share besides the store itself:
//! where in a request the add-ons came from, and the one sentence a request
//! naming no add-on-carrying resource is refused with.
//!
//! An ADD-ON is extra behaviour a Lightsail resource carries — the automatic
//! snapshot and the idle-stop add-on the modelled `AddOnType` enum names. The
//! records they live on, the resolution of a name to one of those records
//! ([`super::ComAmazonawsLightsailLightsail20161128State::with_add_on_record`])
//! and the conversion from a request to a stored add-on
//! ([`super::add_ons_from_requests`]) all live in [`super`], where every other
//! operation reaches them; this module adds only what those two need from the
//! CALLER: which member of which request is being converted, and how a name
//! that resolves to nothing is refused.

/// Where in a request the add-ons being converted came from, so a refusal names
/// the member the CALLER sent rather than the member of whichever operation the
/// conversion happens to be shared with.
///
/// The operations that create a resource carry a list of add-on requests under
/// `addOns`; the operation that enables one afterwards carries a single request
/// under `addOnRequest`. Both go through the same conversion
/// ([`super::add_ons_from_requests`]), so the member path is a parameter of it
/// rather than a sentence one caller rewrites after the fact:
/// [`ADD_ONS_LIST_MEMBER`] and [`ADD_ON_REQUEST_MEMBER`] are the two the model
/// gives.
#[derive(Debug, Clone, Copy)]
pub struct AddOnMember {
    /// The path of the member carrying the add-on requests, for a refusal about
    /// how many of them there are.
    pub carrier: &'static str,
    /// The path of ONE add-on request within it, for a refusal about what that
    /// request says.
    pub entry: &'static str,
}

/// The `addOns` list a create call carries, whose entries are addressed as
/// elements of it.
pub const ADD_ONS_LIST_MEMBER: AddOnMember = AddOnMember {
    carrier: "addOns",
    entry: "addOns[]",
};

/// The single `addOnRequest` of `EnableAddOn`, which IS the one entry.
pub const ADD_ON_REQUEST_MEMBER: AddOnMember = AddOnMember {
    carrier: "addOnRequest",
    entry: "addOnRequest",
};

/// The message an add-on operation refuses a request with when `name` names no
/// add-on-carrying resource of this account.
///
/// Built from the request, and shared by every operation that resolves a
/// resource through
/// [`super::ComAmazonawsLightsailLightsail20161128State::with_add_on_record`],
/// so the one resolution rule is refused with one sentence and one class: the
/// family's recorded refusal states only that the identifier it was handed
/// resolves to nothing — "Requested resource not found: {&lt;resourceName&gt;}",
/// the braces part of the fixed text and the name copied verbatim from the
/// request ([`crate::scaffolded::requested_resource_not_found_message`]) —
/// closed by the envelope the SDK layer in front of Lightsail states around a
/// failed call ([`crate::scaffolded::sdk_envelope_message`]), which is part of
/// the message for this class of refusal. It names no resource type, because
/// such a request names a resource without saying what kind it is.
///
/// The refusal that carries it is the modelled `InvalidInputException` — the
/// class this family is recorded answering a resolution failure in, and the one
/// the envelope above states — rather than the `NotFoundException` envelope the
/// resource readers answer with.
pub fn add_on_resource_not_found(name: &str) -> String {
    crate::scaffolded::sdk_envelope_message(
        &crate::scaffolded::requested_resource_not_found_message(name),
        crate::scaffolded::INVALID_INPUT_STATUS,
        crate::scaffolded::INVALID_INPUT_EXCEPTION_CODE,
    )
}

/// The message every operation that takes an automatic-snapshot add-on request
/// refuses a `snapshotTimeOfDay` that is not an hourly increment with.
///
/// The WHOLE sentence is fixed text: it names the add-on class whose request was
/// wrong, the member of it that is wrong and the form that member takes, and
/// nothing in it comes from the request — a caller that sent a wall-clock minute
/// is told the form, not told its own value back. It is closed by the envelope
/// the SDK layer in front of Lightsail states around a failed call
/// ([`crate::scaffolded::sdk_envelope_message`]), which is part of the message
/// for this class of refusal, exactly as it is for
/// [`add_on_resource_not_found`].
///
/// Shared by every door that converts such a request
/// ([`super::add_ons_from_requests`]), so the one hourly-increment rule the
/// modelled `AutoSnapshotAddOnRequest$snapshotTimeOfDay` documentation states
/// ("Must be in `HH:00` format, and in an hourly increment") is refused with one
/// sentence wherever the request arrives.
pub fn auto_snapshot_hour_format_refusal() -> String {
    crate::scaffolded::sdk_envelope_message(
        "AutoSnapshotAddOn: snapshotTimeOfDay should be in HH:00 format.",
        crate::scaffolded::INVALID_INPUT_STATUS,
        crate::scaffolded::INVALID_INPUT_EXCEPTION_CODE,
    )
}

/// The modelled `AddOnType` of every add-on CONFIGURED on `add_ons`, in the
/// order the record holds them.
///
/// Every add-on the resource carries counts, whatever status it is in:
/// `DisableAddOn` moves an add-on to [`super::ADD_ON_STATUS_DISABLED`] rather
/// than dropping the entry ([`super::add_ons_disabled`]), so a resource whose
/// add-on was turned off still CARRIES that add-on — it keeps the schedule it was
/// configured with, and a later `EnableAddOn` moves it back. That is what a
/// delete has to know: the add-ons it would take down with the resource are the
/// ones configured on it, which is also what the forced delete turns off and
/// reports.
pub fn configured_add_on_types(add_ons: &[super::AddOn]) -> Vec<String> {
    add_ons
        .iter()
        .filter_map(|add_on| add_on.name.clone())
        .collect()
}

/// How a delete refuses a resource that still carries a running add-on, naming
/// the kind of resource and the name the request carried.
///
/// The fixed text is AWS's own and the variable parts are the modelled
/// `ResourceType` the refusing delete addresses (one of the
/// `super::RESOURCE_TYPE_*` constants) and the identifier copied verbatim from
/// the request. The ONE owner of that wording, shared by every delete that takes
/// a force member for the add-ons — `DeleteDisk` and `DeleteInstance`, whose
/// `forceDeleteAddOns` members are documented identically ("a Boolean value to
/// indicate whether to delete all add-ons for the disk" / "for the instance") —
/// so the guard those two enforce cannot be worded two ways.
///
/// The member the sentence tells the caller to specify is spelled as AWS spells
/// it in this sentence, which is not the casing the model gives the member; the
/// recorded refusal is what governs the text.
pub fn cannot_delete_with_add_ons_message(resource_type: &str, name: &str) -> String {
    format!(
        "You cannot delete the {resource_type} {name} with addons. Specify the \
         forceDeleteAddons parameter to delete the {resource_type} and its associated addons."
    )
}
