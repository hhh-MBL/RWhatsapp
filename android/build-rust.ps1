param(
    [switch]$AllAbis,
    [switch]$Release,
    [switch]$SkipBindgen
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$SdkRoot = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { "$env:LOCALAPPDATA\Android\Sdk" }
$CmakeBin = Join-Path $SdkRoot "cmake\3.22.1\bin"
$NdkDir = Join-Path $SdkRoot "ndk\27.1.12297006"

$env:PATH = "$CmakeBin;$env:PATH"
$env:ANDROID_NDK_HOME = $NdkDir
$env:CMAKE_TOOLCHAIN_FILE = Join-Path $NdkDir "build\cmake\android.toolchain.cmake"
$env:CMAKE_MAKE_PROGRAM = Join-Path $CmakeBin "ninja.exe"

# Huge speedup + avoids Windows mmap error 1455 during dev builds.
if (-not $Release) {
    $env:CARGO_PROFILE_DEV_DEBUG = "0"
    $env:CARGO_INCREMENTAL = "1"
}

$targets = if ($AllAbis) { @("-t", "arm64-v8a", "-t", "x86_64") } else { @("-t", "arm64-v8a") }
$cargoArgs = @("ndk") + $targets + @("--platform", "29", "-o", "android\app\src\main\jniLibs", "build", "-p", "rwhatsapp-android-ffi", "--lib")
if ($Release) { $cargoArgs += "--release" }

Push-Location $RepoRoot
try {
    Write-Host "Running: cargo $($cargoArgs -join ' ')"
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $sysrootLib = Join-Path $NdkDir "toolchains\llvm\prebuilt\windows-x86_64\sysroot\usr\lib"
    Copy-Item -Force (Join-Path $sysrootLib "aarch64-linux-android\libc++_shared.so") "android\app\src\main\jniLibs\arm64-v8a\libc++_shared.so"
    if ($AllAbis) {
        Copy-Item -Force (Join-Path $sysrootLib "x86_64-linux-android\libc++_shared.so") "android\app\src\main\jniLibs\x86_64\libc++_shared.so"
    }

    if (-not $SkipBindgen) {
        # Clear Android CMake overrides so host uniffi-bindgen uses the host toolchain.
        Remove-Item Env:CMAKE_TOOLCHAIN_FILE -ErrorAction SilentlyContinue
        Remove-Item Env:CMAKE_MAKE_PROGRAM -ErrorAction SilentlyContinue
        Remove-Item Env:ANDROID_NDK_HOME -ErrorAction SilentlyContinue
        Write-Host "Regenerating UniFFI Kotlin bindings..."
        $so = "android\app\src\main\jniLibs\arm64-v8a\librwhatsapp_android_ffi.so"
        if (-not (Test-Path $so)) { $so = "android\app\src\main\jniLibs\arm64-v8a\liboxidezap_android_ffi.so" }
        & cargo run -p rwhatsapp-android-ffi --bin uniffi-bindgen -- generate --library $so --language kotlin --out-dir android\app\src\main\java
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }
} finally {
    Pop-Location
}
