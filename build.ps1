param([switch]$Linux,[switch]$Diagnostics)
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
$base = 'D:\AnimeHeadRustBuild'
if (Test-Path -LiteralPath "$base\cargo\bin\cargo.exe") {
    $env:RUSTUP_HOME = "$base\rustup"
    $env:CARGO_HOME = "$base\cargo"
    $env:CARGO_TARGET_DIR = "$base\target"
    $env:Path = "$base\cargo\bin;" + $env:Path
}
if (!$env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path $PWD 'target' }
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-Ctarget-feature=+crt-static'
cargo test --workspace --all-features --release --locked
if ($LASTEXITCODE) { throw 'Tests failed' }
cargo build --release --locked
if ($LASTEXITCODE) { throw 'Windows build failed' }
New-Item -ItemType Directory -Force -Path 'dist\热狗-6.0' | Out-Null
New-Item -ItemType Directory -Force -Path 'dist\热狗-6.0\licenses' | Out-Null
Copy-Item -Path 'audio\*.txt' -Destination 'dist\热狗-6.0\licenses'
Copy-Item -LiteralPath 'README.md' -Destination 'dist\热狗-6.0'
Copy-Item -LiteralPath "$env:CARGO_TARGET_DIR\release\热狗.exe" -Destination 'dist\热狗-6.0\热狗.exe'
if ($Diagnostics) {
    cargo build --release --locked --features asr-diagnostics --bin 热狗语音测试
    if ($LASTEXITCODE) { throw 'Diagnostic tool build failed' }
    New-Item -ItemType Directory -Force -Path 'dist\语音测试版' | Out-Null
    Copy-Item -LiteralPath "$env:CARGO_TARGET_DIR\release\热狗语音测试.exe" -Destination 'dist\语音测试版\热狗语音测试.exe'
}
if ($Linux) {
    if (!(Test-Path -LiteralPath "$base\ar.cmd")) { throw 'Missing Zig wrappers. See README for native Linux builds.' }
    $env:ZIG_GLOBAL_CACHE_DIR = "$base\zig-cache"
    $env:ZIG_LOCAL_CACHE_DIR = "$base\zig-cache-local"
    $env:CRATE_CC_NO_DEFAULTS = '1'
    $env:CC_aarch64_unknown_linux_musl="$base\cc-aarch64.cmd"
    $env:AR_aarch64_unknown_linux_musl="$base\ar.cmd"
    $env:CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER='rust-lld'
    cargo build --release --locked --target aarch64-unknown-linux-musl --bin 热狗
    if ($LASTEXITCODE) { throw "Linux ARM64 build failed" }
    python -X utf8 tests/package.py
    if ($LASTEXITCODE) { throw 'Packaging failed' }
}
