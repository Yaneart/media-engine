use crate::*;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::Semaphore,
    time::{Instant, timeout_at},
};

fn failure(provider: &str, code: FailureCode, message: &str) -> Error {
    Error::Providers(vec![Failure {
        provider: provider.into(),
        code,
        retryable: true,
        message: message.into(),
    }])
}

pub(super) fn timeout(name: &str) -> Error {
    failure(
        name,
        FailureCode::ProviderTimeout,
        "Provider deadline exceeded",
    )
}
pub(crate) fn deadline(name: &str) -> Instant {
    let ms = match name {
        "tmdb-official" | "shikimori-graphql" => 3500,
        "tmdb" => 3000,
        "cinemeta" => 15000,
        "videohub-streaming" => 20000,
        "veoveo-embed" => 10000,
        s if s.ends_with("-streaming") => 10000,
        _ => 5000,
    };
    Instant::now() + Duration::from_millis(ms)
}

#[derive(Default)]
struct Circuit {
    failures: u32,
    reopen: Option<Instant>,
    probing: bool,
}
struct Probe<'a>(&'a Mutex<Circuit>);
impl Drop for Probe<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap().probing = false;
    }
}

pub(super) struct Gate {
    capacity: Semaphore,
    active: Semaphore,
    circuit: Mutex<Circuit>,
}
impl Default for Gate {
    fn default() -> Self {
        Self {
            capacity: Semaphore::new(102),
            active: Semaphore::new(2),
            circuit: Mutex::default(),
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Limits(Arc<Mutex<BTreeMap<&'static str, Arc<Gate>>>>);

impl Limits {
    pub(crate) async fn optional<T>(
        &self,
        name: &'static str,
        enabled: bool,
        work: impl Future<Output = Result<T, Error>>,
    ) -> Result<Option<Result<T, Error>>, Error> {
        if !enabled {
            return Ok(None);
        }
        super::outcome(self.call(name, deadline(name), work).await).map(Some)
    }

    pub(crate) async fn call<T>(
        &self,
        name: &'static str,
        until: Instant,
        work: impl Future<Output = Result<T, Error>>,
    ) -> Result<T, Error> {
        let gate = self.0.lock().unwrap().entry(name).or_default().clone();
        let unavailable = |msg| failure(name, FailureCode::ProviderUnavailable, msg);
        let expired = || timeout(name);
        if Instant::now() >= until {
            return Err(expired());
        }
        let _ticket = gate
            .capacity
            .try_acquire()
            .map_err(|_| unavailable("Provider queue full"))?;
        let _slot = timeout_at(until, gate.active.acquire())
            .await
            .map_err(|_| expired())?
            .unwrap();
        if Instant::now() >= until {
            return Err(expired());
        }
        // Only a recovery probe owns this flag. Dropping the caller releases it.
        let _probe = {
            let mut state = gate.circuit.lock().unwrap();
            if let Some(reopen) = state.reopen {
                if state.probing || Instant::now() < reopen {
                    return Err(unavailable("Provider circuit open"));
                }
                state.probing = true;
                Some(Probe(&gate.circuit))
            } else {
                None
            }
        };
        let result = timeout_at(until, work)
            .await
            .unwrap_or_else(|_| Err(expired()));
        let mut state = gate.circuit.lock().unwrap();
        match &result {
            Err(Error::Cancelled) => {}
            Err(Error::Providers(errors)) if errors.iter().any(|e| e.retryable) => {
                state.failures += 1;
                if state.failures >= 3 {
                    state.reopen = Some(Instant::now() + Duration::from_secs(10))
                }
            }
            _ => *state = Circuit::default(),
        }
        result
    }
}

#[derive(Clone, Default)]
pub(crate) struct Budget {
    pub limits: Option<Limits>,
    deadlines: BTreeMap<&'static str, Instant>,
}
impl Budget {
    pub fn new(engine: Option<&Engine>) -> Self {
        Self {
            limits: engine.map(Engine::limits),
            ..Default::default()
        }
    }
    pub fn until(&mut self, name: &'static str, cap: Option<Instant>) -> Instant {
        let d = *self.deadlines.entry(name).or_insert_with(|| deadline(name));
        cap.map_or(d, |c| c.min(d))
    }
    pub async fn run<T>(
        &mut self,
        name: &'static str,
        cap: Option<Instant>,
        work: impl Future<Output = Result<T, Error>>,
    ) -> Result<T, Error> {
        let until = self.until(name, cap);
        match &self.limits {
            Some(limits) => limits.call(name, until, work).await,
            None => work.await,
        }
    }
}
