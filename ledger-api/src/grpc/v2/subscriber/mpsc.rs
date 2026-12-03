//! Update handlers which are sending updates to [`mpsc`] channels.

use std::ops::{Deref, DerefMut};

use ledger_api_types::v2::{TxShape, UpdateFormat};
use tokio::sync::mpsc;

use crate::grpc::v2::{
    services::{StreamingUpdate, UpdateServiceClient},
    subscriber::UpdateHandler,
};

// Re-export for convenience
pub use tokio::sync::mpsc::{Receiver, Sender, error::SendError};

/// Update sender which sends updates to [`mpsc`] channel (essentially a no-op update handler).
///
/// As an update handler, this will return error if failed to send updates to the channel.
/// On cancellation the pending update will be dropped.
///
/// On error, the sender returns the missed update. Handle it before restarting the subscriber
/// from the resume offset.
///
/// To shut down the subscriber, signal shutdown and keep draining the receiver until the channel
/// closes. This allows the subscriber to finish a pending send and the receiver to handle buffered
/// updates.
///
/// If the receiver is dropped with updates still buffered, restart the subscriber from the last
/// offset the receiver saw. The owner of the receiver is responsible for tracking that offset.
#[derive(Debug)]
pub struct UpdateSender<S: TxShape> {
    inner: Sender<StreamingUpdate<S>>,
}

impl<S: TxShape> Clone for UpdateSender<S> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<S: TxShape> UpdateSender<S> {
    /// Wrap existing sender into update sender.
    pub fn wrap(sender: Sender<StreamingUpdate<S>>) -> Self {
        Self { inner: sender }
    }
}

impl<S: TxShape<Event: Send + 'static>> UpdateHandler<S> for UpdateSender<S> {
    type Error = SendError<StreamingUpdate<S>>;

    async fn handle_update(&self, update: StreamingUpdate<S>) -> Result<(), Self::Error> {
        self.inner.send(update).await
    }
}

impl<S: TxShape> From<Sender<StreamingUpdate<S>>> for UpdateSender<S> {
    fn from(value: Sender<StreamingUpdate<S>>) -> Self {
        Self::wrap(value)
    }
}

impl<S: TxShape> From<UpdateSender<S>> for Sender<StreamingUpdate<S>> {
    fn from(value: UpdateSender<S>) -> Self {
        value.inner
    }
}

impl<S: TxShape> AsRef<Sender<StreamingUpdate<S>>> for UpdateSender<S> {
    fn as_ref(&self) -> &Sender<StreamingUpdate<S>> {
        &self.inner
    }
}

impl<S: TxShape> AsMut<Sender<StreamingUpdate<S>>> for UpdateSender<S> {
    fn as_mut(&mut self) -> &mut Sender<StreamingUpdate<S>> {
        &mut self.inner
    }
}

impl<S: TxShape> Deref for UpdateSender<S> {
    type Target = Sender<StreamingUpdate<S>>;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl<S: TxShape> DerefMut for UpdateSender<S> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

/// Type alias for [`Receiver`] which works with [`StreamingUpdate`].
pub type UpdateReceiver<S> = Receiver<StreamingUpdate<S>>;

/// Wrapper for [`mpsc::channel`], which wraps the sender into update sender.
pub fn update_channel<S: TxShape>(buffer: usize) -> (UpdateSender<S>, UpdateReceiver<S>) {
    let (tx, rx) = mpsc::channel(buffer);
    (UpdateSender::wrap(tx), rx)
}

/// A subscriber that forwards updates through an [`UpdateSender`].
pub type Subscriber<S> = super::Subscriber<S, UpdateSender<S>>;

/// Create a subscriber and its update receiver, connected by a bounded [`mpsc`] channel.
pub fn subscriber<S: TxShape<Event: Send + 'static>>(
    client: UpdateServiceClient,
    update_format: UpdateFormat<S>,
    begin_exclusive: i64,
    buffer: usize,
) -> (Subscriber<S>, UpdateReceiver<S>) {
    let (tx, rx) = update_channel(buffer);
    let subscriber = Subscriber::new(client, update_format, tx, begin_exclusive);
    (subscriber, rx)
}
