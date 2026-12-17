set -e

echo "========================================="
echo "Step 1/8: Downloading LLVM..."
echo "========================================="
wget -qO- https://github.com/llvm/llvm-project/releases/download/llvmorg-19.1.0/LLVM-19.1.0-Linux-X64.tar.xz | tar xJ

echo "========================================="
echo "Step 2/8: Installing Rust..."
echo "========================================="
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y

source "$HOME/.cargo/env"

echo "========================================="
echo "Step 3/8: Installing wasm-pack and nightly toolchain..."
echo "========================================="
curl https://rustwasm.github.io/wasm-pack/installer/init.sh -sSf | sh
rustup toolchain install nightly

echo "========================================="
echo "Step 4/8: Building WebAssembly playground..."
echo "========================================="
cd website_playground

RUSTUP_TOOLCHAIN="nightly" RUSTFLAGS="--cfg procmacro2_semver_exempt --cfg super_unstable" CC="$PWD/../LLVM-19.1.0-Linux-X64/bin/clang" wasm-pack build

cd ..

echo "========================================="
echo "Step 5/8: Generating DFIR operator docs..."
echo "========================================="
# `dfir_macro/build.rs` writes `docs/docs/dfir/syntax/surface_ops_gen.md` as a side effect when
# `DFIR_GENERATE_DOCS` is set (which `.cargo/config.toml` does). Nothing else in this script is
# guaranteed to compile `dfir_macro` (the playground no longer depends on it), so do it explicitly.
RUSTUP_TOOLCHAIN="nightly" cargo check -p dfir_macro
test -f docs/docs/dfir/syntax/surface_ops_gen.md

echo "========================================="
echo "Step 6/8: Building Rust documentation..."
echo "========================================="
# Set `SKIP_RUSTDOC=1` to use a prebuilt rustdoc tree already placed at `docs/static/rustdoc`
# instead of running `cargo doc` here. CI does this to reuse the rustdoc built by the
# `docs` job (see `.github/workflows/docs.yml`) rather than building it a second time.
if [ "${SKIP_RUSTDOC:-0}" = "1" ]; then
  if [ ! -f docs/static/rustdoc/hydro_lang/index.html ]; then
    echo "SKIP_RUSTDOC=1 but docs/static/rustdoc does not contain a rustdoc build" >&2
    exit 1
  fi
  echo "SKIP_RUSTDOC=1: using prebuilt rustdoc in docs/static/rustdoc"
else
  RUSTUP_TOOLCHAIN="nightly" RUSTDOCFLAGS="--cfg docsrs -Dwarnings" cargo doc --no-deps --all-features

  cp -r target/doc docs/static/rustdoc
fi

cd docs

echo "========================================="
echo "Step 7/8: Installing npm dependencies..."
echo "========================================="
npm ci

echo "========================================="
echo "Step 8/8: Building Docusaurus site..."
echo "========================================="
LOAD_PLAYGROUND=1 npm run build

echo "========================================="
echo "Build complete!"
echo "========================================="
