//! The one HTTP agent: the system's TLS, and never more than a few requests
//! on the wire.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::auth::{Endpoints, REQUEST_TIMEOUT};

/// Requests in flight at once, over every page that is loading. Home asks for
/// five lists together and two of them page four at a time; Spotify
/// rate-limits bursts, and each request here is a connection of its own
/// (ureq speaks HTTP/1.1). Six is what browsers allow a host.
pub(crate) const REQUESTS_AT_ONCE: usize = 6;

/// An answer may be this large. A page of saved albums carries every album's
/// songs and runs to a few megabytes.
const LARGEST_ANSWER: u64 = 32 * 1024 * 1024;

pub(crate) struct Http {
    pub agent: ureq::Agent,
    gate: Gate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Method {
    Get,
    Put,
    Post,
    Delete,
}

#[derive(Clone, Copy)]
pub(crate) enum Body<'a> {
    Empty,
    Json(&'a [u8]),
    Jpeg(&'a [u8]),
}

pub(crate) struct Reply {
    pub status: u16,
    /// `Retry-After`, in seconds.
    pub retry_after: Option<f64>,
    pub body: Vec<u8>,
}

impl Http {
    pub fn new(endpoints: &Endpoints) -> Http {
        // The system's TLS and the system's certificates: nothing compiled in,
        // and a certificate the machine's owner trusts or distrusts is honoured.
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        let mut config = ureq::Agent::config_builder()
            .tls_config(tls)
            .https_only(!endpoints.local)
            // A redirect would carry the token to wherever it points.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .timeout_global(Some(REQUEST_TIMEOUT))
            .max_idle_connections_per_host(REQUESTS_AT_ONCE);
        if endpoints.local {
            // A proxy from the environment must not come between a test and its server.
            config = config.proxy(None);
        }
        Http { agent: config.build().into(), gate: Gate::new(REQUESTS_AT_ONCE) }
    }

    /// One authorised request, answer read to the end. Waits its turn first.
    pub fn call(&self, method: Method, url: &str, bearer: &str, body: Body<'_>) -> Result<Reply, ureq::Error> {
        let _turn = self.gate.enter();
        let authorization = format!("Bearer {bearer}");
        let send = |request: ureq::RequestBuilder<ureq::typestate::WithBody>| {
            let request = request.header("Authorization", &authorization);
            match body {
                Body::Empty => request.send_empty(),
                Body::Json(bytes) => request.content_type("application/json").send(bytes),
                Body::Jpeg(bytes) => request.content_type("image/jpeg").send(bytes),
            }
        };
        let mut response = match (method, body) {
            (Method::Get, _) => self.agent.get(url).header("Authorization", &authorization).call(),
            (Method::Delete, Body::Empty) => self.agent.delete(url).header("Authorization", &authorization).call(),
            // Spotify takes the songs to take out of a playlist as a JSON body on a DELETE.
            (Method::Delete, _) => send(self.agent.delete(url).force_send_body()),
            (Method::Post, _) => send(self.agent.post(url)),
            (Method::Put, _) => send(self.agent.put(url)),
        }?;
        let retry_after = retry_after(response.headers());
        let body = response.body_mut().with_config().limit(LARGEST_ANSWER).read_to_vec()?;
        Ok(Reply { status: response.status().as_u16(), retry_after, body })
    }
}

/// The wait Spotify asks for, in seconds.
pub(crate) fn retry_after(headers: &ureq::http::HeaderMap) -> Option<f64> {
    let seconds: f64 = headers.get("Retry-After")?.to_str().ok()?.trim().parse().ok()?;
    (seconds.is_finite() && seconds >= 0.0).then_some(seconds)
}

/// Why a request didn't get an answer, in words that hold no address: a search
/// is part of the address, and what somebody searched for is theirs.
pub(crate) fn describe(error: &ureq::Error) -> String {
    match error {
        ureq::Error::Timeout(_) => "timed out".into(),
        ureq::Error::HostNotFound => "host not found".into(),
        ureq::Error::ConnectionFailed => "connection failed".into(),
        ureq::Error::Io(error) => error.kind().to_string(),
        ureq::Error::BodyExceedsLimit(_) => "the answer was too large".into(),
        ureq::Error::BadUri(_) => "bad address".into(),
        ureq::Error::Tls(_) => "secure connection failed".into(),
        _ => "request failed".into(),
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Nothing here leaves its state half-written across a panic, so a poisoned
    // lock is still good to use.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Lets a fixed number through at a time.
struct Gate {
    free: Mutex<usize>,
    freed: Condvar,
}

struct Turn<'a>(&'a Gate);

impl Gate {
    fn new(size: usize) -> Gate {
        Gate { free: Mutex::new(size), freed: Condvar::new() }
    }

    fn enter(&self) -> Turn<'_> {
        let mut free = lock(&self.free);
        while *free == 0 {
            free = self.freed.wait(free).unwrap_or_else(PoisonError::into_inner);
        }
        *free -= 1;
        Turn(self)
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        *lock(&self.0.free) += 1;
        self.0.freed.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[test]
    fn the_gate_never_lets_more_through_than_its_size() {
        let gate = Arc::new(Gate::new(3));
        let (inside, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let threads: Vec<_> = (0..12)
            .map(|_| {
                let (gate, inside, most) = (gate.clone(), inside.clone(), most.clone());
                std::thread::spawn(move || {
                    let _turn = gate.enter();
                    most.fetch_max(inside.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(15));
                    inside.fetch_sub(1, Ordering::SeqCst);
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        assert_eq!(most.load(Ordering::SeqCst), 3);
        assert_eq!(*lock(&gate.free), 3);
    }
}
