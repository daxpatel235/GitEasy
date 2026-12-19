# Wait for the adapter Colab trained, put it where the pipeline expects it, and
# run the rest of the pipeline for that size (export, benchmark, report).
#
#   .\colab\import_adapter.ps1                # the 0.5B
#   .\colab\import_adapter.ps1 -Size 1.5B
#
# Looks for adapter-<size>.zip (or "adapter-<size> (1).zip") in this folder and
# in Downloads, so the browser's download can stay where it landed.

param([string]$Size = "0.5B", [string]$Round = "r2")

$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$tag = $Size.ToLower()
$target = Join-Path $root "work\adapters\$Round-coder-$tag"
$places = @($PSScriptRoot, (Join-Path $env:USERPROFILE "Downloads"))

Write-Output "waiting for adapter-$tag.zip in: $($places -join ', ')"
$zip = $null
while (-not $zip) {
    $zip = $places | ForEach-Object { Get-ChildItem $_ -Filter "adapter-$tag*.zip" -ErrorAction SilentlyContinue } |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not $zip) { Start-Sleep -Seconds 10; continue }
    # Wait until the browser has finished writing it. (PowerShell names ignore
    # case: a variable called $size here would overwrite the $Size parameter.)
    $lastLength = -1
    while ($lastLength -ne $zip.Length) { $lastLength = $zip.Length; Start-Sleep -Seconds 3; $zip.Refresh() }
}
Write-Output "found $($zip.FullName) ($([math]::Round($zip.Length / 1MB, 1)) MB)"

if (Test-Path $target) { Remove-Item -Recurse -Force $target }
New-Item -ItemType Directory -Force $target | Out-Null
Expand-Archive -Path $zip.FullName -DestinationPath $target -Force
foreach ($needed in "adapter_model.safetensors", "adapter_config.json") {
    if (-not (Test-Path (Join-Path $target $needed))) { throw "the zip has no $needed - download it again from cell 6" }
}
Copy-Item $zip.FullName (Join-Path $PSScriptRoot "adapter-$tag.zip") -Force -ErrorAction SilentlyContinue
Write-Output "adapter ready in $target"

& (Join-Path $root "pipeline.ps1") -Sizes $Size -Round $Round
