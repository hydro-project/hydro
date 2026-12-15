use core::pin::Pin;
use core::task::Poll;

use pin_project_lite::pin_project;

use crate::pull::{Pull, PullStep};
use crate::{Context, No, RunSync};

pin_project! {
    /// Future that runs a closure on each item from a pull.
    #[must_use = "futures do nothing unless polled"]
    #[derive(Clone, Debug)]
    pub struct ForEach<Prev, Func> {
        #[pin]
        prev: Prev,
        func: Func,
    }
}

impl<Prev, Func> ForEach<Prev, Func>
where
    Self: Future,
{
    pub(crate) const fn new(prev: Prev, func: Func) -> Self {
        Self { prev, func }
    }
}

impl<Prev, Func, Item> Future for ForEach<Prev, Func>
where
    Prev: Pull<Item = Item>,
    Func: FnMut(Item),
    for<'ctx> Prev::Ctx<'ctx>: Context<'ctx>,
{
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut core::task::Context<'_>) -> Poll<Self::Output> {
        let mut this = self.project();
        let ctx = <Prev::Ctx<'_> as Context<'_>>::from_task(cx);
        loop {
            return match this.prev.as_mut().pull(ctx) {
                PullStep::Ready(item, _meta) => {
                    let () = (this.func)(item);
                    continue;
                }
                PullStep::Pending(_) => Poll::Pending,
                PullStep::Ended(_) => Poll::Ready(()),
            };
        }
    }
}

/// Synchronous when the input pull is: see [`RunSync`].
impl<Prev, Func, Item> RunSync for ForEach<Prev, Func>
where
    Prev: for<'ctx> Pull<Item = Item, Ctx<'ctx> = (), CanPend = No>,
    Func: FnMut(Item),
{
    fn run_sync(self) -> Self::Output {
        let mut this = core::pin::pin!(self);
        let mut this = this.as_mut().project();
        loop {
            match this.prev.as_mut().pull(&mut ()) {
                PullStep::Ready(item, _meta) => {
                    let () = (this.func)(item);
                }
                PullStep::Ended(_) => return,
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

    /// `run_sync` visits every item, with no task context.
    #[test]
    fn for_each_run_sync() {
        let mut seen = Vec::new();
        pull::iter(1..=3).for_each(|x| seen.push(x)).run_sync();
        assert_eq!(vec![1, 2, 3], seen);
    }
}
