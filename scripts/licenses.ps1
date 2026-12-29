# Writes THIRD-PARTY-LICENSES.txt: the license of every crate inside quayra.exe.
# Run it again after a change to Cargo.lock:
#   .\scripts\licenses.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$target = 'x86_64-pc-windows-msvc'

Push-Location $root
try {
    # Only what is linked in: no build scripts, no macros.
    $linked = cargo tree -e 'normal,no-proc-macro' --target $target --prefix none --format '{p}'
    if ($LASTEXITCODE -ne 0) { throw 'cargo tree failed.' }
    $metadata = cargo metadata --format-version 1 --filter-platform $target | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed.' }
} finally {
    Pop-Location
}
$packages = @{}
foreach ($package in $metadata.packages) { $packages["$($package.name) $($package.version)"] = $package }

$texts = [ordered]@{}   # license text -> crates that come with it
$without = @()          # crates that ship no license file
$linked | ForEach-Object { if ($_ -match '^(\S+) v(\S+)') { "$($Matches[1]) $($Matches[2])" } } |
    Sort-Object -Unique | Where-Object { $_ -notlike 'quayra *' } | ForEach-Object {
        $package = $packages[$_]
        if (-not $package) { throw "No metadata for $_." }
        $folder = Split-Path $package.manifest_path
        $files = @(Get-ChildItem $folder, (Join-Path $folder 'LICENSES') -File -ErrorAction SilentlyContinue |
            Where-Object Name -match '^(un)?licen[cs]e|^copying|^copyright|^notice')
        # Of several licenses to choose from, Quayra uses the royalty-free one of Slint, and MIT elsewhere.
        $chosen = @($files | Where-Object Name -match 'royalty-free')
        if (-not $chosen -and $package.license -notmatch ' AND ') {
            $chosen = @($files | Where-Object Name -match '[-_.]mit\b|^notice')
            if (-not ($chosen.Name -match 'mit')) { $chosen = @() }
        }
        if ($chosen) { $files = $chosen }
        if (-not $files) { $without += $package; return }
        foreach ($file in $files) {
            $text = ((Get-Content $file.FullName -Raw) -replace "`r`n", "`n").Trim()
            if (-not $texts.Contains($text)) { $texts[$text] = @() }
            $texts[$text] += "$_ ($($package.license)) $($package.repository)"
        }
    }

$line = '=' * 80
$out = @(
    'Third-party software in Quayra'
    ''
    'quayra.exe contains the libraries below. Each keeps its own license. Where a library'
    'offers a choice, Quayra uses the MIT license, and for Slint the Slint Royalty-free'
    'Desktop, Mobile, and Web Applications License 2.0 (https://slint.dev).'
    ''
    'nucleo-matcher is under the Mozilla Public License 2.0. Quayra uses it unchanged. Its'
    'source code is at https://crates.io/crates/nucleo-matcher.'
    ''
    'Written by scripts/licenses.ps1.'
)
foreach ($text in $texts.Keys) { $out += '', $line, ($texts[$text] | Sort-Object -Unique), $line, '', $text }
if ($without) {
    $out += '', $line, 'These libraries name their license but come without its text:', $line, ''
    $out += $without | ForEach-Object {
        "$($_.name) $($_.version) ($($_.license)) by $($_.authors -join ', ') $($_.repository)"
    }
}
$file = Join-Path $root 'THIRD-PARTY-LICENSES.txt'
[IO.File]::WriteAllText($file, (($out | ForEach-Object { $_ }) -join "`n") + "`n")
Write-Host "$($texts.Count) license texts, $($without.Count) libraries without one."
