# Собирает THIRD-PARTY.txt: библиотеки внутри ostrovok.exe и их лицензии.
# Запускать, когда поменялся Cargo.lock: installer\licenses.ps1
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$root = Split-Path $PSScriptRoot
$all = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc --manifest-path (Join-Path $root 'Cargo.toml') | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'cargo metadata не ответил' }
$package = @{}; $all.packages | ForEach-Object { $package[$_.id] = $_ }
$node = @{}; $all.resolve.nodes | ForEach-Object { $node[$_.id] = $_ }

# всё, что нужно самой программе; то, что нужно только сборке, в неё не попадает
$seen = @{}
$queue = [Collections.Generic.Queue[string]]::new()
$queue.Enqueue($all.resolve.root)
while ($queue.Count) {
    $id = $queue.Dequeue()
    if ($seen[$id]) { continue }
    $seen[$id] = $true
    # макросы работают при сборке, и дальше них идти незачем
    if ($package[$id].targets | Where-Object { $_.kind -contains 'proc-macro' }) { $seen[$id] = 'macro'; continue }
    $node[$id].deps | Where-Object { $_.dep_kinds | Where-Object { $null -eq $_.kind } } | ForEach-Object { $queue.Enqueue($_.pkg) }
}
$list = $seen.Keys | Where-Object { $seen[$_] -eq $true -and $_ -ne $all.resolve.root } | ForEach-Object { $package[$_] } | Sort-Object name, version

$texts = [ordered]@{}
$rows = foreach ($p in $list) {
    $files = Get-ChildItem (Split-Path $p.manifest_path) -File | Where-Object { $_.Name -match '^(LICEN[SC]E|COPYING|COPYRIGHT|NOTICE)' -and $_.Name -notmatch '\.spdx$' } | Sort-Object Name
    # лицензию на выбор берём одну: MIT, если она есть
    $either = $p.license -match '\bOR\b|/'
    if ($either -and ($files | Where-Object Name -match 'MIT')) { $files = $files | Where-Object Name -notmatch 'APACHE|ZLIB|UNLICENSE|^COPYING' }
    if (-not $files) { throw "У $($p.name) $($p.version) нет текста лицензии" }
    foreach ($f in $files) {
        $t = ([IO.File]::ReadAllText($f.FullName) -replace "`r`n", "`n").Trim()
        if (-not $texts.Contains($t)) { $texts[$t] = @() }
        $texts[$t] += "$($p.name) $($p.version)"
    }
    "  $($p.name) $($p.version): $($p.license)"
}
$out = @(
    'Библиотеки, которые входят в Островок, и их лицензии.'
    'Third-party components linked into ostrovok.exe and their licenses.'
    'Файл собирает installer\licenses.ps1.'
    ''
    $rows
    '  Rust standard library: MIT OR Apache-2.0, Copyright (c) The Rust Project Contributors'
)
foreach ($t in $texts.Keys) { $out += '', ('=' * 78), ($texts[$t] -join ', '), ('-' * 78), $t }
[IO.File]::WriteAllText((Join-Path $root 'THIRD-PARTY.txt'), (($out -join "`n") + "`n"), [Text.UTF8Encoding]::new($true))
"THIRD-PARTY.txt: библиотек $(@($list).Count), разных текстов $($texts.Count)"
