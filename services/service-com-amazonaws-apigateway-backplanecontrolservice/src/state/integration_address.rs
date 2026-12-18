// SPDX-License-Identifier: CC0-1.0

//! WHICH identifier of a `.../methods/{httpMethod}/integration[/responses/{statusCode}]`
//! address a refusal names when the address resolves to nothing.
//!
//! The address is a chain — API, resource, method, integration, response — and each link is
//! resolved against the link above it, so a call is refused at the FIRST link that resolves
//! to nothing and the refusal names THAT link: a verb the resource holds no method under
//! reports the method ([`NO_SUCH_METHOD`]), and a method whose integration slot is empty
//! reports the integration ([`NO_SUCH_INTEGRATION`]). The two conditions are therefore
//! distinguishable by the sentence alone, which is what lets a caller tell "no such method"
//! from "that method has no integration yet".
//!
//! Shared by every call addressed at an integration or at one of its integration responses,
//! so each one resolves the chain the same way and states the same sentence for the same
//! unresolvable link.

use super::*;

impl ResourceEntry {
    /// The method a `.../methods/{httpMethod}` address names on this resource, or the
    /// sentence that address is refused with.
    ///
    /// A method's verb is an IDENTIFIER resolved exactly as the request spelled it
    /// ([`crate::ops::put_method::method_key`]), so a verb outside the catalog — or one of
    /// them in another letter case — names no method here.
    pub fn method(&self, http_method: &str) -> Result<&MethodEntry, String> {
        self.methods
            .get(&crate::ops::put_method::method_key(http_method))
            .ok_or_else(|| NO_SUCH_METHOD.to_string())
    }

    /// The same lookup as [`Self::method`], for a call that WRITES on the method it
    /// addresses — its integration, or one of that integration's responses.
    pub fn method_mut(&mut self, http_method: &str) -> Result<&mut MethodEntry, String> {
        self.methods
            .get_mut(&crate::ops::put_method::method_key(http_method))
            .ok_or_else(|| NO_SUCH_METHOD.to_string())
    }
}

impl MethodEntry {
    /// The integration this method carries, or the sentence an address below an empty slot
    /// is refused with.
    ///
    /// An integration carries no identifier of its own — it is the ONE record the method
    /// holds — so the slot being empty is what makes the integration half of the address
    /// unresolvable, and only that: the method it hangs off resolved.
    pub fn integration(&self) -> Result<&GetIntegrationOutput, String> {
        self.integration
            .as_ref()
            .ok_or_else(|| NO_SUCH_INTEGRATION.to_string())
    }

    /// The same lookup as [`Self::integration`], for a call that WRITES through the
    /// integration — one of its integration responses.
    pub fn integration_mut(&mut self) -> Result<&mut GetIntegrationOutput, String> {
        self.integration
            .as_mut()
            .ok_or_else(|| NO_SUCH_INTEGRATION.to_string())
    }
}
