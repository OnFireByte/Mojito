# Windows counterpart of scripts/check: fmt, clippy, core tests, and the
# Windows backend's key-mapping tests.
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

cargo fmt -p mojito -p mojito-windows
cargo clippy -p mojito -p mojito-windows --all-targets -- -D warnings
cargo test -p mojito-core -p mojito-windows