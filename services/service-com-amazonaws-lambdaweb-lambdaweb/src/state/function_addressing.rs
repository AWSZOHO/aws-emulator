// SPDX-License-Identifier: CC0-1.0

//! How a request ADDRESSES one stored web function.
//!
//! A web function is a REGIONAL resource — the create mints its ARN in the Region the
//! call was signed for ([`super::function_arn`]) — so the Region it belongs to is part
//! of the resource's identity: the store keys every record by [`FunctionKey`], and two
//! Regions' functions are different resources even under one name.
//!
//! Every operation that addresses ONE function therefore resolves it among the
//! functions of the Region THAT call was signed for
//! ([`ComAmazonawsLambdawebLambdawebState::addressed_function`] and its writing
//! siblings): the Regions' views partition the store between them for the readers,
//! the writers and the deletes alike, exactly as the listing and the account's usage
//! count report them.
//!
//! The same reading of an identifier carries one member along, to the resources that live
//! UNDER a function ([`addressed_sub_resource_id`]): an ARN naming one of them states the
//! Region, the account and the function it belongs to, so a value in that form resolves
//! only within the function the request addressed.

use super::{ComAmazonawsLambdawebLambdawebState, WebFunction, ARN_NAMESPACE};

/// The resource TYPE a web function's ARN names:
/// `arn:aws:lambda:<region>:<account>:web-function/<functionName>`.
pub const FUNCTION_RESOURCE_TYPE: &str = "web-function";

/// Which stored web function a call addresses: the Region the function belongs to and
/// its `functionName`.
///
/// Both halves are the resource's identity, so the store is keyed by this rather than
/// by the name alone. Ordered Region first and name second, which is why one Region's
/// records are a contiguous run of the map in `functionName` order — the order a
/// listing of that Region walks and mints its cursor from.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FunctionKey {
    /// The Region the function belongs to: "the Region where you created the web
    /// function", which is the Region the create was signed for and the Region its
    /// stored ARN names.
    pub region: String,
    /// The function's own name — its identity within that Region.
    pub name: String,
}

impl FunctionKey {
    /// The key of the function `name` in `region`.
    #[must_use]
    pub fn new(region: &str, name: &str) -> Self {
        Self {
            region: region.to_string(),
            name: name.to_string(),
        }
    }
}

/// The key of the web function a call signed for `signed_for` addresses by
/// `identifier`, or `None` when `identifier` names no function of that Region at all.
///
/// A member that addresses a stored function takes either form — "You can specify
/// either of the following: The function name, for example my-function. The function
/// ARN." (source: `smithy_query(query="doc", shape="GetWebFunctionRequest",
/// member="functionName")`) — and the Region a call is signed for is the Region it acts
/// in, so a bare name names that Region's function of that name.
///
/// An ARN states the Region, the account and the service of the resource it names, so
/// those fields are part of the identity it addresses: an ARN naming another Region,
/// another account or another service names nothing this Region's endpoint holds, and
/// the caller reports the function as absent. The same reading of an ARN's Region and
/// account the revision-key leg already applies to a key named by ARN.
#[must_use]
pub fn addressed_function_key(signed_for: &str, identifier: &str) -> Option<FunctionKey> {
    if !super::is_arn_form(identifier) {
        return Some(FunctionKey::new(signed_for, identifier));
    }
    let arn = ::service_common::arn::parse_of(identifier, ARN_NAMESPACE)?;
    if !names_this_region_and_account(&arn, signed_for) {
        return None;
    }
    let name = ::service_common::arn::resource_id_of_type(identifier, FUNCTION_RESOURCE_TYPE)?;
    Some(FunctionKey::new(signed_for, name))
}

/// Whether the Region and the account `arn` states are the ones a call signed for
/// `signed_for` acts in.
///
/// An EMPTY field names no Region and no account, which leaves the Region the call was
/// signed for and the account it was signed by; a field that names one has to name THIS
/// one. The ONE reading of those two fields, so a function's own identifier and the
/// identifier of a resource UNDER a function cannot disagree about which Region and
/// which account an ARN addresses.
fn names_this_region_and_account(
    arn: &::service_common::arn::Arn<'_>,
    signed_for: &str,
) -> bool {
    (arn.region.is_empty() || arn.region == signed_for)
        && (arn.account.is_empty() || arn.account == ::engine::EMULATOR_ACCOUNT_ID)
}

/// The id of the sub-resource of the function `key` that `identifier` addresses, or
/// `None` when `identifier` names no sub-resource of THAT function at all.
///
/// A web function's sub-resources — its endpoints, its revisions — live inside the
/// function's own record, keyed by their id within it, and the members that address one
/// take either form: the bare id, or the sub-resource's ARN. A bare id is already the key
/// the addressed function holds it under.
///
/// An ARN states the Region, the account, the service and the FUNCTION of the resource it
/// names, so all four are part of the identity it addresses: an ARN naming another
/// Region, another account, another service or another function names nothing the
/// addressed function holds, and the caller reports the sub-resource as absent. That is
/// the same reading of an ARN's fields [`addressed_function_key`] applies one member
/// along, and it is what keeps an id that is unique only WITHIN a function (an endpoint
/// NAME is the caller's own) from reaching another function's record.
///
/// `resource_segment` is the segment a sub-resource's ARN layout puts between its
/// function's ARN and its own id (`<functionArn>/<segment>/<id>`), as
/// [`super::endpoint_arn`] and [`super::revision_arn`] mint it.
#[must_use]
pub fn addressed_sub_resource_id<'a>(
    key: &FunctionKey,
    resource_segment: &str,
    identifier: &'a str,
) -> Option<&'a str> {
    if !super::is_arn_form(identifier) {
        return Some(identifier);
    }
    let arn = ::service_common::arn::parse_of(identifier, ARN_NAMESPACE)?;
    if !names_this_region_and_account(&arn, &key.region) {
        return None;
    }
    // What the ARN names under `web-function/`: `<functionName>/<segment>/<id>`. A
    // function name carries no `/`, so everything before the first one is the whole of
    // the function the ARN names, and the rest has to be this sub-resource's segment and
    // a non-empty id.
    let under_function =
        ::service_common::arn::resource_id_of_type(identifier, FUNCTION_RESOURCE_TYPE)?;
    let (named_function, sub_resource) = under_function.split_once('/')?;
    if named_function != key.name {
        return None;
    }
    let id = sub_resource
        .strip_prefix(resource_segment)?
        .strip_prefix('/')?;
    (!id.is_empty()).then_some(id)
}

impl ComAmazonawsLambdawebLambdawebState {
    /// The stored web function a call signed for `signed_for` addresses by
    /// `identifier`, or `None` when that Region holds none
    /// ([`addressed_function_key`]).
    ///
    /// The ONE resolution every reporting operation that acts on a single function
    /// takes, so no two of them disagree about which record — or whether any — a
    /// request reaches.
    pub fn addressed_function(&self, signed_for: &str, identifier: &str) -> Option<&WebFunction> {
        self.functions.get(&addressed_function_key(signed_for, identifier)?)
    }
}
