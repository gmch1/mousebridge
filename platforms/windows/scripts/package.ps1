# SPDX-License-Identifier: GPL-3.0-or-later

param(
    [Parameter(Mandatory = $true)] [string] $PublishDirectory,
    [Parameter(Mandatory = $true)] [string] $OutputDirectory,
    [Parameter(Mandatory = $true)] [string] $Version,
    [switch] $Portable,
    [string] $Commit = "unknown"
)

$ErrorActionPreference = "Stop"
$repo = (Resolve-Path (Join-Path $PSScriptRoot "..\..\..")).Path
$publish = (Resolve-Path $PublishDirectory).Path
$output = [System.IO.Path]::GetFullPath($OutputDirectory)
$flavor = if ($Portable) { "-portable" } else { "" }
$name = "MouseBridge-v$Version$flavor-win-x64"
$stagingRoot = Join-Path $output "staging"
$stage = Join-Path $stagingRoot $name
$legal = Join-Path $stage "Legal"
$licenses = Join-Path $legal "LICENSES"

if (Test-Path $stagingRoot) { Remove-Item $stagingRoot -Recurse -Force }
New-Item $stage -ItemType Directory -Force | Out-Null
New-Item $licenses -ItemType Directory -Force | Out-Null
$exe = Join-Path $publish "MouseBridge.exe"
if ((Get-Item $exe).VersionInfo.FileVersion -ne "$Version.0" -or (Test-Path (Join-Path $publish "*.dll"))) {
    throw "Expected single-file Windows build $Version"
}
$runtime = "framework-dependent"
if ($Portable) {
    $runtime = "self-contained"
    $assets = Get-Content (Join-Path $repo "platforms/windows/MouseBridge/obj/project.assets.json") -Raw | ConvertFrom-Json -AsHashtable
    $deps = Get-Content (Join-Path $repo "platforms/windows/MouseBridge/bin/Release/net8.0-windows/win-x64/MouseBridge.deps.json") -Raw | ConvertFrom-Json -AsHashtable
    foreach ($nameAndVersion in $deps.libraries.Keys) {
        if ($nameAndVersion -notmatch '^runtimepack\.(Microsoft\.(NETCore|WindowsDesktop)\.App\.Runtime\.win-x64)/([0-9.]+)$') { continue }
        $kind = $Matches[2].ToLowerInvariant()
        $relative = "$($Matches[1])/$($Matches[3])"
        $roots = @($assets.packageFolders.Keys) + @("$env:DOTNET_ROOT/packs")
        $package = $roots | ForEach-Object { Join-Path $_ $relative } | Where-Object { Test-Path $_ } | Select-Object -First 1
        Get-ChildItem -File -Include "LICENSE*","THIRD-PARTY-NOTICES*" -Path (Join-Path $package "*") |
            ForEach-Object { Copy-Item $_.FullName (Join-Path $licenses "$kind-$($_.Name)") }
    }
    if (!(Test-Path "$licenses/netcore-LICENSE*") -or !(Test-Path "$licenses/windowsdesktop-LICENSE*")) {
        throw "Missing runtime licenses"
    }
}
Copy-Item $exe $stage
Copy-Item (Join-Path $repo "LICENSES\BouncyCastle.md") $licenses
Copy-Item (Join-Path $repo "platforms\windows\README.md") (Join-Path $stage "README.md")
Copy-Item (Join-Path $repo "LICENSE") (Join-Path $legal "GPL-3.0.txt")
Copy-Item (Join-Path $repo "COPYRIGHT") $legal
Copy-Item (Join-Path $repo "THIRD_PARTY_NOTICES.md") $legal
Copy-Item (Join-Path $repo "SOURCE.md") $legal
Copy-Item (Join-Path $repo "LICENSES\Apache-2.0.txt") $licenses
Copy-Item (Join-Path $repo "LICENSES\GPL-2.0.txt") $licenses
Copy-Item (Join-Path $repo "LICENSES\Scroll-Reverser-NOTICE.txt") $licenses

@"
MouseBridge Windows $Version
Repository: https://github.com/gmch1/mousebridge-macos
Source commit: $Commit
Build: .NET 8, $runtime, win-x64
Hardware status: Windows M750 L Bluetooth support is not yet physically verified.
"@ | Set-Content (Join-Path $stage "BUILD-INFO.txt") -Encoding utf8

New-Item $output -ItemType Directory -Force | Out-Null
$asset = Join-Path $output "$name.zip"
if (Test-Path $asset) { Remove-Item $asset -Force }
Compress-Archive -Path $stage -DestinationPath $asset -CompressionLevel Optimal
$hash = (Get-FileHash $asset -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  $([System.IO.Path]::GetFileName($asset))" | Set-Content "$asset.sha256" -Encoding ascii
Write-Output $asset
Write-Output "$asset.sha256"
