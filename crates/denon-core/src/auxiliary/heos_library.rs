//! The HEOS library, read and played over the actor's session or a one-shot link.

use denon_protocol::{LibraryPage, LibraryRequest, LibrarySection};

use super::Auxiliary;
use super::heos_playback::{SessionRequest, is_session_end};
use crate::error::Error;

impl Auxiliary {
    /// Reading needs no HEOS source: when the session ends under the read because the main
    /// zone left it, the read goes over a link of its own.
    pub(crate) async fn read_library(&self, section: LibrarySection) -> Result<LibraryPage, Error> {
        let result = self
            .on_heos(
                |reply| SessionRequest::ReadLibrary { section, reply },
                async |link| link.library_page(section).await,
            )
            .await;
        match result {
            Err(error) if is_session_end(&error) => {
                self.on_one_shot_link(async |link| link.library_page(section).await)
                    .await
            }
            other => other,
        }
    }

    pub(crate) async fn send_library(&self, request: LibraryRequest) -> Result<(), Error> {
        let session_request = request.clone();
        self.on_heos(
            |reply| SessionRequest::SendLibrary {
                request: session_request,
                reply,
            },
            async |link| link.send_library(&request).await,
        )
        .await
    }
}
