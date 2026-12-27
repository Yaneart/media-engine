use super::*;
use query::Plan;
use std::{future::poll_fn, sync::Mutex, task::Poll};

#[derive(Default)]
pub(super) struct Slot {
    pub result: Value,
    pub done: bool,
    pub failure: Option<Failure>,
}

impl Plan {
    pub(super) fn snapshot(&self, slots: &[Slot], start: i64, now: i64) -> Value {
        let mut pending = vec![];
        let mut successful = vec![];
        let mut failed = vec![];
        for (&name, slot) in self.providers.iter().zip(slots) {
            if !slot.done {
                pending.push(name)
            }
            if !slot.result.is_null() || slot.done && slot.failure.is_none() {
                successful.push(name)
            }
            if let Some(e) = &slot.failure {
                failed.push(e)
            }
        }
        let mut out = merge::merge(
            &self.query,
            slots.iter().map(|s| &s.result).filter(|v| !v.is_null()),
        );
        out["checkedAt"] = json!(expires(now));
        out["meta"] = json!({"providers":{"requested":self.providers,"successful":successful,"failed":failed},"cached":false,"tookMs":now.saturating_sub(start).max(0)});
        merge::state(
            &mut out,
            self.degraded,
            !failed.is_empty(),
            pending.is_empty(),
        );
        let mut frame = json!({"state":if pending.is_empty(){"complete"}else{"pending"},"pendingProviders":pending});
        frame["availability"] = out;
        frame
    }
}

/// Clock returns Unix milliseconds. The transport must enforce host egress
/// rules, response bounds and return sanitized failures (no request URLs).
pub struct Playback<'a, F, C> {
    pub config: &'a StreamingConfig,
    pub fetch: F,
    pub clock: C,
    pub user_agent: &'a str,
    /// Override the entire AniLiberty search order, including the first title.
    pub anime_titles: Option<&'a [String]>,
}

impl<F, C, R> Playback<'_, F, C>
where
    F: Fn(StreamRequest) -> R + Sync,
    R: Future<Output = Result<Value, Error>>,
    C: Fn() -> i64 + Sync,
{
    pub async fn availability<M, T>(
        &self,
        query: StreamQuery,
        metadata: &mut MetadataClient<M>,
    ) -> Result<Value, Error>
    where
        M: FnMut(IdentityRequest) -> T,
        T: Future<Output = Result<Vec<u8>, Error>>,
    {
        self.run(query, metadata, None).await
    }
    /// Emits zero or more pending frames followed by one complete frame on success.
    pub async fn progressively<M, T>(
        &self,
        query: StreamQuery,
        metadata: &mut MetadataClient<M>,
        mut emit: impl FnMut(Value) + Send,
    ) -> Result<(), Error>
    where
        M: FnMut(IdentityRequest) -> T,
        T: Future<Output = Result<Vec<u8>, Error>>,
    {
        self.run(query, metadata, Some(&mut emit)).await.map(drop)
    }

    async fn run<M, T>(
        &self,
        query: StreamQuery,
        metadata: &mut MetadataClient<M>,
        emit: Option<&mut (dyn FnMut(Value) + Send)>,
    ) -> Result<Value, Error>
    where
        M: FnMut(IdentityRequest) -> T,
        T: Future<Output = Result<Vec<u8>, Error>>,
    {
        let start = (self.clock)();
        let config = self.config;
        if config.key("filmix-streaming").is_some()
            && !config.allow_filmix_http
            && !config
                .filmix_base
                .as_deref()
                .and_then(|s| Url::parse(s).ok())
                .is_some_and(|url| url.scheme() == "https")
        {
            return Err(Error::InvalidQuery);
        }
        let plan = query.prepare(config, metadata).await?;
        let video = metadata.engine.as_ref().map(Engine::video);
        let limits = metadata.engine.as_ref().map(Engine::limits);
        let slots: Vec<Slot> = plan.providers.iter().map(|_| Slot::default()).collect();
        let state = Mutex::new((slots, emit));
        // All futures are scoped to this call. Dropping it drops pending HTTP work.
        let mut tasks: Vec<_> = plan
            .providers
            .iter()
            .enumerate()
            .map(|(i, &provider)| {
                let limits = limits.as_ref();
                let state = &state;
                let plan = &plan;
                let partial = move |value| {
                    let mut guard = state.lock().unwrap();
                    let (slots, emit) = &mut *guard;
                    if let Some(emit) = emit {
                        slots[i].result = value;
                        emit(plan.snapshot(slots, start, (self.clock)()));
                    }
                };
                let query = &plan.query;
                Box::pin(async move {
                    let ctx = Context {
                        provider,
                        query,
                        key: config.key(provider).unwrap(),
                        user_agent: self.user_agent.trim(),
                        filmix_base: config.filmix_base.as_deref(),
                        filmix_device: &config.filmix_device,
                        titles: self.anime_titles,
                        video,
                        now_ms: (self.clock)(),
                        partial: &partial,
                    };
                    let lookup = ctx.lookup(&self.fetch);
                    let result = match limits {
                        Some(l) => l.call(provider, runtime::deadline(provider), lookup).await,
                        None => lookup.await,
                    };
                    (i, result)
                })
            })
            .collect();
        while !tasks.is_empty() {
            let (pos, (i, outcome)) = poll_fn(|cx| {
                for (pos, task) in tasks.iter_mut().enumerate() {
                    if let Poll::Ready(v) = task.as_mut().poll(cx) {
                        return Poll::Ready((pos, v));
                    }
                }
                Poll::Pending
            })
            .await;
            drop(tasks.remove(pos));
            let mut guard = state.lock().unwrap();
            let (slots, emit) = &mut *guard;
            slots[i].done = true;
            match outcome {
                Ok(v) if !v.is_null() => slots[i].result = v,
                Ok(_) => {}
                Err(Error::Providers(mut failures)) if failures.len() == 1 => {
                    slots[i].failure = failures.pop()
                }
                Err(e) => return Err(e),
            }
            if !tasks.is_empty()
                && let Some(emit) = emit
                && slots.iter().any(|s| !s.result.is_null())
            {
                emit(plan.snapshot(slots, start, (self.clock)()));
            }
        }
        drop(tasks);
        let (slots, emit) = state.into_inner().unwrap();
        if !slots.is_empty() && slots.iter().all(|s| s.failure.is_some()) {
            return Err(Error::Providers(
                slots.into_iter().filter_map(|s| s.failure).collect(),
            ));
        }
        let mut frame = plan.snapshot(&slots, start, (self.clock)());
        if let Some(emit) = emit {
            emit(frame);
            Ok(Value::Null)
        } else {
            Ok(frame["availability"].take())
        }
    }
}
