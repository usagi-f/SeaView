<#
.SYNOPSIS
Collects the license texts of the libraries that are compiled into seaview.exe.
#>
param([Parameter(Mandatory)] [string] $Output)
$ErrorActionPreference = 'Stop'

$metadata = cargo metadata --format-version 1 --locked | ConvertFrom-Json
# Leaves out what is only used for building, or on other systems.
$used = cargo tree --locked --edges normal --prefix none --format '{p}' |
    ForEach-Object { ($_ -split ' ')[0, 1] -join ' ' } | Sort-Object -Unique

$text = foreach ($package in $metadata.packages | Sort-Object name) {
    if ("$($package.name) v$($package.version)" -notin $used -or $package.name -eq 'seaview') { continue }
    '=' * 80
    "$($package.name) $($package.version)"
    "License: $($package.license)"
    "$($package.repository)"
    $folder = Split-Path $package.manifest_path
    foreach ($file in Get-ChildItem $folder -File | Where-Object Name -match '^(LICEN[CS]E|COPYING|NOTICE)') {
        ''
        Get-Content $file.FullName
    }
    ''
}
if (-not $text) { throw 'No packages found.' }
$text | Set-Content $Output
