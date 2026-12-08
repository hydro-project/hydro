use core::marker::PhantomData;
use core::pin::Pin;

use pin_project_lite::pin_project;

use crate::pull::{FusedPull, Pull, PullStep};

pin_project! {
    /// Pull combinator that drains its input, discarding every item, and yields no items.
    ///
    /// Pends when the input pends and ends when the input ends, so it inherits the input's
    /// `Ctx`, `CanPend` and `CanEnd`.
    #[must_use = "`Pull`s do nothing unless polled"]
    #[derive(Clone, Debug)]
    pub struct Null<Prev, Item> {
        #[pin]
        prev: Prev,
        _marker: PhantomData<fn() -> Item>,
    }
}

impl<Prev, Item> Null<Prev, Item>
where
    Self: Pull,
{
    pub(crate) const fn new(prev: Prev) -> Self {
        Self {
            prev,
            _marker: PhantomData,
        }
    }
}

impl<Prev, Item> Pull for Null<Prev, Item>
where
    Prev: Pull,
{
    type Ctx<'ctx> = Prev::Ctx<'ctx>;

    type Item = Item;
    type Meta = Prev::Meta;
    type CanPend = Prev::CanPend;
    type CanEnd = Prev::CanEnd;

    fn pull(
        self: Pin<&mut Self>,
        ctx: &mut Self::Ctx<'_>,
    ) -> PullStep<Self::Item, Self::Meta, Self::CanPend, Self::CanEnd> {
        let mut this = self.project();
        loop {
            return match this.prev.as_mut().pull(ctx) {
                PullStep::Ready(_item, _meta) => continue,
                PullStep::Pending(can_pend) => PullStep::Pending(can_pend),
                PullStep::Ended(can_end) => PullStep::Ended(can_end),
            };
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, Some(0))
    }
}

impl<Prev, Item> FusedPull for Null<Prev, Item> where Prev: FusedPull {}

#[cfg(test)]
mod tests {
    use core::pin::pin;

    use crate::pull::test_utils::{TestPull, assert_fused_runtime};
    use crate::pull::{Pull, PullStep};
    use crate::{No, Yes};

    #[test]
    fn null_discards_items_and_forwards_pending() {
        let mut p = pin!(
            TestPull::<_, (), Yes, Yes, false>::new([
                PullStep::Ready(1, ()),
                PullStep::Pending(Yes),
                PullStep::Ready(2, ()),
                PullStep::Ended(Yes),
            ])
            .null::<&str>()
        );
        assert!(p.as_mut().pull(&mut ()).is_pending());
        assert!(p.as_mut().pull(&mut ()).is_ended());
    }

    #[test]
    fn null_is_sync_if_input_is() {
        fn assert_sync<P: Pull<CanPend = No>>(_: &P) {}
        assert_sync(&TestPull::items(0..3).null::<()>());
    }

    #[test]
    fn null_fused_shields_upstream() {
        let p = pin!(TestPull::items_fused(0..2).null::<()>());
        assert_fused_runtime(p);
    }
}
