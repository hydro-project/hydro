use super::{
    DelayType, OperatorCategory, OperatorConstraints, IDENTITY_WRITE_FN, RANGE_0,
    RANGE_1,
};

/// See `defer_tick`.
///
/// This operator is identical to `defer_tick` except that it does not eagerly cause a new
/// tick or loop iteration to be scheduled. Data is buffered until the next tick/iteration fires
/// for another reason (e.g., external input arriving, or a non-lazy `defer_tick` triggering).
pub const DEFER_TICK_LAZY: OperatorConstraints = OperatorConstraints {
    name: "defer_tick_lazy",
    categories: &[OperatorCategory::Control],
    hard_range_inn: RANGE_1,
    soft_range_inn: RANGE_1,
    hard_range_out: RANGE_1,
    soft_range_out: RANGE_1,
    num_args: 0,
    persistence_args: RANGE_0,
    type_args: RANGE_0,
    is_external_input: false,
    flo_type: None,
    ports_inn: None,
    ports_out: None,
    input_delaytype_fn: |_| Some(DelayType::TickLazy),
    is_async: false,
    port_pend_fn: |_, _| super::PortPend::PASSTHROUGH,
    write_fn: IDENTITY_WRITE_FN,
};
