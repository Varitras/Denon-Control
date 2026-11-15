//! HEOS music sources, browsed, searched and played over the actor's session or a one-shot link.

use denon_protocol::BrowseRequest;

use super::Auxiliary;
use super::heos_playback::{SessionRequest, is_session_end};
use crate::error::Error;
use crate::heos_link::BrowseAnswer;

impl Auxiliary {
    /// A read needs no HEOS source: when the session ends under it because the main zone left
    /// the source, it goes over a link of its own. A play is never repeated that way.
    pub(crate) async fn browse_request(
        &self,
        request: BrowseRequest,
    ) -> Result<BrowseAnswer, Error> {
        let is_read = !matches!(request, BrowseRequest::Play { .. });
        let session_request = request.clone();
        let result = self
            .on_heos(
                |reply| SessionRequest::Browse {
                    request: session_request,
                    reply,
                },
                async |link| link.browse_request(&request).await,
            )
            .await;
        match result {
            Err(error) if is_read && is_session_end(&error) => {
                self.on_one_shot_link(async |link| link.browse_request(&request).await)
                    .await
            }
            other => other,
        }
    }
}
