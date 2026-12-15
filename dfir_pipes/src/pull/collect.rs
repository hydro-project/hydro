use core::pin::Pin;
use core::task::Poll;

use pin_project_lite::pin_project;

use crate::pull::{Pull, PullStep};
use crate::{Context, No, RunSync};

pin_project! {
    /// Future that collects all items from a pull into a collection.
    #[must_use = "futures do nothing unless polled"]
    #[derive(Clone, Debug, Default)]
    pub struct Collect<Prev, C> {
        #[pin]
        prev: Prev,
        collect: C,
    }
}

impl<Prev, C> Collect<Prev, C>
where
    Self: Future,
    C: Default,
{
    pub(crate) fn new(prev: Prev) -> Self {
        Self {
            prev,
            collect: C::default(),
        }
    }
}

impl<Prev, C> Future for Collect<Prev, C>
where
    Prev: Pull,
    for<'ctx> Prev::Ctx<'ctx>: Context<'ctx>,
    C: Default + Extend<Prev::Item>,
{
    type Output = C;

    fn poll(self: Pin<&mut Self>, cx: &mut core::task::Context<'_>) -> Poll<Self::Output> {
        let mut this = self.project();
        let ctx = <Prev::Ctx<'_> as Context<'_>>::from_task(cx);

        #[cfg(nightly)]
        this.collect.extend_reserve(this.prev.size_hint().0);

        loop {
            return match this.prev.as_mut().pull(ctx) {
                PullStep::Ready(item, _meta) => {
                    #[cfg(nightly)]
                    this.collect.extend_one(item);
                    #[cfg(not(nightly))]
                    this.collect.extend(core::iter::once(item));

                    continue;
                }
                PullStep::Pending(_) => Poll::Pending,
                PullStep::Ended(_) => Poll::Ready(core::mem::take(this.collect)),
            };
        }
    }
}

/// Synchronous when the input pull is: see [`RunSync`].
impl<Prev, C> RunSync for Collect<Prev, C>
where
    Prev: for<'ctx> Pull<Ctx<'ctx> = (), CanPend = No>,
    C: Default + Extend<Prev::Item>,
{
    fn run_sync(self) -> Self::Output {
        let mut this = core::pin::pin!(self);
        let mut this = this.as_mut().project();

        #[cfg(nightly)]
        this.collect.extend_reserve(this.prev.size_hint().0);

        loop {
            match this.prev.as_mut().pull(&mut ()) {
                PullStep::Ready(item, _meta) => {
                    #[cfg(nightly)]
                    this.collect.extend_one(item);
                    #[cfg(not(nightly))]
                    this.collect.extend(core::iter::once(item));
                }
                PullStep::Ended(_) => return core::mem::take(this.collect),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::vec;
    use alloc::vec::Vec;

    use crate::RunSync;
    use crate::pull::{self, Pull};

    /// `run_sync` collects every item, with no task context.
    #[test]
    fn collect_run_sync() {
        let out: Vec<i32> = pull::iter(1..=3).collect().run_sync();
        assert_eq!(vec![1, 2, 3], out);
    }
}
