//! The HEOS library, read and played over the actor's session or a one-shot link.

use denon_protocol::{LibraryPage, LibraryRequest, LibrarySection};

use super::Auxiliary;
use super::heos_playback::SessionRequest;
use crate::error::Error;

impl Auxiliary {
    pub(crate) async fn read_library(&self, section: LibrarySection) -> Result<LibraryPage, Error> {
        self.on_heos(
            |reply| SessionRequest::ReadLibrary { section, reply },
            async |link| link.library_page(section).await,
        )
        .await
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
