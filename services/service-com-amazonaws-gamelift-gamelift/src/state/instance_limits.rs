// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 instance allowance an account has for game hosting, and how much of it
//! the fleets this store holds are using — what `DescribeEC2InstanceLimits` reports.
//!
//! `EC2InstanceLimit`'s own doc states what the pair means: "Amazon GameLift Servers allows
//! Amazon Web Services accounts a maximum number of instances, per instance type, per Amazon
//! Web Services Region or location", with `CurrentInstances` "the number of instances for
//! the specified instance type and location that are currently being used by the Amazon Web
//! Services account". So the allowance is a per-(type, location) quota of the ACCOUNT, and
//! the utilisation beside it is counted off the fleets this store holds — which is why it
//! lives here with the fleets rather than in the one operation that reports it.

use std::collections::HashMap;

use super::ComAmazonawsGameliftGameliftState;

/// How many instances of one instance type an account may run in one location.
///
/// Instance limits are an account QUOTA rather than a modelled value, so the model carries
/// no number for them: this is the allowance every account starts with, the same for each
/// instance type and location, which a caller raises for its own account the way
/// `DescribeEC2InstanceLimits`' own doc describes — "You can request a limit increase for
/// your account by using the Service limits page in the Amazon GameLift Servers console",
/// an action outside this API. Nothing in this service changes it, so every location reports
/// the same allowance and what differs between them is the utilisation
/// ([`ComAmazonawsGameliftGameliftState::ec2_instances_in_use`]).
pub const EC2_INSTANCE_LIMIT_PER_LOCATION: i32 = 20;

/// How many Amazon EC2 instances one location of a managed fleet runs.
///
/// A managed fleet is created with capacity for a single instance in each of its locations —
/// `CreateFleet` takes no capacity at all, and the operations that change a fleet's capacity
/// (`UpdateFleetCapacity`, the scaling policies) are a separate slice that this store does
/// not serve yet — so a fleet location this store holds runs exactly one instance. Once that
/// slice lands, the count becomes the capacity the fleet location carries and this constant
/// becomes its starting value.
pub const INSTANCES_PER_FLEET_LOCATION: i32 = 1;

impl ComAmazonawsGameliftGameliftState {
    /// How many Amazon EC2 instances of each instance type the account is running in
    /// `location`, counting only the fleets that reside in `region`.
    ///
    /// Both halves of that selection are what `DescribeEC2InstanceLimits` documents: the
    /// result is "limits and usage data on all of the fleets that reside in [the request's
    /// Region], for all instance types that are deployed in [the requested location]" — so a
    /// fleet counts when its home Region is the Region the request is served in AND it
    /// deploys to the location asked about, whether that location is its home Region or one
    /// of its remote locations. A fleet that resides elsewhere is not counted even when it
    /// deploys instances to this very location, which is the doc's own reading: "These
    /// limits do not affect fleets in any other Regions that deploy instances to
    /// [the location]."
    ///
    /// Only a fleet whose instances Amazon GameLift Servers owns has any to count: an
    /// Anywhere fleet "represents compute resources that are not owned or managed by Amazon
    /// GameLift Servers" (see [`super::Fleet::hosts_managed_instances`]), so none of its locations
    /// uses the account's EC2 allowance. A managed fleet's instances are being provisioned
    /// from the moment it is created and are shut down when its location leaves it, which is
    /// exactly as long as this store holds that location's record — so each held location
    /// counts, in any life-cycle status.
    pub fn ec2_instances_in_use(&self, region: &str, location: &str) -> HashMap<String, i32> {
        let mut in_use: HashMap<String, i32> = HashMap::new();
        for fleet in self.fleets.values() {
            if !fleet.hosts_managed_instances()
                || fleet.region != region
                || !fleet.has_location(location)
            {
                continue;
            }
            let Some(instance_type) = fleet.instance_type.clone() else {
                continue;
            };
            let count = in_use.entry(instance_type).or_insert(0);
            *count = count.saturating_add(INSTANCES_PER_FLEET_LOCATION);
        }
        in_use
    }
}
