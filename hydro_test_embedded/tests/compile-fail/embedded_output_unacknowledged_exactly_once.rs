//! `capitalize_unordered`'s output is `AtLeastOnce`, so a sink that does not acknowledge that an
//! element may arrive more than once cannot be wired to it.

use hydro_lang::compile::embedded_runtime::{Acknowledgements, EmbeddedOutputChannel};
use hydro_test_embedded::unordered_output::capitalize_unordered;

fn main() {
    let _output: EmbeddedOutputChannel<capitalize_unordered::outputs::output, Vec<String>> =
        EmbeddedOutputChannel::new(Vec::new(), Acknowledgements::new().no_order());
}
