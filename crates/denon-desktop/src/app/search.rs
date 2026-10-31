//! Looking for receivers without blocking the window: a lookup runs on its own thread and wakes
//! the window when it is done.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use denon_core::files::HostAddresses;
use denon_core::{Configuration, FoundReceiver, confirm_receiver, discover_receivers};

use crate::bridge::Bridge;

const THREAD_NAME: &str = "denon-discovery";

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// Where receivers come from: the network in the app, the simulator in tests.
pub trait Discoverer: Send + Sync {
    fn search(&self) -> BoxFuture<'_, Vec<FoundReceiver>>;
    fn confirm(&self, host: String) -> BoxFuture<'_, Option<FoundReceiver>>;
    /// The addresses of the configured host names, to recognise a receiver configured by name.
    fn resolve(&self, configuration: Configuration) -> BoxFuture<'_, HostAddresses>;
}

pub struct NetworkDiscoverer;

impl Discoverer for NetworkDiscoverer {
    fn search(&self) -> BoxFuture<'_, Vec<FoundReceiver>> {
        Box::pin(discover_receivers())
    }

    fn confirm(&self, host: String) -> BoxFuture<'_, Option<FoundReceiver>> {
        Box::pin(async move { confirm_receiver(&host).await })
    }

    fn resolve(&self, configuration: Configuration) -> BoxFuture<'_, HostAddresses> {
        Box::pin(async move { HostAddresses::resolve(&configuration).await })
    }
}

/// What the receiver search and the connections it replaces need besides the window's own
/// state: the network lookups and the way to start a bridge.
pub struct Services {
    pub discoverer: Arc<dyn Discoverer>,
    /// Connects to the receivers of a configuration that was just written.
    pub launcher: Box<dyn Fn(Configuration) -> Bridge>,
}

impl Services {
    /// The real network and real connections; the bridge calls `waker` as in a normal start.
    pub fn network(waker: impl Fn() + Send + Sync + 'static) -> Self {
        let waker = Arc::new(waker);
        Self {
            discoverer: Arc::new(NetworkDiscoverer),
            launcher: Box::new(move |configuration| {
                let waker = Arc::clone(&waker);
                Bridge::start(configuration, move || waker())
            }),
        }
    }
}

pub enum Lookup {
    /// Every receiver on the network, compared with the configuration if there is one.
    Search(Option<Configuration>),
    Confirm(String),
}

pub enum LookupResult {
    Found {
        found: Vec<FoundReceiver>,
        addresses: HostAddresses,
    },
    Confirmed {
        host: String,
        receiver: Option<FoundReceiver>,
    },
}

/// One running lookup.
pub struct SearchJob {
    results: Receiver<LookupResult>,
    /// The answer when the thread ends without a result.
    fallback: Option<LookupResult>,
}

impl SearchJob {
    /// Starts the lookup; `wake` runs once the result can be polled.
    pub fn spawn(
        discoverer: Arc<dyn Discoverer>,
        lookup: Lookup,
        wake: impl FnOnce() + Send + 'static,
    ) -> Self {
        let (sender, results) = mpsc::channel();
        let fallback = Some(empty_result(&lookup));
        let spawned = thread::Builder::new()
            .name(THREAD_NAME.to_owned())
            .spawn(move || {
                let result = run(discoverer.as_ref(), lookup);
                let _ = sender.send(result);
                wake();
            });
        if let Err(error) = spawned {
            tracing::error!(%error, "cannot start the search thread");
        }
        Self { results, fallback }
    }

    /// The result once the lookup has finished. A lookup that could not run counts as one that
    /// found nothing.
    pub fn poll(&mut self) -> Option<LookupResult> {
        match self.results.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => self.fallback.take(),
        }
    }
}

fn run(discoverer: &dyn Discoverer, lookup: Lookup) -> LookupResult {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let runtime = match runtime {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(%error, "cannot start the search runtime");
            return empty_result(&lookup);
        }
    };
    let result = match lookup {
        Lookup::Search(configuration) => {
            let found = runtime.block_on(discoverer.search());
            let addresses = match configuration {
                Some(configuration) => runtime.block_on(discoverer.resolve(configuration)),
                None => HostAddresses::default(),
            };
            LookupResult::Found { found, addresses }
        }
        Lookup::Confirm(host) => {
            let receiver = runtime.block_on(discoverer.confirm(host.clone()));
            LookupResult::Confirmed { host, receiver }
        }
    };
    // Dropping the runtime would wait for a name lookup that is still blocked in the pool.
    runtime.shutdown_background();
    result
}

fn empty_result(lookup: &Lookup) -> LookupResult {
    match lookup {
        Lookup::Search(_) => LookupResult::Found {
            found: Vec::new(),
            addresses: HostAddresses::default(),
        },
        Lookup::Confirm(host) => LookupResult::Confirmed {
            host: host.clone(),
            receiver: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    const LINGERING_TASK: Duration = Duration::from_secs(3);
    const RESULT_DEADLINE: Duration = Duration::from_secs(1);
    const POLL_INTERVAL: Duration = Duration::from_millis(10);

    /// Leaves a blocking task behind, as a name lookup that has not returned yet does.
    struct Lingering;

    impl Discoverer for Lingering {
        fn search(&self) -> BoxFuture<'_, Vec<FoundReceiver>> {
            Box::pin(async {
                tokio::task::spawn_blocking(|| thread::sleep(LINGERING_TASK));
                Vec::new()
            })
        }

        fn confirm(&self, _host: String) -> BoxFuture<'_, Option<FoundReceiver>> {
            Box::pin(async { None })
        }

        fn resolve(&self, _configuration: Configuration) -> BoxFuture<'_, HostAddresses> {
            Box::pin(async { HostAddresses::default() })
        }
    }

    #[test]
    fn a_lingering_blocking_task_does_not_delay_the_result() {
        let mut job = SearchJob::spawn(Arc::new(Lingering), Lookup::Search(None), || {});
        let started = Instant::now();

        while job.poll().is_none() {
            assert!(started.elapsed() < RESULT_DEADLINE, "the result came late");
            thread::sleep(POLL_INTERVAL);
        }
    }
}
