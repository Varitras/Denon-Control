//! Cover pictures, loaded beside everything else.

use crate::session::Session;

/// Why a cover did not load. `detail` is English and for a report of the problem, not for the
/// screen; it names no address.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum CoverError {
    #[error("{detail}")]
    Failed { detail: String },
}

#[uniffi::export]
impl Session {
    /// The picture at `PlayingView::cover_url` as the file it is, mostly PNG or JPEG. Gives up
    /// after 5 seconds and above 2 MB. Nothing is kept, so the app remembers what it shows. Works
    /// without a connection to a receiver.
    pub async fn cover(&self, url: String) -> Result<Vec<u8>, CoverError> {
        let failed = |detail: String| CoverError::Failed { detail };
        self.on_runtime(beside_the_receiver(async move {
            denon_core::fetch_cover(&url).await
        }))
        .await
        .map_err(failed)?
        .map_err(|error| failed(error.to_string()))
    }
}

/// Runs `work` on a thread with a runtime of its own. Checking the certificate of a picture server
/// blocks its thread, for seconds the first time on Android, and that must not hold up the
/// connection to the receiver.
async fn beside_the_receiver<T: Send + 'static>(
    work: impl Future<Output = T> + Send + 'static,
) -> Result<T, String> {
    let done = tokio::task::spawn_blocking(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| error.to_string())?;
        Ok(runtime.block_on(work))
    });
    done.await.map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// On a runtime with one thread, which a blocking download on it would stop.
    #[test]
    fn a_blocking_download_does_not_hold_up_the_receiver() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let (release, blocked) = std::sync::mpsc::channel();
            let download = tokio::spawn(beside_the_receiver(async move {
                blocked.recv_timeout(Duration::from_secs(10)).is_ok()
            }));
            tokio::time::sleep(Duration::from_millis(20)).await;
            release.send(()).unwrap();
            assert_eq!(download.await.unwrap(), Ok(true));
        });
    }
}
