use super::{FloType, OperatorCategory, OperatorConstraints, IDENTITY_WRITE_FN, RANGE_0, RANGE_1};

// TODO(mingwei)
pub const ALL_ITERATIONS: OperatorConstraints = OperatorConstraints {
    name: "all_iterations",
    categories: &[OperatorCategory::Unwindowing],
    hard_range_inn: RANGE_1,
    soft_range_inn: RANGE_1,
    hard_range_out: RANGE_1,
    soft_range_out: RANGE_1,
    num_args: 0,
    persistence_args: RANGE_0,
    type_args: &(0..=1),
    is_external_input: false,
    flo_type: Some(FloType::Unwindowing),
    ports_inn: None,
    ports_out: None,
    input_delaytype_fn: |_| None,
    is_async: false,
    port_pend_fn: |_, _| super::PortPend::PASSTHROUGH,
    write_fn: IDENTITY_WRITE_FN,
};
