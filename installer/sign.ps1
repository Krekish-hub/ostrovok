# Только подписать черновик. Создание и экспорт ключей здесь не поддерживаются.
#requires -Version 7.2
param([Parameter(Mandatory)][string]$Tag, [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit)
$key=$null
$ecdsa=$null
$ErrorActionPreference = 'Stop'
$repo = 'Krekish-hub/ostrovok'
$name = 'Ostrovok update'
$blob = [Security.Cryptography.CngKeyBlobFormat]
$utf8 = New-Object Text.UTF8Encoding $false
[Console]::OutputEncoding = $OutputEncoding = $utf8
. "$PSScriptRoot/compat-manifest.ps1"

function Hex([byte[]]$b) { -join ($b | ForEach-Object { $_.ToString('x2') }) }
# в открытой части 8 байт заголовка, потом X и Y
function Public($key) { $b = $key.Export($blob::EccPublicBlob); Hex $b[8..71] }
if ($Tag -notmatch '^v(\d+\.\d+\.\d+)$') { throw 'Какой выпуск подписать? Например: installer\sign.ps1 v2.4.0' }
$version = $Matches[1]
$dir = Join-Path ([IO.Path]::GetTempPath()) "ostrovok-sign-$([Guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory $dir | Out-Null
try {
    $releaseJson = gh release view $Tag --repo $repo --json isDraft,databaseId,tagName
    if ($LASTEXITCODE) { throw 'Cannot read draft release' }
    $release = ($releaseJson -join "`n") | ConvertFrom-Json
    if (!$release.isDraft -or $release.tagName -cne $Tag) { throw 'Подписывать можно только черновик' }
    gh release download $Tag --repo $repo --dir $dir
    if ($LASTEXITCODE) { throw 'Выпуск не скачался' }
    $setup = Join-Path $dir "ostrovok-setup-$version.exe"
    # собран ли он нашим release.yml из этого тега, а не подложен
    gh attestation verify $setup --repo $repo --signer-workflow "$repo/.github/workflows/release.yml" --source-ref "refs/tags/$Tag" --source-digest $Commit
    if ($LASTEXITCODE) { throw 'Установщик собран не нашим release.yml из этого тега. Не подписываю' }

    $page = Join-Path $dir 'update-v1.json'
    $u = [IO.File]::ReadAllText($page, $utf8) | ConvertFrom-Json
    $sum = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
    if ($u.version -ne $version -or $u.sha256 -ne $sum) { throw 'update-v1.json не про этот установщик' }

    if ($u.notes -isnot [string] -or $u.notes -match '[\x00-\x1f]') { throw 'Недопустимое описание' }
    $provider = [Security.Cryptography.CngProvider]::new('Microsoft Platform Crypto Provider')
    $key = [Security.Cryptography.CngKey]::Open($name,$provider)
    if ($key.IsMachineKey -or $key.IsEphemeral -or [int]$key.ExportPolicy -ne 0 -or $key.AlgorithmGroup.AlgorithmGroup -ne 'ECDSA' -or $key.KeySize -ne 256 -or $key.KeyUsage -ne 'Signing' -or ([int]$key.UIPolicy.ProtectionLevel -band 3) -ne 3) { throw 'Не подтверждена защита TPM' }
    $public = Public $key
    # островки ждут подпись ключом из исходников этого же тега
    $code = gh api "repos/$repo/contents/src/update.rs?ref=$Commit" -H 'Accept: application/vnd.github.raw' | Out-String
    if ($LASTEXITCODE) { throw 'Нет исходника релиза' }
    $pins = [regex]::Match($code, '(?m)^const KEYS: &\[&str\] = &\[("[0-9a-fA-F]{128}"(?:,\s*"[0-9a-fA-F]{128}")*)\];\r?$')
    if (!$pins.Success -or ($pins.Groups[1].Value -split ',\s*') -notcontains ('"' + $public + '"')) { throw "Ключа с этого компьютера нет в KEYS у $Tag" }

    $ecdsa = New-Object Security.Cryptography.ECDsaCng $key
    if ($ecdsa.ExportParameters($false).Curve.Oid.Value -ne '1.2.840.10045.3.1.7') { throw 'Expected P-256' }
    $sign = $ecdsa.SignData($utf8.GetBytes("ostrovok`n$version`n$sum`n$($u.notes)"), [Security.Cryptography.HashAlgorithmName]::SHA256)
    $json = [ordered]@{ version = $version; sha256 = $sum; notes = $u.notes; sign = (Hex $sign) } | ConvertTo-Json
    [IO.File]::WriteAllText($page, $json, $utf8)

    if (!$ecdsa.VerifyData($utf8.GetBytes("ostrovok`n$version`n$sum`n$($u.notes)"), $sign, [Security.Cryptography.HashAlgorithmName]::SHA256)) { throw 'Ошибка проверки подписи' }
    # Старые клиенты читают другое имя. Копия появляется только после проверки настоящей подписи.
    $compatDir = Join-Path $dir 'compat'
    New-Item -ItemType Directory $compatDir | Out-Null
    $compat = Join-Path $compatDir 'update.json'
    New-SignedCompatibilityManifest -ManifestPath $page -InstallerPath $setup -Version $version -Keys @($public) -OutputPath $compat
    # A local TPM prompt may take time. Recheck before touching remote files.
    $currentJson = gh release view $Tag --repo $repo --json isDraft,databaseId,tagName
    if ($LASTEXITCODE) { throw 'Cannot recheck draft release' }
    $current = ($currentJson -join "`n") | ConvertFrom-Json
    if (!$current.isDraft -or $current.databaseId -ne $release.databaseId -or $current.tagName -cne $Tag) { throw 'Draft changed during signing; upload blocked' }
    $currentCommit = gh api "repos/$repo/commits/$Tag" --jq '.sha'
    if ($LASTEXITCODE -or $currentCommit -cne $Commit) { throw 'Tag changed during signing; upload blocked' }
    gh release upload $Tag $page $compat --repo $repo --clobber
    if ($LASTEXITCODE) { throw 'Подпись не загрузилась' }
    $check = Join-Path $dir 'verify'
    gh release download $Tag --repo $repo --dir $check
    if ($LASTEXITCODE) { throw 'Нет подтверждения загрузки' }
    if ((Get-FileHash (Join-Path $check 'update.json')).Hash -ne (Get-FileHash (Join-Path $check 'update-v1.json')).Hash) { throw 'Манифесты не совпадают' }
    foreach ($asset in @($page, $compat, $setup)) {
        $remote = Join-Path $check (Split-Path $asset -Leaf)
        if ((Get-FileHash $asset).Hash -ne (Get-FileHash $remote).Hash) { throw 'Файлы черновика изменились' }
    }
    "Черновик $version подписан. Публикация выполняется отдельно после испытаний."
}
finally {
    if ($ecdsa) { $ecdsa.Dispose() }
    if ($key) { $key.Dispose() }
    "Для сверки оставлены открытые файлы черновика в $dir"
}
