use std::cell::RefCell;
use std::rc::Rc;

use dfir_rs::dfir_syntax;
use dfir_rs::util::collect_ready;
use multiplatform_test::multiplatform_test;

/// `source_per_tick`'s argument is evaluated anew on every tick, unlike `source_iter`'s, which is
/// evaluated once and so only emits during the first tick.
#[multiplatform_test]
pub fn test_source_per_tick_reevaluates_every_tick() {
    let (out_send, mut out_recv) = dfir_rs::util::unbounded_channel::<u32>();
    let mut df = dfir_syntax! {
        source_per_tick(0..2) -> for_each(|x| out_send.send(x).unwrap());
    };
    df.run_tick_sync();
    df.run_tick_sync();
    assert_eq!(&[0, 1, 0, 1], &*collect_ready::<Vec<_>, _>(&mut out_recv));

    let (out_send, mut out_recv) = dfir_rs::util::unbounded_channel::<u32>();
    let mut df = dfir_syntax! {
        source_iter(0..2) -> for_each(|x| out_send.send(x).unwrap());
    };
    df.run_tick_sync();
    df.run_tick_sync();
    assert_eq!(&[0, 1], &*collect_ready::<Vec<_>, _>(&mut out_recv));
}

/// `source_per_tick`'s argument may use tick-local state, such as the `context`.
#[multiplatform_test]
pub fn test_source_per_tick_context() {
    let (out_send, mut out_recv) = dfir_rs::util::unbounded_channel::<usize>();
    let mut df = dfir_syntax! {
        source_per_tick([context.current_tick().0 as usize])
            -> for_each(|x| out_send.send(x).unwrap());
    };
    df.run_tick_sync();
    df.run_tick_sync();
    df.run_tick_sync();
    assert_eq!(&[0, 1, 2], &*collect_ready::<Vec<_>, _>(&mut out_recv));
}

/// `source_per_tick` can drain a buffer which is filled between ticks: each tick emits exactly
/// what was added since the previous one.
#[multiplatform_test]
pub fn test_source_per_tick_drains_buffer() {
    let buffer = Rc::new(RefCell::new(Vec::<u32>::new()));
    let (out_send, mut out_recv) = dfir_rs::util::unbounded_channel::<u32>();
    let mut df = {
        let buffer = Rc::clone(&buffer);
        dfir_syntax! {
            source_per_tick(std::mem::take(&mut *buffer.borrow_mut()))
                -> for_each(|x| out_send.send(x).unwrap());
        }
    };

    buffer.borrow_mut().extend([1, 2]);
    df.run_tick_sync();
    assert_eq!(&[1, 2], &*collect_ready::<Vec<_>, _>(&mut out_recv));

    // Nothing new: nothing emitted.
    df.run_tick_sync();
    assert!(collect_ready::<Vec<_>, _>(&mut out_recv).is_empty());

    buffer.borrow_mut().push(3);
    df.run_tick_sync();
    assert_eq!(&[3], &*collect_ready::<Vec<_>, _>(&mut out_recv));
    assert!(buffer.borrow().is_empty());
}
