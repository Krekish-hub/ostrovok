# Снимки одним листом, а лист текстом в журнал прогона: для тех, кому скачать приложенные файлы нечем.
# Обратно в картинку: строки между «лист» и «конец», склеенные вместе, это JPEG в base64.
param([Parameter(Mandatory)][string]$Dir, [string[]]$Names = @('*'), [int]$Cols = 4, [int]$Wide = 440)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$all = @(foreach ($n in $Names) { Get-ChildItem (Join-Path $Dir "$n.png") -ErrorAction SilentlyContinue })
if (-not $all) { throw 'Снимков нет' }
# 1.0, а не 1: с целым числом PowerShell округлил бы и второе
$pics = @(foreach ($f in $all) { [System.Drawing.Image]::FromFile($f.FullName) })
$rows = [Math]::Ceiling($pics.Count / $Cols)
$tall = [int](($pics | ForEach-Object { $_.Height * [Math]::Min(1.0, $Wide / $_.Width) } | Measure-Object -Maximum).Maximum) + 18
$sheet = New-Object System.Drawing.Bitmap ($Cols * ($Wide + 6)), ([int]$rows * $tall)
$g = [System.Drawing.Graphics]::FromImage($sheet)
$g.InterpolationMode = 'HighQualityBicubic'
$g.Clear([System.Drawing.Color]::Black)
$font = New-Object System.Drawing.Font 'Segoe UI', 8
for ($i = 0; $i -lt $pics.Count; $i++) {
  $x = ($i % $Cols) * ($Wide + 6); $y = [Math]::Floor($i / $Cols) * $tall
  $k = [Math]::Min(1.0, $Wide / $pics[$i].Width)
  $g.DrawString($all[$i].BaseName, $font, [System.Drawing.Brushes]::White, $x, $y)
  $g.DrawImage($pics[$i], [int]$x, [int]$y + 16, [int]($pics[$i].Width * $k), [int]($pics[$i].Height * $k))
}
$jpeg = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object MimeType -eq 'image/jpeg'
$how = New-Object System.Drawing.Imaging.EncoderParameters 1
$how.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter ([System.Drawing.Imaging.Encoder]::Quality), ([long]88)
$to = New-Object System.IO.MemoryStream
$sheet.Save($to, $jpeg, $how)
$text = [Convert]::ToBase64String($to.ToArray())
'лист'
for ($i = 0; $i -lt $text.Length; $i += 4000) { $text.Substring($i, [Math]::Min(4000, $text.Length - $i)) }
'конец'
