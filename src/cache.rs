use anyhow::Result;
use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Tras un fallo con valor previo, no se vuelve a consultar la fuente durante este tiempo.
const BACKOFF: Duration = Duration::from_secs(15);

struct Entry {
    fetched: Instant,
    expires: Instant,
    stale: bool,
    value: Box<dyn Any + Send + Sync>,
}

/// Caché con TTL. Si la fuente falla entrega el último valor bueno (marcado como viejo) hasta `max_stale`.
#[derive(Default)]
pub struct Cache {
    items: Mutex<HashMap<String, Entry>>,
}

impl Cache {
    /// Devuelve `(valor, viejo)`. `viejo` es true si la fuente falló y se entrega el último valor bueno.
    pub async fn fetch<T: Clone + Send + Sync + 'static>(
        &self,
        key: &str,
        ttl: Duration,
        max_stale: Duration,
        fut: impl Future<Output = Result<T>>,
    ) -> Result<(T, bool)> {
        if let Some(hit) = self.peek::<T>(key, |e| e.expires > Instant::now()) {
            return Ok(hit);
        }
        let now = Instant::now();
        match fut.await {
            Ok(v) => {
                let e = Entry { fetched: now, expires: now + ttl, stale: false, value: Box::new(v.clone()) };
                self.items.lock().unwrap().insert(key.into(), e);
                Ok((v, false))
            }
            Err(err) => {
                let mut m = self.items.lock().unwrap();
                match m.get_mut(key) {
                    Some(e) if e.fetched.elapsed() <= max_stale => {
                        e.expires = Instant::now() + BACKOFF;
                        e.stale = true;
                        e.value.downcast_ref::<T>().cloned().map(|v| (v, true)).ok_or(err)
                    }
                    _ => {
                        m.remove(key);
                        Err(err)
                    }
                }
            }
        }
    }

    /// Como `fetch`, sin límite de antigüedad y sin indicar si el valor es viejo.
    pub async fn get_or_refresh<T: Clone + Send + Sync + 'static>(
        &self,
        key: &str,
        ttl: Duration,
        fut: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        self.fetch(key, ttl, Duration::MAX, fut).await.map(|(v, _)| v)
    }

    fn peek<T: Clone + 'static>(&self, key: &str, ok: impl Fn(&Entry) -> bool) -> Option<(T, bool)> {
        let m = self.items.lock().unwrap();
        let e = m.get(key).filter(|e| ok(e))?;
        e.value.downcast_ref::<T>().cloned().map(|v| (v, e.stale))
    }

    /// Fuerza una nueva consulta en la próxima petición, conservando el último valor bueno.
    pub fn expire(&self, key: &str) {
        if let Some(e) = self.items.lock().unwrap().get_mut(key) {
            e.expires = Instant::now();
        }
    }

    pub fn clear(&self, key: &str) {
        self.items.lock().unwrap().remove(key);
    }
}
