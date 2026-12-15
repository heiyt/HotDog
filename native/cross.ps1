# Optional Windows -> ARM64 cross build. Run in a configured Rust environment.
param([string]$Base = 'D:\AnimeHeadRustBuild')
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$sys = Join-Path $Base 'native-arm64'
New-Item -ItemType Directory -Force $sys | Out-Null
if (!(Test-Path "$sys\libasound.so")) {
    Push-Location $sys
    try {
        curl.exe -fLsS 'https://deb.debian.org/debian/pool/main/a/alsa-lib/libasound2_1.2.8-1+b1_arm64.deb' -o alsa.deb
        if ($LASTEXITCODE -or (Get-FileHash alsa.deb).Hash -ne '9FA889400FCEE4B92C8F4A2FAFBB7F2CD33444D9EC1665A71002AB67C06114BB') { throw 'ALSA download failed' }
        tar.exe -xf alsa.deb data.tar.xz
        if ($LASTEXITCODE) { throw 'bad ALSA package' }
        tar.exe -xf data.tar.xz ./usr/lib/aarch64-linux-gnu/libasound.so.2.0.0
        if ($LASTEXITCODE) { throw 'missing ALSA library' }
        Copy-Item usr/lib/aarch64-linux-gnu/libasound.so.2.0.0 libasound.so
    } finally { Pop-Location }
}
# Only give alsa-sys the link flags for the actual ARM64 library.
@"
@echo off
echo %* | findstr /i alsa >nul || exit /b 1
echo %* | findstr /i modversion >nul && (echo 1.2.8 & exit /b 0)
echo -L$($sys.Replace('\','/')) -lasound
exit /b 0
"@ | Set-Content -Encoding ascii "$sys\alsa.cmd"
@"
@echo off
"$Base\zigpy\ziglang\zig.exe" cc -target aarch64-linux-gnu.2.28 %*
"@ | Set-Content -Encoding ascii "$sys\cc.cmd"
$env:ZIG_GLOBAL_CACHE_DIR="$Base\zig-cache"
$env:ZIG_LOCAL_CACHE_DIR="$Base\zig-cache-local"
$env:CRATE_CC_NO_DEFAULTS='1'
$env:PKG_CONFIG_ALLOW_CROSS='1'
python "$PSScriptRoot\gtk-libs.py" $sys
if ($LASTEXITCODE) { throw 'GTK staging failed' }
$env:PKG_CONFIG_aarch64_unknown_linux_gnu="$sys\gtk-pkg.cmd"
$env:CC_aarch64_unknown_linux_gnu="$sys\cc.cmd"
$env:AR_aarch64_unknown_linux_gnu="$Base\ar.cmd"
# Zig supplies the glibc 2.28 link stubs. rust-lld understands rustc's
# Cortex-A53 erratum flags and accepts long UTF-8 response files on Windows.
Push-Location $sys
try {
    if (!(Test-Path 'gcc.deb')) {
        curl.exe -fsSL 'https://deb.debian.org/debian/pool/main/g/gcc-12/libgcc-s1_12.2.0-14+deb12u1_arm64.deb' -o gcc.deb
    }
    if ((Get-FileHash gcc.deb).Hash -ne '576926B283613DB80168DDF76380A3BD877602778CF0D226CAA7BFBFA71EACF3') {throw 'libgcc download failed'}
    tar.exe -xf gcc.deb data.tar.xz
    tar.exe -xf data.tar.xz ./lib/aarch64-linux-gnu/libgcc_s.so.1
    Copy-Item lib/aarch64-linux-gnu/libgcc_s.so.1 libgcc_s.so -Force
    'int main(void){return 0;}' | Set-Content -Encoding ascii check.c
    .\cc.cmd -v -o check check.c *> zig.log
    if ($LASTEXITCODE) {throw 'Zig ARM64 probe failed'}
    $line = (Get-Content zig.log | Where-Object {$_ -like 'ld.lld * -o check *'} | Select-Object -Last 1)
    foreach ($file in $line.Split(' ')) {
        if ($file -match '\\(lib\w+\.so)\.\d+$') {
            Copy-Item -LiteralPath $file -Destination $Matches[1] -Force
        } elseif ($file -match '\\(Scrt1.o|crti.o|crtn.o|libc_nonshared.a)$') {
            Copy-Item -LiteralPath $file -Destination $Matches[1] -Force
        }
    }
} finally { Pop-Location }
$env:HOTDOG_ARM_SYSROOT=$sys
$env:CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER='rust-lld'
$env:CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-C linker-flavor=ld.lld -L native=$sys -C link-arg=$sys\libc_nonshared.a -C link-arg=--allow-shlib-undefined"
cargo build --bins --release --locked --target aarch64-unknown-linux-gnu
if ($LASTEXITCODE) { throw 'Linux ARM64 build failed' }
