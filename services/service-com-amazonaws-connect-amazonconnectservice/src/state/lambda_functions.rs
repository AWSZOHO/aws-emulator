// SPDX-License-Identifier: CC0-1.0

//! The AWS Lambda functions an instance is allowed to use: the record
//! `AssociateLambdaFunction` writes onto an instance and the page `ListLambdaFunctions`
//! reports off it.
//!
//! One concern, so one file: the set of functions an instance holds is addressed by three
//! operations of its own — the associate, the list and the disassociate — so the bound it is
//! held to, the record it is made of and the projection a listing reports are written once
//! here rather than in one operation's file.
//!
//! What this module does NOT decide is whether the FUNCTION a record names exists, or what
//! letting an instance use it takes in the service that owns it: that is the function target,
//! and it lives in [`super::integration_target`] beside the hop into Lambda, which every
//! reference this service holds to a Lambda function is resolved through.

use super::InstanceRecord;

/// The member name this plane publishes for the function a request names, spelled as the
/// model spells it (`smithy_query(query="operation",operation="AssociateLambdaFunction")`),
/// for a refusal that names the member it is about.
pub const FUNCTION_ARN_PARAMETER: &str = "FunctionArn";

/// How many Lambda functions one instance holds before `AssociateLambdaFunction` refuses
/// another with the modelled `ServiceQuotaExceededException` — the error that operation
/// documents for work the service will not take now.
///
/// The EMULATOR's own bound on its store, for the reason [`super::INSTANCE_QUOTA`] gives: a
/// record is kept for the life of the process unless a caller disassociates it, so an
/// unbounded associate would let any caller that reaches this operation grow the map until
/// the host ran out of memory.
pub const LAMBDA_FUNCTIONS_PER_INSTANCE_QUOTA: usize = 1_000;

/// The page size `ListLambdaFunctions` uses when the caller sends no `MaxResults`: its
/// page-size member documents no default
/// (`smithy_query(query="doc",shape="ListLambdaFunctionsRequest",member="MaxResults")` ->
/// "The maximum number of results to return per page."), so the modelled maximum of the
/// shape it targets stands in (`MaxResult25` -> range 1..25), for the reason
/// [`super::LIST_INSTANCES_DEFAULT_PAGE_SIZE`] gives: an unpaginated caller sees as much as
/// one page can legally hold.
pub const LIST_LAMBDA_FUNCTIONS_DEFAULT_PAGE_SIZE: usize = 25;

/// One function an instance was allowed to use: the ARN the request named, the grant that
/// was written on that function for this instance, and the idempotency token of the call
/// that wrote it.
#[derive(Debug, Clone)]
pub struct LambdaFunctionRecord {
    /// The `FunctionArn` the request carried, which the record is keyed by and which a
    /// listing reports verbatim.
    pub function_arn: String,
    /// The identifier every statement of this association's grant on the function carries
    /// ([`super::grant_instance_invoke`]), so the grant is told apart from any other the
    /// function holds and can be found again when it is taken back.
    pub grant_id: String,
    /// The `ClientToken` of the call that associated the function, when it carried one: a
    /// retry of that call is the same token naming the same function, and it reports the
    /// association it already made rather than conflicting with it.
    pub client_token: Option<String>,
}

impl InstanceRecord {
    /// The functions this instance may use, each paired with its own ARN as the pagination
    /// key, in ascending ARN order.
    ///
    /// A pure read of the store: the page a listing reports is cut out of this by
    /// [`super::paginate`], and nothing here changes what a later caller sees.
    #[must_use]
    pub fn lambda_function_entries(&self) -> Vec<(String, String)> {
        self.lambda_functions
            .iter()
            .map(|(key, record)| (key.clone(), record.function_arn.clone()))
            .collect()
    }

    /// This instance's record of the function `function_arn` when the call that wrote it
    /// carried the idempotency token `client_token`, which makes this call that call's
    /// RETRY rather than a second association of the same function.
    ///
    /// A token the instance holds no record under, and a token held against a DIFFERENT
    /// function, are not that retry: the one record per function this service keeps decides
    /// the rest.
    #[must_use]
    pub fn lambda_function_associated_with_token(
        &self,
        client_token: &str,
        function_arn: &str,
    ) -> Option<&LambdaFunctionRecord> {
        self.lambda_functions
            .get(function_arn)
            .filter(|record| record.client_token.as_deref() == Some(client_token))
    }
}
