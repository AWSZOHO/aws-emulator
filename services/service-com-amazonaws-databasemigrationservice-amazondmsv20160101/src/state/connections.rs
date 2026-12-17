// SPDX-License-Identifier: CC0-1.0

//! The connections between a replication instance and an endpoint: the record
//! `TestConnection` persists and `DescribeConnections` reports.
//!
//! A connection is not a resource a caller creates on its own — "connections are created
//! when you test an endpoint" (`DescribeConnections`) — and it is "status of the connection
//! between an endpoint and a replication instance" (`Connection`), so it is held under the
//! PAIR it is about ([`connection_key`]) rather than under an ARN of its own: a second test
//! of the same endpoint from the same replication instance re-tests the connection the
//! account already holds instead of adding a second one beside it.
//!
//! A connection also does not outlive the pair: a connection whose endpoint or whose
//! replication instance has left the account is about resources that are no longer there,
//! so the store drops it when they go ([`settle_connections`]).
//!
//! The test a connection records is not finished when the call that started it answers:
//! `TestConnection` reports it [`CONNECTION_TESTING`], and the status the test settles on
//! is what every later reading reports — the transition the clock owes a record here.
//!
//! [`settle_connections`]: ComAmazonawsDatabasemigrationserviceAmazondmsv20160101State::settle_connections

use std::time::SystemTime;

use crate::ops::types::Connection;

use super::{ComAmazonawsDatabasemigrationserviceAmazondmsv20160101State, Owed, Pending};

/// The status a connection carries while the test that created it is being performed, which
/// is what `TestConnection` answers with: the call starts the test, it does not finish it.
/// One of the values the `Connection$Status` doc publishes.
pub const CONNECTION_TESTING: &str = "testing";

/// The status a connection carries once its test has established the endpoint can be
/// reached from the replication instance. One of the values the `Connection$Status` doc
/// publishes; the two the doc publishes beyond these — `failed`, which carries the
/// `LastFailureMessage` of a test that did not establish it, and `deleting`, the status of a
/// connection `DeleteConnection` has accepted — belong to operations and outcomes this
/// crate does not serve yet, so nothing here reports them.
pub const CONNECTION_SUCCESSFUL: &str = "successful";

/// The filter names `DescribeConnections$Filters` publishes: "Valid filter names:
/// endpoint-arn | replication-instance-arn".
pub const CONNECTION_FILTERS: &[&str] = &["endpoint-arn", "replication-instance-arn"];

/// How many connections this emulator's store holds at once.
///
/// The emulator keeps every connection in memory for the life of the process and
/// `TestConnection` is the only operation that adds one, so the store keeps a ceiling on
/// itself and reports reaching it as the quota that operation models
/// (`ResourceQuotaExceededFault`). The emulator's OWN ceiling, not a published DMS quota.
pub const MAX_CONNECTIONS: usize = 1000;

/// The store key of the connection between `endpoint_arn` and `replication_instance_arn`.
///
/// A connection is about a PAIR of resources and carries no identifier of its own, so the
/// pair is its handle: the key is also what a paged report resumes against, so it has to be
/// derived from the pair rather than from the order a test happened to arrive in.
pub fn connection_key(endpoint_arn: &str, replication_instance_arn: &str) -> String {
    format!("{endpoint_arn}|{replication_instance_arn}")
}

/// One connection: a replication instance having been pointed at an endpoint, and what the
/// test of that pairing established.
///
/// The record holds only what is true of the CONNECTION. The endpoint's and the instance's
/// own identifiers are not copied onto it: a connection reports them
/// ([`ComAmazonawsDatabasemigrationserviceAmazondmsv20160101State::connection_shape`]) by
/// reading the resources themselves, so a resource renamed after its connection was tested
/// is reported under the name it carries now.
#[derive(Debug, Clone)]
pub struct ConnectionRecord {
    /// This connection's store key, [`connection_key`] of the pair below.
    pub key: String,
    /// "The ARN string that uniquely identifies the endpoint" the connection is to.
    pub endpoint_arn: String,
    /// "The ARN of the replication instance" the connection is from.
    pub replication_instance_arn: String,
    /// "The connection status", one of the values the `Connection$Status` doc publishes.
    pub status: String,
    /// "The error message when the connection last failed", which a connection whose test
    /// established the endpoint can be reached carries none of.
    pub last_failure_message: Option<String>,
    /// The transition the clock owes this connection: the status its running test settles
    /// on.
    pub pending: Option<Pending>,
    /// Bumped once per connection first tested, so a report scans in that order.
    pub sequence: u64,
}

impl ComAmazonawsDatabasemigrationserviceAmazondmsv20160101State {
    /// The connections this emulator holds, oldest first.
    ///
    /// A connection carries a sequence for the same reason an endpoint does: two readings of
    /// an unchanged account have to list the same connections in the same order, which is
    /// what a paged report resumes against.
    pub fn ordered_connections(&self) -> Vec<&ConnectionRecord> {
        let mut records: Vec<&ConnectionRecord> = self.connections.values().collect();
        records.sort_by_key(|record| record.sequence);
        records
    }

    /// `record` as the modelled `Connection` shape — the ONE projection every operation that
    /// answers with a connection goes through, so a test and a later report describe the
    /// same pairing identically.
    ///
    /// The two identifier members are read off the resources the connection is about rather
    /// than copied onto the record when it was tested: `EndpointIdentifier` is "the
    /// identifier of the endpoint" and `ReplicationInstanceIdentifier` "the replication
    /// instance identifier", which are facts of those resources and change when they are
    /// renamed.
    pub fn connection_shape(&self, record: &ConnectionRecord) -> Connection {
        Connection {
            replication_instance_arn: Some(record.replication_instance_arn.clone()),
            endpoint_arn: Some(record.endpoint_arn.clone()),
            status: Some(record.status.clone()),
            last_failure_message: record.last_failure_message.clone(),
            endpoint_identifier: self
                .endpoints
                .get(&record.endpoint_arn)
                .map(|endpoint| endpoint.identifier.clone()),
            replication_instance_identifier: self
                .replication_instances
                .get(&record.replication_instance_arn)
                .map(|instance| instance.identifier.clone()),
        }
    }

    /// Materialise what the clock owes every connection, called from the store's own
    /// [`settle`] once the resources whose removal has fallen due have left it.
    ///
    /// Two things are owed. A connection is about a pair of resources, so one whose endpoint
    /// or whose replication instance the account no longer holds is about something that is
    /// not there and leaves with it. And a connection whose test has run its course carries
    /// the status that test settled on.
    ///
    /// [`settle`]: ComAmazonawsDatabasemigrationserviceAmazondmsv20160101State::settle
    pub fn settle_connections(&mut self, now: SystemTime) {
        let orphaned: Vec<String> = self
            .connections
            .values()
            .filter(|record| {
                !self.endpoints.contains_key(&record.endpoint_arn)
                    || !self
                        .replication_instances
                        .contains_key(&record.replication_instance_arn)
            })
            .map(|record| record.key.clone())
            .collect();
        for key in orphaned {
            self.connections.remove(&key);
        }

        for record in self.connections.values_mut() {
            if let Some(pending) = record.pending {
                if now >= pending.due {
                    record.pending = None;
                    if let Owed::ToStatus(next) = pending.owed {
                        record.status = next.to_string();
                    }
                }
            }
        }
    }
}
