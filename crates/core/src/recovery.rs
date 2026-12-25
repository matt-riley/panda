//! Retry only a provider request. Tool dispatch lives outside this boundary.
use super::{Cancel, Emit, Event};
use anyhow::Result;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct TransientFailure {
    pub reason: String,
    pub retry_after: Option<Duration>,
}
impl std::fmt::Display for TransientFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}
impl std::error::Error for TransientFailure {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct RequestPolicy {
    pub max_retries: u32,
    pub timeout_ms: Option<u32>,
}
impl Default for RequestPolicy {
    fn default() -> Self {
        Self {
            max_retries: 3,
            timeout_ms: None,
        }
    }
}
impl RequestPolicy {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub(crate) fn enabled(self, enabled: bool) -> Self {
        Self {
            max_retries: if enabled { self.max_retries } else { 0 },
            ..self
        }
    }
}
const MAX_RETRY_DELAY: Duration = Duration::from_secs(60);

fn backoff_delay(attempt: u32) -> Duration {
    Duration::from_secs(2u64 << attempt.min(5)).min(MAX_RETRY_DELAY)
}

pub(crate) fn request<T>(
    policy: RequestPolicy,
    cancel: &Cancel,
    emit: &mut Emit,
    mut send: impl FnMut(&Cancel, &mut Emit) -> Result<T>,
) -> Result<T> {
    for attempt in 0.. {
        cancel.check()?;
        let mut streamed = false;
        let token = cancel.for_request(policy.timeout_ms);
        let result = send(&token, &mut |event| {
            streamed = true;
            emit(event);
        });
        let Err(error) = result else { return result };
        let Some(transient) = error.downcast_ref::<TransientFailure>() else {
            return Err(error);
        };
        if streamed
            || token
                .response_started
                .load(std::sync::atomic::Ordering::Acquire)
            || attempt >= policy.max_retries
        {
            return Err(error);
        }
        let backoff = backoff_delay(attempt);
        let delay = transient.retry_after.unwrap_or(backoff);
        if delay > MAX_RETRY_DELAY {
            return Err(error.context(format!("retry requested in {}s", delay.as_secs())));
        }
        emit(Event::Retry {
            attempt: attempt + 1,
            seconds: delay.as_secs_f64().ceil() as u64,
        });
        let deadline = Instant::now() + delay;
        loop {
            cancel.check()?;
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            std::thread::sleep(remaining.min(Duration::from_millis(40)));
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn retry_sequences(failures in 0..7usize, streamed in any::<bool>(), permanent in any::<bool>()) {
            let mut requests = 0;
            let mut retries = 0;
            let result = request(RequestPolicy::default(), &Cancel::default(), &mut |event| {
                if matches!(event,Event::Retry{..}) {retries+=1}
            }, |_, emit| {
                requests+=1;
                if requests > failures {return Ok(())}
                if streamed {emit(Event::Text("partial".into()))}
                if permanent {anyhow::bail!("permanent failure")}
                Err(TransientFailure{reason:"temporary".into(),retry_after:Some(Duration::ZERO)}.into())
            });
            let allowed = if streamed || permanent {0} else {3};
            prop_assert_eq!(retries, failures.min(allowed));
            prop_assert_eq!(requests,retries+1);
            prop_assert_eq!(result.is_ok(),failures<=allowed);
        }
    }
    #[test]
    fn cancelling_countdown_never_sends_again() {
        let cancel = Cancel::default();
        let mut calls = 0;
        let err = request::<()>(
            RequestPolicy::default(),
            &cancel,
            &mut |_| cancel.stop(),
            |_, _| {
                calls += 1;
                Err(TransientFailure {
                    reason: "unavailable".into(),
                    retry_after: None,
                }
                .into())
            },
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "cancelled");
        assert_eq!(calls, 1);
    }

    #[test]
    fn default_backoff_caps_at_max_retry_delay_for_high_attempts() {
        let expected = [2, 4, 8, 16, 32, 60, 60, 60];
        for (attempt, secs) in expected.into_iter().enumerate() {
            let delay = backoff_delay(attempt as u32);
            assert_eq!(delay, Duration::from_secs(secs));
            assert!(delay <= MAX_RETRY_DELAY);
        }

        // Verify attempt 5 (6th retry) emits a 60s retry instead of aborting at 64s.
        let cancel = Cancel::default();
        let mut calls = 0u32;
        let mut last_retry = None;
        let err = request::<()>(
            RequestPolicy {
                max_retries: 6,
                timeout_ms: None,
            },
            &cancel,
            &mut |event| {
                if let Event::Retry { attempt, seconds } = event {
                    last_retry = Some((attempt, seconds));
                    if attempt == 6 {
                        cancel.stop();
                    }
                }
            },
            |_, _| {
                let attempt = calls;
                calls += 1;
                Err(TransientFailure {
                    reason: "unavailable".into(),
                    retry_after: (attempt < 5).then_some(Duration::ZERO),
                }
                .into())
            },
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "cancelled");
        assert_eq!(calls, 6);
        assert_eq!(last_retry, Some((6, 60)));

        // Explicit retry_after above 60s still aborts.
        let err = request::<()>(
            RequestPolicy::default(),
            &Cancel::default(),
            &mut |_| {},
            |_, _| {
                Err(TransientFailure {
                    reason: "rate limited".into(),
                    retry_after: Some(Duration::from_secs(61)),
                }
                .into())
            },
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "retry requested in 61s");
    }
}
