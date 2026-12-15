use core::pin::Pin;
use core::task::Poll;

use pin_project_lite::pin_project;

use crate::pull::{Pull, PullStep};
use crate::push::{Push, PushStep};
use crate::{Context, No, RunSync};

pin_project! {
    /// [`Future`] for pulling from a [`Pull`] and pushing to a [`Push`].
    #[must_use = "futures do nothing unless polled"]
    #[derive(Clone, Debug)]
    pub struct SendPush<Pul, Psh> {
        #[pin]
        pull: Pul,
        #[pin]
        push: Psh,
        pull_ended: bool,
        size_hinted: bool,
    }
}

impl<Pul, Psh> SendPush<Pul, Psh>
where
    Self: Future,
{
    /// Create a new [`SendPush`] from the given `pull` and `push` sides.
    pub(crate) const fn new(pull: Pul, push: Psh) -> Self {
        Self {
            pull,
            push,
            pull_ended: false,
            size_hinted: false,
        }
    }
}

impl<Pul, Psh, Item, Meta> Future for SendPush<Pul, Psh>
where
    Pul: Pull<Item = Item, Meta = Meta>,
    Meta: Copy,
    Psh: Push<Item, Meta>,
    for<'ctx> Pul::Ctx<'ctx>: Context<'ctx>,
    for<'ctx> Psh::Ctx<'ctx>: Context<'ctx>,
{
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut core::task::Context<'_>) -> Poll<Self::Output> {
        let mut this = self.project();
        if !*this.pull_ended {
            // Forward size hint from pull to push once, so the push side
            // can pre-allocate capacity (e.g., Vec::reserve).
            if !core::mem::replace(this.size_hinted, true) {
                let hint = Pull::size_hint(&*this.pull);
                this.push.as_mut().size_hint(hint);
            }
            loop {
                // Ensure push is ready before pulling.
                match this
                    .push
                    .as_mut()
                    .poll_ready(<Psh::Ctx<'_> as Context<'_>>::from_task(cx))
                {
                    PushStep::Done => {}
                    PushStep::Pending(_) => return Poll::Pending,
                }

                match this
                    .pull
                    .as_mut()
                    .pull(<Pul::Ctx<'_> as Context<'_>>::from_task(cx))
                {
                    PullStep::Ready(item, meta) => {
                        this.push.as_mut().start_send(item, meta);
                    }
                    PullStep::Pending(_) => return Poll::Pending,
                    PullStep::Ended(_) => {
                        *this.pull_ended = true;
                        break;
                    }
                }
            }
        }
        match this
            .push
            .as_mut()
            .poll_finalize(<Psh::Ctx<'_> as Context<'_>>::from_task(cx))
        {
            PushStep::Done => Poll::Ready(()),
            PushStep::Pending(_) => Poll::Pending,
        }
    }
}

/// Synchronous when both the pull and the push are: see [`RunSync`].
impl<Pul, Psh, Item, Meta> RunSync for SendPush<Pul, Psh>
where
    Pul: for<'ctx> Pull<Item = Item, Meta = Meta, Ctx<'ctx> = (), CanPend = No>,
    Meta: Copy,
    Psh: for<'ctx> Push<Item, Meta, Ctx<'ctx> = (), CanPend = No>,
{
    fn run_sync(self) -> Self::Output {
        // Same protocol as `poll`, but driven in one shot with `&mut ()` as the context. The
        // `Pending` variants are uninhabited (`CanPend = No`), so no arms are needed for them.
        let mut this = core::pin::pin!(self);
        let mut this = this.as_mut().project();
        if !*this.pull_ended {
            if !core::mem::replace(this.size_hinted, true) {
                let hint = Pull::size_hint(&*this.pull);
                this.push.as_mut().size_hint(hint);
            }
            loop {
                let PushStep::Done = this.push.as_mut().poll_ready(&mut ());
                match this.pull.as_mut().pull(&mut ()) {
                    PullStep::Ready(item, meta) => this.push.as_mut().start_send(item, meta),
                    PullStep::Ended(_) => {
                        *this.pull_ended = true;
                        break;
                    }
                }
            }
        }
        let PushStep::Done = this.push.as_mut().poll_finalize(&mut ());
    }
}

#[cfg(test)]
mod tests {
    use core::task::Waker;

    extern crate alloc;
    use alloc::vec;
    use alloc::vec::Vec;

    use super::SendPush;
    use crate::pull::test_utils::TestPull;
    use crate::push::PushStep;
    use crate::push::test_utils::{PushCall, TestPush};
    use crate::{RunSync, Yes};

    /// `size_hint` is forwarded exactly once from pull to push, even across multiple polls.
    #[test]
    fn send_push_forwards_size_hint_once() {
        let pull = TestPull::items(0..2);
        // First poll_ready returns Pending, so SendPush will be polled twice.
        let push = TestPush::<i32, _, _>::new_fused(
            [PushStep::Pending(Yes)],
            [PushStep::Pending(Yes), PushStep::Done],
        );
        let mut send = core::pin::pin!(SendPush::new(pull, push));

        let waker = Waker::noop();
        let mut cx = core::task::Context::from_waker(waker);

        // First poll: size_hint forwarded, then poll_ready returns Pending.
        let result = send.as_mut().poll(&mut cx);
        assert!(result.is_pending());

        // Second poll: size_hint must NOT be forwarded again.
        let result = send.as_mut().poll(&mut cx);
        assert!(result.is_pending());

        // Third poll: finalize completes.
        let result = send.as_mut().poll(&mut cx);
        assert!(result.is_ready());

        let hint_calls: Vec<_> = send
            .into_ref()
            .get_ref()
            .push
            .history
            .iter()
            .filter(|c| matches!(c, PushCall::SizeHint(_, _)))
            .collect();
        assert_eq!(hint_calls.len(), 1);
        assert_eq!(hint_calls[0], &PushCall::SizeHint(2, Some(2)));
    }

    /// `SendPush` must not re-poll the pull after it returned Ended,
    /// even if `poll_finalize` returns Pending.
    #[test]
    fn send_push_no_repoll_after_ended_on_finalize_pending() {
        let pull = TestPull::items(0..2);
        let push = TestPush::<i32, _, _>::new_fused([], [PushStep::Pending(Yes), PushStep::Done]);
        let mut send = core::pin::pin!(SendPush::new(pull, push));

        let waker = Waker::noop();
        let mut cx = core::task::Context::from_waker(waker);

        let result = send.as_mut().poll(&mut cx);
        assert!(result.is_pending(), "expected Pending from first poll");

        let result = send.as_mut().poll(&mut cx);
        assert!(result.is_ready(), "expected Ready from second poll");

        let items: Vec<i32> = send.into_ref().get_ref().push.items();
        assert_eq!(items, vec![0, 1]);
    }

    /// A statically synchronous pipeline runs to completion without a task context. This is the
    /// shape of a generated subgraph pivot: a pull into a `for_each` push.
    #[test]
    fn send_push_run_sync() {
        let pull = TestPull::items(0..3);
        let out = core::cell::RefCell::new(Vec::new());
        SendPush::new(pull, crate::push::for_each(|x| out.borrow_mut().push(x))).run_sync();
        assert_eq!(vec![0, 1, 2], out.into_inner());
    }
}
