use anyhow::Result;
use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Caché con TTL que, si la fuente falla, entrega el último valor conocido.
#[derive(Default)]
pub struct Cache {
    items: Mutex<HashMap<String, (Instant, Box<dyn Any + Send + Sync>)>>,
}

impl Cache {
    pub async fn get_or_refresh<T: Clone + Send + Sync + 'static>(
        &self,
        key: &str,
        ttl: Duration,
        fut: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        if let Some(v) = self.peek::<T>(key, true) {
            return Ok(v);
        }
        match fut.await {
            Ok(v) => {
                self.items.lock().unwrap().insert(key.into(), (Instant::now() + ttl, Box::new(v.clone())));
                Ok(v)
            }
            Err(e) => self.peek::<T>(key, false).ok_or(e),
        }
    }

    fn peek<T: Clone + 'static>(&self, key: &str, fresh_only: bool) -> Option<T> {
        let m = self.items.lock().unwrap();
        let (exp, v) = m.get(key)?;
        if fresh_only && *exp <= Instant::now() {
            return None;
        }
        v.downcast_ref::<T>().cloned()
    }

    pub fn clear(&self, key: &str) {
        self.items.lock().unwrap().remove(key);
    }
}
