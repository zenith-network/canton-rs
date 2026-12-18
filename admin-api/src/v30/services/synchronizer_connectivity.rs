use admin_api_types::error::ValueError;
use canton_base::retry::{RetryConfig, RetryHandler};
use canton_proto::admin_api_proto::com::digitalasset::canton::admin::participant::v30::{
    self as proto, synchronizer_connectivity_service_client as svc_proto,
};
use canton_types::topology::{PhysicalSynchronizerId, SynchronizerId};
use protobuf_utils::InvalidProtoField as _;

use crate::v30::{client::InterceptedService, error::AdminApiError};

/// Wrapper for [`SynchronizerConnectivityServiceClient`][svc_proto::SynchronizerConnectivityServiceClient].
#[derive(Clone, Debug)]
pub struct SynchronizerConnectivityClient {
    service: svc_proto::SynchronizerConnectivityServiceClient<InterceptedService>,
    retry_handler: RetryHandler,
}

impl SynchronizerConnectivityClient {
    /// Create a wrapper from underlying tonic service client
    pub fn new(
        service: svc_proto::SynchronizerConnectivityServiceClient<InterceptedService>,
        retry_handler: RetryHandler,
    ) -> Self {
        Self {
            service,
            retry_handler,
        }
    }

    /// Set retry config for the client
    pub fn set_retry_config(&mut self, retry_config: RetryConfig) {
        self.retry_handler = retry_config.into_handler();
    }

    /// List connected synchronizers.
    pub async fn list_connected_synchronizers(
        &self,
    ) -> Result<Vec<ConnectedSynchronizer>, AdminApiError> {
        let request = proto::ListConnectedSynchronizersRequest::default();

        self.retry_handler
            .call(&self.service, &request, |mut svc, req| async move {
                svc.list_connected_synchronizers(req)
                    .await
                    .map_err(AdminApiError::from_status)
            })
            .await?
            .connected_synchronizers
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<_, _>>()
            .validated_of::<proto::ListConnectedSynchronizersResponse>("connected_synchronizers")
            .map_err(AdminApiError::value_error)
    }

    /// Get the physical synchronizer ID of the given synchronizer alias.
    ///
    /// Fail if there is more than one active synchronizer connection for the alias.
    pub async fn get_synchronizer_id(
        &self,
        synchronizer_alias: String,
    ) -> Result<PhysicalSynchronizerId, AdminApiError> {
        let request = proto::GetSynchronizerIdRequest {
            synchronizer_alias,
            ..Default::default()
        };

        let physical_synchronizer_id = self
            .retry_handler
            .call(&self.service, &request, |mut svc, req| async move {
                svc.get_synchronizer_id(req)
                    .await
                    .map_err(AdminApiError::from_status)
            })
            .await?
            // We get only physical id from the response here, because the logical can be
            // extracted from it
            // Caller can just use physical_synchronizer_id.logical()
            .physical_synchronizer_id;

        PhysicalSynchronizerId::parse(&physical_synchronizer_id)
            .validated_of::<proto::GetSynchronizerIdResponse>("physical_synchronizer_id")
            .map_err(AdminApiError::value_error)
    }
}

/// Connected synchronizer description, returned from
/// [`list_connected_synchronizers()`][SynchronizerConnectivityClient::list_connected_synchronizers].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ConnectedSynchronizer {
    pub synchronizer_alias: String,
    pub synchronizer_id: SynchronizerId,
    pub physical_synchronizer_id: PhysicalSynchronizerId,
    pub healthy: bool,
}

impl TryFrom<proto::list_connected_synchronizers_response::Result> for ConnectedSynchronizer {
    type Error = ValueError;

    fn try_from(
        value: proto::list_connected_synchronizers_response::Result,
    ) -> Result<Self, Self::Error> {
        type Proto = proto::list_connected_synchronizers_response::Result;

        let synchronizer_id = value
            .synchronizer_id
            .try_into()
            .validated_of::<Proto>("synchronizer_id")?;
        let physical_synchronizer_id = value
            .physical_synchronizer_id
            .try_into()
            .validated_of::<Proto>("physical_synchronizer_id")?;

        Ok(Self {
            synchronizer_alias: value.synchronizer_alias,
            synchronizer_id,
            physical_synchronizer_id,
            healthy: value.healthy,
        })
    }
}
