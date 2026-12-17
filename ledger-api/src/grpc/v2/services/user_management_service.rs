use std::num::NonZeroU32;

use canton_base::retry::{RetryConfig, RetryHandler};
use ledger_api_proto::{
    com::daml::ledger::api::v2::admin::{
        self as proto, user_management_service_client as svc_proto,
    },
    prost_types::FieldMask,
};
use ledger_api_types::{
    canton_types::{LedgerString, PartyId, UserId},
    v2::{Page, PageStringToken, Right, Rights, User},
    value::v2::errors::IntoValueError as _,
};
use protobuf_utils::{InvalidProtoField as _, RequiredProtoField as _};

use crate::grpc::v2::{client::InterceptedService, error::LedgerApiError};

/// Service to manage users and their rights for interacting with the Ledger API served by
/// a participant node.
///
/// The authorization rules for its RPCs are specified as boolean expressions over these facts:
///
/// 1. `HasRight(r)` denoting whether the authenticated user has right `r` and
/// 2. `IsAuthenticatedUser(uid)` denoting whether `uid` is the empty string or equal to the ID of
///    the authenticated user.
/// 3. `IsAuthenticatedIdentityProviderAdmin(idp)` denoting whether `idp` is equal to the
///    `identity_provider_id` of the authenticated user and the user has
///    an IdentityProviderAdmin right.
///
/// If `user_id` is not set, then the data for the authenticated user will be retrieved.
///
/// If `identity_provider_id` is not set, then it's effectively set to the value of access token's
/// 'iss' field if that is provided. If `identity_provider_id` remains unset, the default identity
/// provider will be assumed.
///
/// A user resource consists of:
///
/// 1. a set of properties represented by the [`User`],
/// 2. a set of user rights, where each right is represented by the [`Right`].
///
/// A user resource, once it has been created, can be modified. In order to update the properties
/// represented by the [`User`] use [`update_user`][UserManagementServiceClient::update_user].
/// The only fields that can be modified are those marked as `Modifiable`. In order to grant or
/// revoke user rights use [`grant_user_rights`][UserManagementServiceClient::grant_user_rights] and
/// [`revoke_user_rights`][UserManagementServiceClient::revoke_user_rights].
#[derive(Clone, Debug)]
pub struct UserManagementServiceClient {
    service: svc_proto::UserManagementServiceClient<InterceptedService>,
    retry_handler: RetryHandler,
}

impl UserManagementServiceClient {
    /// Create a wrapper from underlying tonic service client
    pub fn new(
        service: svc_proto::UserManagementServiceClient<InterceptedService>,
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

    /// Create a new user.
    ///
    /// # Arguments
    ///
    /// - `user` - The user to create.
    /// - `rights` - The rights to be assigned to the user upon creation, which SHOULD include
    ///   appropriate rights for the [`user.primary_party`][User::primary_party].
    ///
    /// # Returns
    ///
    /// Retrieved user.
    ///
    /// # Required authorization
    ///
    /// ```plaintext
    /// HasRight(ParticipantAdmin)
    ///     OR IsAuthenticatedIdentityProviderAdmin(user.identity_provider_id)
    /// ```
    pub async fn create_user(&self, user: User, rights: Rights) -> Result<User, LedgerApiError> {
        let request = proto::CreateUserRequest {
            user: Some(user.into()),
            rights: rights.into_iter().map(Into::into).collect(),
        };

        self.retry_handler
            .call(&self.service, &request, |mut svc, req| async move {
                svc.create_user(req)
                    .await
                    .map_err(LedgerApiError::from_status)
            })
            .await?
            .user
            .required_of::<proto::CreateUserResponse>("user")
            .no_msg()?
            .try_into()
            .map_err(Into::into)
    }

    /// Get the user data of a specific user or the authenticated user.
    ///
    /// # Arguments
    ///
    /// - `user_id` - The user whose data to retrieve. If not set, then the data for the
    ///   authenticated user will be retrieved.
    /// - `identity_provider_id` - The ID of the Identity Provider. If not set, assume the user is
    ///   managed by the default identity provider.
    ///
    /// # Returns
    ///
    /// Retrieved user.
    ///
    /// # Required authorization
    ///
    /// ```plaintext
    /// HasRight(ParticipantAdmin)
    ///     OR IsAuthenticatedIdentityProviderAdmin(identity_provider_id)
    ///     OR IsAuthenticatedUser(user_id)
    /// ```
    pub async fn get_user(
        &self,
        user_id: Option<UserId>,
        identity_provider_id: Option<LedgerString>,
    ) -> Result<User, LedgerApiError> {
        let request = proto::GetUserRequest {
            user_id: user_id.map(Into::into).unwrap_or_default(),
            identity_provider_id: identity_provider_id.map(Into::into).unwrap_or_default(),
        };

        self.retry_handler
            .call(&self.service, &request, |mut svc, req| async move {
                svc.get_user(req).await.map_err(LedgerApiError::from_status)
            })
            .await?
            .user
            .required_of::<proto::GetUserResponse>("user")
            .no_msg()?
            .try_into()
            .map_err(Into::into)
    }

    /// Update selected modifiable attributes of a user.
    ///
    /// Note that duplicated updates are rejected.
    ///
    /// # Arguments
    ///
    /// - `user_id` - The user to update.
    /// - `updates` - List of updates to apply.
    /// - `identity_provider_id` - The ID of the Identity Provider. If not set, assume the user is
    ///   managed by the default identity provider.
    ///
    /// # Returns
    ///
    /// Updated user.
    ///
    /// # Required authorization
    ///
    /// ```plaintext
    /// HasRight(ParticipantAdmin)
    ///     OR IsAuthenticatedIdentityProviderAdmin(user.identity_provider_id)
    /// ```
    pub async fn update_user(
        &self,
        user_id: UserId,
        updates: UserUpdates,
        identity_provider_id: Option<LedgerString>,
    ) -> Result<User, LedgerApiError> {
        let mut user = User::new(user_id);
        user.identity_provider_id = identity_provider_id;

        let mut paths = Vec::new();
        for update in updates.inner {
            paths.push(update.mask_path().to_string());
            match update {
                UserUpdate::PrimaryParty(value) => user.primary_party = value,
                UserUpdate::IsDeactivated(value) => user.is_deactivated = value,
                UserUpdate::PrimaryPartyAuthentication(value) => {
                    user.primary_party_authentication = value
                }
            }
        }

        let request = proto::UpdateUserRequest {
            user: Some(user.into()),
            update_mask: Some(FieldMask { paths }),
        };

        self.retry_handler
            .call(&self.service, &request, |mut svc, req| async move {
                svc.update_user(req)
                    .await
                    .map_err(LedgerApiError::from_status)
            })
            .await?
            .user
            .required_of::<proto::UpdateUserResponse>("user")
            .no_msg()?
            .try_into()
            .map_err(Into::into)
    }

    /// Delete an existing user and all its rights.
    ///
    /// # Arguments
    ///
    /// - `user_id` - The user to delete.
    /// - `identity_provider_id` - The ID of the Identity Provider. If not set, assume the user is
    ///   managed by the default identity provider.
    ///
    /// # Required authorization
    ///
    /// ```plaintext
    /// HasRight(ParticipantAdmin)
    ///     OR IsAuthenticatedIdentityProviderAdmin(identity_provider_id)
    /// ```
    pub async fn delete_user(
        &self,
        user_id: UserId,
        identity_provider_id: Option<LedgerString>,
    ) -> Result<(), LedgerApiError> {
        let request = proto::DeleteUserRequest {
            user_id: user_id.into(),
            identity_provider_id: identity_provider_id.map(Into::into).unwrap_or_default(),
        };

        self.retry_handler
            .call(&self.service, &request, |mut svc, req| async move {
                svc.delete_user(req)
                    .await
                    .map_err(LedgerApiError::from_status)
            })
            .await?;

        Ok(())
    }

    /// List all existing users.
    ///
    /// # Arguments
    ///
    /// - `page_token` - Pagination token to determine the specific page to fetch. Set to `None` to
    ///   fetch the first page.
    /// - `page_size` - Maximum number of results to be returned by the server. The server will
    ///   return no more than that many results, but it might return fewer. If set to `None`, the
    ///   server will decide the number of results to be returned.
    /// - `identity_provider_id` - The ID of the Identity Provider. If not set, assume the user is
    ///   managed by the default identity provider.
    ///
    /// # Returns
    ///
    /// A subset of users of the participant node that fit into this page.
    /// The [`items`][Page::items] can be empty if there are no more users.
    ///
    /// The [`next_page_token`][Page::next_page_token] is the pagination token to retrieve the next
    /// page. It is `None` if there are no further results.
    ///
    /// # Required authorization
    ///
    /// ```plaintext
    /// HasRight(ParticipantAdmin)
    ///     OR IsAuthenticatedIdentityProviderAdmin(identity_provider_id)
    /// ```
    pub async fn list_users(
        &self,
        page_token: Option<PageStringToken>,
        page_size: Option<NonZeroU32>,
        identity_provider_id: Option<LedgerString>,
    ) -> Result<Page<PageStringToken, User>, LedgerApiError> {
        let page_size = page_size
            .map(|value| value.get().try_into().unwrap_or(i32::MAX))
            .unwrap_or(0);

        let request = proto::ListUsersRequest {
            page_token: PageStringToken::into_proto(page_token),
            page_size,
            identity_provider_id: identity_provider_id.map(Into::into).unwrap_or_default(),
        };

        let response = self
            .retry_handler
            .call(&self.service, &request, |mut svc, req| async move {
                svc.list_users(req)
                    .await
                    .map_err(LedgerApiError::from_status)
            })
            .await?;

        let items = response
            .users
            .into_iter()
            .enumerate()
            .map(|(idx, user)| {
                User::try_from(user)
                    .validated_of::<proto::ListUsersResponse>("users")
                    .with_msg_owned(format!("failed to convert users[{idx}]"))
            })
            .collect::<Result<_, _>>()?;
        let next_page_token = PageStringToken::try_from_proto(response.next_page_token)
            .validated_of::<proto::ListUsersResponse>("next_page_token")
            .no_msg()?;

        Ok(Page {
            items,
            next_page_token,
        })
    }

    /// Grant rights to a user.
    ///
    /// Granting rights does not affect the resource version of the corresponding user.
    ///
    /// # Arguments
    ///
    /// - `user_id` - The user to whom to grant rights.
    /// - `rights` - The rights to grant.
    /// - `identity_provider_id` - The ID of the Identity Provider. If not set, assume the user is
    ///   managed by the default identity provider.
    ///
    /// # Returns
    ///
    /// The rights that were newly granted by the request.
    ///
    /// # Required authorization
    ///
    /// ```plaintext
    /// HasRight(ParticipantAdmin)
    ///     OR IsAuthenticatedIdentityProviderAdmin(identity_provider_id)
    /// ```
    ///
    /// # Note on retry
    ///
    /// When you have a retry policy enabled, retrying this may cause unexpected results. If the
    /// Canton node accepted the rights change, but then failed to deliver the response - list of
    /// new rights, after a retry you will get an empty list as a result. Consider using this method
    /// with disabled retry and retry manually or list the rights to confirm that desired ones were
    /// added.
    pub async fn grant_user_rights(
        &self,
        user_id: UserId,
        rights: Rights,
        identity_provider_id: Option<LedgerString>,
    ) -> Result<Rights, LedgerApiError> {
        let request = proto::GrantUserRightsRequest {
            user_id: user_id.into(),
            rights: rights.into_iter().map(Into::into).collect(),
            identity_provider_id: identity_provider_id.map(Into::into).unwrap_or_default(),
        };

        self.retry_handler
            .call(&self.service, &request, |mut svc, req| async move {
                svc.grant_user_rights(req)
                    .await
                    .map_err(LedgerApiError::from_status)
            })
            .await?
            .newly_granted_rights
            .into_iter()
            .enumerate()
            .map(|(idx, right)| {
                Right::try_from(right)
                    .validated_of::<proto::GrantUserRightsResponse>("newly_granted_rights")
                    .with_msg_owned(format!("failed to convert newly_granted_rights[{idx}]"))
                    .map_err(LedgerApiError::value_error)
            })
            .collect()
    }

    /// Revoke rights from a user.
    /// Revoking rights does not affect the resource version of the corresponding user.
    ///
    /// # Arguments
    ///
    /// - `user_id` - The user from whom to revoke rights.
    /// - `rights` - The rights to revoke.
    /// - `identity_provider_id` - The ID of the Identity Provider. If not set, assume the user is
    ///   managed by the default identity provider.
    ///
    /// # Returns
    ///
    /// The rights that were actually revoked by the request.
    ///
    /// # Required authorization
    ///
    /// ```plaintext
    /// HasRight(ParticipantAdmin)
    ///     OR IsAuthenticatedIdentityProviderAdmin(identity_provider_id)
    /// ```
    pub async fn revoke_user_rights(
        &self,
        user_id: UserId,
        rights: Rights,
        identity_provider_id: Option<LedgerString>,
    ) -> Result<Rights, LedgerApiError> {
        let request = proto::RevokeUserRightsRequest {
            user_id: user_id.into(),
            rights: rights.into_iter().map(Into::into).collect(),
            identity_provider_id: identity_provider_id.map(Into::into).unwrap_or_default(),
        };

        self.retry_handler
            .call(&self.service, &request, |mut svc, req| async move {
                svc.revoke_user_rights(req)
                    .await
                    .map_err(LedgerApiError::from_status)
            })
            .await?
            .newly_revoked_rights
            .into_iter()
            .enumerate()
            .map(|(idx, right)| {
                Right::try_from(right)
                    .validated_of::<proto::RevokeUserRightsResponse>("newly_revoked_rights")
                    .with_msg_owned(format!("failed to convert newly_revoked_rights[{idx}]"))
                    .map_err(LedgerApiError::value_error)
            })
            .collect()
    }

    /// List the set of all rights granted to a user.
    ///
    /// # Arguments
    ///
    /// - `user_id` - The user for which to list the rights. If not set, then the rights for the
    ///   authenticated user will be listed.
    /// - `identity_provider_id` - The ID of the Identity Provider. If not set, assume the user is
    ///   managed by the default identity provider.
    ///
    /// # Returns
    ///
    /// All rights of the user.
    ///
    /// # Required authorization
    ///
    /// ```plaintext
    /// HasRight(ParticipantAdmin)
    ///     OR IsAuthenticatedIdentityProviderAdmin(identity_provider_id)
    ///     OR IsAuthenticatedUser(user_id)
    /// ```
    pub async fn list_user_rights(
        &self,
        user_id: Option<UserId>,
        identity_provider_id: Option<LedgerString>,
    ) -> Result<Rights, LedgerApiError> {
        let request = proto::ListUserRightsRequest {
            user_id: user_id.map(Into::into).unwrap_or_default(),
            identity_provider_id: identity_provider_id.map(Into::into).unwrap_or_default(),
        };

        self.retry_handler
            .call(&self.service, &request, |mut svc, req| async move {
                svc.list_user_rights(req)
                    .await
                    .map_err(LedgerApiError::from_status)
            })
            .await?
            .rights
            .into_iter()
            .enumerate()
            .map(|(idx, right)| {
                Right::try_from(right)
                    .validated_of::<proto::ListUserRightsResponse>("rights")
                    .with_msg_owned(format!("failed to convert rights[{idx}]"))
                    .map_err(LedgerApiError::value_error)
            })
            .collect()
    }

    /// Update the assignment of a user from one IDP to another.
    ///
    /// # Arguments
    ///
    /// - `user_id` - User to update.
    /// - `source_identity_provider_id` - Current identity provider ID of the user. If omitted, the
    ///   default IDP is assumed.
    /// - `target_identity_provider_id` - Target identity provider ID of the user. If omitted, the
    ///   default IDP is assumed.
    ///
    /// # Required authorization
    ///
    /// ```plaintext
    /// HasRight(ParticipantAdmin)
    /// ```
    pub async fn update_user_identity_provider_id(
        &self,
        user_id: UserId,
        source_identity_provider_id: Option<LedgerString>,
        target_identity_provider_id: Option<LedgerString>,
    ) -> Result<(), LedgerApiError> {
        let request = proto::UpdateUserIdentityProviderIdRequest {
            user_id: user_id.into(),
            source_identity_provider_id: source_identity_provider_id
                .map(Into::into)
                .unwrap_or_default(),
            target_identity_provider_id: target_identity_provider_id
                .map(Into::into)
                .unwrap_or_default(),
        };

        self.retry_handler
            .call(&self.service, &request, |mut svc, req| async move {
                svc.update_user_identity_provider_id(req)
                    .await
                    .map_err(LedgerApiError::from_status)
            })
            .await?;

        Ok(())
    }
}

/// Possible user update operations.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum UserUpdate {
    /// Set [`primary_party`][User::primary_party] for the user.
    PrimaryParty(Option<PartyId>),

    /// Set [`is_deactivated`][User::is_deactivated] for the user.
    IsDeactivated(bool),

    /// Set [`primary_party_authentication`][User::primary_party_authentication] for the user.
    PrimaryPartyAuthentication(bool),
}

impl UserUpdate {
    fn mask_path(&self) -> &str {
        match self {
            UserUpdate::PrimaryParty(_) => "primary_party",
            UserUpdate::IsDeactivated(_) => "is_deactivated",
            UserUpdate::PrimaryPartyAuthentication(_) => "primary_party_authentication",
        }
    }
}

/// Input for [`UserManagementServiceClient::update_user`].
#[derive(Clone, Debug)]
pub struct UserUpdates {
    inner: Vec<UserUpdate>,
}

impl UserUpdates {
    /// Create new updates collection.
    pub fn new(update: UserUpdate) -> Self {
        Self {
            inner: vec![update],
        }
    }

    /// Add an update to the collection.
    pub fn with(mut self, update: UserUpdate) -> Self {
        self.inner.push(update);
        self
    }

    pub fn as_slice(&self) -> &[UserUpdate] {
        &self.inner
    }
}
