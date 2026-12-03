use std::sync::Arc;

use bytes::Bytes;
use egui::Context;

#[cfg(feature = "vector")]
use crate::DemEncoding;
use crate::{
    SourceData, TileData, TileId,
    io::Fetch,
    jobs::{Job, Jobs},
};

/// Asynchronously fetch and cache tiles' data from different local and remote sources.
pub struct TilesIo {
    /// Fetched tiles. A tile that fails to fetch is never tried again.
    fetched: Jobs<TileId, (), Bytes>,

    /// Set if the tiles are elevation, packed that way.
    #[cfg(feature = "vector")]
    elevation: Option<DemEncoding>,
}

impl TilesIo {
    pub fn new(fetch: impl Fetch + Send + Sync + 'static, egui_ctx: Context) -> Self {
        // The queue holds no more fetches than run at once, so newer requests do not wait
        // behind a long line of old ones.
        let concurrency = fetch.max_concurrency();
        let fetch = Arc::new(fetch);

        Self {
            fetched: Jobs::new(
                concurrency,
                concurrency,
                move |tile_id, ()| {
                    let fetch = fetch.clone();
                    async move {
                        log::trace!("Fetching tile: {tile_id:?}");
                        // It would probably be more consistent to push it to the caller, but
                        // it's not that important right now.
                        fetch
                            .fetch(tile_id)
                            .await
                            .inspect_err(|err| log::warn!("Fetch error: {err}"))
                            .ok()
                    }
                },
                egui_ctx,
            ),
            #[cfg(feature = "vector")]
            elevation: None,
        }
    }

    /// Tiles are elevation, packed as `encoding` says.
    #[cfg(feature = "vector")]
    pub fn with_elevation(mut self, encoding: DemEncoding) -> Self {
        self.elevation = Some(encoding);
        self
    }

    /// The tile's data, made sure to be fetched unless it is ready or missing.
    pub fn data(&mut self, tile_id: TileId) -> TileData {
        self.fetched.receive();

        #[cfg(feature = "vector")]
        let elevation = self.elevation;

        match self.fetched.get(&tile_id) {
            Some(Job::Pending) => TileData::Loading,
            Some(Job::Failed) => TileData::Missing,
            Some(Job::Done(data)) => {
                let data = data.clone();
                #[cfg(feature = "vector")]
                let data = match elevation {
                    Some(encoding) => SourceData::Elevation { data, encoding },
                    None => SourceData::Encoded(data),
                };
                #[cfg(not(feature = "vector"))]
                let data = SourceData::Encoded(data);
                TileData::Ready(Arc::new(data))
            }
            None => {
                // If the queue is full, this tile is requested again on a later call.
                self.fetched.request(tile_id, ());
                TileData::Loading
            }
        }
    }

    pub fn stats(&self) -> Stats {
        Stats {
            in_progress: self.fetched.in_progress(),
        }
    }
}

#[derive(Clone, Default)]
pub struct Stats {
    /// Number of tiles being loaded right now, that is fetched or styled.
    pub in_progress: usize,
}
