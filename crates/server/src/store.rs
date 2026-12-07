//! `BlobStore` over `object_store` (any S3-compatible service or local filesystem).

use std::sync::Arc;

use bytes::Bytes;
use note_publish_core::{Blob, BlobStore, Error, Result};
use object_store::path::Path;
use object_store::{GetOptions, GetRange, ObjectStore, ObjectStoreExt};

pub struct Store(pub Arc<dyn ObjectStore>);

#[async_trait::async_trait]
impl BlobStore for Store {
    async fn put(&self, key: &str, bytes: Bytes) -> Result<()> {
        self.0
            .put(&Path::from(key), bytes.into())
            .await
            .map_err(Error::internal)?;
        Ok(())
    }

    async fn get(&self, key: &str, range: Option<(u64, Option<u64>)>) -> Result<Option<Blob>> {
        let range = range.map(|(start, len)| match len {
            Some(len) => GetRange::Bounded(start..start + len),
            None => GetRange::Offset(start),
        });
        let options = GetOptions {
            range,
            ..GetOptions::default()
        };
        match self.0.get_opts(&Path::from(key), options).await {
            Ok(res) => {
                let (size, offset) = (res.meta.size, res.range.start);
                let bytes = res.bytes().await.map_err(Error::internal)?;
                Ok(Some(Blob {
                    bytes,
                    size,
                    offset,
                }))
            }
            Err(object_store::Error::NotFound { .. }) => Ok(None),
            Err(e) => Err(Error::internal(e)),
        }
    }

    async fn delete(&self, key: &str) -> Result<()> {
        match self.0.delete(&Path::from(key)).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(e) => Err(Error::internal(e)),
        }
    }
}
