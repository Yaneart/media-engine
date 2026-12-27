use crate::Error;
use futures_util::future::{BoxFuture, FutureExt, WeakShared};
use std::{
    any::Any,
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::time::Instant;

type Data = Arc<dyn Any + Send + Sync>;
type Task = BoxFuture<'static, Result<Data, Error>>;

struct Entry {
    key: String,
    data: Data,
    fresh: Instant,
    expires: Instant,
}

#[derive(Default)]
struct State {
    entries: VecDeque<Entry>,
    pending: HashMap<String, WeakShared<Task>>,
}
#[derive(Default, Clone)]
pub(crate) struct Cache<const N: usize = 500>(Arc<Mutex<State>>);

impl<const N: usize> Cache<N> {
    pub fn read<T: Clone + 'static>(&self, key: &str) -> Option<(T, bool)> {
        let (data, stale) = {
            let mut state = self.0.lock().unwrap();
            let entries = &mut state.entries;
            let i = entries.iter().position(|e| e.key == key)?;
            let entry = entries.remove(i)?;
            let now = Instant::now();
            if now >= entry.expires {
                return None;
            }
            let hit = (entry.data.clone(), now >= entry.fresh);
            entries.push_back(entry);
            hit
        };
        Some((data.downcast_ref::<T>()?.clone(), stale))
    }
    pub fn write<T: Send + Sync + 'static>(
        &self,
        key: String,
        value: T,
        ttl: Duration,
        stale: Duration,
    ) {
        let fresh = Instant::now() + ttl;
        let mut state = self.0.lock().unwrap();
        state
            .entries
            .retain(|e| e.key != key && e.expires > Instant::now());
        if ttl.is_zero() {
            return;
        }
        if state.entries.len() == N {
            state.entries.pop_front();
        }
        state.entries.push_back(Entry {
            key,
            data: Arc::new(value),
            fresh,
            expires: fresh + stale,
        })
    }
    // Only waiters own the future. The last drop cancels the underlying work.
    pub fn load<
        T: Clone + Send + Sync + 'static,
        F: Future<Output = Result<T, Error>> + Send + 'static,
    >(
        &self,
        key: String,
        work: F,
    ) -> (bool, impl Future<Output = Result<T, Error>> + use<T, F, N>) {
        let mut state = self.0.lock().unwrap();
        state.pending.retain(|_, task| task.upgrade().is_some());
        let (leader, task) =
            if let Some(task) = state.pending.get(&key).and_then(WeakShared::upgrade) {
                (false, task)
            } else {
                let task = async move { work.await.map(|value| Arc::new(value) as Data) }
                    .boxed()
                    .shared();
                state.pending.insert(key, task.downgrade().unwrap());
                (true, task)
            };
        (leader, async move {
            Ok(task
                .await?
                .downcast_ref::<T>()
                .expect("operation-specific key")
                .clone())
        })
    }
}
