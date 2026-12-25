# Снимки настоящих окон. Отладочная сборка живёт за краем экрана (OSTROVOK_QUIET), просьбы получает через WM_COPYDATA,
# картинку отдаёт PrintWindow. Страницы рисуют и тесты (film.rs), но только здесь видно окно целиком: стекло, тень, сборку слоёв.
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Win {
  [StructLayout(LayoutKind.Sequential)] public struct Data { public IntPtr id; public int size; public IntPtr at; }
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int l, t, r, b; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string name, string title);
  [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr h, uint m, IntPtr w, ref Data d, uint how, uint wait, out IntPtr said);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint how);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr how);
  public static bool Say(IntPtr h, string text) {
    var d = new Data { id = (IntPtr)9, size = text.Length * 2, at = Marshal.StringToHGlobalUni(text) };
    IntPtr said;
    SendMessageTimeoutW(h, 0x4A, IntPtr.Zero, ref d, 2, 5000, out said);
    Marshal.FreeHGlobal(d.at);
    return said != IntPtr.Zero;
  }
}
'@
[void][Win]::SetProcessDpiAwarenessContext([IntPtr](-4))
New-Item -ItemType Directory -Force $Out | Out-Null
$env:OSTROVOK_QUIET = '1'
$env:OSTROVOK_SCALE = '2'
# своя папка: настроек там нет, и писать в чужие незачем
$env:LOCALAPPDATA = Join-Path $Out 'home'
New-Item -ItemType Directory -Force $env:LOCALAPPDATA | Out-Null

function Open-Window([string]$How, [string]$Class) {
  $script:run = Start-Process $Exe -ArgumentList $How -PassThru
  foreach ($n in 1..100) {
    Start-Sleep -Milliseconds 200
    $script:win = [Win]::FindWindowW($Class, [NullString]::Value)
    if ($script:win -ne [IntPtr]::Zero) { Start-Sleep 2; return }
    if ($script:run.HasExited) { throw "$How закрылся сам, код $($script:run.ExitCode)" }
  }
  throw "$How не открыл окна"
}

function Close-Window { if (-not $script:run.HasExited) { $script:run.Kill(); $script:run.WaitForExit() } }

function Say($What) {
  if (-not [Win]::Say($script:win, ($What | ConvertTo-Json -Compress -Depth 9))) { throw "Окно не слышит: $($What | ConvertTo-Json -Compress)" }
}

function Feed($What) { Say @{ do = 'feed'; m = $What } }

function Shot([string]$Name, [double]$Wait = 1.5) {
  Start-Sleep -Milliseconds ($Wait * 1000)
  $r = New-Object Win+Rect
  [void][Win]::GetWindowRect($script:win, [ref]$r)
  $b = New-Object System.Drawing.Bitmap ($r.r - $r.l), ($r.b - $r.t)
  $g = [System.Drawing.Graphics]::FromImage($b)
  $dc = $g.GetHdc()
  # 2: окно целиком вместе с тем, что собрал DirectComposition
  $ok = [Win]::PrintWindow($script:win, $dc, 2)
  $g.ReleaseHdc($dc)
  # одноцветная картинка: Windows ничего не отдала
  $c = @{}
  foreach ($x in 1..40) { foreach ($y in 1..40) { $c[$b.GetPixel([int](($b.Width - 1) * $x / 41), [int](($b.Height - 1) * $y / 41)).ToArgb()] = 1 } }
  $b.Save((Join-Path $Out "$Name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
  "$Name`: $($b.Width)x$($b.Height), PrintWindow $ok, цветов $($c.Count)"
  $g.Dispose(); $b.Dispose()
  if ($c.Count -lt 3) { $script:empty += $Name }
}

$script:empty = @()

# островок
Open-Window '--isle' 'OstrovokIsle'
Say @{ do = 'back'; c = 0x384868FF }
Say @{ do = 'time'; at = '2026-12-25T14:05:00' }
$now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
Feed @{ t = 'keeps'; k = 'pet.id'; v = 'cat' }
Feed @{ t = 'keeps'; k = 'sky'; v = @{ on = $true; auto = $true } }
Feed @{ t = 'keeps'; k = 'rings'; v = @('cpu', 'ram', 'net') }
Feed @{ t = 'sys'; cpu = 30; ram = 50; batt = 80; ac = $true }
Feed @{ t = 'sense'; temp = 61; gpu = 40; fan = 35; vram = 52; disk = 47; net = @(12.4, 0.3) }
Feed @{ t = 'mouse'; v = 60; name = 'MX' }
Feed @{ t = 'vol'; v = 45 }
Feed @{ t = 'bright'; v = 70 }
Shot 'isle-idle'
$wet = 0..9 | ForEach-Object { , @(($now + $_ * 15 * 60000), @(0, 0, 0.4, 1.2, 2.4, 1.6, 0.6, 0, 0, 0)[$_], 61) }
$sky = @{ t = 'sky'; state = 'ok'; v = 9; feel = 7; code = 3; day = $true; wind = 4; place = 'Oslo'; at = $now; wet = $wet
  hours = @(15..22 | ForEach-Object { @{ h = $_; v = 24 - $_; code = @(3, 61, 63, 61, 2, 1, 0, 0)[$_ - 15]; day = $_ -lt 18 } })
  days = @(4..6 | ForEach-Object { @{ d = $_; max = 9; min = 3; code = 61 } }) + @(0..2 | ForEach-Object { @{ d = $_; max = 7; min = 1; code = $_ } }) }
Feed $sky
Shot 'isle-sky-soon'
Say @{ do = 'move'; x = 0; y = 12 }
Shot 'isle-near'
Say @{ do = 'down'; x = 0; y = 12 }
Say @{ do = 'up'; x = 0; y = 12 }
Shot 'isle-open'
# номера страниц: порядок `TABS` в src/isle/mod.rs. Сначала язык самой Windows, потом другой: его выбирают в настройках
function Pages([string]$Tongue) {
  foreach ($p in @(@(0, 'start'), @(1, 'home'), @(3, 'timer'), @(4, 'shelf'), @(5, 'notes'), @(6, 'settings'))) {
    Say @{ do = 'tap'; key = 'tab'; n = $p[0] }
    Shot "isle-$Tongue-$($p[1])"
  }
}
Pages 'own'
# строка языка в конце списка: сначала прокрутить
Say @{ do = 'to'; key = 'to'; n = 9 }
Say @{ do = 'wheel'; d = -1200 }
Shot 'isle-own-settings-end'
Say @{ do = 'tap'; key = 'lang'; n = 1 }
Pages 'ru'
foreach ($p in @(@(7, 'look'), @(8, 'pet'), @(9, 'wall'), @(10, 'bar'), @(11, 'alerts'), @(16, 'mods'))) {
  Say @{ do = 'tap'; key = 'to'; n = $p[0] }
  Shot "isle-ru-set-$($p[1])"
  Say @{ do = 'tap'; key = 'tab'; n = 6 }
  Start-Sleep 1
}
Close-Window

# док
Open-Window '--bar' 'OstrovokBar'
Say @{ do = 'back'; c = 0x384868FF }
Say @{ do = 'clock'; at = '2026-12-25T14:05:00' }
Say @{ do = 'pics'; ids = @('a', 'b', 'c') }
Feed @{ t = 'names'; map = @{ a = 'Paint'; b = 'Word'; c = 'Notepad' } }
Feed @{ t = 'keep'; pins = @('a', 'b', 'c'); look = @{}; dock = @{ tools = $true } }
Feed @{ t = 'run'; list = @(, @{ h = 1; title = 'Picture'; key = 'a'; name = 'Paint' }); alive = @(, 'a'); tray = @(); front = 1; lang = 'EN' }
Feed @{ t = 'vol'; v = 40; mute = $false }
# док прячется сам: выезжает к курсору и стоит, пока тот над ним
Feed @{ t = 'hover'; on = $true; x = 750; y = 480 }
Shot 'bar'
Close-Window

# диспетчер
Open-Window '--tasks' 'OstrovokManager'
Shot 'tasks' 4
Close-Window

Remove-Item -Recurse -Force $env:LOCALAPPDATA -ErrorAction SilentlyContinue
if ($script:empty) { throw "Пустые снимки: $($script:empty -join ', ')" }
