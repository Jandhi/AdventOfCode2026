# Installs the Nog VS Code extension by linking this folder into
# ~/.vscode/extensions, so edits here take effect on the next window reload.
#
#   powershell -ExecutionPolicy Bypass -File tools\vscode-nog\install.ps1
#
# Run it from the checkout you'll keep (not a temporary worktree): the link
# points at this folder. Pass -Uninstall to remove the link.
param([switch]$Uninstall)

$ErrorActionPreference = 'Stop'
$extensions = Join-Path $env:USERPROFILE '.vscode\extensions'
$link = Join-Path $extensions 'local.nog-0.1.0'

if (Test-Path $link) {
    # A junction: removing it leaves this folder alone.
    (Get-Item $link).Delete()
    Write-Host "Removed $link"
}
if ($Uninstall) { return }

New-Item -ItemType Directory -Force $extensions | Out-Null
New-Item -ItemType Junction -Path $link -Target $PSScriptRoot | Out-Null
Write-Host "Linked $link -> $PSScriptRoot"
Write-Host 'Reload VS Code (Ctrl+Shift+P > "Developer: Reload Window") to pick it up.'
