# Builds the Windows release zip: GUI binary, CLI and project licenses.
param(
    [string]$Version = "",
    [string]$Target = "x86_64-pc-windows-msvc"
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($Version)) {
    $match = Select-String -Path "Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if (-not $match) {
        throw "could not read the workspace version from Cargo.toml"
    }
    $Version = $match.Matches[0].Groups[1].Value
}

$root = "target/dist/omnicopy-$Version-$Target"
if (Test-Path $root) {
    Remove-Item -Recurse -Force $root
}
New-Item -ItemType Directory -Force -Path $root | Out-Null

cargo build --release -p omnicopy-gui -p omnicopy-cli --target $Target
if ($LASTEXITCODE -ne 0) {
    throw "cargo build failed"
}

Copy-Item "target/$Target/release/omnicopy-gui.exe" $root
Copy-Item "target/$Target/release/omnicopy.exe" $root
Copy-Item README.md, LICENSE-MIT, LICENSE-APACHE $root

$zip = "$root.zip"
if (Test-Path $zip) {
    Remove-Item -Force $zip
}
Compress-Archive -Path $root -DestinationPath $zip

$hash = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLower()
"$hash  $(Split-Path $zip -Leaf)" | Out-File -FilePath "$zip.sha256" -Encoding ascii

Write-Host $zip
