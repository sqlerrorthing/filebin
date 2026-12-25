use derive_new::new;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::any::type_name;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use storage::Storage;
use tokio::sync::Notify;
use tracing::{error, trace};

type InflightMap = parking_lot::Mutex<HashMap<String, Arc<InflightLoad>>>;

#[derive(Debug, Default)]
struct InflightLoad {
    notify: Notify,
    /// Set when the key was cleared during the load, so the loaded value may be outdated
    stale: AtomicBool,
}

#[derive(Debug, Clone, new)]
pub struct Cache<S: Storage, R> {
    storage: S,
    repository: R,
    ttl: u32,

    #[new(default)]
    inflight: Arc<InflightMap>,
}

struct InflightGuard<'a> {
    key: &'a str,
    inflight: &'a InflightMap,
    load: Arc<InflightLoad>,
}

impl Drop for InflightGuard<'_> {
    fn drop(&mut self) {
        let mut map = self.inflight.lock();
        map.remove(self.key);
        self.load.notify.notify_waiters();
    }
}

impl<S: Storage, R> Cache<S, R> {
    pub async fn load_or_cache<T: Serialize + DeserializeOwned + Sync, E>(
        &self,
        key: impl AsRef<str>,
        load: impl AsyncFnOnce(&R) -> Result<T, E>,
    ) -> Result<T, E> {
        let key = key.as_ref();

        loop {
            if let Some(cached) = self.fetch_cache(key).await {
                return Ok(cached);
            }

            trace!("Reached cache miss for {}", type_name::<T>());

            let (is_leader, inflight) = {
                let mut in_flight = self.inflight.lock();
                if let Some(inflight) = in_flight.get(key) {
                    (false, inflight.clone())
                } else {
                    let inflight = Arc::new(InflightLoad::default());
                    in_flight.insert(key.to_owned(), inflight.clone());
                    (true, inflight)
                }
            };

            if !is_leader {
                let notified = inflight.notify.notified();

                // The leader may have finished before `notified` was created,
                // in that case nobody would wake us up
                let still_loading = self
                    .inflight
                    .lock()
                    .get(key)
                    .is_some_and(|current| Arc::ptr_eq(current, &inflight));

                if still_loading {
                    notified.await;
                }

                continue;
            }

            let _guard = InflightGuard {
                key,
                inflight: &self.inflight,
                load: inflight.clone(),
            };

            let result = load(&self.repository).await?;
            self.cache(key, &result).await;

            if inflight.stale.load(Ordering::SeqCst) {
                self.delete_keys(vec![key.to_owned()]).await;
            }

            drop(_guard);

            return Ok(result);
        }
    }

    async fn cache<T: Serialize + Sync>(&self, key: &str, value: &T) {
        _ = self
            .storage
            .set(key, value, Some(self.ttl))
            .await
            .inspect_err(|e| error!("failed to cache item in storage: {e}"));
    }

    async fn fetch_cache<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.storage
            .get::<_, T>(key)
            .await
            .inspect_err(|e| error!("Failed to fetch cached item from storage: {e}"))
            .ok()
            .flatten()
    }

    pub async fn clear_cache_keys<K, I>(&self, keys: I)
    where
        K: Into<String> + Send,
        I: IntoIterator<Item = K> + Send,
        I::IntoIter: Send,
    {
        let keys: Vec<String> = keys.into_iter().map(Into::into).collect();

        {
            let in_flight = self.inflight.lock();
            for load in keys.iter().filter_map(|key| in_flight.get(key)) {
                load.stale.store(true, Ordering::SeqCst);
            }
        }

        self.delete_keys(keys).await;
    }

    async fn delete_keys(&self, keys: Vec<String>) {
        _ = self
            .storage
            .bulk_delete(keys)
            .await
            .inspect_err(|e| error!("Failed to bulk delete keys: {e}"));
    }

    pub fn repository(&self) -> &R {
        &self.repository
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;
    use std::sync::atomic::AtomicU32;
    use std::time::Duration;
    use storage::SetTtl;
    use tokio::sync::Semaphore;
    use tokio::time::timeout;

    #[derive(Debug, Clone, Default)]
    struct MemoryStorage(Arc<parking_lot::Mutex<HashMap<String, Vec<u8>>>>);

    impl Storage for MemoryStorage {
        type Error = Infallible;

        async fn set<K, V>(
            &self,
            key: K,
            value: &V,
            _ttl: impl Into<SetTtl> + Send,
        ) -> Result<(), Self::Error>
        where
            K: Into<String> + Send,
            V: Serialize + Sync,
        {
            let value = postcard::to_allocvec(value).unwrap();
            self.0.lock().insert(key.into(), value);
            Ok(())
        }

        async fn set_if_absent<K, V>(
            &self,
            key: K,
            value: &V,
            _ttl: u32,
        ) -> Result<bool, Self::Error>
        where
            K: Into<String> + Send,
            V: Serialize + Sync,
        {
            let value = postcard::to_allocvec(value).unwrap();
            let mut map = self.0.lock();
            let key = key.into();
            Ok(!map.contains_key(&key) && map.insert(key, value).is_none())
        }

        async fn set_ex<K>(&self, key: K, _ttl: Option<u32>) -> Result<bool, Self::Error>
        where
            K: Into<String> + Send,
        {
            Ok(self.0.lock().contains_key(&key.into()))
        }

        async fn get<K, V>(&self, key: K) -> Result<Option<V>, Self::Error>
        where
            K: Into<String> + Send,
            V: DeserializeOwned,
        {
            let map = self.0.lock();
            Ok(map
                .get(&key.into())
                .map(|value| postcard::from_bytes(value).unwrap()))
        }

        async fn delete<K>(&self, key: K) -> Result<bool, Self::Error>
        where
            K: Into<String> + Send,
        {
            Ok(self.0.lock().remove(&key.into()).is_some())
        }

        async fn bulk_delete<I>(&self, keys: I) -> Result<(), Self::Error>
        where
            I: IntoIterator<Item: Into<String> + Send, IntoIter: Send> + Send,
        {
            let mut map = self.0.lock();
            for key in keys {
                map.remove(&key.into());
            }
            Ok(())
        }
    }

    #[tokio::test]
    async fn value_loaded_before_invalidation_is_not_cached() {
        let cache = Cache::new(MemoryStorage::default(), AtomicU32::new(1), 60);
        let loaded = Semaphore::new(0);
        let resume = Semaphore::new(0);

        let load = cache.load_or_cache("key", async |value| {
            let old = value.load(Ordering::SeqCst);
            loaded.add_permits(1);
            resume.acquire().await.unwrap().forget();
            Ok::<_, Infallible>(old)
        });

        let update = async {
            loaded.acquire().await.unwrap().forget();
            cache.repository().store(2, Ordering::SeqCst);
            cache.clear_cache_keys(["key"]).await;
            resume.add_permits(1);
        };

        tokio::join!(load, update).0.unwrap();

        let value = cache
            .load_or_cache("key", async |value| {
                Ok::<_, Infallible>(value.load(Ordering::SeqCst))
            })
            .await
            .unwrap();
        assert_eq!(value, 2);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_loads_do_not_hang() {
        let cache = Cache::new(MemoryStorage::default(), (), 60);

        for i in 0..2000 {
            let tasks: Vec<_> = (0..8)
                .map(|_| {
                    let cache = cache.clone();
                    tokio::spawn(async move {
                        cache
                            .load_or_cache(format!("key:{i}"), async |_| Ok::<_, Infallible>(i))
                            .await
                    })
                })
                .collect();

            for task in tasks {
                let value = timeout(Duration::from_secs(5), task)
                    .await
                    .expect("load should not hang")
                    .unwrap()
                    .unwrap();
                assert_eq!(value, i);
            }
        }
    }
}
