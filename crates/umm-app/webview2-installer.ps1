# Builds the installer that comes with its own WebView2 Runtime, beside the usual one: for PCs
# where Microsoft's is missing or broken and can't be installed. UMM then always uses its own
# copy, in a WebView2 folder next to umm-app.exe, and updates with this installer.
#
#   .\crates\umm-app\webview2-installer.ps1 [-Cab <Microsoft.WebView2.FixedVersionRuntime.<version>.x64.cab>]
#
# The runtime is Microsoft's "Fixed Version" one, from the Download section of
# https://developer.microsoft.com/microsoft-edge/webview2/ (x64). -Cab unpacks it into
# crates/umm-app/WebView2, which later builds reuse (less what UMM doesn't use, see below);
# pass a newer one to update it, as its
# security fixes only reach users with UMM's next release.
#
# The installer lands beside the usual one, in target/release/bundle/nsis, named
# ..._x64-webview2-setup.exe: UMM's updater tells the two apart by that ending. Build the usual
# installer first: this build replaces it in that folder before renaming its own.
param([string]$Cab)
$ErrorActionPreference = "Stop"

$app = $PSScriptRoot
$runtime = Join-Path $app "WebView2"

if ($Cab) {
    $unpacked = Join-Path ([IO.Path]::GetTempPath()) "umm-webview2-cab"
    Remove-Item -Recurse -Force $unpacked -ErrorAction SilentlyContinue
    New-Item -ItemType Directory $unpacked | Out-Null
    expand.exe $Cab -F:* $unpacked | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "expand could not unpack $Cab" }
    # The cab holds one folder, Microsoft.WebView2.FixedVersionRuntime.<version>.<arch>.
    $inner = Get-ChildItem -Directory $unpacked | Select-Object -First 1
    if (-not $inner -or -not (Test-Path (Join-Path $inner.FullName "msedgewebview2.exe"))) {
        throw "$Cab is not a WebView2 Fixed Version Runtime"
    }
    Remove-Item -Recurse -Force $runtime -ErrorAction SilentlyContinue
    Move-Item $inner.FullName $runtime
    Remove-Item -Recurse -Force $unpacked
}
$webview = Join-Path $runtime "msedgewebview2.exe"
if (-not (Test-Path $webview)) {
    throw "no WebView2 runtime in ${runtime}: pass -Cab with Microsoft's Fixed Version Runtime"
}
Write-Host "WebView2 Runtime $((Get-Item $webview).VersionInfo.ProductVersion)"

# What UMM never uses, about 55 MB of the installer: WebView2's own text (its menus and error
# pages) in languages other than English, which it falls back to, as UMM's interface is in
# English; Widevine, which plays DRM-protected video; and Edge's extras, which nothing in the
# runtime links to, only loads or starts for their feature: Copilot, its AI (ONNX), Windows
# account sign-in (OneAuth), Microsoft-protected documents (MIP), the PDF viewer, IE mode.
Get-ChildItem (Join-Path $runtime "Locales") -Exclude "en-US.pak" | Remove-Item -Force
$unused = "WidevineCdm", "mscopilot.exe", "copilotapp.exe", "unified_copilot_telemetry.dll",
    "onnxruntime.dll", "oneauth.dll", "mip_core_gn.dll", "mspdf.dll", "PdfPreview",
    "dual_engine_adapter_x64.dll"
foreach ($u in $unused) {
    Remove-Item -Recurse -Force (Join-Path $runtime $u) -ErrorAction SilentlyContinue
}

Push-Location $app
try {
    # Cargo writes its progress to stderr, which "Stop" would take for a failure.
    $ErrorActionPreference = "Continue"
    cargo tauri build --config tauri.webview2.conf.json
    $ErrorActionPreference = "Stop"
    if ($LASTEXITCODE -ne 0) { throw "cargo tauri build failed" }
} finally {
    Pop-Location
}

$conf = Get-Content (Join-Path $app "tauri.conf.json") -Raw | ConvertFrom-Json
$nsis = Join-Path $app "..\..\target\release\bundle\nsis"
$built = Join-Path $nsis "$($conf.productName)_$($conf.version)_x64-setup.exe"
$named = Join-Path $nsis "$($conf.productName)_$($conf.version)_x64-webview2-setup.exe"
Move-Item -Force $built $named
Write-Host "Built $((Resolve-Path $named).Path)"
