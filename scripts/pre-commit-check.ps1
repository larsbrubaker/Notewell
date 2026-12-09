# Pre-commit checks for Notewell. Run from the repo root. Mirrors CI (.github/workflows/ci.yml).

$ErrorActionPreference = "Continue"
$failed = $false

Write-Host "==> cargo test --workspace" -ForegroundColor Cyan
cargo test --workspace --quiet
if ($LASTEXITCODE -ne 0) { $failed = $true }

Write-Host "==> cargo fmt --check" -ForegroundColor Cyan
cargo fmt --package notewell-core --package notewell-native --package notewell-web -- --check
if ($LASTEXITCODE -ne 0) { $failed = $true }

Write-Host "==> cargo clippy" -ForegroundColor Cyan
cargo clippy --workspace --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { $failed = $true }

Write-Host "==> cargo clippy (wasm32)" -ForegroundColor Cyan
cargo clippy -p notewell-web --target wasm32-unknown-unknown -- -D warnings
if ($LASTEXITCODE -ne 0) { $failed = $true }

if ($failed) {
    Write-Host "PRE-COMMIT CHECKS FAILED" -ForegroundColor Red
    exit 1
}
Write-Host "All pre-commit checks passed" -ForegroundColor Green
