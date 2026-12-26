# Release build without local paths inside the executable. Result: dist\ArkhamCity-DualSenseIcons.exe
$ErrorActionPreference = 'Stop'; Set-Location $PSScriptRoot
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$PSScriptRoot\target" }
$env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$cargo=cargo", "--remap-path-prefix=$PSScriptRoot=src", "--remap-path-prefix=$env:USERPROFILE=home", '-Clink-arg=/PDBALTPATH:%_PDB%') -join [char]0x1f
cargo build --release --target-dir $target; if ($LASTEXITCODE) { throw 'build failed' }
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item "$target\release\ArkhamCity-DualSenseIcons.exe" dist -Force
