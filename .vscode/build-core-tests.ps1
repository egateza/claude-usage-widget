# Builds the cuw-core unit tests and copies the test binary to a fixed path
# (target/debug/cuw_core_tests.exe) so launch.json can point at it.
$ErrorActionPreference = 'Stop'
$exe = $null
cargo test --no-run -p cuw-core --lib --message-format=json-diagnostic-rendered-ansi | ForEach-Object {
    $msg = $_ | ConvertFrom-Json
    if ($msg.reason -eq 'compiler-message') { Write-Host $msg.message.rendered }
    if ($msg.reason -eq 'compiler-artifact' -and $msg.executable -and $msg.profile.test) { $exe = $msg.executable }
}
if ($LASTEXITCODE -ne 0 -or -not $exe) { Write-Error 'Building the core tests failed.'; exit 1 }
Copy-Item $exe target/debug/cuw_core_tests.exe -Force
Write-Host "Test binary: $exe"
