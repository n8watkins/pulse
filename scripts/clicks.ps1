# Clicks Pulse's tiles with real mouse input and checks what each click did.
# For GitHub-hosted Windows runners only: it moves the mouse, clicks and takes
# the foreground, so it refuses to run anywhere else (GITHUB_ACTIONS unset).
#
# Each case starts a test copy (its own PULSE_SETTINGS_DIR and
# PULSE_INSTANCE_NAME, the sample readings, the dark theme) shown with
# PULSE_SHOW=1, which shows the panel without activating it: the first click
# also has to activate the window (the tray and the shortcut show it already
# active, the easier case). The mouse is moved and clicked with SendInput at
# the tile's place on the screen; the tiles are found by their colored
# squares, with offsets from that square taken from panel.slint.
#
# After every click a picture of the panel is saved and checked:
#   - one click on a tile or compact footer figure opens its card (the tile
#     takes the open color) and one more closes it, from the very first click;
#   - no focus ring (Theme.focus) is left on anything that was clicked;
#   - a top card (Processor, Memory) opened, with its More opened and closed
#     again, or opened while a bottom card was open, starts at its top: the
#     area under the tiles is not scrolled (the tile's bottom corners are
#     square only then) and the More row is back where it was;
#   - an open top card is joined to its tile in both themes (square tile
#     corners, the joiner right under the tile, the card's corner there
#     square), also when the list was scrolled with the wheel before the
#     card opened and after the open card was scrolled away and back;
#   - the alert line sits on the title row, a click opens its list of
#     problems, a click elsewhere closes it and a problem's link opens its
#     card;
#   - a tip never swallows or delays a click: with the Network tile's icon
#     tip on show one click opens the card, and a click on the footer's keys
#     takes their tip away, leaving no focus ring;
#   - a star in the Drives or Graphics card toggles on one click and leaves
#     the card open, with no focus ring; the last filled star stays filled;
#   - one click on the WSL row opens the WSL card under it with no focus
#     ring, its More opens and closes back to the card's top, and one more
#     click on the row closes it.
#
# Writes <Out>\<case>\NN-<step>.png, <Out>\results.json and a summary; with
# -Strict the exit code is 1 when any check failed.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\clicks.ps1 `
#     -Exe <pulse-native.exe> -Out <folder> [-Strict]
param(
  [Parameter(Mandatory)] [string]$Exe,
  [Parameter(Mandatory)] [string]$Out,
  [switch]$Strict,
  [int]$WaitMs = 900
)
$ErrorActionPreference = "Stop"
if ($env:GITHUB_ACTIONS -ne "true") {
  Write-Output "clicks.ps1 moves the mouse and clicks: it runs on GitHub-hosted runners only."
  exit 2
}
New-Item -ItemType Directory -Force $Out | Out-Null
$out = (Resolve-Path $Out).Path
$copy = Join-Path $out "pulse-click-copy.exe"
Copy-Item (Resolve-Path $Exe).Path $copy -Force

Add-Type -AssemblyName System.Drawing
Add-Type -ReferencedAssemblies System.Drawing @"
using System; using System.Drawing; using System.Drawing.Imaging;
using System.Runtime.InteropServices; using System.Text; using System.Collections.Generic;
public static class U {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] struct MOUSEINPUT { public int dx, dy; public uint data, flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Sequential)] struct INPUT { public uint type; public MOUSEINPUT mi; }
  public delegate bool EnumProc(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] static extern uint SendInput(uint n, INPUT[] i, int size);
  [DllImport("user32.dll")] static extern int GetSystemMetrics(int i);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr p);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();

  public static IntPtr Find(uint pid) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, p) => {
      uint q; GetWindowThreadProcessId(h, out q);
      if (q == pid && IsWindowVisible(h)) {
        var s = new StringBuilder(256); GetWindowText(h, s, 256);
        if (s.ToString() == "Pulse") { found = h; return false; }
      }
      return true;
    }, IntPtr.Zero);
    return found;
  }

  // Real mouse input: an absolute move over the whole virtual screen, a pause
  // (the hover the user's pointer makes), then a press and a release.
  static uint Send(int x, int y, uint flags) {
    int vx = GetSystemMetrics(76), vy = GetSystemMetrics(77), vw = GetSystemMetrics(78), vh = GetSystemMetrics(79);
    var i = new INPUT[1];
    i[0].type = 0;
    i[0].mi.dx = (int)Math.Round((x - vx) * 65535.0 / Math.Max(1, vw - 1));
    i[0].mi.dy = (int)Math.Round((y - vy) * 65535.0 / Math.Max(1, vh - 1));
    i[0].mi.flags = flags | 0x8000 | 0x4000; // ABSOLUTE | VIRTUALDESK
    return SendInput(1, i, Marshal.SizeOf(typeof(INPUT)));
  }
  public static uint Click(int x, int y) {
    uint n = Send(x, y, 0x0001); // MOVE
    System.Threading.Thread.Sleep(150);
    n += Send(x, y, 0x0002); // LEFTDOWN
    System.Threading.Thread.Sleep(60);
    n += Send(x, y, 0x0004); // LEFTUP
    return n;
  }
  public static uint Move(int x, int y) { return Send(x, y, 0x0001); }
  // Real wheel input at (x, y): that many notches, down when positive (120
  // each, as one click of a mouse wheel), a short pause between them.
  public static uint Wheel(int x, int y, int notches) {
    uint n = Send(x, y, 0x0001);
    System.Threading.Thread.Sleep(150);
    for (int k = 0; k < Math.Abs(notches); k++) {
      var i = new INPUT[1];
      i[0].type = 0;
      i[0].mi.data = unchecked((uint)(notches > 0 ? -120 : 120));
      i[0].mi.flags = 0x0800; // WHEEL, at the pointer
      n += SendInput(1, i, Marshal.SizeOf(typeof(INPUT)));
      System.Threading.Thread.Sleep(80);
    }
    return n;
  }

  // A picture of what is on the screen in the window's rectangle.
  public class Shot {
    public int W, H, L, T; public int[] Px;
    public int At(int x, int y) { if (x < 0 || y < 0 || x >= W || y >= H) return 0; return Px[y * W + x]; }
  }
  public static Shot Grab(IntPtr h, string png) {
    RECT r; GetWindowRect(h, out r);
    int w = r.R - r.L, hh = r.B - r.T;
    using (var bmp = new Bitmap(w, hh, PixelFormat.Format32bppArgb)) {
      using (var g = Graphics.FromImage(bmp)) g.CopyFromScreen(r.L, r.T, 0, 0, new Size(w, hh));
      if (png != null) bmp.Save(png, ImageFormat.Png);
      var d = bmp.LockBits(new Rectangle(0, 0, w, hh), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
      var s = new Shot { W = w, H = hh, L = r.L, T = r.T, Px = new int[w * hh] };
      for (int y = 0; y < hh; y++) Marshal.Copy(d.Scan0 + y * d.Stride, s.Px, y * w, w);
      bmp.UnlockBits(d);
      return s;
    }
  }
  public static int Diff(int a, int b) {
    int dr = Math.Abs(((a >> 16) & 255) - ((b >> 16) & 255));
    int dg = Math.Abs(((a >> 8) & 255) - ((b >> 8) & 255));
    int db = Math.Abs((a & 255) - (b & 255));
    return Math.Max(dr, Math.Max(dg, db));
  }
  // The top-left of the first n x n block of one color, reading from the top.
  public static int[] Square(Shot s, int color, int n, int tol, int y0) {
    for (int y = Math.Max(0, y0); y + n <= s.H; y++)
      for (int x = 0; x + n <= s.W; x++) {
        bool ok = true;
        for (int j = 0; j < n && ok; j++) for (int i = 0; i < n && ok; i++) if (Diff(s.At(x + i, y + j), color) > tol) ok = false;
        if (ok) return new int[] { x, y };
      }
    return null;
  }
  public static int Count(Shot s, int color, int tol, int x0, int y0, int x1, int y1) {
    int n = 0;
    for (int y = y0; y <= y1; y++) for (int x = x0; x <= x1; x++) if (Diff(s.At(x, y), color) <= tol) n++;
    return n;
  }
  // Pixels that differ by more than tol between two pictures, in a box.
  public static int Changed(Shot a, Shot b, int tol, int x0, int y0, int x1, int y1) {
    int n = 0;
    for (int y = y0; y <= y1; y++) for (int x = x0; x <= x1; x++) if (Diff(a.At(x, y), b.At(x, y)) > tol) n++;
    return n;
  }
  // The last row, going down from y0 at column x, that is still `color`.
  public static int RunDown(Shot s, int x, int y0, int color, int tol) {
    int y = y0;
    while (y + 1 < s.H && Diff(s.At(x, y + 1), color) <= tol) y++;
    return y;
  }
  // Where the band [x0, x1] x [ty, ty + th) of `a` is found again in `b`,
  // searching rows y0..y1: the top row and the mean difference there.
  public static double[] Match(Shot a, Shot b, int x0, int x1, int ty, int th, int y0, int y1) {
    double best = double.MaxValue; int at = -1;
    for (int y = Math.Max(0, y0); y <= y1 && y + th <= b.H; y++) {
      long sum = 0;
      for (int j = 0; j < th; j++) for (int x = x0; x <= x1; x++) sum += Diff(a.At(x, ty + j), b.At(x, y + j));
      double m = (double)sum / (th * (x1 - x0 + 1));
      if (m < best) { best = m; at = y; }
    }
    return new double[] { at, best };
  }
}
"@
[void][U]::SetProcessDPIAware()

# Theme colors (dark), from `Theme` in apps/native/ui/panel.slint.
function C($hex) { return [int]("0x" + $hex) }
$col = @{
  cpu = C "60a5fa"; mem = C "a78bfa"; gpu = C "fbbf24"; drive = C "2dd4bf"; net = C "f472b6"
  sel = C "262d2a"; focus = C "7dd3fc"; bg = C "0d0f0e"; ink = C "f1f4f2"
}
# Per kind of tile, in logical px from its colored square: where the tile
# starts, its size, where its background is sampled and where it is clicked.
$kinds = @{
  hero = @{ ox = 10; oy = 13; w = 175; h = 118; sx = 4; sy = 50; cx = 88; cy = 45; r = 14 }
  mini = @{ ox = 9; oy = 9; w = 177; h = 49; sx = 4; sy = 30; cx = 60; cy = 25; r = 10 }
  tile = @{ ox = 9; oy = 12; w = 100; h = 83; sx = 4; sy = 40; cx = 40; cy = 40; r = 12 }
  # The compact panel's small tiles (round 11): the square 6, 8 in a 40 px
  # tile; the background sampled in its padding, under the square.
  cell = @{ ox = 6; oy = 8; w = 116; h = 40; sx = 3; sy = 33; cx = 40; cy = 28; r = 8 }
}
$results = New-Object System.Collections.ArrayList
$script:fails = 0

function Check($case, $step, $what, $ok, $detail) {
  [void]$results.Add([ordered]@{ case = $case; step = $step; check = $what; pass = [bool]$ok; detail = $detail })
  if (-not $ok) { $script:fails++ }
  Write-Output ("  {0} {1}: {2} ({3})" -f ($(if ($ok) { "PASS" } else { "FAIL" })), $step, $what, $detail)
}

function Start-Panel($case, $view, $extra = @{}) {
  $dir = Join-Path $out "settings\$case"
  New-Item -ItemType Directory -Force $dir | Out-Null
  $envs = @{
    PULSE_SAMPLE = "1"; PULSE_SHOW = "1"; PULSE_THEME = "dark"; PULSE_VIEW = $view; PULSE_GPUS = "1"
    PULSE_SETTINGS_DIR = $dir; PULSE_INSTANCE_NAME = "Pulse-clicks-" + [guid]::NewGuid().ToString("N")
    PULSE_AUTOSTART_NAME = "Pulse-clicks-test"
  }
  foreach ($k in $extra.Keys) { $envs[$k] = $extra[$k] }
  foreach ($k in $envs.Keys) { Set-Item "env:$k" $envs[$k] }
  try { $p = Start-Process $copy -PassThru } finally { foreach ($k in $envs.Keys) { Remove-Item "env:$k" -ErrorAction SilentlyContinue } }
  $h = [IntPtr]::Zero
  $end = (Get-Date).AddSeconds(45)
  while ((Get-Date) -lt $end -and $h -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 200; $h = [U]::Find([uint32]$p.Id) }
  if ($h -eq [IntPtr]::Zero) { throw "no Pulse window for $case" }
  # Settle: the first readings, fonts and the sample history drawn.
  Start-Sleep -Seconds 5
  # The pointer away from the panel, as when the tray or the shortcut opened it.
  [void][U]::Move(5, 5)
  Start-Sleep -Milliseconds 300
  $s = [double][U]::GetDpiForWindow($h) / 96.0
  return @{ proc = $p; h = $h; s = $s; case = $case; n = 0; dir = (New-Item -ItemType Directory -Force (Join-Path $out $case)).FullName }
}

function Stop-Panel($pn) {
  if ($pn.proc -and -not $pn.proc.HasExited) { Stop-Process -Id $pn.proc.Id -Force -ErrorAction SilentlyContinue }
  try { Wait-Process -Id $pn.proc.Id -Timeout 10 -ErrorAction SilentlyContinue } catch {}
}

function Shot($pn, $step) {
  $pn.n = $pn.n + 1
  $png = Join-Path $pn.dir ("{0:d2}-{1}.png" -f $pn.n, $step)
  return [U]::Grab($pn.h, $png)
}

# Finds a tile by its colored square: the top tiles below the header, the
# expanded bottom ones in the panel's last 180 px and the compact small
# tiles in its last 60 (below the list, whose app icons are colored squares
# too).
function Locate($pn, $shot, $name, $kind) {
  $k = $kinds[$kind]; $s = $pn.s
  $y0 = $(if ($kind -eq "hero" -or $kind -eq "mini") { [int](36 * $s) } elseif ($kind -eq "cell") { $shot.H - [int](60 * $s) } else { $shot.H - [int](180 * $s) })
  $sq = [U]::Square($shot, $col[$name], [int][math]::Max(3, [math]::Floor(4 * $s)), 6, $y0)
  if ($null -eq $sq) { return $null }
  return @{
    kind = $kind; name = $name
    x = $sq[0] - [int]($k.ox * $s); y = $sq[1] - [int]($k.oy * $s)
    w = [int]($k.w * $s); h = [int]($k.h * $s)
  }
}
function P($pn, $t, $lx, $ly) { return @([int]($t.x + $lx * $pn.s), [int]($t.y + $ly * $pn.s)) }

function ClickTile($pn, $shot, $t) {
  $k = $kinds[$t.kind]; $p = P $pn $t $k.cx $k.cy
  $n = [U]::Click($shot.L + $p[0], $shot.T + $p[1])
  Start-Sleep -Milliseconds $WaitMs
  return $n
}

function IsOpen($pn, $shot, $t) {
  $k = $kinds[$t.kind]; $p = P $pn $t $k.sx $k.sy
  return ([U]::Diff($shot.At($p[0], $p[1]), $col.sel) -le 3)
}
function RingPixels($pn, $shot, $t) {
  return [U]::Count($shot, $col.focus, 24, $t.x - 2, $t.y - 2, $t.x + $t.w + 1, $t.y + $t.h + 1)
}
# A top tile's bottom corners are square only while its card is joined to it:
# open, with the area under the tiles not scrolled (`joined` in panel.slint).
function Joined($pn, $shot, $t) {
  $p = P $pn $t 1 ($kinds[$t.kind].h - 1)
  return ([U]::Diff($shot.At($p[0], $p[1]), $col.sel) -le 3)
}

# One tile: the first click after the panel opens opens its card, the next
# one closes it, and no ring is left either time.
function Case-Toggle($view, $name, $kind) {
  $case = "$view-$name-toggle"
  Write-Output "$case"
  $pn = Start-Panel $case $view
  try {
    $shot = Shot $pn "shown"
    $t = Locate $pn $shot $name $kind
    if ($null -eq $t) { Check $case "shown" "the $name tile is on the panel" $false "no square of its color"; return }
    $sent = ClickTile $pn $shot $t
    $shot = Shot $pn "click-1"
    Check $case "click 1" "SendInput took the clicks" ($sent -eq 3) "$sent of 3 events"
    Check $case "click 1" "one click opens the $name card" (IsOpen $pn $shot $t) "tile color at its sample point"
    $ring = RingPixels $pn $shot $t
    Check $case "click 1" "no focus ring after a mouse click" ($ring -lt 8) "$ring focus-colored pixels"
    [void](ClickTile $pn $shot $t)
    $shot = Shot $pn "click-2"
    Check $case "click 2" "one more click closes it" (-not (IsOpen $pn $shot $t)) "tile color at its sample point"
    $ring = RingPixels $pn $shot $t
    Check $case "click 2" "no focus ring after a mouse click" ($ring -lt 8) "$ring focus-colored pixels"
  } finally { Stop-Panel $pn }
}

# Clicks a tile until its card is open (at most twice), for the cases below
# that are about what happens next; says how many clicks it took.
function OpenWith($pn, $shot, $t, $tag) {
  for ($i = 1; $i -le 2; $i++) {
    [void](ClickTile $pn $shot $t)
    $shot = Shot $pn "$tag-click-$i"
    if (IsOpen $pn $shot $t) { return @{ shot = $shot; clicks = $i } }
  }
  return @{ shot = $shot; clicks = 0 }
}

# A top card's More opened and closed again: the card starts at its top.
function Case-More($view, $name) {
  $kind = $(if ($view -eq "compact") { "mini" } else { "hero" })
  $pad = $(if ($view -eq "compact") { 8 } else { 10 })
  $case = "$view-$name-more"
  Write-Output "$case"
  $pn = Start-Panel $case $view
  try {
    $shot = Shot $pn "shown"
    $t = Locate $pn $shot $name $kind
    if ($null -eq $t) { Check $case "shown" "the $name tile is on the panel" $false "no square"; return }
    $o = OpenWith $pn $shot $t "open"
    Check $case "open" "the $name card opens" ($o.clicks -gt 0) "$($o.clicks) click(s)"
    if ($o.clicks -eq 0) { return }
    $shot = $o.shot
    # The card's bottom: down its left padding (the card color), 4 px in from
    # the panel's side margin, from 8 px into its body (under the joiner).
    # The rounded corner ends that column a few px above the real bottom.
    $margin = $(if ($view -eq "compact") { 9 } else { 11 })
    $bottom = [U]::RunDown($shot, [int](($margin + 4) * $pn.s), [int]($t.y + $t.h + 16 * $pn.s), $col.sel, 3)
    $rowC = [int]($bottom - ($pad + 10) * $pn.s)
    # The row's band from its bold "More" (past the chevron, which turns when
    # More opens) through its label: a band without "More" can match any
    # mostly empty band of the card.
    $x0 = [int](($margin + 29) * $pn.s); $x1 = [int](($margin + 230) * $pn.s)
    $th = [int](18 * $pn.s); $ty = $rowC - [int]($th / 2)
    $before = $shot
    [void][U]::Click($shot.L + [int](($margin + 45) * $pn.s), $shot.T + $rowC)
    Start-Sleep -Milliseconds ($WaitMs + 400)
    $shot = Shot $pn "more-open"
    $top = [int]($t.y + $t.h)
    $m = [U]::Match($before, $shot, $x0, $x1, $ty, $th, $top, $shot.H - $th)
    Check $case "More opened" "the More row is found again" ($m[1] -lt 30) ("at y {0}, mean difference {1:n1}" -f $m[0], $m[1])
    $rowC2 = [int]($m[0] + $th / 2)
    [void][U]::Click($shot.L + [int](($margin + 45) * $pn.s), $shot.T + $rowC2)
    Start-Sleep -Milliseconds ($WaitMs + 400)
    $shot = Shot $pn "more-closed"
    $m2 = [U]::Match($before, $shot, $x0, $x1, $ty, $th, $top, $shot.H - $th)
    Check $case "More closed" "the card starts at its top (the area under the tiles is not scrolled)" (Joined $pn $shot $t) "tile corner"
    Check $case "More closed" "the More row is back where it was" ([math]::Abs($m2[0] - $ty) -le 2) ("at y {0}, was {1}" -f $m2[0], $ty)
  } finally { Stop-Panel $pn }
}

# A top card opened while a bottom card is open starts at its top.
function Case-Switch($view, $name, $low, $lowKind) {
  $kind = $(if ($view -eq "compact") { "mini" } else { "hero" })
  $case = "$view-$low-then-$name"
  Write-Output "$case"
  $pn = Start-Panel $case $view
  try {
    $shot = Shot $pn "shown"
    $lt = Locate $pn $shot $low $lowKind
    $t = Locate $pn $shot $name $kind
    if ($null -eq $lt -or $null -eq $t) { Check $case "shown" "both tiles are on the panel" $false "no square"; return }
    $o = OpenWith $pn $shot $lt "low"
    Check $case "open $low" "the $low card opens" ($o.clicks -gt 0) "$($o.clicks) click(s)"
    $o = OpenWith $pn $o.shot $t "top"
    Check $case "open $name" "the $name card opens" ($o.clicks -gt 0) "$($o.clicks) click(s)"
    if ($o.clicks -eq 0) { return }
    Check $case "open $name" "the card starts at its top" (Joined $pn $o.shot $t) "tile corner"
  } finally { Stop-Panel $pn }
}

# A top card (Processor, Memory) is joined to its tile as round 11 draws it
# (and as the bottom cards are): the tile's bottom corners square, an 8 px
# joiner of the tile's width in the open color right under it, the gap beside
# the tile left as the panel's background, and the card's corner under the
# tile square. Checked in both themes: right after the panel opens, after the
# list under the tiles was scrolled and the card opened then (it opens at the
# top), and after the open card was scrolled away and back (the tile rounds
# its corners while the card is away).
function Case-Join($view, $name, $theme) {
  $kind = $(if ($view -eq "compact") { "mini" } else { "hero" })
  $case = "$view-$name-join-$theme"
  Write-Output "$case"
  $pal = $(if ($theme -eq "light") {
      @{ cpu = C "2563eb"; mem = C "7c3aed"; sel = C "e8ebe9"; bg = C "ffffff" }
    } else { @{ cpu = $col.cpu; mem = $col.mem; sel = $col.sel; bg = $col.bg } })
  $pn = Start-Panel $case $view @{ PULSE_THEME = $theme }
  try {
    $s = $pn.s
    $shot = Shot $pn "shown"
    $k = $kinds[$kind]
    $sq = [U]::Square($shot, $pal[$name], [int][math]::Max(3, [math]::Floor(4 * $s)), 6, [int](36 * $s))
    if ($null -eq $sq) { Check $case "shown" "the $name tile is on the panel" $false "no square of its color"; return }
    $t = @{ kind = $kind; name = $name; x = $sq[0] - [int]($k.ox * $s); y = $sq[1] - [int]($k.oy * $s); w = [int]($k.w * $s); h = [int]($k.h * $s) }
    $isSel = { param($sh, $x, $y) [U]::Diff($sh.At($x, $y), $pal.sel) -le 3 }
    # The square's rounded corner puts its first whole block a px or two in
    # from its edge, so the tile's own edges are measured once it is open:
    # along a row near its bottom, out from the square, while in the open color.
    $edges = {
      param($sh)
      $ry = $t.y + $t.h - [int](4 * $s)
      $l = $sq[0]; while ($l -gt 0 -and (& $isSel $sh ($l - 1) $ry)) { $l-- }
      $r = $sq[0]; while ($r -lt $sh.W - 1 -and (& $isSel $sh ($r + 1) $ry)) { $r++ }
      return @($l, $r)
    }
    $bottom = $t.y + $t.h
    $join = [int](8 * $s)
    # The checks of one picture with the card open at its top.
    $joined = {
      param($sh, $step)
      $c1 = & $isSel $sh ($t.x + 1) ($bottom - 1)
      $c2 = & $isSel $sh ($t.x + $t.w - 2) ($bottom - 1)
      Check $case $step "the tile's bottom corners are square" ($c1 -and $c2) "left $c1, right $c2"
      $area = ($t.w - 2) * $join
      $n = [U]::Count($sh, $pal.sel, 3, $t.x + 1, $bottom, $t.x + $t.w - 2, $bottom + $join - 1)
      Check $case $step "the joiner fills the tile's width right under it, no gap" ($n -ge [int]($area * 0.98)) "$n of $area pixels in the open color"
      # Beside the tile: the 8 px between the tiles, mid-way down the joiner.
      $gx = $(if ($name -eq "cpu") { $t.x + $t.w + [int](4 * $s) } else { $t.x - [int](4 * $s) })
      $gy = $bottom + [int](4 * $s)
      $gap = [U]::Diff($sh.At($gx, $gy), $pal.bg) -le 3
      $body = & $isSel $sh $gx ($bottom + $join + [int](3 * $s))
      Check $case $step "the joiner is only the tile's width, the card starts under it" ($gap -and $body) "background beside the joiner $gap, card under it $body"
      # The card's corner under the tile: its first row reaches the card's edge.
      $ex = $(if ($name -eq "cpu") { $t.x } else { $t.x + $t.w - 1 })
      $corner = & $isSel $sh $ex ($bottom + $join)
      Check $case $step "the card's corner under the tile is square" $corner "open color at the card's edge"
    }
    # The list's band under the tiles, to see whether a wheel turn moved it.
    $band = @([int](20 * $s), ($bottom + [int](40 * $s)), [int](360 * $s), ($bottom + [int](200 * $s)))
    $moved = { param($a, $b) [U]::Changed($a, $b, 30, $band[0], [math]::Min($band[1], $a.H - 1), $band[2], [math]::Min($band[3], $a.H - 1)) }
    $wheelAt = @(($shot.L + [int](190 * $s)), ($shot.T + $bottom + [int](120 * $s)))

    # 1. Opened right away.
    [void][U]::Click($shot.L + $t.x + [int]($k.cx * $s), $shot.T + $t.y + [int]($k.cy * $s))
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "open"
    if (-not (& $isSel $shot ($t.x + [int]($k.sx * $s)) ($t.y + [int]($k.sy * $s)))) { Check $case "open" "one click opens the $name card" $false "tile color"; return }
    $e = & $edges $shot
    $w = $e[1] - $e[0] + 1
    Check $case "open" "the open tile is found whole" ([math]::Abs($w - $t.w) -le 2) "x $($e[0]) to $($e[1]), $w px wide, $($t.w) expected"
    $t.x = $e[0]; $t.w = $w
    & $joined $shot "open"
    # Closed again, the list scrolled down, then the card opened.
    [void][U]::Click($shot.L + $t.x + [int]($k.cx * $s), $shot.T + $t.y + [int]($k.cy * $s))
    Start-Sleep -Milliseconds $WaitMs
    $before = Shot $pn "closed"
    [void][U]::Wheel($wheelAt[0], $wheelAt[1], 3)
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "list-scrolled"
    $m = & $moved $before $shot
    if ($view -eq "expanded") {
      Check $case "list scrolled" "the wheel scrolls the list under the tiles" ($m -ge [int](400 * $s * $s)) "$m pixels changed"
    } else { Write-Output "  note: the compact list moved $m pixels on the wheel" }
    [void][U]::Click($shot.L + $t.x + [int]($k.cx * $s), $shot.T + $t.y + [int]($k.cy * $s))
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "open-after-scroll"
    & $joined $shot "opened after a scroll"
    # The open card scrolled away: the tile rounds its corners (nothing to
    # join); scrolled back to the top, it is joined again.
    $before = $shot
    [void][U]::Wheel($wheelAt[0], $wheelAt[1], 2)
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "card-scrolled"
    if ((& $moved $before $shot) -ge [int](400 * $s * $s)) {
      $c1 = & $isSel $shot ($t.x + 1) ($bottom - 1)
      Check $case "card scrolled" "scrolled away, the tile rounds its bottom corners" (-not $c1) "corner in the open color $c1"
    } else { Write-Output "  note: the open card does not scroll here" }
    [void][U]::Wheel($wheelAt[0], $wheelAt[1], -6)
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "card-back"
    & $joined $shot "scrolled back to the top"
  } finally { Stop-Panel $pn }
}

# The alert line on the title row (several problems: memory, C: errors, D:
# almost full): a click opens the list of every problem, a click elsewhere
# only closes it, and a problem's link opens its card.
function Case-Alerts($view) {
  $case = "$view-alerts"
  Write-Output "$case"
  $pn = Start-Panel $case $view @{ PULSE_DRIVES = "2"; PULSE_WARN = "1" }
  try {
    $s = $pn.s
    $warn = C "ff9b6b"
    $shot = Shot $pn "shown"
    # The line's dot: the first warning-colored block on the title row.
    $dot = [U]::Square($shot, $warn, [int][math]::Max(3, [math]::Floor(4 * $s)), 10, 0)
    $onRow = ($null -ne $dot) -and ($dot[1] -lt [int](40 * $s))
    Check $case "shown" "the alert line is on the title row" $onRow ($(if ($dot) { "dot at $($dot[0]),$($dot[1])" } else { "no dot" }))
    if (-not $onRow) { return }
    $g = AlertGeo $view
    [void][U]::Click($shot.L + $dot[0] + [int](30 * $s), $shot.T + $dot[1] + [int](3 * $s))
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "line-clicked"
    $st = AlertState $pn $shot $view
    Check $case "line clicked" "one click opens the list of problems" $st.open $st.detail
    # A click on the panel away from the list (the bottom tiles) only closes it.
    [void][U]::Click($shot.L + [int](60 * $s), $shot.T + $shot.H - [int](70 * $s))
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "clicked-away"
    $st = AlertState $pn $shot $view
    Check $case "clicked away" "a click elsewhere closes the list" $st.closed $st.detail
    $mem = Locate $pn $shot "mem" $(if ($view -eq "compact") { "mini" } else { "hero" })
    # The first row's link, "Open Memory", at the row's right end.
    [void][U]::Click($shot.L + $dot[0] + [int](30 * $s), $shot.T + $dot[1] + [int](3 * $s))
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "line-clicked-again"
    [void][U]::Click($shot.L + [int]($g.linkX * $s), $shot.T + [int]($g.row1Y * $s))
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "link-clicked"
    $st = AlertState $pn $shot $view
    Check $case "link clicked" "the link closes the list" $st.closed $st.detail
    if ($null -ne $mem) { Check $case "link clicked" "the link opens the Memory card" (IsOpen $pn $shot $mem) "Memory tile color" }
  } finally { Stop-Panel $pn }
}

# The alert list as a layer of its own (`AlertLayer` in panel.slint): while
# it is open the panel under it is dimmed by a scrim, and the list has a
# header on its raised surface. Places in logical px from panel.slint: the
# list is `inset` in from the sides (11 expanded, 9 compact) at `alert-list-y`
# (43, 37); its header is 38 px under a 1 px edge, then a 1 px rule, then
# the rows (4 px padding); a row's title line is 20 px, 10 px into the row,
# with its link at the row's right end (8 px in).
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class K {
  [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  // A real key press and release (Esc is 0x1B), to the foreground window.
  public static void Tap(byte vk) {
    keybd_event(vk, 0, 0, UIntPtr.Zero);
    System.Threading.Thread.Sleep(60);
    keybd_event(vk, 0, 2, UIntPtr.Zero);
  }
}
"@
$alertCol = @{ raised = C "171b19"; bg = C "0d0f0e" }
function AlertGeo($view) {
  $x = $(if ($view -eq "compact") { 9 } else { 11 })
  $y = $(if ($view -eq "compact") { 37 } else { 43 })
  $w = 380 - 2 * $x
  return @{
    x = $x; y = $y; w = $w
    # The first row's title line, its middle; a place on its title (well
    # left of the link) and on its link (near the link's right end).
    row1Y = $y + 1 + 38 + 1 + 4 + 10 + 10
    titleX = $x + 1 + 4 + 44 + 30
    linkX = $x + $w - 1 - 4 - 8 - 24
  }
}
# Whether the list is open: the scrim dims the panel's own color in the
# strip left of the list (away from it, under the rows of the panel), and
# the list's header shows its raised surface. Closed: the strip is the
# panel's color again.
function AlertState($pn, $shot, $view) {
  $s = $pn.s; $g = AlertGeo $view
  $x0 = [int](2 * $s); $x1 = [int](($g.x - 3) * $s); $y0 = [int](200 * $s); $y1 = $shot.H - [int](60 * $s)
  $strip = ($x1 - $x0 + 1) * ($y1 - $y0 + 1)
  $bg = [U]::Count($shot, $alertCol.bg, 2, $x0, $y0, $x1, $y1)
  $hx0 = [int](($g.x + 120) * $s); $hx1 = [int](($g.x + 250) * $s); $hy0 = [int](($g.y + 10) * $s); $hy1 = [int](($g.y + 30) * $s)
  $head = ($hx1 - $hx0 + 1) * ($hy1 - $hy0 + 1)
  $raised = [U]::Count($shot, $alertCol.raised, 2, $hx0, $hy0, $hx1, $hy1)
  $dimmed = ($bg -lt $strip * 0.1)
  return @{
    open = $dimmed -and ($raised -ge $head * 0.8)
    closed = ($bg -ge $strip * 0.9)
    scrim = $dimmed
    detail = "panel color in the side strip $bg of $strip, list surface in the header $raised of $head"
  }
}

# The layer: a real click on the line opens the list over a scrim; a real
# click on a row (on its title, not its link) opens that card and closes
# the list; a click on the scrim closes it and does nothing more (the card
# open under it stays open); Esc closes it and leaves the panel shown.
function Case-AlertLayer($view) {
  $case = "$view-alert-layer"
  Write-Output "$case"
  # Two problems: memory (opens Memory), then C: has errors (opens Drives).
  $pn = Start-Panel $case $view @{ PULSE_WARN = "1" }
  try {
    $s = $pn.s; $g = AlertGeo $view
    $shot = Shot $pn "shown"
    $dot = [U]::Square($shot, (C "ff9b6b"), [int][math]::Max(3, [math]::Floor(4 * $s)), 10, 0)
    if (($null -eq $dot) -or ($dot[1] -ge [int](40 * $s))) { Check $case "shown" "the alert line is on the title row" $false "no dot"; return }
    $st = AlertState $pn $shot $view
    Check $case "shown" "no scrim while the list is closed" $st.closed $st.detail
    $mem = Locate $pn $shot "mem" $(if ($view -eq "compact") { "mini" } else { "hero" })
    $line = @(($shot.L + $dot[0] + [int](30 * $s)), ($shot.T + $dot[1] + [int](3 * $s)))

    [void][U]::Click($line[0], $line[1])
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "line-clicked"
    $st = AlertState $pn $shot $view
    Check $case "line clicked" "one click opens the list over a scrim" $st.open $st.detail
    $ring = [U]::Count($shot, $col.focus, 24, 0, 0, $shot.W - 1, [int](($g.y + 140) * $s))
    Check $case "line clicked" "no focus ring after a mouse click" ($ring -lt 8) "$ring focus-colored pixels"

    # The first row (Memory), clicked on its title, not its link.
    [void][U]::Click($shot.L + [int]($g.titleX * $s), $shot.T + [int]($g.row1Y * $s))
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "row-clicked"
    $st = AlertState $pn $shot $view
    Check $case "row clicked" "a click on the row closes the list" $st.closed $st.detail
    if ($null -ne $mem) { Check $case "row clicked" "a click on the row opens its card (Memory)" (IsOpen $pn $shot $mem) "Memory tile color" }
    $ring = [U]::Count($shot, $col.focus, 24, 0, 0, $shot.W - 1, $shot.H - 1)
    Check $case "row clicked" "no focus ring after a mouse click" ($ring -lt 8) "$ring focus-colored pixels"

    [void][U]::Click($line[0], $line[1])
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "line-clicked-again"
    $st = AlertState $pn $shot $view
    Check $case "line clicked again" "the list opens again" $st.open $st.detail
    # The scrim, at the panel's bottom left (under it, the footer).
    [void][U]::Click($shot.L + [int](30 * $s), $shot.T + $shot.H - [int](18 * $s))
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "scrim-clicked"
    $st = AlertState $pn $shot $view
    Check $case "scrim clicked" "a click on the scrim closes the list" $st.closed $st.detail
    if ($null -ne $mem) { Check $case "scrim clicked" "and does nothing more: the Memory card stays open" (IsOpen $pn $shot $mem) "Memory tile color" }

    [void][U]::Click($line[0], $line[1])
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "line-clicked-third"
    $st = AlertState $pn $shot $view
    Check $case "line clicked a third time" "the list opens again" $st.open $st.detail
    [K]::Tap(0x1B)
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "esc"
    $st = AlertState $pn $shot $view
    Check $case "esc" "Esc closes the list" $st.closed $st.detail
    $shown = ([U]::Find([uint32]$pn.proc.Id) -ne [IntPtr]::Zero)
    Check $case "esc" "and leaves the panel shown" $shown "window visible: $shown"
    if ($null -ne $mem) { Check $case "esc" "and the Memory card open" (IsOpen $pn $shot $mem) "Memory tile color" }
  } finally { Stop-Panel $pn }
}

# The view button with Settings open (the owner's choice over round 11):
# it stays in the header, left of the gear, and switches the panel while
# Settings stays open; so does the sheet's View row (row 7 of the compact
# sheet), one state with the button. Settings is open while the Processor
# tile's color is nowhere on the panel (the sheet covers the tiles).
function SettingsOpen($shot) { return ([U]::Count($shot, $col.cpu, 6, 0, 0, $shot.W - 1, $shot.H - 1) -lt 5) }
# The view button's middle: 2 buttons and 4 px left of the x (`close-x`).
function ViewBtn($compact) {
  if ($compact) { return @((380 - 7 - 28 - 4 - 2 * 28 + 14), 23) }
  return @((380 - 9 - 30 - 4 - 2 * 30 + 15), 24)
}
function Case-SettingsView {
  $case = "compact-settings-view"
  Write-Output "$case"
  $pn = Start-Panel $case "compact" @{ PULSE_OPEN = "settings" }
  try {
    $shot = Shot $pn "shown"
    $h0 = $shot.H
    Check $case "shown" "Settings is open" (SettingsOpen $shot) "no Processor color on the panel"
    $b = ViewBtn $true
    ClickAt $pn $shot $b[0] $b[1]
    $shot = Shot $pn "button-expanded"
    $v = Saved $pn
    Check $case "button" "one click on the view button shows the expanded panel" ($shot.H -ge $h0 + [int](100 * $pn.s)) "height $h0 then $($shot.H)"
    Check $case "button" "with Settings still open" (SettingsOpen $shot) "no Processor color on the panel"
    Check $case "button" "the view is saved" ($v.view -eq "expanded") "saved $($v.view)"
    Check $case "button" "no focus ring after a mouse click" ((Rings $pn $shot) -lt 8) "$(Rings $pn $shot) focus-colored pixels"
    $h1 = $shot.H
    $b = ViewBtn $false
    ClickAt $pn $shot $b[0] $b[1]
    $shot = Shot $pn "button-compact"
    $v = Saved $pn
    Check $case "button again" "one more click goes back to the compact panel" ($shot.H -le $h1 - [int](100 * $pn.s)) "height $h1 then $($shot.H)"
    Check $case "button again" "with Settings still open" (SettingsOpen $shot) "no Processor color on the panel"
    Check $case "button again" "the view is saved" ($v.view -eq "compact") "saved $($v.view)"
    # The View row: Expanded, the first of two segments (the choice ends at
    # x 371; Compact is about 64 px wide, Expanded about 69).
    ClickAt $pn $shot (371 - 2 - 64 - 34) (RowY 7)
    $shot = Shot $pn "row-expanded"
    $v = Saved $pn
    Check $case "View row" "one click on Expanded shows the expanded panel" ($shot.H -ge $h0 + [int](100 * $pn.s)) "height $($shot.H)"
    Check $case "View row" "with Settings still open" (SettingsOpen $shot) "no Processor color on the panel"
    Check $case "View row" "the view is saved" ($v.view -eq "expanded") "saved $($v.view)"
    Check $case "View row" "no focus ring after a mouse click" ((Rings $pn $shot) -lt 8) "$(Rings $pn $shot) focus-colored pixels"
    # The x closes Settings on the expanded panel it left.
    ClickAt $pn $shot (380 - 9 - 15) 24
    $shot = Shot $pn "closed"
    Check $case "closed" "the x closes Settings, on the expanded panel" ((-not (SettingsOpen $shot)) -and ($shot.H -ge $h0 + [int](100 * $pn.s))) "height $($shot.H)"
  } finally { Stop-Panel $pn }
}

# Tips never swallow or delay a click: the pointer rests on the Network
# tile's icon until its tip shows (a light label over the tile in the dark
# theme), then one click there opens the Network card and takes the tip away.
# Then the same on the footer's shortcut keys, which open nothing: the click
# only takes the tip away and leaves no focus ring.
function TipPixels($shot, $x0, $y0, $x1, $y1) {
  return [U]::Count($shot, (C "f1f4f2"), 2, [math]::Max(0, $x0), [math]::Max(0, $y0), [math]::Min($shot.W - 1, $x1), [math]::Min($shot.H - 1, $y1))
}
function Case-TipClick {
  $case = "expanded-tips-click"
  Write-Output "$case"
  $pn = Start-Panel $case "expanded"
  try {
    $s = $pn.s
    $shot = Shot $pn "shown"
    $t = Locate $pn $shot "net" "tile"
    if ($null -eq $t) { Check $case "shown" "the net tile is on the panel" $false "no square of its color"; return }
    # The icon after "Network" (x 23 + the title + 5, y 9.5, 14 px).
    $p = P $pn $t 90 16
    $band = @($t.x, ($t.y - [int](40 * $s)), ($t.x + $t.w), ($t.y + [int](4 * $s)))
    $before = TipPixels $shot $band[0] $band[1] $band[2] $band[3]
    [void][U]::Move($shot.L + $p[0], $shot.T + $p[1])
    Start-Sleep -Milliseconds 900
    $shot = Shot $pn "icon-pointed"
    $on = TipPixels $shot $band[0] $band[1] $band[2] $band[3]
    Check $case "icon pointed" "the icon's tip shows after a short wait" (($on - $before) -ge [int](600 * $s * $s)) "$before light pixels before, $on after"
    [void][U]::Click($shot.L + $p[0], $shot.T + $p[1])
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "icon-clicked"
    Check $case "icon clicked" "one click on the icon opens the Network card" (IsOpen $pn $shot $t) "tile color at its sample point"
    # The card now stands over the band: count only where the tip was, over
    # the tile's own top rows, which the card does not cover.
    $off = TipPixels $shot $band[0] ($t.y - [int](2 * $s)) $band[2] ($t.y + [int](4 * $s))
    Check $case "icon clicked" "the click takes the tip away" ($off -lt [int](40 * $s * $s)) "$off light pixels where the tip was"
    $ring = RingPixels $pn $shot $t
    Check $case "icon clicked" "no focus ring after a mouse click" ($ring -lt 8) "$ring focus-colored pixels"
    # The footer's keys: 11 px in, the caps centered 18 px under the footer line.
    $kx = [int](40 * $s); $ky = $shot.H - [int](17 * $s)
    $kband = @(0, ($shot.H - [int](90 * $s)), [int](320 * $s), ($shot.H - [int](36 * $s)))
    $base = TipPixels $shot $kband[0] $kband[1] $kband[2] $kband[3]
    [void][U]::Move($shot.L + $kx, $shot.T + $ky)
    Start-Sleep -Milliseconds 900
    $shot = Shot $pn "keys-pointed"
    $on = TipPixels $shot $kband[0] $kband[1] $kband[2] $kband[3]
    Check $case "keys pointed" "the shortcut's tip shows" (($on - $base) -ge [int](1500 * $s * $s)) "$base light pixels before, $on after"
    [void][U]::Click($shot.L + $kx, $shot.T + $ky)
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "keys-clicked"
    $off = TipPixels $shot $kband[0] $kband[1] $kband[2] $kband[3]
    Check $case "keys clicked" "a click takes the tip away" (($off - $base) -lt [int](300 * $s * $s)) "$base light pixels before the tip, $off after the click"
    $ring = [U]::Count($shot, $col.focus, 24, 0, $shot.H - [int](36 * $s), $shot.W - 1, $shot.H - 1)
    Check $case "keys clicked" "no focus ring after a mouse click" ($ring -lt 8) "$ring focus-colored pixels"
  } finally { Stop-Panel $pn }
}

# The stars of a bottom card (Drives with two drives, Graphics with two
# cards): a click on an empty star fills it and the card stays open, a click
# on a filled one of two empties it, and the last filled star stays filled.
# Their places come from the card's layout in panel.slint, from the card's
# bottom (the joiner, the bottom padding, then the rows from the last up):
# Drives lists C: (NVMe, with its health line, 41 px) then D: (SATA, 25);
# Graphics two rows of 50 px 8 apart (compact: 24 px each).
function StarPixels($pn, $shot, $color, $p) {
  $r = [int](6 * $pn.s)
  return [U]::Count($shot, $color, 24, $p[0] - $r, $p[1] - $r, $p[0] + $r, $p[1] + $r)
}
function Case-Star($view, $name) {
  $case = "$view-$name-stars"
  Write-Output "$case"
  $kind = $(if ($view -eq "compact") { "cell" } else { "tile" })
  $extra = $(if ($name -eq "drive") { @{ PULSE_DRIVES = "2" } } else { @{ PULSE_GPUS = "2" } })
  $pn = Start-Panel $case $view $extra
  try {
    $s = $pn.s
    $shot = Shot $pn "shown"
    $t = Locate $pn $shot $name $kind
    if ($null -eq $t) { Check $case "shown" "the $name tile is on the panel" $false "no square of its color"; return }
    $o = OpenWith $pn $shot $t "open"
    Check $case "open" "the $name card opens on one click" ($o.clicks -eq 1) "$($o.clicks) click(s)"
    if ($o.clicks -eq 0) { return }
    $shot = $o.shot
    $c = $(if ($view -eq "compact") { 9 + 10 + 10 } else { 11 + 10 + 10 })
    $join = $(if ($view -eq "compact") { 6 + 8 } else { 8 + 10 })
    # Star centers from the tile's top (window px): the second row, then the first.
    $rows = $(if ($name -eq "drive") { @((25 - 12.5), (25 + 41 - 12.5)) } elseif ($view -eq "compact") { @((24 - 12), (48 - 12)) } else { @((50 - 9), (108 - 9)) })
    $top = $t.y
    $second = @([int]($c * $s), [int]($top - ($join + $rows[0]) * $s))
    $first = @([int]($c * $s), [int]($top - ($join + $rows[1]) * $s))
    $color = $col[$name]
    # Where a ring around either star would be drawn.
    $ringBox = @(([int](($c - 14) * $s)), ($first[1] - [int](14 * $s)), ([int](($c + 14) * $s)), ($second[1] + [int](14 * $s)))
    # Drives: C: is the default (first row); Graphics: the card with more
    # video memory, the second row.
    $on = $(if ($name -eq "drive") { $first } else { $second })
    $off = $(if ($name -eq "drive") { $second } else { $first })
    $a = StarPixels $pn $shot $color $on; $b = StarPixels $pn $shot $color $off
    Check $case "open" "the default's star is filled, the other's empty" (($a -ge 20) -and ($b -lt 8)) "$a and $b star-colored pixels"
    [void][U]::Click($shot.L + $off[0], $shot.T + $off[1])
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "star-added"
    $b = StarPixels $pn $shot $color $off; $a = StarPixels $pn $shot $color $on
    Check $case "star added" "one click fills the empty star and keeps the other" (($b -ge 20) -and ($a -ge 20)) "$b and $a star-colored pixels"
    Check $case "star added" "the card stays open" (IsOpen $pn $shot $t) "tile color at its sample point"
    $ring = [U]::Count($shot, $col.focus, 24, $ringBox[0], $ringBox[1], $ringBox[2], $ringBox[3])
    Check $case "star added" "no focus ring after a mouse click" ($ring -lt 8) "$ring focus-colored pixels"
    [void][U]::Click($shot.L + $on[0], $shot.T + $on[1])
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "star-removed"
    $a = StarPixels $pn $shot $color $on; $b = StarPixels $pn $shot $color $off
    Check $case "star removed" "one click empties a filled star of two" (($a -lt 8) -and ($b -ge 20)) "$a and $b star-colored pixels"
    Check $case "star removed" "the card stays open" (IsOpen $pn $shot $t) "tile color at its sample point"
    [void][U]::Click($shot.L + $off[0], $shot.T + $off[1])
    Start-Sleep -Milliseconds $WaitMs
    $shot = Shot $pn "last-star"
    $b = StarPixels $pn $shot $color $off
    Check $case "last star" "the last filled star stays filled" ($b -ge 20) "$b star-colored pixels"
    Check $case "last star" "the card stays open" (IsOpen $pn $shot $t) "tile color at its sample point"
    $ring = [U]::Count($shot, $col.focus, 24, $ringBox[0], $ringBox[1], $ringBox[2], $ringBox[3])
    Check $case "last star" "no focus ring after a mouse click" ($ring -lt 8) "$ring focus-colored pixels"
  } finally { Stop-Panel $pn }
}

# Settings (round 11). The compact sheet's rows are 32 px each with no notes,
# so their places are known exactly: from the top with Settings just opened
# (PULSE_OPEN=settings), from the bottom with it at its end
# (PULSE_OPEN=settings-end). Each control must act on one click (the saved
# settings.json says so), leave no focus ring, and the change must show in
# the panel.
function Saved($pn) {
  $f = Join-Path $out "settings\$($pn.case)\settings.json"
  if (-not (Test-Path $f)) { return $null }
  return (Get-Content -Raw $f | ConvertFrom-Json)
}
function ClickAt($pn, $shot, $lx, $ly) {
  [void][U]::Click($shot.L + [int]($lx * $pn.s), $shot.T + [int]($ly * $pn.s))
  Start-Sleep -Milliseconds $WaitMs
}
function Rings($pn, $shot) {
  return [U]::Count($shot, $col.focus, 24, 0, [int](43 * $pn.s), $shot.W - 1, $shot.H - 1)
}
# Pixels of `ink` in a box (logical px), for what a change draws.
function InkIn($pn, $shot, $color, $tol, $x0, $y0, $x1, $y1) {
  $s = $pn.s
  return [U]::Count($shot, $color, $tol, [int]($x0 * $s), [int]($y0 * $s), [int]($x1 * $s), [int]($y1 * $s))
}
# The rows of the compact sheet from its top: their vertical middles.
function RowY($i) { return 43 + 32 * $i + 15.5 }
# A segment of a row's choice, by its place from the row's right end (the
# sheet's content ends at x 371): the last segment, or the first of three.
$lastSeg = 371 - 22

function Case-SettingsTop {
  $case = "compact-settings-top"
  Write-Output "$case"
  $pn = Start-Panel $case "compact" @{ PULSE_OPEN = "settings" }
  try {
    $shot = Shot $pn "shown"
    # Detail cards (row 5): Compact.
    ClickAt $pn $shot $lastSeg (RowY 5)
    $shot = Shot $pn "detail-cards"
    $v = Saved $pn
    Check $case "Detail cards" "one click picks Compact" ($v.card_detail -eq "compact") "saved $($v.card_detail)"
    Check $case "Detail cards" "no focus ring after a mouse click" ((Rings $pn $shot) -lt 8) "$(Rings $pn $shot) focus-colored pixels"
    # Long cards (row 6): Everything.
    ClickAt $pn $shot $lastSeg (RowY 6)
    $shot = Shot $pn "long-cards"
    $v = Saved $pn
    Check $case "Long cards" "one click picks Everything" ($v.long_cards -eq "everything") "saved $($v.long_cards)"
    Check $case "Long cards" "no focus ring after a mouse click" ((Rings $pn $shot) -lt 8) "$(Rings $pn $shot) focus-colored pixels"
    # Task Manager link (row 9, after View and Compact panel taps): Header, the first of three.
    ClickAt $pn $shot (371 - 160 + 28) (RowY 9)
    $shot = Shot $pn "task-manager-header"
    $v = Saved $pn
    Check $case "Task Manager link" "one click picks Header" ($v.task_manager -eq "header") "saved $($v.task_manager)"
    Check $case "Task Manager link" "no focus ring after a mouse click" ((Rings $pn $shot) -lt 8) "$(Rings $pn $shot) focus-colored pixels"
    # The shortcut's row (row 3): one click waits for keys (the row is
    # outlined in the focus color), one more stops waiting.
    ClickAt $pn $shot 120 (RowY 3)
    $shot = Shot $pn "keys-waiting"
    $band = InkIn $pn $shot $col.focus 24 4 (43 + 32 * 3 - 2) 376 (43 + 32 * 4 + 1)
    Check $case "Open or close Pulse" "one click waits for the new keys" ($band -ge 200) "$band focus-colored pixels on the row"
    ClickAt $pn $shot 120 (RowY 3)
    $shot = Shot $pn "keys-stopped"
    Check $case "Open or close Pulse" "one more click stops waiting, no ring left" ((Rings $pn $shot) -lt 8) "$(Rings $pn $shot) focus-colored pixels"
    # The header's Task Manager icon shows once Settings closes (the x).
    $before = InkIn $pn $shot (C "98a19d") 40 255 9 283 37
    ClickAt $pn $shot 359 23
    $shot = Shot $pn "settings-closed"
    $after = InkIn $pn $shot (C "98a19d") 40 255 9 283 37
    Check $case "closed" "Task Manager is an icon in the header" (($after - $before) -ge 25) "$before muted pixels where it goes in Settings, $after after"
  } finally { Stop-Panel $pn }
}

# Task Manager link: Hidden takes the link out of the Memory card, and
# Compact panel taps on Expand opens a card in the expanded panel and goes
# back on the next click.
function Case-SettingsChange {
  $case = "compact-settings-change"
  Write-Output "$case"
  $pn = Start-Panel $case "compact"
  try {
    $shot = Shot $pn "shown"
    $t = Locate $pn $shot "mem" "mini"
    if ($null -eq $t) { Check $case "shown" "the mem tile is on the panel" $false "no square"; return }
    # The Memory card's link, at its top right (under the tiles, x 250 on).
    $link = { param($sh) [U]::Count($sh, (C "f1f4f2"), 40, [int](250 * $pn.s), [int](($t.y / $pn.s + 49 + 8 + 8) * $pn.s), [int](370 * $pn.s), [int](($t.y / $pn.s + 49 + 8 + 32) * $pn.s)) }
    $o = OpenWith $pn $shot $t "cards"
    $withLink = & $link $o.shot
    Check $case "Cards" "the Memory card has its Task Manager link" ($withLink -ge 30) "$withLink light pixels where it goes"
    [void](ClickTile $pn $o.shot $t)
    # Settings by the gear, then Task Manager link: Hidden, and Compact
    # panel taps: Expand.
    $shot = Shot $pn "card-closed"
    ClickAt $pn $shot (380 - 7 - 28 - 2 - 14) 23
    $shot = Shot $pn "settings"
    ClickAt $pn $shot $lastSeg (RowY 9)
    ClickAt $pn $shot $lastSeg (RowY 8)
    $shot = Shot $pn "hidden-expand"
    $v = Saved $pn
    Check $case "Settings" "Hidden and Expand saved, one click each" (($v.task_manager -eq "hidden") -and ($v.compact_taps -eq "expand")) "saved $($v.task_manager), $($v.compact_taps)"
    Check $case "Settings" "no focus ring after a mouse click" ((Rings $pn $shot) -lt 8) "$(Rings $pn $shot) focus-colored pixels"
    ClickAt $pn $shot 359 23
    $shot = Shot $pn "back"
    $h0 = $shot.H
    # A tap on the Memory tile: the expanded panel, with the card.
    [void](ClickTile $pn $shot $t)
    $shot = Shot $pn "tap-expands"
    Check $case "Expand" "a tap in the compact panel shows the expanded one" ($shot.H -ge $h0 + [int](150 * $pn.s)) "height $h0 then $($shot.H)"
    $hero = Locate $pn $shot "mem" "hero"
    if ($null -ne $hero) {
      Check $case "Expand" "with the Memory card open" (IsOpen $pn $shot $hero) "tile color"
      $noLink = [U]::Count($shot, (C "f1f4f2"), 40, [int](250 * $pn.s), [int](($hero.y / $pn.s + 118 + 8 + 10) * $pn.s), [int](370 * $pn.s), [int](($hero.y / $pn.s + 118 + 8 + 36) * $pn.s))
      Check $case "Hidden" "the card has no Task Manager link" ($noLink -lt 10) "$noLink light pixels where it went"
      [void](ClickTile $pn $shot $hero)
      $shot = Shot $pn "tap-back"
      Check $case "Expand" "the next tap closes the card and goes back" ($shot.H -le $h0 + 2) "height $($shot.H), was $h0"
    } else { Check $case "Expand" "the Memory tile is found in the expanded panel" $false "no square" }
  } finally { Stop-Panel $pn }
}

# The sheet's end (two graphics cards, a battery): a star, a Show switch,
# the last shown card's switch (which stays), Graphics temperature and
# Show battery, one click each; the card left out leaves the tile's title.
function Case-SettingsEnd {
  $case = "compact-settings-end"
  Write-Output "$case"
  $pn = Start-Panel $case "compact" @{ PULSE_OPEN = "settings-end"; PULSE_GPUS = "2"; PULSE_BATTERY = "64,0" }
  try {
    $shot = Shot $pn "shown"
    $H = $shot.H / $pn.s
    # From the bottom: About (34.4 and 4 under it), Update notifications,
    # Updates (one line each in the compact sheet; a test copy has no update
    # status row), Show, Low memory alert, Show battery, Graphics
    # temperature, then Graphics cards (106), whose card lines start 46 px
    # into it, 26 apart.
    $about = $H - 4 - 34.4 - 2 * 32
    $batY = $about - 3 * 32 + 15.5
    $tempY = $about - 4 * 32 + 15.5
    $gc = $about - 4 * 32 - 106
    $line1 = $gc + 46 + 12; $line2 = $line1 + 26
    # The first card's star (AMD; the NVIDIA card has more memory and is on
    # the tile): both starred.
    ClickAt $pn $shot 42 $line1
    $shot = Shot $pn "star"
    $v = Saved $pn
    Check $case "Graphics cards" "one click stars the first card too" (@($v.card_stars).Count -eq 2) "$(@($v.card_stars).Count) saved stars"
    Check $case "Graphics cards" "no focus ring after a mouse click" ((Rings $pn $shot) -lt 8) "$(Rings $pn $shot) focus-colored pixels"
    # The first card's Show switch: hidden.
    ClickAt $pn $shot 354 $line1
    $shot = Shot $pn "show-off"
    $v = Saved $pn
    Check $case "Graphics cards" "one click hides the first card" (@($v.cards_hidden).Count -eq 1) "$(@($v.cards_hidden).Count) hidden"
    # The last shown card's switch stays on.
    ClickAt $pn $shot 354 $line2
    $shot = Shot $pn "last-shown"
    $v = Saved $pn
    Check $case "Graphics cards" "the last shown card stays shown" (@($v.cards_hidden).Count -eq 1) "$(@($v.cards_hidden).Count) hidden"
    Check $case "Graphics cards" "no focus ring after a mouse click" ((Rings $pn $shot) -lt 8) "$(Rings $pn $shot) focus-colored pixels"
    ClickAt $pn $shot 351 $tempY
    $shot = Shot $pn "temperature-off"
    $v = Saved $pn
    Check $case "Graphics temperature" "one click switches it off" ($v.gpu_temp -eq $false) "saved $($v.gpu_temp)"
    ClickAt $pn $shot 351 $batY
    $shot = Shot $pn "battery-off"
    $v = Saved $pn
    Check $case "Show battery" "one click switches it off" ($v.tiles.battery -eq $false) "saved $($v.tiles.battery)"
    Check $case "Show battery" "no focus ring after a mouse click" ((Rings $pn $shot) -lt 8) "$(Rings $pn $shot) focus-colored pixels"
    ClickAt $pn $shot 359 23
    $shot = Shot $pn "closed"
    # The battery's tile is gone: its muted square (x 15, 8 px into the last
    # row) is now the Graphics tile's colored one.
    $bat = [U]::Count($shot, (C "98a19d"), 12, [int](13 * $pn.s), $shot.H - [int](44 * $pn.s), [int](23 * $pn.s), $shot.H - [int](30 * $pn.s))
    Check $case "closed" "the battery's tile is gone" ($bat -lt 10) "$bat muted pixels where its square was"
  } finally { Stop-Panel $pn }
}

# The expanded sheet: Reset brings back Alt, Shift, P in one click (a saved
# shortcut of other keys shows it), and Detail cards' Compact acts on one.
function Case-SettingsExpanded {
  $case = "expanded-settings"
  Write-Output "$case"
  $dir = Join-Path $out "settings\$case"
  New-Item -ItemType Directory -Force $dir | Out-Null
  '{"hotkey":"Ctrl+Shift+F19","hotkey_last":"Ctrl+Shift+F19"}' | Set-Content (Join-Path $dir "settings.json")
  $pn = Start-Panel $case "expanded" @{ PULSE_OPEN = "settings" }
  try {
    $shot = Shot $pn "shown"
    # Detail cards: the row from y 363 (the shortcut's note takes three
    # lines beside Reset), 55 tall, its choice from 375 to 405; Compact is
    # the last segment.
    ClickAt $pn $shot (363 - 22) 390
    $shot = Shot $pn "detail-cards"
    $v = Saved $pn
    Check $case "Detail cards" "one click picks Compact" ($v.card_detail -eq "compact") "saved $($v.card_detail)"
    # Reset, left of the keys (Ctrl, Shift, F19 from x 252): x 200 to 245
    # on the row from y 219 to 291.
    ClickAt $pn $shot 222 255
    $shot = Shot $pn "reset"
    $v = Saved $pn
    Check $case "Reset" "one click goes back to Alt, Shift, P" ($v.hotkey -eq "Alt+Shift+P") "saved $($v.hotkey)"
    Check $case "Reset" "no focus ring after a mouse click" ((Rings $pn $shot) -lt 8) "$(Rings $pn $shot) focus-colored pixels"
  } finally { Stop-Panel $pn }
}

# The WSL row (round 11): one click opens the WSL card under it with no focus
# ring, its More opens and closes back to the card's top, and one more click
# on the row closes the card. With the sample readings the WSL row is the
# first of "Top apps" in both panels (list from y 134 compact, 209
# expanded). Opened, the expanded card does not fit under the tiles, so the
# area scrolls the WSL row to its top (y 166, the tiles' bottom); the compact
# panel keeps room for the whole card. Places from panel.slint (`WslCard`):
# More is 8 + 60 + 18 + 6 px into the compact card, 10 + 68 + 18 + 8 + 5 x 24
# + 6 into the full one.
function Case-Wsl($view) {
  $case = "$view-wsl"
  Write-Output "$case"
  $pn = Start-Panel $case $view
  try {
    $s = $pn.s
    $compact = ($view -eq "compact")
    $margin = $(if ($compact) { 9 } else { 11 })
    $listY = $(if ($compact) { 134 } else { 209 })
    $rowH = $(if ($compact) { 29 } else { 53 })
    $openTop = $(if ($compact) { 134 } else { 166 })
    $moreAt = $(if ($compact) { 8 + 60 + 18 + 6 + 13 } else { 10 + 68 + 18 + 8 + 120 + 6 + 13 })
    # A point of the row's own background: above the compact row's text, or
    # under the expanded row's detail line, left of its bar.
    $rowPt = { param($top) if ($compact) { @([int](200 * $s), [int](($top + 2) * $s)) } else { @([int](272 * $s), [int](($top + 46) * $s)) } }
    $isSel = { param($sh, $p) [U]::Diff($sh.At($p[0], $p[1]), $col.sel) -le 3 }
    $rings = { param($sh, $top) [U]::Count($sh, $col.focus, 24, 0, [int](($top - 3) * $s), $sh.W - 1, [int](($top + $rowH + 3) * $s)) }
    $shot = Shot $pn "shown"
    Check $case "shown" "the WSL row is closed" (-not (& $isSel $shot (& $rowPt $listY))) "row color at its sample point"
    [void][U]::Click($shot.L + [int](120 * $s), $shot.T + [int](($listY + $rowH / 2) * $s))
    Start-Sleep -Milliseconds ($WaitMs + 300)
    $shot = Shot $pn "click-1"
    Check $case "click 1" "one click opens the WSL card" (& $isSel $shot (& $rowPt $openTop)) "row color at y $openTop"
    $card = @([int](200 * $s), [int](($openTop + $rowH + 4) * $s))
    Check $case "click 1" "the card hangs under the row" (& $isSel $shot $card) "card color under the row"
    $r = & $rings $shot $openTop
    Check $case "click 1" "no focus ring after a mouse click" ($r -lt 8) "$r focus-colored pixels"
    # More, and back.
    $mc = [int](($openTop + $rowH + $moreAt) * $s)
    $x0 = [int](($margin + 10 + 29) * $s); $x1 = [int](($margin + 10 + 230) * $s)
    $th = [int](18 * $s); $ty = $mc - [int]($th / 2)
    $before = $shot
    [void][U]::Click($shot.L + [int](($margin + 10 + 45) * $s), $shot.T + $mc)
    Start-Sleep -Milliseconds ($WaitMs + 400)
    $shot = Shot $pn "more-open"
    $m = [U]::Match($before, $shot, $x0, $x1, $ty, $th, [int](40 * $s), $shot.H - $th)
    Check $case "More opened" "the More row is found again" ($m[1] -lt 30) ("at y {0}, mean difference {1:n1}" -f $m[0], $m[1])
    # Opened, the next Linux program shows under More: its name in the ink
    # color, where before there was only the card's padding and the gap.
    $lx0 = [int](($margin + 10 + 28) * $s); $lx1 = [int](($margin + 10 + 200) * $s)
    $ink0 = [U]::Count($before, $col.ink, 6, $lx0, $ty + $th + [int](2 * $s), $lx1, $ty + $th + [int](22 * $s))
    $ink1 = [U]::Count($shot, $col.ink, 6, $lx0, [int]$m[0] + $th + [int](2 * $s), $lx1, [int]$m[0] + $th + [int](22 * $s))
    Check $case "More opened" "the rest of the Linux programs show under More" ($ink1 -ge 30 -and $ink0 -lt 30) "$ink1 ink pixels under More, $ink0 before"
    # The ring is looked for on the row that was clicked: the program list
    # above it has app icons with edges near the focus color (VS Code's).
    $r = [U]::Count($shot, $col.focus, 24, 0, [int]$m[0] - [int](6 * $s), $shot.W - 1, [int]$m[0] + $th + [int](4 * $s))
    Check $case "More opened" "no focus ring after a mouse click" ($r -lt 8) "$r focus-colored pixels"
    [void][U]::Click($shot.L + [int](($margin + 10 + 45) * $s), $shot.T + [int]($m[0] + $th / 2))
    Start-Sleep -Milliseconds ($WaitMs + 400)
    $shot = Shot $pn "more-closed"
    $m2 = [U]::Match($before, $shot, $x0, $x1, $ty, $th, [int](40 * $s), $shot.H - $th)
    Check $case "More closed" "the card is back at its top" (& $isSel $shot (& $rowPt $openTop)) "row color at y $openTop"
    Check $case "More closed" "the More row is back where it was" ([math]::Abs($m2[0] - $ty) -le 2) ("at y {0}, was {1}" -f $m2[0], $ty)
    [void][U]::Click($shot.L + [int](120 * $s), $shot.T + [int](($openTop + $rowH / 2) * $s))
    Start-Sleep -Milliseconds ($WaitMs + 300)
    $shot = Shot $pn "click-2"
    Check $case "click 2" "one more click closes it" (-not (& $isSel $shot $card)) "no card color under the row"
    $r = & $rings $shot $openTop
    Check $case "click 2" "no focus ring after a mouse click" ($r -lt 8) "$r focus-colored pixels"
  } finally { Stop-Panel $pn }
}

Case-Wsl "expanded"
Case-Wsl "compact"
Case-SettingsTop
Case-SettingsChange
Case-SettingsEnd
Case-SettingsExpanded
Case-SettingsView
Case-TipClick
foreach ($v in @("expanded", "compact")) {
  Case-Star $v "drive"
  Case-Star $v "gpu"
  Case-Alerts $v
  Case-AlertLayer $v
  $top = $(if ($v -eq "compact") { "mini" } else { "hero" })
  $low = $(if ($v -eq "compact") { "cell" } else { "tile" })
  Case-Toggle $v "cpu" $top
  Case-Toggle $v "mem" $top
  Case-Toggle $v "gpu" $low
  Case-Toggle $v "drive" $low
  Case-Toggle $v "net" $low
  Case-More $v "cpu"
  Case-More $v "mem"
  Case-Switch $v "cpu" "gpu" $low
  Case-Switch $v "mem" "net" $low
  foreach ($th in @("dark", "light")) {
    Case-Join $v "cpu" $th
    Case-Join $v "mem" $th
  }
}

$results | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $out "results.json")
Remove-Item $copy -ErrorAction SilentlyContinue
Remove-Item (Join-Path $out "settings") -Recurse -ErrorAction SilentlyContinue
$total = $results.Count
Write-Output ""
Write-Output "$($total - $script:fails) of $total checks passed"
if ($Strict -and $script:fails -gt 0) { exit 1 }
