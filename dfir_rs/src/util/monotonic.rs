/// A wrapper christening a closure as a [monotonic function](https://github.com/hydro-project/lattices/blob/main/docs/lattice_math.md#the-calm-theorem-and-monotonicity)
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct MonotonicFn<F>(pub F);

/// A wrapper christening a closure as a [lattice morphism](https://github.com/hydro-project/lattices/blob/main/docs/lattice_math.md#lattice-morphism)
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct Morphism<F>(pub F);
