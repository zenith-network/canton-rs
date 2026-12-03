//! Resilient subscriptions to Ledger updates.

use std::{
    error::Error as StdError,
    fmt::Debug,
    pin::{Pin, pin},
    sync::Arc,
    time::Duration,
};

use ledger_api_types::v2::{HasOffset as _, TxShape, UpdateFormat};
use parking_lot::Mutex;
use tokio::time;
use tokio_stream::{Stream, StreamExt as _};
use tower::{
    retry::backoff::{Backoff as _, ExponentialBackoffMaker, MakeBackoff as _},
    util::rng::HasherRng,
};
#[cfg(feature = "tracing")]
use tracing::{debug, error, trace};

use crate::grpc::v2::{
    error::LedgerApiError,
    services::{StreamingUpdate, UpdateServiceClient},
};

pub mod mpsc;

/// Handles Ledger updates delivered by a [`Subscriber`].
///
/// # Implementation
///
/// An error from [`handle_update()`][UpdateHandler::handle_update] stops the subscriber and is
/// returned as [`SubscriberError::HandlingError`]. Return an error only when the subscription must
/// stop, such as when the update receiver has closed.
///
/// The subscriber records the update's offset before calling the handler. Restarting from
/// [`SubscriberStateSnapshot::resume_offset`] after a handler error skips the failed update.
///
/// The subscriber waits for `handle_update()` to finish before fetching the next update. To
/// process updates outside the subscriber's loop, use [`mpsc::UpdateSender`] as the handler and
/// read updates from [`mpsc::UpdateReceiver`].
pub trait UpdateHandler<S: TxShape> {
    /// Unrecoverable error of the handling.
    type Error: StdError + 'static;

    /// Handle one update.
    fn handle_update(
        &self,
        update: StreamingUpdate<S>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

/// An owned snapshot of the subscriber's state.
#[derive(Clone, Debug)]
pub struct SubscriberStateSnapshot {
    begin_exclusive: i64,
    last_seen_offset: Option<i64>,
    last_handled_offset: Option<i64>,
}

impl SubscriberStateSnapshot {
    /// The exclusive offset the subscriber initially started from.
    pub fn begin_exclusive(&self) -> i64 {
        self.begin_exclusive
    }

    /// The offset of the last update the subscriber received.
    pub fn last_seen_offset(&self) -> Option<i64> {
        self.last_seen_offset
    }

    /// The offset of the last update the subscriber handled successfully.
    ///
    /// This can lag behind [`last_seen_offset`][Self::last_seen_offset] while the handler processes
    /// an update.
    pub fn last_handled_offset(&self) -> Option<i64> {
        self.last_handled_offset
    }

    /// An offset for restarting the subscriber after an unrecoverable error or shutdown.
    ///
    /// Returns [`last_seen_offset`][Self::last_seen_offset] when available, otherwise
    /// [`begin_exclusive`][Self::begin_exclusive].
    ///
    /// Check the handler's guarantees before resuming from this offset.
    pub fn resume_offset(&self) -> i64 {
        self.last_seen_offset.unwrap_or(self.begin_exclusive)
    }
}

/// Shared state of a subscriber.
///
/// Clones refer to the same state.
#[derive(Clone)]
pub struct SubscriberState {
    // Note that we're using mutex from parking_lot here. Since it provides sync API, we cannot
    // get cancelled before updating the state. It also usually works faster then tokio mutex.
    inner: Arc<Mutex<SubscriberStateSnapshot>>,
}

impl SubscriberState {
    fn new(begin_exclusive: i64) -> Self {
        Self {
            inner: Arc::new(Mutex::new(SubscriberStateSnapshot {
                begin_exclusive,
                last_seen_offset: None,
                last_handled_offset: None,
            })),
        }
    }

    fn set_last_seen_offset(&self, offset: i64) {
        // Don't want to hold the lock while logging
        {
            let mut inner = self.inner.lock();
            inner.last_seen_offset = Some(offset);
        }

        #[cfg(feature = "tracing")]
        debug!(offset, "last seen offset updated");
    }

    fn set_last_handled_offset(&self, offset: i64) {
        // Don't want to hold the lock while logging
        {
            let mut inner = self.inner.lock();
            inner.last_handled_offset = Some(offset);
        }

        #[cfg(feature = "tracing")]
        trace!(offset, "last handled offset updated");
    }

    /// Get an owned snapshot of the subscriber's state.
    pub fn get(&self) -> SubscriberStateSnapshot {
        self.inner.lock().clone()
    }
}

// I think it's fine to hardcode this for now
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(10);

/// Subscribes to Ledger updates and passes them to an [`UpdateHandler`].
///
/// The subscriber reopens the stream after a recoverable error. The client's retry policy
/// governs attempts to open the stream. If opening the stream fails after any client retries,
/// the subscriber returns [`SubscriberError::UpdateStreamError`].
pub struct Subscriber<S: TxShape, H: UpdateHandler<S>> {
    client: UpdateServiceClient,
    state: SubscriberState,
    update_format: UpdateFormat<S>,
    update_handler: H,
}

impl<S, H> Subscriber<S, H>
where
    S: TxShape,
    H: UpdateHandler<S>,
{
    /// Create a subscriber.
    ///
    /// The subscriber reads updates after `begin_exclusive` using
    /// [`UpdateServiceClient::get_updates`].
    pub fn new(
        client: UpdateServiceClient,
        update_format: UpdateFormat<S>,
        update_handler: H,
        begin_exclusive: i64,
    ) -> Self {
        Self {
            client,
            state: SubscriberState::new(begin_exclusive),
            update_format,
            update_handler,
        }
    }

    /// Get the subscriber's shared state.
    ///
    /// Clone this state before running the subscriber to inspect its progress during or after the
    /// run. To restart after a failure, see [`SubscriberStateSnapshot::resume_offset`].
    pub fn state(&self) -> &SubscriberState {
        &self.state
    }

    /// The Ledger API client used by the subscriber.
    pub fn client(&self) -> &UpdateServiceClient {
        &self.client
    }

    /// The subscriber's update format.
    pub fn update_format(&self) -> &UpdateFormat<S> {
        &self.update_format
    }

    /// The subscriber's update handler.
    pub fn update_handler(&self) -> &H {
        &self.update_handler
    }
}

impl<S, H> Subscriber<S, H>
where
    S: TxShape + Clone,
    H: UpdateHandler<S>,
{
    /// Run the subscriber until an unrecoverable error occurs.
    ///
    /// This future is generally __not safe__ to cancel. For graceful shutdown, use
    /// [`Subscriber::run_with_shutdown`].
    pub async fn run(self) -> Result<!, SubscriberError<H::Error>> {
        // Never shutdown
        let shutdown = std::future::pending::<!>();

        self.main_loop(shutdown).await
    }

    /// Run the subscriber until `shutdown` resolves or an unrecoverable error occurs.
    ///
    /// When `shutdown` resolves, the subscriber lets the current handler call finish before
    /// returning. If handling succeeds, this method returns `Ok(())`.
    ///
    /// This future is generally __not safe__ to cancel.
    pub async fn run_with_shutdown(
        self,
        shutdown: impl Future<Output = ()>,
    ) -> Result<(), SubscriberError<H::Error>> {
        self.main_loop(shutdown).await
    }

    /// Run the subscriber and restart the stream on recoverable errors.
    async fn main_loop<F>(self, shutdown: F) -> Result<F::Output, SubscriberError<H::Error>>
    where
        F: Future,
    {
        let mut shutdown = pin!(shutdown);

        // TODO: At some point probably it makes sense to improve the retry handling.
        //       For now keeping it very simple and using exponential backoff.
        let mut backoff_maker = ExponentialBackoffMaker::new(
            Duration::from_millis(500),
            Duration::from_secs(10),
            0.3,
            HasherRng::default(),
        )
        .expect("should be a valid backoff");
        let mut backoff = backoff_maker.make_backoff();

        loop {
            let offset_before = self.state.get().last_handled_offset;

            #[cfg_attr(not(feature = "tracing"), allow(unused_variables))]
            let recoverable_error = match self.run_until_result(shutdown.as_mut()).await {
                // shutdown resolved
                Ok(output) => return Ok(output),
                Err(Error::Unrecoverable(error)) => return Err(error),
                Err(Error::Recoverable(error)) => error,
            };

            if self.state.get().last_handled_offset > offset_before {
                // something advanced, so we can reset the backoff
                backoff = backoff_maker.make_backoff();
            }

            let delay = backoff.next_backoff();

            #[cfg(feature = "tracing")]
            {
                let restart_after_sec = delay
                    .deadline()
                    .duration_since(time::Instant::now())
                    .as_secs();

                error!(
                    error = display_error(&recoverable_error),
                    restart_after_sec, "Subscriber encountered an error, restarting"
                );
            }

            // If shutdown, don't wait for restart
            tokio::select! {
                biased;
                output = shutdown.as_mut() => return on_shutdown(output),
                () = delay => {}
            }
        }
    }

    /// Subscribe to updates from the resume offset.
    ///
    /// Returns when the stream ends, getting or handling an update fails, or shutdown resolves.
    async fn run_until_result<F>(
        &self,
        mut shutdown: Pin<&mut F>,
    ) -> Result<F::Output, Error<H::Error>>
    where
        F: Future,
    {
        let begin_exclusive = self.state.get().resume_offset();

        #[cfg(feature = "tracing")]
        debug!(begin_exclusive, "Subscribing to Ledger updates");

        let get_updates =
            self.client
                .get_updates(begin_exclusive, None, self.update_format.clone());

        let updates = tokio::select! {
            biased;
            output = shutdown.as_mut() => return on_shutdown(output),
            result = get_updates => result.map_err(UnrecoverableError::UpdateStreamError)?,
        };

        self.handle_updates(updates, shutdown).await
    }

    /// Handle stream of updates.
    async fn handle_updates<U, F>(
        &self,
        mut updates: U,
        mut shutdown: Pin<&mut F>,
    ) -> Result<F::Output, Error<H::Error>>
    where
        U: Stream<Item = Result<StreamingUpdate<S>, LedgerApiError>> + Unpin,
        F: Future,
    {
        loop {
            // Failure of one stream item implies re-creation of the stream, so we propagate this
            // error
            let next_update = tokio::select! {
                biased;
                output = shutdown.as_mut() => return on_shutdown(output),
                result = updates.try_next() => result.map_err(RecoverableError::UpdateError)?,
            };

            let Some(update) = next_update else {
                return Err(RecoverableError::UpdateStreamEnded.into());
            };

            let maybe_output = self.handle_update(update, shutdown.as_mut()).await?;

            if let Some(output) = maybe_output {
                return Ok(output);
            }
        }
    }

    /// Handle one update (call the update handler).
    ///
    /// Updates subscriber state. If error is returned, last handled offset will not be updated.
    ///
    /// Successful return value is `Ok(Some(_))` if shutdown resolved. Otherwise it's `Ok(None)`.
    async fn handle_update<F>(
        &self,
        update: StreamingUpdate<S>,
        mut shutdown: Pin<&mut F>,
    ) -> Result<Option<F::Output>, Error<H::Error>>
    where
        F: Future,
    {
        let offset = update.offset();
        self.state.set_last_seen_offset(offset);

        let mut handle_update = pin!(self.update_handler.handle_update(update));

        let wait_for_handler = async |handler| -> Result<_, _> {
            #[cfg(feature = "tracing")]
            debug!("Subscriber received shutdown signal, waiting for handler to finish");

            time::timeout(SHUTDOWN_TIMEOUT, handler)
                .await
                .map_err(|_| UnrecoverableError::ShutdownTimeout)
        };

        // We only handle shutdown on fetching new updates - this allows the handler to finish
        // even if shutdown has resolved at this moment
        let (result, maybe_output) = tokio::select! {
            // Biased towards the handler, so that we will log only if the handler is actually
            // blocked now
            biased;
            result = handle_update.as_mut() => (result, None),
            output = shutdown.as_mut() => (wait_for_handler(handle_update).await?, Some(output))
        };

        result.map_err(UnrecoverableError::HandlingError)?;
        self.state.set_last_handled_offset(offset);

        Ok(maybe_output)
    }
}

/// An unrecoverable subscriber error.
#[derive(Debug, thiserror::Error)]
pub enum SubscriberError<E: StdError> {
    /// The subscriber failed to open the Ledger API update stream.
    #[error("subscriber failed to open the Ledger API update stream")]
    UpdateStreamError(#[source] LedgerApiError),

    /// Update handler returned an error.
    #[error("subscriber failed to handle an update")]
    HandlingError(#[source] E),

    /// Graceful shutdown timeout exceeded.
    #[error("graceful shutdown timeout exceeded")]
    ShutdownTimeout,
}

/// Private type alias (renamed to simplify reading the code).
///
/// This error always terminates the main loop.
type UnrecoverableError<E> = SubscriberError<E>;

/// Private representation of recoverable and unrecoverable errors.
#[derive(Debug, thiserror::Error)]
enum Error<E: StdError> {
    /// Unrecoverable error.
    ///
    /// This error always terminates the main loop.
    #[error(transparent)]
    Unrecoverable(#[from] UnrecoverableError<E>),

    /// Recoverable error.
    ///
    /// This error never terminates the main loop.
    #[error(transparent)]
    Recoverable(#[from] RecoverableError),
}

/// Recoverable error in the subscriber.
///
/// This error never terminates the main loop and always handled internally.
#[derive(Debug, thiserror::Error)]
enum RecoverableError {
    /// Failed to fetch one update from the stream
    #[error("error on receiving update from updates stream")]
    UpdateError(#[source] LedgerApiError),

    /// Updates stream ended (it is expected to be infinite)
    #[error("unexpected end of updates stream")]
    UpdateStreamEnded,
}

/// Simple helper to log shutdown signal
fn on_shutdown<T, E>(output: T) -> Result<T, E> {
    #[cfg(feature = "tracing")]
    debug!("Subscriber received shutdown signal");

    Ok(output)
}

/// Collect error chain for logging as a single string
///
/// E.g.: `"initialization failed: failed to fetch init data: endpoint unavailable"`
#[cfg(feature = "tracing")]
fn display_error<E: StdError + ?Sized>(error: &E) -> String {
    let mut res = error.to_string();

    let mut source = error.source();
    while let Some(err) = source {
        res.push_str(": ");
        res.push_str(&err.to_string());
        source = err.source();
    }

    res
}
