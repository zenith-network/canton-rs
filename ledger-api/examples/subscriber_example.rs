use ledger_api::{
    grpc::v2::{
        LedgerApiClient,
        services::StreamingUpdate,
        subscriber::{SubscriberError, mpsc, mpsc::SendError},
    },
    types::v2::{EventFormat, Filters, LedgerEffects, TransactionFormat, UpdateFormat},
};
use tokio::signal;

const BUF_SIZE: usize = 16;

// Note: This is just a code example. It won't run properly unless you manually setup a participant
// for it.
#[tokio::main]
async fn main() {
    let client = LedgerApiClient::builder("http://localhost:1234")
        .connect()
        .await
        .unwrap();

    let format = UpdateFormat::new().include_transactions(TransactionFormat::<LedgerEffects>::new(
        EventFormat::new().with_filter_for_any(Filters::wildcard()),
    ));

    // Start the subscription from the beginning of the ledger.
    let begin_exclusive = 0;

    // Subscribe to LEDGER_EFFECTS updates for all transactions.
    let (subscriber, updates) =
        mpsc::subscriber(client.update(), format, begin_exclusive, BUF_SIZE);

    // Shutdown on termination
    let shutdown = async {
        signal::ctrl_c()
            .await
            .expect("failed to listen for termination");
    };

    let (result, ()) = tokio::join!(subscriber.run_with_shutdown(shutdown), log_updates(updates));

    if let Err(error) = result {
        match error {
            SubscriberError::UpdateStreamError(_) | SubscriberError::ShutdownTimeout => {
                panic!("{error}")
            }
            SubscriberError::HandlingError(SendError(update)) => {
                // handle missed update manually
                log_update(&update);
                panic!("channel closed")
            }
        }
    }
}

// This future will print some updates information
async fn log_updates(mut updates: mpsc::UpdateReceiver<LedgerEffects>) {
    while let Some(update) = updates.recv().await {
        log_update(&update);
    }
}

fn log_update(update: &StreamingUpdate<LedgerEffects>) {
    match update {
        StreamingUpdate::<LedgerEffects>::Transaction(tx) => {
            println!("transaction at offset={}", tx.offset)
        }
        StreamingUpdate::<LedgerEffects>::Reassignment(re) => {
            println!("reassignment at offset={}", re.offset)
        }
        StreamingUpdate::<LedgerEffects>::TopologyTransaction(ttx) => {
            println!("topology transaction at offset={}", ttx.offset)
        }
        StreamingUpdate::<LedgerEffects>::OffsetCheckpoint(cp) => {
            println!("checkpoint with offset={}", cp.offset)
        }

        // This is a fallback variant needed because update is non-exhaustive.
        _ => panic!("unsupported event type"),
    }
}
