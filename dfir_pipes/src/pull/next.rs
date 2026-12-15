use core::pin::Pin;
use core::task::{Context, Poll};

use pin_project_lite::pin_project;

use crate::pull::{Pull, PullStep};
use crate::{No, RunSync};

pin_project! {
    /// A future which resolves with the next item from a [`Pull`].
    ///
    /// This is the `Pull` equivalent of the `StreamExt::next()` future.
    /// It polls the underlying pull and returns the result as a future.
    #[must_use = "futures do nothing unless polled"]
    #[derive(Clone, Debug, Default)]
    pub struct Next<Prev> {
        #[pin]
        prev: Prev,
    }
}

impl<Prev> Next<Prev>
where
    Self: Future,
{
    pub(crate) const fn new(prev: Prev) -> Self {
        Self { prev }
    }
}

impl<Prev> Future for Next<Prev>
where
    Prev: Pull,
{
    type Output = Option<(Prev::Item, Prev::Meta)>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.project();
        let ctx = <Prev::Ctx<'_> as crate::Context<'_>>::from_task(cx);
        this.prev.pull(ctx).into_poll()
    }
}

/// Synchronous when the input pull is: see [`RunSync`].
impl<Prev> RunSync for Next<Prev>
where
    Prev: for<'ctx> Pull<Ctx<'ctx> = (), CanPend = No>,
{
    fn run_sync(self) -> Self::Output {
        let mut this = core::pin::pin!(self);
        match this.as_mut().project().prev.pull(&mut ()) {
            PullStep::Ready(item, meta) => Some((item, meta)),
            PullStep::Ended(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::RunSync;
    use crate::pull::{self, Pull};

    /// `run_sync` yields the next item, then `None`, with no task context.
    #[test]
    fn next_run_sync() {
        let mut pull = pull::iter([7, 8]);
        assert_eq!(Some((7, ())), pull.by_ref().next().run_sync());
        assert_eq!(Some((8, ())), pull.by_ref().next().run_sync());
        assert_eq!(None, pull.next().run_sync());
    }
}
