#requires -Version 7.2
<#
.SYNOPSIS
Проверяет описание существующего выпуска по CHANGELOG.md из указанного коммита.
.DESCRIPTION
Запускайте через pwsh с авторизованным GitHub CLI. Укажите полный SHA проверенного
коммита и тег. Сначала просмотрите Body. Только повторный запуск с -Apply заменяет
текст до ссылки Code signing policy. Ссылка и всё ниже сохраняются без изменений.
.EXAMPLE
pwsh -File installer/release-notes.ps1 -Tag v2.19.4 -Commit 544281694a34e4f1517d1eb3d0e769523c493f86
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('\Av[0-9]+\.[0-9]+\.[0-9]+\z', Options='None')][string]$Tag,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-fA-F]{40}\z')][string]$Commit,
    [switch]$Apply
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$repo = 'Krekish-hub/ostrovok'
$utf8 = [Text.UTF8Encoding]::new($false, $true)

function Read-Api([string]$Path) {
    $raw = gh api --hostname github.com "repos/$repo/$Path"
    if ($LASTEXITCODE) { throw "Ошибка GitHub API ($Path)" }
    ($raw -join "`n") | ConvertFrom-Json -AsHashtable
}

function Confirm-Tag {
    $obj = (Read-Api "git/ref/tags/$Tag").object
    if ($obj.type -eq 'tag') { $obj = (Read-Api "git/tags/$($obj.sha)").object }
    if ($obj.type -ne 'commit' -or $obj.sha -ne $Commit) { throw 'Тег не соответствует коммиту' }
}

function New-Body([string]$Log, [string]$Body) {
    $v = [regex]::Escape($Tag.Substring(1))
    $sections = [regex]::Matches($Log, "(?ms)^## $v[ `t]*`r?`n(.*?)(?=^## |\z)")
    if ($sections.Count -ne 1 -or !$sections[0].Groups[1].Value.Trim()) { throw "Не найден уникальный раздел $Tag" }
    $marker = [regex]::Escape("[Code signing policy](https://github.com/$repo#code-signing-policy)")
    $footers = [regex]::Matches($Body, "(?m)^$marker[ `t]*`r?$")
    if ($footers.Count -ne 1) { throw 'Не найдена единственная ссылка Code signing policy' }
    $notes = $sections[0].Groups[1].Value.Trim().Replace("`r`n", "`n")
    "$notes`n`n" + $Body.Substring($footers[0].Index)
}

$previous = [Console]::OutputEncoding
try {
    [Console]::OutputEncoding = $OutputEncoding = $utf8
    Confirm-Tag
    $file = Read-Api "contents/CHANGELOG.md?ref=$Commit"
    if ($file.encoding -ne 'base64') { throw 'Неизвестная кодировка CHANGELOG.md' }
    $log = $utf8.GetString([Convert]::FromBase64String($file.content))
    $release = Read-Api "releases/tags/$Tag"
    if ($release.tag_name -cne $Tag) { throw 'Не совпадает тег выпуска' }
    $body = New-Body $log $release.body
    $changed = $release.body -cne $body
    if ($Apply -and $changed) {
        $path = "releases/$($release.id)"
        Confirm-Tag
        $current = Read-Api $path
        if ($current.tag_name -cne $Tag -or $current.body -cne $release.body) { throw 'Выпуск изменился, повторите проверку' }
        @{body=$body} | ConvertTo-Json -Compress | gh api --hostname github.com --method PATCH "repos/$repo/$path" --input - --silent
        if ($LASTEXITCODE -or (Read-Api $path).body -cne $body) { throw 'Не удалось подтвердить сохранение описания' }
    }
    [pscustomobject]@{Tag=$Tag; NeedsChange=$changed -and !$Apply; Applied=$changed -and $Apply; Body=$body}
} finally {
    [Console]::OutputEncoding = $previous
}
