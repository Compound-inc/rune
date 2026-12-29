# Regenerates Rune's offline precompiled SPIR-V 1.3 shader archives and sorted lookup tables.
# Pass `-Check` to verify existing committed archives and tables match without rewriting.
param(
    [switch]$Check
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
Push-Location $RepoRoot
try {
    $toolArgs = @()
    if ($Check) {
        $toolArgs += "--check"
    }
    & cargo run --manifest-path tools/shader-precompile/Cargo.toml -- @toolArgs
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
} finally {
    Pop-Location
}