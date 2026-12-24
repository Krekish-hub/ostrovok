# Подпись выпуска Островка. Закрытый ключ живёт в хранилище ключей Windows на компьютере автора и на GitHub не попадает:
# даже тот, кто войдёт в аккаунт и подменит выпуск, не сможет разослать своё обновление.
#
#   installer\sign.ps1 -New -Backup E:\ostrovok-key.txt      один раз: сделать ключ и его запасную копию
#   installer\sign.ps1 -Restore E:\ostrovok-key.txt          вернуть ключ из копии, например на новом компьютере
#   installer\sign.ps1 v2.4.0                                 проверить черновик выпуска, подписать и опубликовать
#
# Запасную копию держите на флешке, а не на компьютере и не в облаке: это и есть сам ключ. Без ключа и копии
# островки, которые уже стоят у людей, обновить будет нельзя никогда.
param([Parameter(Position = 0)][string]$Tag, [switch]$New, [string]$Backup, [string]$Restore)
$ErrorActionPreference = 'Stop'
$repo = 'Krekish-hub/ostrovok'
$name = 'Ostrovok update'
$blob = [Security.Cryptography.CngKeyBlobFormat]
$utf8 = New-Object Text.UTF8Encoding $false

function Hex([byte[]]$b) { -join ($b | ForEach-Object { $_.ToString('x2') }) }
# в открытой части 8 байт заголовка, потом X и Y
function Public($key) { $b = $key.Export($blob::EccPublicBlob); Hex $b[8..71] }

function Keep([byte[]]$private) {
    if ([Security.Cryptography.CngKey]::Exists($name)) { throw "Ключ «$name» на этом компьютере уже есть" }
    $p = New-Object Security.Cryptography.CngKeyCreationParameters
    # Windows спросит вас при каждой подписи, а достать ключ обратно не даст
    $p.ExportPolicy = [Security.Cryptography.CngExportPolicies]::None
    $p.UIPolicy = New-Object Security.Cryptography.CngUIPolicy ([Security.Cryptography.CngUIProtectionLevels]::ProtectKey), 'Подпись выпусков Островка'
    $p.Parameters.Add((New-Object Security.Cryptography.CngProperty $blob::EccPrivateBlob.Format, $private, ([Security.Cryptography.CngPropertyOptions]::None)))
    $key = [Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::ECDsaP256, $name, $p)
    # Windows могла не принять ключ из копии и молча сделать свой
    if ((Public $key) -ne (Hex $private[8..71])) { $key.Delete(); throw 'Windows сохранила другой ключ, пользоваться им нельзя' }
    "Ключ на месте. Его открытую часть впишите в KEYS в src\update.rs:"
    "const KEYS: &[&str] = &[`"$(Public $key)`"];"
}

if ($New) {
    if (-not $Backup) { throw 'Скажите, куда положить запасную копию: -New -Backup E:\ostrovok-key.txt' }
    if (Test-Path $Backup) { throw "$Backup уже есть, поверх не пишу" }
    $p = New-Object Security.Cryptography.CngKeyCreationParameters
    $p.ExportPolicy = [Security.Cryptography.CngExportPolicies]::AllowPlaintextExport
    $once = [Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::ECDsaP256, $null, $p)
    $private = $once.Export($blob::EccPrivateBlob)
    [IO.File]::WriteAllText($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Backup), (Hex $private), $utf8)
    Keep $private
    return
}
if ($Restore) {
    $t = [IO.File]::ReadAllText((Resolve-Path $Restore).ProviderPath).Trim()
    if ($t -notmatch '^[0-9a-f]{208}$') { throw 'Это не запасная копия ключа' }
    Keep ([byte[]](0..103 | ForEach-Object { [Convert]::ToByte($t.Substring($_ * 2, 2), 16) }))
    return
}

if ($Tag -notmatch '^v(\d+\.\d+\.\d+)$') { throw 'Какой выпуск подписать? Например: installer\sign.ps1 v2.4.0' }
$version = $Matches[1]
$dir = Join-Path ([IO.Path]::GetTempPath()) "ostrovok-sign-$([Guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory $dir | Out-Null
try {
    gh release download $Tag --repo $repo --dir $dir
    if ($LASTEXITCODE) { throw 'Выпуск не скачался' }
    $setup = Join-Path $dir "ostrovok-setup-$version.exe"
    # собран ли он нашим release.yml из этого тега, а не подложен
    gh attestation verify $setup --repo $repo --signer-workflow "$repo/.github/workflows/release.yml" --source-ref "refs/tags/$Tag"
    if ($LASTEXITCODE) { throw 'Установщик собран не нашим release.yml из этого тега. Не подписываю' }

    $page = Join-Path $dir 'update.json'
    $u = [IO.File]::ReadAllText($page, $utf8) | ConvertFrom-Json
    $sum = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
    if ($u.version -ne $version -or $u.sha256 -ne $sum) { throw 'update.json не про этот установщик' }

    $key = [Security.Cryptography.CngKey]::Open($name)
    $public = Public $key
    # островки ждут подпись ключом из исходников этого же тега
    $code = gh api "repos/$repo/contents/src/update.rs?ref=$Tag" -H 'Accept: application/vnd.github.raw' | Out-String
    if ($LASTEXITCODE -or -not $code.Contains($public)) { throw "Ключа с этого компьютера нет в KEYS у $Tag" }

    $ecdsa = New-Object Security.Cryptography.ECDsaCng $key
    $sign = $ecdsa.SignData($utf8.GetBytes("ostrovok`n$version`n$sum`n$($u.notes)"), [Security.Cryptography.HashAlgorithmName]::SHA256)
    $json = [ordered]@{ version = $version; sha256 = $sum; notes = $u.notes; sign = (Hex $sign) } | ConvertTo-Json
    [IO.File]::WriteAllText($page, $json, $utf8)

    gh release upload $Tag $page --repo $repo --clobber
    if ($LASTEXITCODE) { throw 'Подпись не загрузилась' }
    gh release edit $Tag --repo $repo --draft=false --latest
    if ($LASTEXITCODE) { throw 'Выпуск остался черновиком' }
    "Островок $version подписан и опубликован"
}
finally {
    Remove-Item $dir -Recurse -Force
}
