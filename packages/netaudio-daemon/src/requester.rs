//! Who sent the API request that a task is serving. The journal records it
//! with every operation that request starts. Work handed to another task
//! takes the requester along with `handle` and `within`.

use std::sync::Arc;

tokio::task_local! {
    static REQUESTER: Arc<str>;
}

/// The Unix user of a socket client, or "tcp" for a request on the TCP port.
pub fn current() -> Option<String> {
    handle().map(|requester| requester.to_string())
}

pub fn handle() -> Option<Arc<str>> {
    REQUESTER.try_with(Arc::clone).ok()
}

pub async fn scope<F: Future>(requester: Arc<str>, future: F) -> F::Output {
    REQUESTER.scope(requester, future).await
}

pub async fn within<F: Future>(requester: Option<Arc<str>>, future: F) -> F::Output {
    match requester {
        Some(requester) => REQUESTER.scope(requester, future).await,
        None => future.await,
    }
}
