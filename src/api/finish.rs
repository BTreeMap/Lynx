//! Saves that a leaving client cannot cut short.

use std::future::Future;
use std::pin::Pin;
use std::task::{ready, Context, Poll};

use tokio::runtime::Handle;

/// Runs `work` to its end. Axum drops a handler when its client leaves, maybe
/// after the database saved a change and before the cache heard of it. What is
/// left then goes on as a task. Until then this is an ordinary await, which is
/// faster than a task from the start.
pub fn finish<T: Send + 'static>(work: impl Future<Output = T> + Send + 'static) -> Finish<T> {
    Finish(Some(Box::pin(work)))
}

pub struct Finish<T: Send + 'static>(Option<Pin<Box<dyn Future<Output = T> + Send>>>);

impl<T: Send + 'static> Future for Finish<T> {
    type Output = T;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let work = self.0.as_mut().expect("polled after it was done");
        let done = ready!(work.as_mut().poll(cx));
        self.0 = None;
        Poll::Ready(done)
    }
}

impl<T: Send + 'static> Drop for Finish<T> {
    fn drop(&mut self) {
        if let (Some(work), Ok(runtime)) = (self.0.take(), Handle::try_current()) {
            runtime.spawn(work);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::sync::oneshot;

    #[tokio::test]
    async fn work_goes_on_after_its_caller_left() {
        let (saved, wait) = oneshot::channel();
        let (tell, told) = oneshot::channel();
        let save = finish(async move {
            wait.await.unwrap();
            tell.send("cache cleared").unwrap();
        });
        let left = tokio::time::timeout(Duration::from_millis(1), save).await;
        assert!(left.is_err());

        saved.send(()).unwrap();
        assert_eq!(told.await, Ok("cache cleared"));
    }

    #[tokio::test]
    async fn work_that_is_awaited_answers() {
        assert_eq!(finish(async { 7 }).await, 7);
    }
}
