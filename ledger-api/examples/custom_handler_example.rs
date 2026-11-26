use ledger_api::{
    grpc::v2::{
        LedgerApiClient,
        services::StreamingUpdate,
        subscriber::{Subscriber, SubscriberError, UpdateHandler},
    },
    types::v2::{EventFormat, Filters, TransactionFormat, UpdateFormat},
};
use ledger_api_types::v2::{AcsDelta, Transaction, TxShape, Update};
use tokio::sync::mpsc::{Receiver, Sender, channel, error::SendError};

const BUF_SIZE: usize = 16;

/// This is a custom handler, which will send only transactions, skipping other updates.
struct CustomHandler<S: TxShape> {
    sender: Sender<Transaction<S::Event>>,
}

impl<S: TxShape<Event: Send + 'static>> UpdateHandler<S> for CustomHandler<S> {
    type Error = SendError<Transaction<S::Event>>;

    async fn handle_update(&self, update: StreamingUpdate<S>) -> Result<(), Self::Error> {
        // This implementation follows the UpdateHandler rules - it it's cancelled, it's safe to
        // get and match the same update for the second time.
        // It is also cheap.
        match update {
            // If it's a transaction, send it
            Update::Transaction(tx) => self.sender.send(tx).await,
            // Otherwise do nothing
            _ => Ok(()),
        }
    }
}

// Note: This is just a code example. It won't run properly unless you manually setup a participant
// for it.
#[tokio::main]
async fn main() {
    let client = LedgerApiClient::builder("http://localhost:1234")
        .connect()
        .await
        .unwrap();

    let format = UpdateFormat::new().include_transactions(TransactionFormat::<AcsDelta>::new(
        EventFormat::new().with_filter_for_any(Filters::wildcard()),
    ));

    // Start the subscription from the beginning of the ledger.
    let begin_exclusive = 0;

    // Creating custom handler
    let (sender, transactions) = channel(BUF_SIZE);
    let update_handler = CustomHandler { sender };

    // Subscribe to ACS_DELTA transactions.
    let subscriber = Subscriber::new(client.update(), format, update_handler, begin_exclusive);

    let (Err(error), ()) = tokio::join!(subscriber.run(), log_transactions(transactions));

    match error {
        SubscriberError::UpdateStreamError(_) | SubscriberError::ShutdownTimeout => {
            panic!("{error}")
        }
        SubscriberError::HandlingError(SendError(tx)) => {
            // handle missed transaction manually
            log_transaction(&tx);
            panic!("channel closed")
        }
    }
}

// This future will print some transactions information
async fn log_transactions(mut txs: Receiver<Transaction<<AcsDelta as TxShape>::Event>>) {
    while let Some(tx) = txs.recv().await {
        log_transaction(&tx)
    }
}

fn log_transaction(tx: &Transaction<<AcsDelta as TxShape>::Event>) {
    println!(
        "transaction at offset={} has {} events",
        tx.offset,
        tx.events.len()
    );
}
